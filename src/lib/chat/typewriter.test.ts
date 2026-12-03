import { describe, expect, it } from 'vitest';
import { Typewriter } from './typewriter';

describe('Typewriter', () => {
  it('reveals text gradually at about the base speed', () => {
    const w = new Typewriter({ cps: 40, catchUp: 0 });
    w.push('0123456789');
    expect(w.text).toBe('');
    expect(w.tick(100)).toBe(true); // 40 cps × 0.1 s = 4
    expect(w.text).toBe('0123');
    expect(w.caughtUp).toBe(false);
    w.tick(100);
    w.tick(100);
    expect(w.text).toBe('0123456789');
    expect(w.caughtUp).toBe(true);
    expect(w.tick(100)).toBe(false);
  });

  it('carries fractions between frames', () => {
    const w = new Typewriter({ cps: 10, catchUp: 0 });
    w.push('abc');
    expect(w.tick(50)).toBe(false); // 0.5 char
    expect(w.tick(50)).toBe(true); // 1.0
    expect(w.text).toBe('a');
  });

  it('speeds up when it falls behind', () => {
    const slow = new Typewriter({ cps: 38, catchUp: 0 });
    const fast = new Typewriter({ cps: 38, catchUp: 2.5 });
    const long = 'x'.repeat(400);
    slow.push(long);
    fast.push(long);
    slow.tick(200);
    fast.tick(200);
    expect(fast.text.length).toBeGreaterThan(slow.text.length * 10);
  });

  it('never splits an emoji or a surrogate pair', () => {
    const w = new Typewriter({ cps: 10, catchUp: 0 });
    w.push('😊🌙');
    w.tick(100);
    expect(w.text).toBe('😊');
    expect(w.length).toBe(2);
  });

  it('clamps huge frame gaps (window was hidden)', () => {
    const w = new Typewriter({ cps: 40, catchUp: 0 });
    w.push('x'.repeat(100));
    w.tick(60_000);
    expect(w.text.length).toBe(10); // 250 ms worth
  });

  it('finishNow shows everything', () => {
    const w = new Typewriter();
    w.push('سلام ');
    w.push('داش');
    w.finishNow();
    expect(w.text).toBe('سلام داش');
    expect(w.fullText).toBe('سلام داش');
    expect(w.caughtUp).toBe(true);
  });
});
