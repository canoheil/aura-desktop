// Live typing effect for streamed replies: text arrives in bursts, the bubble reveals it at a steady,
// readable pace and speeds up when it falls behind (so a long reply never lags seconds behind the model).

export interface TypewriterOptions {
  /** Base speed, chars per second. */
  cps: number;
  /** Extra chars/s per char of backlog (catch-up). */
  catchUp: number;
}

export const DEFAULT_TYPEWRITER: TypewriterOptions = { cps: 38, catchUp: 2.5 };

export class Typewriter {
  private chars: string[] = [];
  private shown = 0;
  private carry = 0;
  private cache = '';

  constructor(private readonly opts: TypewriterOptions = DEFAULT_TYPEWRITER) {}

  push(text: string): void {
    if (text) this.chars.push(...Array.from(text)); // code points: never split an emoji
  }

  /** Advances by `dtMs`; returns true if more text became visible. */
  tick(dtMs: number): boolean {
    const backlog = this.chars.length - this.shown;
    if (backlog <= 0) return false;
    const cps = this.opts.cps + backlog * this.opts.catchUp;
    this.carry += (cps * Math.max(0, Math.min(dtMs, 250))) / 1000;
    const step = Math.floor(this.carry);
    if (step <= 0) return false;
    this.carry -= step;
    this.shown = Math.min(this.chars.length, this.shown + step);
    this.cache = this.chars.slice(0, this.shown).join('');
    return true;
  }

  finishNow(): void {
    this.shown = this.chars.length;
    this.carry = 0;
    this.cache = this.chars.join('');
  }

  get text(): string {
    return this.cache;
  }

  get fullText(): string {
    return this.chars.join('');
  }

  /** Everything pushed so far is visible. */
  get caughtUp(): boolean {
    return this.shown >= this.chars.length;
  }

  get length(): number {
    return this.chars.length;
  }
}
