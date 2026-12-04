// Chat controller: owns the chat UI state and drives Aura while she listens, thinks and talks
// (docs/ARCHITECTURE.md, "جریان یک پیام"):
//
//   typing in the box        → listening (back to rest 1.8 s after the last keystroke)
//   message sent             → thinking (+ "waking up…" if the first word takes > 8 s: model loading)
//   first visible text       → talk; the bubble types the reply at a readable pace
//   [[emo:x]] / [[act:wave]] → one-shot animation + halo color (emotionMap.ts)
//   reply revealed           → rest; the bubble stays for a reading time, then fades
//   error                    → error animation + an in-character line; unreachable → offline halo
//
// Memory (phase 4): the conversation is stored by Rust and continues after a restart (the history is loaded
// on start); when a background memory pass learns something, a faint "یادم موند ✓" shows under the bubble.
//
// Tools (phase 5): Rust runs them inside the turn. One that has to ask first shows its question in the bubble
// with بله / همیشه / نه (no answer in 2 minutes = no); a reminder that was set adds "⏰ 14:25" under the reply.
// When a reminder is due, Rust shows Aura and sends `aura://reminder`: she waves, says it, and a soft ding
// plays (after the running reply, if one is running).
//
// At rest the halo shows Aura's mood (Rust `persona::MoodTracker`, pushed as `aura://mood`): the feeling of
// her recent replies for ~10 minutes, sleepy late at night. A reply's own feeling shows first, for a moment.
import type { BaseState } from '../character/Director';
import type { HaloState } from '../character/halo';
import {
  aiStatus,
  chatBudget,
  chatCancel,
  chatSend,
  historyClear,
  historyFreshStart,
  historyList,
  moodGet,
  type AiStatus,
  type Budget,
  type ChatEvent,
  type EndReason,
  type ErrorKind,
  type HistoryEntry,
  type Mood,
  type ReminderDue,
  type ToolAnswer,
  toolConfirm,
} from '../ipc/chat';
import { playDing } from './ding';
import type { MemoryChanged } from '../ipc/memory';
import { inputFill } from './budget';
import { settingsOpen } from '../ipc/settings';
import { emotionReaction, type EmotionAction, type EmotionReaction } from './emotionMap';
import { detectLang, reminderTime, STRINGS, systemLang, type Lang, type Strings } from './lang';
import { errorLine, readingTimeMs } from './lines';
import { TagStream, type Tag } from './tags';
import { Typewriter } from './typewriter';

export interface CharacterHooks {
  setBase(state: BaseState): void;
  play(action: EmotionAction): void;
  greet(): void;
  error(): void;
  setHalo(state: HaloState): void;
}

export type Phase = 'idle' | 'waiting' | 'streaming';

export interface Bubble {
  text: string;
  /** Text is still arriving or being revealed (shows the caret). */
  typing: boolean;
  /** Muted line under the text ("waking up…", "cut off"). */
  note: string | null;
  error: boolean;
  /** Offer a button that opens the settings window (Ollama missing, model not installed). */
  settings?: boolean;
}

/** A tool waiting for the user's OK (shown in the bubble). */
export interface ToolQuestion {
  callId: string;
  question: string;
}

export const MAX_INPUT = 2000;

/** The halo at rest for a mood (there is no "sad" halo: sadness shows in the animation only). */
export function restingHalo(mood: Mood): HaloState {
  switch (mood) {
    case 'happy':
    case 'annoyed':
    case 'sleepy':
      return mood;
    default:
      return 'calm';
  }
}

const LISTEN_IDLE_MS = 1800;
const WAKING_MS = 8000;
const STATUS_POLL_MS = 30_000;
const MOOD_HOLD_MS = 8000;
/** The "یادم موند ✓" hint stays at least this long (longer while the bubble it belongs to is open). */
const MEMORY_HINT_MS = 8000;
const SELF_CLEAR_ECHO_MS = 2000;
/** A due reminder stays readable a while longer than a reply (the user may be away from the screen). */
const REMINDER_EXTRA_MS = 12_000;
/** Reminders that came during a reply are said this long after it finished. */
const REMINDER_AFTER_TURN_MS = 2500;
/** Several reminders due at once arrive as separate events: gathered into one bubble. */
const REMINDER_GATHER_MS = 60;

export class ChatController {
  inputOpen = $state(false);
  historyOpen = $state(false);
  draft = $state('');
  phase = $state<Phase>('idle');
  bubble = $state<Bubble | null>(null);
  history = $state<HistoryEntry[]>([]);
  /** History entries before this index are no longer sent to the model. */
  windowStart = $state(0);
  mood = $state<Mood>('neutral');
  /** Context budget of the saved settings (long-message guard); null until loaded. */
  budget = $state<Budget | null>(null);
  lang = $state<Lang>(systemLang());
  /** null = not checked yet. */
  online = $state<boolean | null>(null);
  model = $state('');
  /** Bumped to ask the input box to take focus. */
  focusRequest = $state(0);
  /** A memory pass just learned something: the "یادم موند ✓" hint (facts as stored, for the tooltip). */
  memoryHint = $state<string[] | null>(null);
  /** A tool asks before it runs (بله / همیشه / نه). */
  confirm = $state<ToolQuestion | null>(null);
  readonly t: Strings = $derived(STRINGS[this.lang]);
  /** Draft size relative to what the model can take (> 1 = too long to send). */
  readonly inputFill: number = $derived(inputFill(this.draft, this.budget));
  readonly inputTooLong: boolean = $derived(this.inputFill > 1);

  /** Set by the bubble component: is the pointer over it? (keeps it from fading while being read) */
  isBubbleHovered: () => boolean = () => false;

  private turn = 0;
  private tags = new TagStream();
  private writer = new Typewriter();
  private streamDone = false;
  /** Text of the running turn (put back in the box if Rust refuses it as too long). */
  private sentText = '';
  /** A reply's own feeling is still showing on the halo (the mood takes over after MOOD_HOLD_MS). */
  private holding = false;
  private endReason: EndReason | null = null;
  private reaction: EmotionReaction | null = null;
  private raf = 0;
  private lastFrame = 0;
  private timers = { listen: 0, waking: 0, hide: 0, mood: 0, poll: 0, hint: 0, reminder: 0 };
  /** Muted line for the end of this reply (a reminder that was set). */
  private turnNote: string | null = null;
  /** Due reminders not said yet (a reply was running, or more are arriving). */
  private reminders: ReminderDue[] = [];
  /** When this window last cleared the conversation itself (to ignore the echo of `aura://memory-changed`). */
  private clearedAt = 0;
  private disposed = false;

  constructor(private readonly hooks: CharacterHooks) {}

  start(): () => void {
    void this.checkStatus();
    void this.refreshMood();
    void this.refreshBudget();
    void this.refreshHistory(); // the stored conversation (continues after a restart)
    this.timers.poll = window.setInterval(() => void this.checkStatus(), STATUS_POLL_MS);
    return () => this.dispose();
  }

  dispose(): void {
    this.disposed = true;
    for (const t of Object.values(this.timers)) {
      clearTimeout(t);
      clearInterval(t);
    }
    cancelAnimationFrame(this.raf);
  }

  // ───────────────────────────── input box ─────────────────────────────

  openInput(): void {
    this.inputOpen = true;
    this.focusRequest++;
    if (this.online === false) void this.checkStatus();
    void this.refreshBudget(); // settings may have changed since
  }

  closeInput(): void {
    this.inputOpen = false;
    this.historyOpen = false;
    this.stopListening();
  }

  toggleInput(): void {
    if (this.inputOpen) this.closeInput();
    else this.openInput();
  }

  /** Esc: close the history panel first, then the box. */
  escape(): void {
    if (this.historyOpen) this.historyOpen = false;
    else this.closeInput();
  }

  /** The window lost focus (user clicked elsewhere): tidy up unless something is in progress. */
  blurred(): void {
    if (!this.draft.trim()) this.closeInput();
  }

  onDraftInput(): void {
    clearTimeout(this.timers.listen);
    if (!this.draft.trim()) return this.stopListening();
    if (this.phase !== 'idle') return;
    this.hooks.setBase('listening');
    this.timers.listen = window.setTimeout(() => this.stopListening(), LISTEN_IDLE_MS);
  }

  private stopListening(): void {
    clearTimeout(this.timers.listen);
    if (this.phase === 'idle') this.hooks.setBase('idle');
  }

  // ───────────────────────────── a turn ─────────────────────────────

  send(): void {
    const text = this.draft.trim().slice(0, MAX_INPUT);
    if (!text || this.inputTooLong) return;
    this.draft = '';
    this.sentText = text;
    this.lang = detectLang(text) ?? this.lang;
    clearTimeout(this.timers.listen);
    if (this.phase !== 'idle') this.writer.finishNow(); // the running reply is replaced (Rust cancels it)

    const id = ++this.turn;
    this.tags = new TagStream();
    this.writer = new Typewriter();
    this.streamDone = false;
    this.endReason = null;
    this.reaction = null;
    this.turnNote = null;
    this.confirm = null;
    clearTimeout(this.timers.hide);
    clearTimeout(this.timers.mood);
    this.holding = false;
    this.bubble = null;
    this.hideMemoryHint();
    this.phase = 'waiting';
    this.hooks.setBase('thinking');
    this.hooks.setHalo('thinking');
    clearTimeout(this.timers.waking);
    this.timers.waking = window.setTimeout(() => {
      if (id === this.turn && this.phase === 'waiting') this.bubble = { text: '', typing: true, note: this.t.wakingUp, error: false };
    }, WAKING_MS);

    chatSend(text, (e) => this.onEvent(id, e)).catch((err) => this.onEvent(id, { type: 'error', kind: 'provider', message: String(err) }));
    if (this.historyOpen) void this.refreshHistory();
  }

  cancel(): void {
    void chatCancel();
  }

  private onEvent(id: number, e: ChatEvent): void {
    if (id !== this.turn || this.disposed) return; // a replaced turn
    switch (e.type) {
      case 'start':
        this.model = e.model;
        this.online = true; // it answered: back online even before the next status poll
        break;
      case 'thinking':
        break; // already thinking
      case 'delta':
        this.onText(this.tags.push(e.text));
        break;
      case 'history_trimmed':
        console.info(`[aura] ${e.dropped} old messages left the model's context window`);
        break;
      case 'tool_confirm':
        clearTimeout(this.timers.waking);
        this.confirm = { callId: e.callId, question: this.t.confirm.question(e.tool, e.args ?? {}) };
        // Waiting (no text yet): the question replaces "waking up…"; while talking it goes under the text.
        if (this.phase === 'waiting') this.bubble = { text: '', typing: false, note: null, error: false };
        break;
      case 'tool_done':
        this.confirm = null;
        if (!e.ok) console.info(`[aura] tool ${e.tool} failed or was refused`, e.info);
        else if (e.tool === 'reminder' && e.info.action === 'add' && typeof e.info.dueAt === 'number') {
          this.turnNote = this.t.reminderSet(reminderTime(e.info.dueAt, this.lang));
        }
        break;
      case 'done':
        this.confirm = null;
        this.onText(this.tags.flush());
        this.streamDone = true;
        this.endReason = e.reason;
        if (e.reason === 'length') this.writer.push(' …');
        if (this.phase === 'waiting') this.beginTalking(); // empty reply: still close the turn cleanly
        this.runLoop();
        void this.refreshHistory();
        void this.refreshMood();
        void this.refreshBudget();
        break;
      case 'error':
        this.confirm = null;
        this.onError(e.kind, e.message);
        break;
    }
  }

  /** The confirm bubble was answered (Rust continues the turn either way). */
  answerConfirm(answer: ToolAnswer): void {
    const c = this.confirm;
    if (!c) return;
    this.confirm = null;
    // Nothing said yet: back to thinking until the reply starts.
    if (this.phase === 'waiting' && this.bubble && !this.bubble.text) this.bubble = null;
    toolConfirm(c.callId, answer)
      .then((open) => {
        if (!open) console.info('[aura] the tool question had already expired');
      })
      .catch((e) => console.warn('[aura] tool_confirm failed', e));
  }

  private onText({ text, tags }: { text: string; tags: Tag[] }): void {
    for (const tag of tags) this.onTag(tag);
    if (!text) return;
    if (this.phase === 'waiting') this.beginTalking();
    this.writer.push(text);
    this.runLoop();
  }

  private onTag(tag: Tag): void {
    if (tag.kind === 'act' && tag.value === 'wave') return this.hooks.greet();
    if (tag.kind !== 'emo') return;
    const r = emotionReaction(tag.value);
    if (!this.reaction && r.action) this.hooks.play(r.action); // one animation per reply, the first feeling
    this.reaction = r; // the halo follows the latest one
  }

  private beginTalking(): void {
    clearTimeout(this.timers.waking);
    this.phase = 'streaming';
    this.hooks.setBase('talk');
    this.hooks.setHalo('speaking');
    this.bubble = { text: '', typing: true, note: null, error: false };
  }

  /** Reveals text frame by frame; ends the turn once the stream is done and everything is visible. */
  private runLoop(): void {
    if (this.raf) return;
    this.lastFrame = performance.now();
    const step = (now: number) => {
      this.raf = 0;
      if (this.disposed) return;
      const dt = now - this.lastFrame;
      this.lastFrame = now;
      if (this.writer.tick(dt) && this.bubble) this.bubble.text = this.writer.text;
      if (this.writer.caughtUp && this.streamDone) return this.finishTurn();
      if (!this.writer.caughtUp) this.raf = requestAnimationFrame(step); // else: woken again by the next push / done
    };
    this.raf = requestAnimationFrame(step);
  }

  private finishTurn(): void {
    const text = this.writer.text.trim();
    const note = this.endReason === 'incomplete' ? this.t.err.incomplete : this.turnNote;
    this.bubble = { text: text || this.t.err.empty, typing: false, note, error: false };
    this.endTurn(this.reaction?.halo ?? 'calm');
  }

  private onError(kind: ErrorKind, message: string): void {
    clearTimeout(this.timers.waking);
    this.writer.finishNow();
    const partial = this.writer.text.trim();
    if (kind === 'cancelled') {
      this.bubble = partial ? { text: partial, typing: false, note: null, error: false } : null;
      this.endTurn('calm');
      void this.refreshHistory();
      return;
    }
    console.warn(`[aura] chat error (${kind}): ${message}`);
    if (kind === 'input_too_long') {
      if (!this.draft.trim()) this.draft = this.sentText; // not stored by Rust: give the text back
      void this.refreshBudget();
    }
    this.hooks.error();
    const line = errorLine(this.t, kind, message, this.model);
    const settings = kind === 'unreachable' || kind === 'model_missing';
    this.bubble = partial ? { text: partial, typing: false, note: line, error: false, settings } : { text: line, typing: false, note: null, error: true, settings };
    if (kind === 'unreachable') this.online = false;
    this.endTurn('calm');
    void this.refreshHistory();
  }

  /** `feeling`: the halo of the reply's own emotion, shown for a moment before the mood takes over. */
  private endTurn(feeling: HaloState): void {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.phase = 'idle';
    this.streamDone = true;
    this.hooks.setBase(this.draft.trim() ? 'listening' : 'idle');
    this.hold(feeling);
    this.scheduleHide(readingTimeMs(this.bubble?.text.length ?? 0));
    if (this.reminders.length) this.scheduleReminders(REMINDER_AFTER_TURN_MS);
  }

  /** Shows `halo` for MOOD_HOLD_MS (if it differs from the resting one), then the mood again. */
  private hold(halo: HaloState): void {
    clearTimeout(this.timers.mood);
    this.holding = false;
    this.applyHalo(halo);
    if (halo === 'calm' || halo === restingHalo(this.mood)) return;
    this.holding = true;
    this.timers.mood = window.setTimeout(() => {
      this.holding = false;
      if (this.phase === 'idle') this.applyHalo(restingHalo(this.mood));
    }, MOOD_HOLD_MS);
  }

  /** Halo at rest: offline wins while Ollama is unreachable; plain "calm" means the mood's color. */
  private applyHalo(halo: HaloState): void {
    this.hooks.setHalo(this.online === false ? 'offline' : halo === 'calm' ? restingHalo(this.mood) : halo);
  }

  /** The mood changed (`aura://mood` or after a reply). Shows at once unless a turn or a feeling is on. */
  setMood(mood: Mood): void {
    if (mood === this.mood) return;
    this.mood = mood;
    if (this.phase === 'idle' && !this.holding) this.applyHalo('calm');
  }

  async refreshMood(): Promise<void> {
    try {
      this.setMood(await moodGet());
    } catch (e) {
      console.warn('[aura] mood_get failed', e);
    }
  }

  async refreshBudget(): Promise<void> {
    try {
      this.budget = await chatBudget();
    } catch (e) {
      console.warn('[aura] chat_budget failed', e);
    }
  }

  private scheduleHide(ms: number): void {
    clearTimeout(this.timers.hide);
    if (!this.bubble) return;
    this.timers.hide = window.setTimeout(() => {
      if (this.phase !== 'idle') return;
      if (this.isBubbleHovered()) return this.scheduleHide(2000);
      this.bubble = null;
    }, ms);
  }

  /** First-run setup finished: wave and say hello (no model call, so it works whatever the model does). */
  firstHello(): void {
    if (this.phase !== 'idle') return;
    this.hooks.greet();
    this.hold('happy');
    this.bubble = { text: this.t.firstHello, typing: false, note: null, error: false };
    this.scheduleHide(readingTimeMs(this.bubble.text.length) + 4000);
    void this.checkStatus();
  }

  openSettings(): void {
    void settingsOpen();
  }

  // ───────────────────────────── reminders ─────────────────────────────

  /** `aura://reminder`: Rust already showed the window and stored the line in the conversation. */
  reminderDue(r: ReminderDue): void {
    if (this.disposed) return;
    this.reminders.push(r);
    if (this.phase === 'idle') this.scheduleReminders(REMINDER_GATHER_MS); // else: after the reply (endTurn)
  }

  private scheduleReminders(ms: number): void {
    clearTimeout(this.timers.reminder);
    this.timers.reminder = window.setTimeout(() => this.sayReminders(), ms);
  }

  private sayReminders(): void {
    if (this.disposed || !this.reminders.length || this.phase !== 'idle') return;
    const text = this.reminders.map((r) => r.message).join('\n');
    this.reminders = [];
    this.hooks.greet();
    this.hold('happy');
    this.bubble = { text, typing: false, note: null, error: false };
    this.scheduleHide(readingTimeMs(text.length) + REMINDER_EXTRA_MS);
    void playDing();
    if (this.historyOpen) void this.refreshHistory();
  }

  // ───────────────────────────── memory ─────────────────────────────

  /** `aura://memory-learned`: show the hint (not over a reply that is still being typed). */
  memoryLearned(facts: string[]): void {
    if (!facts.length || this.disposed) return;
    this.memoryHint = facts;
    this.scheduleHintHide(MEMORY_HINT_MS);
    void this.refreshBudget(); // the memory block grew
  }

  private scheduleHintHide(ms: number): void {
    clearTimeout(this.timers.hint);
    this.timers.hint = window.setTimeout(() => {
      if (this.bubble && this.phase === 'idle') return this.scheduleHintHide(1500); // goes with the bubble
      this.memoryHint = null;
    }, ms);
  }

  hideMemoryHint(): void {
    clearTimeout(this.timers.hint);
    this.memoryHint = null;
  }

  /** The hint was clicked: the memory tab in the settings window. */
  openMemory(): void {
    this.hideMemoryHint();
    void settingsOpen('memory');
  }

  /** `aura://memory-changed`: a pass, an edit in the memory tab, or "delete everything" there. */
  memoryChanged(e: MemoryChanged): void {
    if (this.disposed) return;
    // Our own "پاک کردن" sends the same event; by then a new message may already be on its way.
    if (e.conversationCleared) {
      if (Date.now() - this.clearedAt > SELF_CLEAR_ECHO_MS) this.conversationCleared();
    } else if (this.historyOpen) void this.refreshHistory(); // a compaction moved the divider
    void this.refreshBudget();
  }

  /** The stored conversation was deleted (here or from the memory tab): empty the UI too. */
  private conversationCleared(): void {
    this.turn++; // ignore events of a reply that was running
    this.writer.finishNow();
    this.bubble = null;
    this.confirm = null;
    this.hideMemoryHint();
    if (this.phase !== 'idle') this.endTurn('calm');
    this.history = [];
    this.windowStart = 0;
    void this.refreshMood();
  }

  dismissBubble(): void {
    clearTimeout(this.timers.hide);
    if (this.phase === 'idle') this.bubble = null;
  }

  // ───────────────────────────── history & status ─────────────────────────────

  toggleHistory(): void {
    this.historyOpen = !this.historyOpen;
    if (this.historyOpen) void this.refreshHistory();
  }

  async refreshHistory(): Promise<void> {
    try {
      const view = await historyList();
      this.history = view.entries;
      this.windowStart = view.windowStart;
    } catch (e) {
      console.warn('[aura] history_list failed', e);
    }
  }

  async clearHistory(): Promise<void> {
    await historyClear();
    this.clearedAt = Date.now();
    this.conversationCleared();
    void this.refreshBudget();
  }

  /** "شروع تازه": keep the conversation on screen, but Aura starts over (nothing older is sent). */
  async freshStart(): Promise<void> {
    await historyFreshStart();
    this.turn++; // a running reply is cancelled by Rust; ignore its events
    this.writer.finishNow();
    this.confirm = null;
    if (this.phase !== 'idle') {
      this.bubble = null;
      this.endTurn('calm');
    }
    await this.refreshHistory();
    void this.refreshBudget();
  }

  async checkStatus(): Promise<void> {
    try {
      this.applyStatus(await aiStatus());
    } catch (e) {
      console.warn('[aura] ai_status failed', e);
    }
  }

  /** A status from a poll or from the `ai-status` event (settings saved, Ollama came back). */
  applyStatus(s: AiStatus): void {
    const was = this.online;
    this.online = s.reachable;
    if (s.model) this.model = s.model;
    if (was === this.online || this.phase !== 'idle') return;
    if (!this.online) {
      clearTimeout(this.timers.mood); // offline wins over a reply's feeling
      this.holding = false;
    }
    if (!this.holding) this.applyHalo('calm');
  }
}
