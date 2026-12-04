// Animation Director: decides which sprite action/frame is visible. Pure logic, no rendering, no timers:
// the renderer calls update(now) every tick and receives show/crossfade commands. See docs/ARCHITECTURE.md
// ("Animation Director") and docs/SPRITES.md (rest rig, transition rules).
//
// Layers:
//   base     persistent state: idle (= REST: the code-animated rest pose + occasional idle "accent"), listening,
//            thinking, talk
//   one-shot plays one cycle on top of the base, then returns to it: wave, happy, sad, error (holds last frame)
//
// Transition rules:
//   - from REST (or an accent), anything starts at once
//   - immediate requests start now; everything else waits for the current loop cycle to end
//   - one-shots are only interrupted by requests with priority >= INTERRUPT_PRIORITY (listening, error)
//   - EVERY change of clip (and every return to rest) is a crossfade (`crossfadeMs`); frame steps inside a
//     clip are plain `show`s, or crossfades of the clip's `blend_ms` when it has one (slow face loops).
//     Hard cuts between clips read as a "slideshow" even when the poses match.

import { frameAt, type ActionDef } from './manifest';

export type BaseState = 'idle' | 'listening' | 'thinking' | 'talk';

export const PRIORITY = {
  error: 100,
  listening: 80,
  thinking: 60,
  talk: 50,
  emotion: 30,
  greet: 20,
  accent: 5,
  rest: 0,
} as const;

/** Requests at or above this priority may cut into a running one-shot. */
export const INTERRUPT_PRIORITY = PRIORITY.listening;

export interface DirectorOutput {
  /** Display this frame. Only used for the next frame of the clip already visible (and the very first frame). */
  show(action: string, frame: number): void;
  /** Fade from whatever is visible now to this frame over `ms`. Used for every change of clip. */
  crossfade(action: string, frame: number, ms: number): void;
}

export interface DirectorOptions {
  actions: Record<string, Pick<ActionDef, 'durations_ms' | 'total_ms' | 'loop'> & Partial<Pick<ActionDef, 'blend_ms'>>>;
  rest: { action: string; frame: number };
  /** Which sprite action loops for each non-idle base state. */
  baseActions?: Partial<Record<Exclude<BaseState, 'idle'>, string>>;
  /** Action played as the occasional accent while resting. Default: rest.action. */
  accentAction?: string;
  accentMinMs?: number;
  accentMaxMs?: number;
  crossfadeMs?: number;
  /** How long a non-looping one-shot (error) holds its last frame. */
  holdMs?: number;
  /** Injectable RNG in [0, 1) for deterministic tests. */
  random?: () => number;
  /** Actions that are currently usable (e.g. textures loaded). Default: all. */
  isReady?: (action: string) => boolean;
}

interface Playing {
  action: string;
  kind: 'base' | 'accent' | 'oneshot';
  priority: number;
  startedAt: number;
  /** Loop forever (base) vs one cycle (accent/oneshot). */
  loop: boolean;
  holdMs: number;
}

type Pending =
  | { type: 'rest'; priority: number }
  | { type: 'oneshot'; action: string; priority: number; holdMs: number };

export interface DirectorSnapshot {
  base: BaseState;
  debugAction: string | null;
  action: string;
  frame: number;
  kind: 'rest' | Playing['kind'];
  pending: string | null;
  nextAccentInMs: number | null;
}

export class Director {
  private readonly opts: Required<Omit<DirectorOptions, 'baseActions' | 'accentAction'>> & {
    baseActions: Record<Exclude<BaseState, 'idle'>, string>;
    accentAction: string;
  };
  private base: BaseState = 'idle';
  private playing: Playing | null = null; // null = REST
  private pending: Pending | null = null;
  private nextAccentAt: number | null = null;
  private lastCycle = 0;
  private shown: { action: string; frame: number } | null = null;
  private paused = false;
  private debugAction: string | null = null;

  constructor(
    options: DirectorOptions,
    private readonly out: DirectorOutput,
  ) {
    this.opts = {
      accentMinMs: 6000,
      accentMaxMs: 14000,
      crossfadeMs: 200,
      holdMs: 3000,
      random: Math.random,
      isReady: () => true,
      ...options,
      baseActions: { listening: 'listening', thinking: 'thinking', talk: 'talk', ...options.baseActions },
      accentAction: options.accentAction ?? options.rest.action,
    };
  }

  // ───────────────────────────── public API ─────────────────────────────

  /** Call once after construction. Shows the rest frame and schedules the first accent. */
  start(now: number): void {
    this.playing = null;
    this.emit(this.opts.rest.action, this.opts.rest.frame);
    this.scheduleAccent(now);
  }

  setBase(state: BaseState, now: number): void {
    this.debugAction = null;
    this.base = state;
    const cur = this.playing;
    if (state === 'idle') {
      // Let a running loop finish its cycle, then rest. One-shots return to rest on their own.
      if (cur?.kind === 'base') this.queue({ type: 'rest', priority: PRIORITY.rest });
      else if (cur === null) this.scheduleAccent(now);
      return;
    }
    const action = this.opts.baseActions[state];
    if (!this.ready(action)) return;
    const priority = PRIORITY[state];
    if (cur?.kind === 'oneshot' && priority < INTERRUPT_PRIORITY) return; // returns to the new base when done
    if (cur?.kind === 'base' && cur.action === action) return;
    if (this.pending?.type === 'rest') this.pending = null;
    this.begin({ action, kind: 'base', priority, loop: true, holdMs: 0 }, now);
  }

  /** One cycle of `action` on top of the base. Ignored if the action is unknown or not ready. */
  play(action: string, now: number, opts: { priority?: number; immediate?: boolean; holdMs?: number } = {}): void {
    const def = this.opts.actions[action];
    if (!def || !this.ready(action)) return;
    const priority = opts.priority ?? PRIORITY.emotion;
    const holdMs = opts.holdMs ?? (def.loop ? 0 : this.opts.holdMs);
    const cur = this.playing;
    const req: Omit<Playing, 'startedAt'> = { action, kind: 'oneshot', priority, loop: false, holdMs };

    if (cur === null || cur.kind === 'accent') return this.begin(req, now);
    if (cur.kind === 'oneshot') {
      if (priority >= INTERRUPT_PRIORITY && priority > cur.priority) return this.begin(req, now);
      return this.queue({ type: 'oneshot', action, priority, holdMs });
    }
    // cur.kind === 'base'
    if (opts.immediate || priority >= INTERRUPT_PRIORITY) return this.begin(req, now);
    this.queue({ type: 'oneshot', action, priority, holdMs });
  }

  greet(now: number): void {
    this.play('wave', now, { priority: PRIORITY.greet });
  }

  error(now: number): void {
    this.play('error', now, { priority: PRIORITY.error, immediate: true });
  }

  /**
   * Debug only: loop any action as the base, bypassing state rules. `null` returns to normal idle behaviour.
   */
  debugLoop(action: string | null, now: number): void {
    this.pending = null;
    if (action === null) {
      this.debugAction = null;
      this.base = 'idle';
      return this.toRest(now);
    }
    if (!this.ready(action)) return;
    this.debugAction = action;
    this.begin({ action, kind: 'base', priority: PRIORITY.error, loop: true, holdMs: 0 }, now);
  }

  /** Freeze timing (window hidden). On resume, the current clip restarts cleanly. */
  setPaused(paused: boolean, now: number): void {
    if (this.paused === paused) return;
    this.paused = paused;
    if (!paused) {
      if (this.playing) this.playing.startedAt = now;
      this.lastCycle = 0;
      if (!this.playing) this.scheduleAccent(now);
    }
  }

  update(now: number): void {
    if (this.paused) return;
    const cur = this.playing;

    if (cur === null) {
      if (this.pending) return this.applyPending(now);
      if (this.base === 'idle' && !this.debugAction && this.nextAccentAt !== null && now >= this.nextAccentAt && this.ready(this.opts.accentAction)) {
        this.begin({ action: this.opts.accentAction, kind: 'accent', priority: PRIORITY.accent, loop: false, holdMs: 0 }, now);
      }
      return;
    }

    const def = this.opts.actions[cur.action];
    const elapsed = now - cur.startedAt;

    if (cur.loop) {
      const pos = frameAt(def, elapsed, true);
      if (pos.cycle > this.lastCycle) {
        this.lastCycle = pos.cycle;
        if (this.pending) return this.applyPending(now); // at the cycle boundary
      }
      return this.emit(cur.action, pos.frame);
    }

    // one cycle (accent / one-shot), then optional hold on the last frame
    const pos = frameAt(def, elapsed, false);
    if (!pos.done || elapsed < def.total_ms + cur.holdMs) return this.emit(cur.action, pos.frame);
    this.finishOneCycle(now);
  }

  snapshot(now: number): DirectorSnapshot {
    const p = this.playing;
    return {
      base: this.base,
      debugAction: this.debugAction,
      action: this.shown?.action ?? this.opts.rest.action,
      frame: this.shown?.frame ?? this.opts.rest.frame,
      kind: p ? p.kind : 'rest',
      pending: this.pending ? (this.pending.type === 'rest' ? 'rest' : this.pending.action) : null,
      nextAccentInMs: this.nextAccentAt === null || p ? null : Math.max(0, this.nextAccentAt - now),
    };
  }

  // ───────────────────────────── internals ─────────────────────────────

  private ready(action: string): boolean {
    return action in this.opts.actions && this.opts.isReady(action);
  }

  private queue(p: Pending): void {
    if (!this.pending || p.priority >= this.pending.priority) this.pending = p;
  }

  private begin(p: Omit<Playing, 'startedAt'>, now: number): void {
    this.playing = { ...p, startedAt: now };
    this.lastCycle = 0;
    this.nextAccentAt = null;
    this.fadeTo(p.action, 0);
  }

  private applyPending(now: number): void {
    const p = this.pending!;
    this.pending = null;
    if (p.type === 'rest') return this.toRest(now);
    this.begin({ action: p.action, kind: 'oneshot', priority: p.priority, loop: false, holdMs: p.holdMs }, now);
  }

  /** A one-shot or accent finished: next queued one-shot, else the debug loop, else the base state. */
  private finishOneCycle(now: number): void {
    if (this.pending && this.pending.type === 'oneshot') return this.applyPending(now);
    this.pending = null;
    if (this.debugAction) {
      return this.begin({ action: this.debugAction, kind: 'base', priority: PRIORITY.error, loop: true, holdMs: 0 }, now);
    }
    if (this.base === 'idle') return this.toRest(now);
    const action = this.opts.baseActions[this.base];
    if (!this.ready(action)) return this.toRest(now);
    this.begin({ action, kind: 'base', priority: PRIORITY[this.base], loop: true, holdMs: 0 }, now);
  }

  private toRest(now: number): void {
    this.playing = null;
    this.lastCycle = 0;
    this.fadeTo(this.opts.rest.action, this.opts.rest.frame);
    this.scheduleAccent(now);
  }

  /** Change of clip: crossfade, unless that exact image is already on screen. */
  private fadeTo(action: string, frame: number): void {
    if (this.shown && this.shown.action === action && this.shown.frame === frame) return;
    this.shown = { action, frame };
    this.out.crossfade(action, frame, this.opts.crossfadeMs);
  }

  private scheduleAccent(now: number): void {
    const { accentMinMs: min, accentMaxMs: max, random } = this.opts;
    this.nextAccentAt = now + min + random() * (max - min);
  }

  /** Next frame of the clip on screen (or the very first frame): a plain step, or a short dissolve. */
  private emit(action: string, frame: number): void {
    if (this.shown && this.shown.action === action && this.shown.frame === frame) return;
    const blend = this.shown?.action === action ? (this.opts.actions[action]?.blend_ms ?? 0) : 0;
    this.shown = { action, frame };
    if (blend > 0) this.out.crossfade(action, frame, blend);
    else this.out.show(action, frame);
  }
}
