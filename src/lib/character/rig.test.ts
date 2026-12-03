import { describe, expect, it } from 'vitest';
import { Blinker, buildGrid, deformGrid, displace, DEFAULT_RIG, rigPoseAt } from './rig';

const AX = 140;

describe('rig: displacement', () => {
  const swayOnly = { sway: 1.6, breath: 0 };

  it('never moves the body column or the head', () => {
    for (const y of [0, 50, 200, 440]) expect(displace(AX + 20, y, swayOnly, AX)[0]).toBe(0); // body column
    for (const x of [0, 60, 220, 270]) expect(displace(x, 50, swayOnly, AX)[0]).toBe(0); // above swayTopY
  });

  it('sways the hair tips by the full amplitude, both sides in the same direction', () => {
    expect(displace(10, 440, swayOnly, AX)[0]).toBeCloseTo(1.6, 6);
    expect(displace(265, 440, swayOnly, AX)[0]).toBeCloseTo(1.6, 6);
    const mid = displace(10, 250, swayOnly, AX)[0];
    expect(mid).toBeGreaterThan(0);
    expect(mid).toBeLessThan(1.6);
  });

  it('swells the chest outwards and slightly up on the in-breath', () => {
    const full = { sway: 0, breath: 1 };
    const [lx] = displace(110, 150, full, AX);
    const [rx, ry] = displace(170, 150, full, AX);
    expect(lx).toBeLessThan(0);
    expect(rx).toBeGreaterThan(0);
    expect(ry).toBeLessThan(0);
    expect(Math.abs(rx)).toBeLessThanOrEqual(DEFAULT_RIG.swellAmpPx);
    expect(displace(170, 150, { sway: 0, breath: 0 }, AX)).toEqual([0, 0]);
  });

  it('keeps the whole deformation within ~2px', () => {
    for (let t = 0; t < 10000; t += 97) {
      const pose = rigPoseAt(t);
      expect(Math.abs(pose.sway)).toBeLessThanOrEqual(DEFAULT_RIG.swayAmpPx + 1e-9);
      for (let y = 0; y <= 456; y += 19)
        for (let x = 0; x <= 271; x += 17) {
          const [dx, dy] = displace(x, y, pose, AX);
          expect(Math.hypot(dx, dy)).toBeLessThan(2.2);
        }
    }
  });
});

describe('rig: grid', () => {
  const g = buildGrid(271, 456, [140, 451], 10);

  it('covers the frame exactly, anchor at the origin', () => {
    expect(g.cols).toBe(28);
    expect(g.rows).toBe(47);
    expect([g.base[0], g.base[1]]).toEqual([-140, -451]);
    const last = g.base.length - 2;
    expect([g.base[last], g.base[last + 1]]).toEqual([131, 5]);
    expect([g.uvs[last], g.uvs[last + 1]]).toEqual([1, 1]);
    expect(g.indices.length).toBe(27 * 46 * 6);
    expect(Math.max(...g.indices)).toBe(g.cols * g.rows - 1);
  });

  it('deforms into the output buffer without touching the base', () => {
    const out = new Float32Array(g.base.length);
    const before = g.base.slice();
    deformGrid(g, [140, 451], { sway: 1.6, breath: 1 }, out);
    expect(g.base).toEqual(before);
    expect(out).not.toEqual(before);
    deformGrid(g, [140, 451], { sway: 0, breath: 0 }, out);
    expect(out).toEqual(before);
  });
});

describe('rig: Blinker', () => {
  const fixed = (gap: number, extra: object = {}) => new Blinker(0, { minGapMs: gap, maxGapMs: gap, random: () => 0.99, ...extra });

  it('closes, holds, and opens on schedule', () => {
    const b = fixed(1000);
    expect(b.weightAt(999)).toBe(0);
    expect(b.weightAt(1035)).toBeCloseTo(0.5, 6); // closing (70ms)
    expect(b.weightAt(1080)).toBe(1); // holding (40ms)
    expect(b.weightAt(1155)).toBeCloseTo(0.5, 6); // opening (90ms)
    expect(b.weightAt(1200)).toBe(0);
    expect(b.weightAt(2199)).toBe(0); // next blink 1000ms after the last one ended
    expect(b.weightAt(2235)).toBeCloseTo(0.5, 6);
  });

  it('sometimes blinks twice in a row', () => {
    const b = new Blinker(0, { minGapMs: 1000, maxGapMs: 1000, random: () => 0, doubleChance: 0.15 });
    b.weightAt(1000);
    expect(b.weightAt(1200)).toBe(0);
    expect(b.weightAt(1320 + 35)).toBeCloseTo(0.5, 6); // second blink 120ms later
  });

  it('skips blinks that were due long ago instead of replaying them', () => {
    const b = fixed(1000);
    expect(b.weightAt(1e9)).toBe(0); // no stack overflow, no stale blink
    expect(b.weightAt(1e9 + 1035)).toBeCloseTo(0.5, 6);
  });

  it('reset() postpones the next blink', () => {
    const b = fixed(1000);
    b.reset(900);
    expect(b.weightAt(1500)).toBe(0);
    expect(b.weightAt(1935)).toBeCloseTo(0.5, 6);
  });
});
