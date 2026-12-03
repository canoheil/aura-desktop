// Code-driven "alive" layer drawn on top of the stabilized sprites (docs/SPRITES.md: "Rest rig").
//
// Every frame (rest pose and action frames alike) is drawn through the same deformable grid mesh, so this
// motion never stops or jumps when the clip changes — it runs continuously at the display's refresh rate:
//   - sway:   the hair on both sides drifts sideways, more towards the tips; the body centre stays put
//   - swell:  the chest widens slightly on each breath
//   - blink:  in rest only, a closed-eyes overlay fades in and out at random intervals
// Breathing (vertical scale from the feet) and floating stay in ambient.ts; they move the whole container.
// Pure math, no Pixi: unit-tested in rig.test.ts.

export interface RigPose {
  /** Sideways hair offset at full weight, sprite px (signed). */
  sway: number;
  /** Breath phase 0..1 (0 = exhaled). */
  breath: number;
}

export interface RigOptions {
  /** Peak hair sway at the tips, px. */
  swayAmpPx: number;
  swayPeriodMs: number;
  /** Peak chest widening at the centre of the swell, px. */
  swellAmpPx: number;
  /** Chest centre and radii (frame px, gaussian sigma). */
  swellCenter: [number, number];
  swellSigma: [number, number];
  /** Half-width of the body column that never sways (px from the anchor x). */
  bodyHalfWidth: number;
  /** Distance over which sway fades in outside that column. */
  sideRamp: number;
  /** Sway is 0 above swayTopY (head stays still), full at swayBottomY (hair tips); exponent shapes the curve. */
  swayTopY: number;
  swayBottomY: number;
  swayExponent: number;
  breathPeriodMs: number;
}

export const DEFAULT_RIG: RigOptions = {
  swayAmpPx: 1.6,
  swayPeriodMs: 3200,
  swellAmpPx: 0.8,
  swellCenter: [140, 150],
  swellSigma: [45, 60],
  bodyHalfWidth: 35,
  sideRamp: 50,
  swayTopY: 60,
  swayBottomY: 440,
  swayExponent: 1.5,
  breathPeriodMs: 4000, // same period as ambient.ts breathing so swell and rise line up
};

const TAU = Math.PI * 2;
const clamp01 = (v: number) => (v < 0 ? 0 : v > 1 ? 1 : v);

/** Pose at time `tMs`. Two incommensurate sines so the sway never looks like a metronome. */
export function rigPoseAt(tMs: number, o: RigOptions = DEFAULT_RIG): RigPose {
  const p = TAU * (tMs / o.swayPeriodMs);
  return {
    sway: o.swayAmpPx * (0.75 * Math.sin(p) + 0.25 * Math.sin(p * 1.68 + 1)),
    breath: 0.5 - 0.5 * Math.cos((TAU * tMs) / o.breathPeriodMs),
  };
}

/** Displacement [dx, dy] (px) of frame point (x, y). `anchorX` = the character's centre line. */
export function displace(x: number, y: number, pose: RigPose, anchorX: number, o: RigOptions = DEFAULT_RIG): [number, number] {
  const side = clamp01((Math.abs(x - anchorX) - o.bodyHalfWidth) / o.sideRamp);
  const down = clamp01((y - o.swayTopY) / (o.swayBottomY - o.swayTopY)) ** o.swayExponent;
  let dx = pose.sway * side * down;
  let dy = 0;
  if (pose.breath > 0) {
    const ux = (x - o.swellCenter[0]) / o.swellSigma[0];
    const uy = (y - o.swellCenter[1]) / o.swellSigma[1];
    const g = Math.exp(-0.5 * (ux * ux + uy * uy)) * pose.breath * o.swellAmpPx;
    dx += g * ux; // outwards from the centre line
    dy -= 0.5 * g; // and slightly up
  }
  return [dx, dy];
}

export interface Grid {
  /** Undeformed vertex positions relative to the anchor (x - ax, y - ay), interleaved. */
  base: Float32Array;
  uvs: Float32Array;
  indices: Uint32Array;
  cols: number;
  rows: number;
}

/** Regular grid over a w×h frame, ~`step` px cells, positioned so the anchor is the origin. */
export function buildGrid(w: number, h: number, anchor: [number, number], step = 10): Grid {
  const cols = Math.max(1, Math.round(w / step)) + 1;
  const rows = Math.max(1, Math.round(h / step)) + 1;
  const base = new Float32Array(cols * rows * 2);
  const uvs = new Float32Array(cols * rows * 2);
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const i = (r * cols + c) * 2;
      const u = c / (cols - 1);
      const v = r / (rows - 1);
      uvs[i] = u;
      uvs[i + 1] = v;
      base[i] = u * w - anchor[0];
      base[i + 1] = v * h - anchor[1];
    }
  }
  const indices = new Uint32Array((cols - 1) * (rows - 1) * 6);
  let k = 0;
  for (let r = 0; r < rows - 1; r++) {
    for (let c = 0; c < cols - 1; c++) {
      const a = r * cols + c;
      const b = a + 1;
      const d = a + cols;
      const e = d + 1;
      indices.set([a, b, d, b, e, d], k);
      k += 6;
    }
  }
  return { base, uvs, indices, cols, rows };
}

/** Writes the deformed positions of `grid` for `pose` into `out` (same length as grid.base). */
export function deformGrid(grid: Grid, anchor: [number, number], pose: RigPose, out: Float32Array, o: RigOptions = DEFAULT_RIG): void {
  const { base } = grid;
  for (let i = 0; i < base.length; i += 2) {
    const fx = base[i] + anchor[0];
    const fy = base[i + 1] + anchor[1];
    const [dx, dy] = displace(fx, fy, pose, anchor[0], o);
    out[i] = base[i] + dx;
    out[i + 1] = base[i + 1] + dy;
  }
}

export interface BlinkOptions {
  minGapMs: number;
  maxGapMs: number;
  closeMs: number;
  holdMs: number;
  openMs: number;
  /** Chance that a blink is immediately followed by a second one. */
  doubleChance: number;
  random: () => number;
}

export const DEFAULT_BLINK: BlinkOptions = {
  minGapMs: 2500,
  maxGapMs: 6500,
  closeMs: 70,
  holdMs: 40,
  openMs: 90,
  doubleChance: 0.15,
  random: Math.random,
};

/**
 * Blink scheduler. `weightAt(now)` returns how closed the eyes are (0 open … 1 closed).
 * `reset(now)` (call when entering rest) postpones the next blink by a fresh random gap.
 */
export class Blinker {
  private readonly o: BlinkOptions;
  private nextAt: number;
  private startedAt: number | null = null;

  constructor(now: number, options: Partial<BlinkOptions> = {}) {
    this.o = { ...DEFAULT_BLINK, ...options };
    this.nextAt = now + this.gap();
  }

  reset(now: number): void {
    this.startedAt = null;
    this.nextAt = now + this.gap();
  }

  weightAt(now: number): number {
    const { closeMs, holdMs, openMs } = this.o;
    const total = closeMs + holdMs + openMs;
    if (this.startedAt === null) {
      if (now < this.nextAt) return 0;
      // A blink that was due long ago (tab throttled, window hidden) is skipped, not replayed.
      if (now - this.nextAt >= total) {
        this.nextAt = now + this.gap();
        return 0;
      }
      this.startedAt = this.nextAt;
    }
    const t = now - this.startedAt;
    if (t >= total) {
      const double = this.o.random() < this.o.doubleChance;
      this.nextAt = this.startedAt + total + (double ? 120 : this.gap());
      this.startedAt = null;
      return now >= this.nextAt ? this.weightAt(now) : 0; // at most one more level: weightAt skips stale blinks
    }
    if (t < closeMs) return t / closeMs;
    if (t < closeMs + holdMs) return 1;
    return 1 - (t - closeMs - holdMs) / openMs;
  }

  private gap(): number {
    const { minGapMs, maxGapMs, random } = this.o;
    return minGapMs + random() * (maxGapMs - minGapMs);
  }
}
