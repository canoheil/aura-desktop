import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { frameAt, ManifestError, parseManifest } from './manifest';

const good = () => ({
  schema: 'aura.sprites.v1',
  character: 'aura',
  rest: { action: 'idle', frame: 0 },
  actions: {
    idle: { frames: ['idle/0.png', 'idle/1.png'], durations_ms: [83, 84], total_ms: 999, loop: true, canvas: [271, 456], anchor: [140, 451] },
  },
});

describe('parseManifest', () => {
  it('accepts a valid manifest and recomputes total_ms', () => {
    const m = parseManifest(good());
    expect(m.actions.idle.total_ms).toBe(167);
  });

  it.each([
    ['schema', (m: any) => (m.schema = 'v0'), /schema/],
    ['empty frames', (m: any) => (m.actions.idle.frames = []), /frames/],
    ['duration count', (m: any) => (m.actions.idle.durations_ms = [83]), /durations_ms/],
    ['zero duration', (m: any) => (m.actions.idle.durations_ms = [83, 0]), /durations_ms/],
    ['loop type', (m: any) => (m.actions.idle.loop = 'yes'), /loop/],
    ['canvas', (m: any) => (m.actions.idle.canvas = [0, 10]), /canvas/],
    ['missing rest action', (m: any) => (m.rest.action = 'nope'), /rest action/],
    ['rest frame range', (m: any) => (m.rest.frame = 5), /rest frame/],
  ])('rejects bad %s', (_name, mutate, msg) => {
    const m = good();
    mutate(m);
    expect(() => parseManifest(m)).toThrow(ManifestError);
    expect(() => parseManifest(m)).toThrow(msg);
  });

  it('accepts the real repository manifest (84 frames, files exist)', () => {
    const dir = new URL('../../../public/sprites/aura/', import.meta.url);
    const m = parseManifest(JSON.parse(readFileSync(new URL('manifest.json', dir), 'utf8')));
    const frames = Object.values(m.actions).flatMap((a) => a.frames);
    expect(frames.length).toBe(84);
    for (const f of frames) expect(() => readFileSync(new URL(f, dir))).not.toThrow();
    expect(m.actions.error.loop).toBe(false);
    expect(m.rest).toEqual({ action: 'idle', frame: 0 });
  });
});

describe('frameAt', () => {
  const def = { durations_ms: [100, 50, 100], total_ms: 250 };
  it('walks variable frame durations', () => {
    expect([0, 99, 100, 149, 150, 249].map((t) => frameAt(def, t, true).frame)).toEqual([0, 0, 1, 1, 2, 2]);
  });
  it('wraps and counts cycles when looping', () => {
    expect(frameAt(def, 260, true)).toEqual({ frame: 0, cycle: 1, done: false });
    expect(frameAt(def, 760, true).cycle).toBe(3);
  });
  it('stops on the last frame for one-shots', () => {
    expect(frameAt(def, 250, false)).toEqual({ frame: 2, cycle: 1, done: true });
    expect(frameAt(def, 9999, false).frame).toBe(2);
  });
  it('clamps negative time', () => {
    expect(frameAt(def, -5, true).frame).toBe(0);
  });
});
