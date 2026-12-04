// The chat controller's turn flow against a scripted backend: what Aura does and what the bubble shows.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Budget, ChatEvent, Mood } from '../ipc/chat';

const backend = vi.hoisted(() => ({
  sends: [] as { text: string; emit: (e: ChatEvent) => void }[],
  reachable: true,
  mood: 'neutral' as Mood,
  budget: null as Budget | null,
}));

vi.mock('../ipc/chat', () => ({
  chatSend: vi.fn(async (text: string, emit: (e: ChatEvent) => void) => {
    backend.sends.push({ text, emit });
  }),
  chatCancel: vi.fn(async () => {}),
  historyList: vi.fn(async () => ({ entries: [], windowStart: 0 })),
  historyClear: vi.fn(async () => {}),
  historyFreshStart: vi.fn(async () => {}),
  chatBudget: vi.fn(async () => backend.budget),
  moodGet: vi.fn(async () => backend.mood),
  aiStatus: vi.fn(async () => ({ reachable: backend.reachable, version: '0.40.19', baseUrl: 'http://127.0.0.1:11434', model: '', error: null })),
  toolConfirm: vi.fn(async () => true),
}));

vi.mock('./ding', () => ({ playDing: vi.fn(async () => {}) }));

vi.mock('../ipc/settings', () => ({
  settingsOpen: vi.fn(async () => {}),
}));

const { ChatController } = await import('./chat.svelte');
const { settingsOpen } = await import('../ipc/settings');
const { STRINGS, reminderTime } = await import('./lang');
const { toolConfirm } = await import('../ipc/chat');
const { playDing } = await import('./ding');

let calls: string[];
let chat: InstanceType<typeof ChatController>;

function make(): InstanceType<typeof ChatController> {
  return new ChatController({
    setBase: (s) => calls.push(`base:${s}`),
    play: (a) => calls.push(`play:${a}`),
    greet: () => calls.push('greet'),
    error: () => calls.push('error'),
    setHalo: (h) => calls.push(`halo:${h}`),
  });
}

function send(text: string): (e: ChatEvent) => void {
  chat.draft = text;
  chat.send();
  return backend.sends[backend.sends.length - 1].emit;
}

beforeEach(() => {
  vi.stubGlobal('window', globalThis);
  vi.stubGlobal('navigator', { language: 'en-US', languages: ['en-US'] });
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'performance'] });
  // No rAF in node: 60 fps frames on the fake clock.
  vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => setTimeout(() => cb(performance.now()), 16));
  vi.stubGlobal('cancelAnimationFrame', (id: number) => clearTimeout(id));
  backend.sends.length = 0;
  backend.reachable = true;
  backend.mood = 'neutral';
  backend.budget = null;
  calls = [];
  chat = make();
});

afterEach(() => {
  chat.dispose();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('ChatController', () => {
  it('listens while typing and rests after a pause', () => {
    chat.draft = 'سل';
    chat.onDraftInput();
    expect(calls).toEqual(['base:listening']);
    vi.advanceTimersByTime(1900);
    expect(calls).toEqual(['base:listening', 'base:idle']);
  });

  it('runs a whole turn: think → talk with emotion → rest, then fades', () => {
    const emit = send('سلام داش');
    expect(chat.lang).toBe('fa');
    expect(chat.phase).toBe('waiting');
    expect(chat.draft).toBe('');
    expect(calls).toEqual(['base:thinking', 'halo:thinking']);

    emit({ type: 'start', messageId: 'm1', model: 'gemma4:e2b' });
    emit({ type: 'delta', text: '[[emo:hap' });
    expect(chat.phase).toBe('waiting'); // nothing visible yet
    emit({ type: 'delta', text: 'py]] سلام! ' });
    expect(chat.phase).toBe('streaming');
    expect(calls).toContain('play:happy');
    expect(calls).toContain('base:talk');
    expect(calls).toContain('halo:speaking');
    emit({ type: 'delta', text: '[[emo:smile]] خوبی؟' });
    emit({ type: 'done', reason: 'stop', usage: { prompt: 900, completion: 20 } });
    expect(chat.bubble?.typing).toBe(true); // still revealing

    vi.advanceTimersByTime(1500);
    expect(chat.phase).toBe('idle');
    expect(chat.bubble).toEqual({ text: 'سلام! خوبی؟', typing: false, note: null, error: false });
    expect(calls.filter((c) => c.startsWith('play:'))).toEqual(['play:happy']); // one animation per reply
    expect(calls.slice(-2)).toEqual(['base:idle', 'halo:happy']);
    expect(chat.model).toBe('gemma4:e2b');

    vi.advanceTimersByTime(8000);
    expect(calls[calls.length - 1]).toBe('halo:calm');
    vi.advanceTimersByTime(30_000);
    expect(chat.bubble).toBeNull();
  });

  it('keeps the bubble while it is hovered', () => {
    const emit = send('hi');
    emit({ type: 'delta', text: 'Hey.' });
    emit({ type: 'done', reason: 'stop', usage: null });
    vi.advanceTimersByTime(500);
    let hovered = true;
    chat.isBubbleHovered = () => hovered;
    vi.advanceTimersByTime(60_000);
    expect(chat.bubble?.text).toBe('Hey.');
    hovered = false;
    vi.advanceTimersByTime(2100);
    expect(chat.bubble).toBeNull();
  });

  it('says it is waking up when the first word takes long (model loading)', () => {
    const emit = send('hello');
    vi.advanceTimersByTime(8100);
    expect(chat.bubble?.note).toBe(STRINGS.en.wakingUp);
    expect(chat.bubble?.typing).toBe(true);
    emit({ type: 'delta', text: 'Morning!' });
    expect(chat.bubble?.note).toBeNull();
  });

  it('waves on [[act:wave]] and appends … when cut by the token cap', () => {
    const emit = send('hi');
    emit({ type: 'delta', text: '[[act:wave]] Hi there' });
    emit({ type: 'done', reason: 'length', usage: null });
    vi.advanceTimersByTime(2000);
    expect(calls).toContain('greet');
    expect(chat.bubble?.text).toBe('Hi there …');
  });

  it('notes an incomplete reply', () => {
    const emit = send('hi');
    emit({ type: 'delta', text: 'Well, the thing is' });
    emit({ type: 'done', reason: 'incomplete', usage: null });
    vi.advanceTimersByTime(2000);
    expect(chat.bubble?.note).toBe(STRINGS.en.err.incomplete);
  });

  it('goes offline when Ollama is unreachable, and back when it answers', () => {
    const emit = send('hi');
    emit({ type: 'error', kind: 'unreachable', message: 'connection refused' });
    expect(calls).toContain('error');
    expect(chat.online).toBe(false);
    expect(chat.phase).toBe('idle');
    expect(chat.bubble).toEqual({ text: STRINGS.en.err.unreachable, typing: false, note: null, error: true, settings: true });
    expect(calls[calls.length - 1]).toBe('halo:offline');

    const emit2 = send('hi again');
    emit2({ type: 'start', messageId: 'm2', model: 'gemma4:e2b' });
    emit2({ type: 'delta', text: "I'm here." });
    emit2({ type: 'done', reason: 'stop', usage: null });
    vi.advanceTimersByTime(2000);
    expect(chat.online).toBe(true);
    expect(calls[calls.length - 1]).toBe('halo:calm');
  });

  it('keeps the partial text when stopped, and the error line as a note after partial text', () => {
    let emit = send('tell me a story');
    emit({ type: 'delta', text: 'Once upon a time' });
    emit({ type: 'error', kind: 'cancelled', message: '' });
    expect(chat.bubble).toEqual({ text: 'Once upon a time', typing: false, note: null, error: false });
    expect(calls).not.toContain('error');

    emit = send('again');
    emit({ type: 'delta', text: 'There was' });
    emit({ type: 'error', kind: 'timeout', message: 'no data for 120s' });
    expect(chat.bubble).toEqual({ text: 'There was', typing: false, note: STRINGS.en.err.timeout, error: false, settings: false });
  });

  it('ignores events of a reply that was replaced by a newer message', () => {
    const first = send('one');
    first({ type: 'delta', text: 'First answer' });
    const second = send('two');
    first({ type: 'delta', text: ' still going' });
    first({ type: 'error', kind: 'cancelled', message: '' });
    expect(chat.phase).toBe('waiting');
    second({ type: 'delta', text: 'Second.' });
    second({ type: 'done', reason: 'stop', usage: null });
    vi.advanceTimersByTime(2000);
    expect(chat.bubble?.text).toBe('Second.');
  });

  it('closes an empty reply cleanly', () => {
    const emit = send('hi');
    emit({ type: 'delta', text: '[[emo:shy]]' });
    emit({ type: 'done', reason: 'stop', usage: null });
    vi.advanceTimersByTime(100);
    expect(chat.phase).toBe('idle');
    expect(chat.bubble?.text).toBe(STRINGS.en.err.empty);
  });

  it('Esc closes the history first, then the box', () => {
    chat.openInput();
    chat.toggleHistory();
    chat.escape();
    expect([chat.inputOpen, chat.historyOpen]).toEqual([true, false]);
    chat.escape();
    expect(chat.inputOpen).toBe(false);
  });

  it('only closes on blur when nothing is typed', () => {
    chat.openInput();
    chat.draft = 'half a thought';
    chat.blurred();
    expect(chat.inputOpen).toBe(true);
    chat.draft = '';
    chat.blurred();
    expect(chat.inputOpen).toBe(false);
  });

  it('says the first hello with a wave after the setup', () => {
    chat.firstHello();
    expect(calls).toEqual(['greet', 'halo:happy']);
    expect(chat.bubble).toEqual({ text: STRINGS.en.firstHello, typing: false, note: null, error: false });
    vi.advanceTimersByTime(9000);
    expect(calls.at(-1)).toBe('halo:calm');
    vi.advanceTimersByTime(30_000);
    expect(chat.bubble).toBeNull();
  });

  it('a missing model offers the settings window', () => {
    const emit = send('hi');
    emit({ type: 'error', kind: 'model_missing', message: 'model "gemma4:e2b" not found, try pulling it first' });
    expect(chat.bubble?.settings).toBe(true);
    chat.openSettings();
    expect(settingsOpen).toHaveBeenCalledOnce();
  });

  it('follows ai-status events', () => {
    chat.applyStatus({ reachable: false, version: null, baseUrl: 'http://127.0.0.1:11434', model: '', error: { kind: 'unreachable', message: 'refused' } });
    expect(chat.online).toBe(false);
    expect(calls.at(-1)).toBe('halo:offline');
    chat.applyStatus({ reachable: true, version: '0.40.19', baseUrl: 'http://127.0.0.1:11434', model: 'gemma4:e4b', error: null });
    expect(chat.online).toBe(true);
    expect(chat.model).toBe('gemma4:e4b');
    expect(calls.at(-1)).toBe('halo:calm');
  });

  it('rests in the color of her mood, after showing a reply\'s own feeling for a moment', async () => {
    chat.setMood('sleepy');
    expect(calls.at(-1)).toBe('halo:sleepy');
    chat.setMood('sad'); // no sad halo: calm
    expect(calls.at(-1)).toBe('halo:calm');

    let emit = send('again??');
    emit({ type: 'delta', text: '[[emo:annoyed]] Again.' });
    backend.mood = 'annoyed'; // what Rust's tracker says after this reply
    emit({ type: 'done', reason: 'stop', usage: null });
    await vi.advanceTimersByTimeAsync(1500);
    expect(calls.at(-1)).toBe('halo:annoyed');
    expect(chat.mood).toBe('annoyed');
    await vi.advanceTimersByTimeAsync(9000);
    expect(calls.at(-1)).toBe('halo:annoyed'); // the mood stays after the moment

    emit = send('hmm, let me think');
    emit({ type: 'delta', text: '[[emo:thinking]] Hm. Maybe.' });
    emit({ type: 'done', reason: 'stop', usage: null });
    await vi.advanceTimersByTimeAsync(1500);
    expect(calls.at(-1)).toBe('halo:thinking'); // the reply's own feeling first
    chat.setMood('happy'); // a mood event meanwhile waits for it
    expect(calls.at(-1)).toBe('halo:thinking');
    await vi.advanceTimersByTimeAsync(8000);
    expect(calls.at(-1)).toBe('halo:happy');
  });

  it('does not send a message the model cannot take, and gets refused ones back', async () => {
    backend.budget = { model: '', numCtx: 2048, compact: true, ratio: 1, safety: 205, reply: 200, persona: 900, memory: 0, tools: 0, history: 0, room: 743, turnOverhead: 20, inputMax: 100, lastPrompt: null, lastCached: null };
    await chat.refreshBudget();
    chat.draft = 'a'.repeat(400);
    expect(chat.inputTooLong).toBe(true);
    chat.send();
    expect(backend.sends).toHaveLength(0);
    expect(chat.draft).toHaveLength(400);

    chat.draft = 'short one';
    expect(chat.inputTooLong).toBe(false);
    const emit = send('short one');
    expect(chat.draft).toBe('');
    emit({ type: 'error', kind: 'input_too_long', message: 'message needs ~120 tokens, limit 100' });
    expect(chat.draft).toBe('short one');
    expect(chat.bubble?.text).toBe(STRINGS.en.err.inputTooLong);
  });

  it('a fresh start keeps the history on screen and marks where Aura starts over', async () => {
    const { historyList } = await import('../ipc/chat');
    vi.mocked(historyList).mockResolvedValueOnce({ entries: [{ id: 'u1', role: 'user', text: 'hi', ts: 1, partial: false }, { id: 'a1', role: 'assistant', text: 'Hey.', ts: 2, partial: false }], windowStart: 2 });
    await chat.freshStart();
    expect(chat.history).toHaveLength(2);
    expect(chat.windowStart).toBe(2);
  });

  it('shows "noted" after a memory pass, and its click opens the memory tab', async () => {
    chat.memoryLearned([]);
    expect(chat.memoryHint).toBeNull();
    chat.memoryLearned(['Kano has a cat named Mochi.']);
    expect(chat.memoryHint).toEqual(['Kano has a cat named Mochi.']);
    vi.advanceTimersByTime(8000);
    expect(chat.memoryHint).toBeNull();

    chat.memoryLearned(['Kano likes green tea.']);
    chat.openMemory();
    expect(chat.memoryHint).toBeNull();
    expect(settingsOpen).toHaveBeenLastCalledWith('memory');
  });

  it('the "noted" hint stays with an open bubble and goes away with a new message', async () => {
    let emit = send('remember: I hate mornings');
    emit({ type: 'start', messageId: 'a1', model: 'gemma4:e2b' });
    emit({ type: 'delta', text: '[[emo:smile]] Noted.' });
    emit({ type: 'done', reason: 'stop', usage: null });
    await vi.advanceTimersByTimeAsync(1500);
    chat.isBubbleHovered = () => true; // being read: the bubble stays, and the hint with it
    chat.memoryLearned(['Kano hates mornings.']);
    await vi.advanceTimersByTimeAsync(12_000);
    expect(chat.bubble).not.toBeNull();
    expect(chat.memoryHint).not.toBeNull();
    emit = send('and coffee');
    expect(chat.memoryHint).toBeNull();
    emit({ type: 'error', kind: 'cancelled', message: 'cancelled' });
  });

  it('empties the history when the memory tab deletes everything', async () => {
    const { historyList } = await import('../ipc/chat');
    vi.mocked(historyList).mockResolvedValueOnce({ entries: [{ id: 'u1', role: 'user', text: 'hi', ts: 1, partial: false }], windowStart: 0 });
    await chat.refreshHistory();
    expect(chat.history).toHaveLength(1);
    chat.memoryChanged({ conversationCleared: false });
    expect(chat.history).toHaveLength(1);
    chat.memoryChanged({ conversationCleared: true });
    expect(chat.history).toHaveLength(0);
  });

  it('ignores the echo of its own clear, so a message sent right after survives', async () => {
    await chat.clearHistory();
    const emit = send('hello again');
    emit({ type: 'start', messageId: 'a2', model: 'gemma4:e2b' });
    chat.memoryChanged({ conversationCleared: true });
    emit({ type: 'delta', text: 'Hi.' });
    expect(chat.phase).not.toBe('idle');
  });

  // ── tools (phase 5) ──

  it('asks in the bubble when a tool needs an OK, then goes on thinking', () => {
    const emit = send('remember I like green tea');
    emit({ type: 'start', messageId: 'a1', model: 'gemma4:e2b' });
    emit({ type: 'tool_confirm', callId: 't9', tool: 'memory', args: { action: 'remember', fact: 'The user likes green tea.' } });
    expect(chat.confirm).toEqual({ callId: 't9', question: 'Remember this?\n«The user likes green tea.»' });
    expect(chat.bubble).toEqual({ text: '', typing: false, note: null, error: false });
    vi.advanceTimersByTime(9000);
    expect(chat.bubble?.note).toBeNull(); // no "waking up" over the question

    chat.answerConfirm('always');
    expect(toolConfirm).toHaveBeenLastCalledWith('t9', 'always');
    expect(chat.confirm).toBeNull();
    expect(chat.bubble).toBeNull(); // back to thinking
    expect(chat.phase).toBe('waiting');
    chat.answerConfirm('no'); // a second click does nothing
    expect(toolConfirm).toHaveBeenCalledTimes(1);

    emit({ type: 'tool_done', tool: 'memory', ok: true, info: { action: 'remember', fact: 'The user likes green tea.', new: true } });
    emit({ type: 'delta', text: 'Noted.' });
    emit({ type: 'done', reason: 'stop', usage: null });
    vi.advanceTimersByTime(1500);
    expect(chat.bubble).toEqual({ text: 'Noted.', typing: false, note: null, error: false });
  });

  it('a question under text already said, gone when the turn ends', () => {
    const emit = send('یادت باشه چای سبز دوست دارم');
    emit({ type: 'delta', text: 'باشه، ' });
    vi.advanceTimersByTime(500);
    emit({ type: 'tool_confirm', callId: 't1', tool: 'memory', args: { action: 'remember', fact: 'The user likes green tea.' } });
    expect(chat.bubble?.text.trim()).toBe('باشه،'); // the text stays
    expect(chat.confirm?.question.startsWith('اینو یادم بمونه؟')).toBe(true);
    emit({ type: 'error', kind: 'cancelled', message: 'cancelled' });
    expect(chat.confirm).toBeNull();
  });

  it('notes the time of a reminder it set under the reply', () => {
    const now = Date.now();
    const emit = send('remind me in 20 minutes to take the tea');
    emit({ type: 'tool_done', tool: 'reminder', ok: true, info: { action: 'add', id: 1, text: 'take the tea', dueAt: now + 20 * 60_000 } });
    emit({ type: 'delta', text: "Okay, I'll remind you at 14:25." });
    emit({ type: 'done', reason: 'stop', usage: null });
    vi.advanceTimersByTime(3000);
    expect(chat.bubble?.note).toBe(`⏰ ${reminderTime(now + 20 * 60_000, 'en')}`);
  });

  it('says a due reminder with a wave and a ding — after the running reply', () => {
    const r = { id: 3, text: 'چای', message: '⏰ یادت نره: چای', dueAt: 1, late: false };
    chat.reminderDue(r);
    vi.advanceTimersByTime(100);
    expect(calls).toContain('greet');
    expect(chat.bubble).toEqual({ text: r.message, typing: false, note: null, error: false });
    expect(playDing).toHaveBeenCalledTimes(1);

    calls = [];
    const emit = send('hi');
    chat.reminderDue({ ...r, id: 4, message: '⏰ Reminder: stretch' });
    vi.advanceTimersByTime(500);
    expect(calls).not.toContain('greet'); // not in the middle of a reply
    emit({ type: 'delta', text: 'Hey.' });
    emit({ type: 'done', reason: 'stop', usage: null });
    vi.advanceTimersByTime(1000);
    expect(chat.bubble?.text).toBe('Hey.');
    vi.advanceTimersByTime(3000);
    expect(chat.bubble?.text).toBe('⏰ Reminder: stretch');
    expect(calls).toContain('greet');
    expect(playDing).toHaveBeenCalledTimes(2);
    vi.advanceTimersByTime(12_000);
    expect(chat.bubble).not.toBeNull(); // a reminder stays readable longer than a reply
  });

  it('gathers reminders due at the same time into one bubble', () => {
    chat.reminderDue({ id: 1, text: 'a', message: '⏰ Reminder: a', dueAt: 1, late: false });
    chat.reminderDue({ id: 2, text: 'b', message: '⏰ Reminder: b', dueAt: 1, late: false });
    vi.advanceTimersByTime(100);
    expect(chat.bubble?.text).toBe('⏰ Reminder: a\n⏰ Reminder: b');
    expect(calls.filter((c) => c === 'greet')).toHaveLength(1);
  });
});
