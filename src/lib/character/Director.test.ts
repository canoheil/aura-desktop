import { describe, expect, it } from 'vitest';
import { Director, type DirectorOptions } from './Director';

// Minimal fake clips: every frame 100ms.
const clip = (n: number, loop = true) => ({ durations_ms: Array(n).fill(100), total_ms: n * 100, loop });
const actions = {
  idle: clip(4),
  listening: clip(2),
  thinking: clip(2),
  talk: clip(3),
  wave: clip(3),
  happy: clip(2),
  error: clip(2, false),
};

type Cmd = [string, string, number];

function setup(extra: Partial<DirectorOptions> = {}) {
  const log: Cmd[] = [];
  const d = new Director(
    {
      actions,
      rest: { action: 'idle', frame: 0 },
      accentMinMs: 1000,
      accentMaxMs: 1000,
      random: () => 0,
      ...extra,
    },
    {
      show: (a, f) => log.push(['show', a, f]),
      crossfade: (a, f) => log.push(['fade', a, f]),
    },
  );
  d.start(0);
  const tick = (from: number, to: number, step = 10) => {
    for (let t = from; t <= to; t += step) d.update(t);
  };
  return { d, log, tick, last: () => log[log.length - 1] };
}

describe('Director: rest & accent', () => {
  it('starts on the rest frame', () => {
    const { log, d } = setup();
    expect(log).toEqual([['show', 'idle', 0]]);
    expect(d.snapshot(0).kind).toBe('rest');
  });

  it('stays still until the accent is due, then plays idle once and returns to rest', () => {
    const { log, tick, d } = setup();
    tick(0, 990);
    expect(log.length).toBe(1); // no boil: nothing shown while resting
    tick(1000, 1390);
    expect(log.map((c) => c[2])).toEqual([0, 1, 2, 3]); // accent: frames 1..3 (frame 0 already visible)
    expect(d.snapshot(1390).kind).toBe('accent');
    tick(1400, 1410);
    expect(d.snapshot(1410).kind).toBe('rest');
    expect(log[log.length - 1]).toEqual(['show', 'idle', 0]); // seamless loop clip → hard cut back
  });

  it('reschedules the next accent after returning to rest', () => {
    const { d, tick } = setup();
    tick(0, 1410); // accent 1000–1400, back to rest at 1400
    expect(d.snapshot(1410).nextAccentInMs).toBe(990);
  });

  it('uses the injected RNG for the accent interval', () => {
    const { d } = setup({ accentMinMs: 6000, accentMaxMs: 14000, random: () => 0.5 });
    expect(d.snapshot(0).nextAccentInMs).toBe(10000);
  });
});

describe('Director: base states', () => {
  it('starts a base loop instantly from rest (hard cut, frame 0)', () => {
    const { d, last } = setup();
    d.setBase('listening', 50);
    expect(last()).toEqual(['show', 'listening', 0]);
  });

  it('crossfades between base loops (thinking → talk)', () => {
    const { d, last, tick } = setup();
    d.setBase('thinking', 0);
    tick(0, 150);
    d.setBase('talk', 150);
    expect(last()).toEqual(['fade', 'talk', 0]);
  });

  it('crossfades into a base state during an accent', () => {
    const { d, tick, last } = setup();
    tick(0, 1150); // accent running
    d.setBase('listening', 1150);
    expect(last()).toEqual(['fade', 'listening', 0]);
  });

  it('returns to rest only at the end of the current loop cycle', () => {
    const { d, tick, log, last } = setup();
    d.setBase('talk', 0);
    tick(0, 120);
    d.setBase('idle', 120);
    tick(130, 290);
    expect(last()).toEqual(['show', 'talk', 2]); // still finishing the cycle
    tick(300, 310);
    expect(last()).toEqual(['show', 'idle', 0]);
    expect(log.some((c) => c[0] === 'fade')).toBe(false);
  });

  it('cancels a pending return-to-rest when a new base arrives', () => {
    const { d, tick, last } = setup();
    d.setBase('talk', 0);
    d.setBase('idle', 50);
    d.setBase('thinking', 60);
    tick(60, 400);
    expect(d.snapshot(400).base).toBe('thinking');
    expect(last()[1]).toBe('thinking');
  });

  it('does not schedule accents while not idle', () => {
    const { d } = setup();
    d.setBase('thinking', 0);
    expect(d.snapshot(0).nextAccentInMs).toBeNull();
  });
});

describe('Director: one-shots', () => {
  it('plays a one-shot instantly from rest and returns to rest', () => {
    const { d, tick, last } = setup();
    d.greet(100);
    expect(last()).toEqual(['show', 'wave', 0]);
    tick(100, 390);
    expect(last()).toEqual(['show', 'wave', 2]);
    tick(400, 410);
    expect(last()).toEqual(['show', 'idle', 0]);
  });

  it('waits for the loop boundary before an emotion during talk, then resumes talk', () => {
    const { d, tick, last } = setup();
    d.setBase('talk', 0);
    tick(0, 100);
    d.play('happy', 100);
    tick(110, 290);
    expect(last()[1]).toBe('talk');
    tick(300, 310);
    expect(last()).toEqual(['show', 'happy', 0]);
    tick(320, 510);
    expect(last()).toEqual(['show', 'talk', 0]);
  });

  it('a lower-priority base change does not cut a one-shot; the new base follows it', () => {
    const { d, tick, last } = setup();
    d.play('happy', 0);
    d.setBase('talk', 50);
    expect(last()).toEqual(['show', 'happy', 0]);
    tick(50, 210);
    expect(last()).toEqual(['show', 'talk', 0]);
  });

  it('listening interrupts a one-shot with a crossfade', () => {
    const { d, last } = setup();
    d.play('happy', 0);
    d.setBase('listening', 50);
    expect(last()).toEqual(['fade', 'listening', 0]);
  });

  it('error cuts in immediately, holds the last frame, then crossfades back', () => {
    const { d, tick, last } = setup({ holdMs: 500 });
    d.setBase('talk', 0);
    d.error(50);
    expect(last()).toEqual(['fade', 'error', 0]);
    tick(60, 600);
    expect(last()).toEqual(['show', 'error', 1]); // holding last frame (non-loop clip)
    d.setBase('idle', 600);
    tick(610, 760);
    expect(last()).toEqual(['fade', 'idle', 0]); // non-seamless end → crossfade
  });

  it('a lower-priority one-shot cannot cut into error', () => {
    const { d, last } = setup();
    d.error(0);
    d.greet(10);
    expect(last()).toEqual(['show', 'error', 0]); // from rest: hard cut
    expect(d.snapshot(10).pending).toBe('wave');
  });

  it('ignores unknown or not-ready actions', () => {
    const { d, log } = setup({ isReady: (a) => a !== 'wave' });
    d.greet(0);
    d.play('does_not_exist', 0);
    expect(log).toEqual([['show', 'idle', 0]]);
  });
});

describe('Director: debug loop', () => {
  it('loops any action, survives one-shots, and returns to rest on null', () => {
    const { d, tick, last } = setup();
    d.debugLoop('wave', 0);
    tick(0, 650);
    expect(last()[1]).toBe('wave');
    expect(d.snapshot(650)).toMatchObject({ base: 'idle', debugAction: 'wave', kind: 'base' });
    d.debugLoop(null, 650);
    expect(last()).toEqual(['fade', 'idle', 0]);
    expect(d.snapshot(650).kind).toBe('rest');
  });
});

describe('Director: pause', () => {
  it('does nothing while paused and restarts the clip cleanly on resume', () => {
    const { d, log, tick } = setup();
    d.setBase('talk', 0);
    d.setPaused(true, 50);
    tick(50, 5000);
    expect(log).toEqual([
      ['show', 'idle', 0],
      ['show', 'talk', 0],
    ]);
    d.setPaused(false, 5000);
    tick(5000, 5100);
    expect(log[log.length - 1]).toEqual(['show', 'talk', 1]);
  });
});
