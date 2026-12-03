import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { frameAt, ManifestError, parseManifest } from './manifest';

const good = () => ({
  schema: 'aura.sprites.v2',
  character: 'aura',
  rest: { base: 'rest/base.png', blink: 'rest/blink.png', canvas: [271, 456], anchor: [140, 451] },
  actions: {
    idle: { frames: ['idle/0.png', 'idle/1.png'], durations_ms: [83, 84], total_ms: 999, loop: true, canvas: [271, 456], anchor: [140, 451], mode: 'face' },
  },
});

describe('parseManifest', () => {
  it('accepts a valid manifest and recomputes total_ms', () => {
    const m = parseManifest(good());
    expect(m.actions.idle.total_ms).toBe(167);
    expect(m.actions.idle.mode).toBe('face');
    expect(m.actions.idle.blend_ms).toBe(0);
    expect(m.rest.blink).toBe('rest/blink.png');
  });

  it('reads an optional per-clip blend_ms', () => {
    const raw: any = good();
    raw.actions.idle.blend_ms = 300;
    expect(parseManifest(raw).actions.idle.blend_ms).toBe(300);
  });

  it('treats a missing blink as "no blinking" and a missing mode as face', () => {
    const raw: any = good();
    delete raw.rest.blink;
    delete raw.actions.idle.mode;
    const m = parseManifest(raw);
    expect(m.rest.blink).toBeNull();
    expect(m.actions.idle.mode).toBe('face');
  });

  it.each([
    ['schema', (m: any) => (m.schema = 'aura.sprites.v1'), /schema/],
    ['empty frames', (m: any) => (m.actions.idle.frames = []), /frames/],
    ['duration count', (m: any) => (m.actions.idle.durations_ms = [83]), /durations_ms/],
    ['zero duration', (m: any) => (m.actions.idle.durations_ms = [83, 0]), /durations_ms/],
    ['loop type', (m: any) => (m.actions.idle.loop = 'yes'), /loop/],
    ['canvas', (m: any) => (m.actions.idle.canvas = [0, 10]), /canvas/],
    ['rest base', (m: any) => (m.rest.base = ''), /rest.base/],
    ['rest blink type', (m: any) => (m.rest.blink = 7), /rest.blink/],
    ['rest canvas', (m: any) => (m.rest.canvas = [271]), /rest: bad canvas/],
    ['canvas differs from rest', (m: any) => (m.actions.idle.canvas = [272, 456]), /differ from rest/],
    ['anchor differs from rest', (m: any) => (m.actions.idle.anchor = [141, 451]), /differ from rest/],
    ['mode', (m: any) => (m.actions.idle.mode = 'dance'), /mode/],
    ['blend_ms', (m: any) => (m.actions.idle.blend_ms = -1), /blend_ms/],
    ['reserved name', (m: any) => (m.actions['@rest'] = m.actions.idle), /reserved/],
  ])('rejects bad %s', (_name, mutate, msg) => {
    const m = good();
    mutate(m);
    expect(() => parseManifest(m)).toThrow(ManifestError);
    expect(() => parseManifest(m)).toThrow(msg);
  });

  it('accepts the real repository manifest (75 frame files + rest rig, files exist)', () => {
    const dir = new URL('../../../public/sprites/aura/', import.meta.url);
    const m = parseManifest(JSON.parse(readFileSync(new URL('manifest.json', dir), 'utf8')));
    const frames = Object.values(m.actions).flatMap((a) => a.frames);
    expect(new Set(frames).size).toBe(75);
    for (const f of [...frames, m.rest.base, m.rest.blink!]) expect(() => readFileSync(new URL(f, dir))).not.toThrow();
    expect(m.actions.error.loop).toBe(false);
    expect(m.actions.wave.mode).toBe('motion');
    expect(m.actions.talk.mode).toBe('face');
    // Upright frames only, slow, dissolved: the tilted generated frames read as the head twitching left-right.
    for (const a of ['listening', 'thinking']) {
      expect(m.actions[a].blend_ms).toBeGreaterThan(0);
      expect(Math.min(...m.actions[a].durations_ms)).toBeGreaterThanOrEqual(m.actions[a].blend_ms);
    }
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
