// Code-driven "alive" motion layered on top of the sprites (docs/SPRITES.md: Rest rig).
// Breathing scales the body vertically around the feet; floating moves the whole character + halo.
// Local deformation (hair sway, chest swell, blink) lives in rig.ts.

export interface AmbientOptions {
  breathPeriodMs: number;
  /** Peak vertical scale gain (0.008 = +0.8%). */
  breathAmp: number;
  floatPeriodMs: number;
  /** Peak vertical offset in sprite px. */
  floatAmpPx: number;
}

export const DEFAULT_AMBIENT: AmbientOptions = {
  breathPeriodMs: 4000,
  breathAmp: 0.008,
  floatPeriodMs: 5500,
  floatAmpPx: 3,
};

export interface AmbientPose {
  /** Vertical scale of the body, >= 1. Pivot: feet. */
  breathScale: number;
  /** Vertical offset in sprite px (negative = up). */
  floatY: number;
}

/**
 * Pose at time `tMs`. `intensity` (0..1) damps breathing while a sprite animation plays,
 * so code motion doesn't fight the drawn motion.
 */
export function ambientAt(tMs: number, intensity = 1, o: AmbientOptions = DEFAULT_AMBIENT): AmbientPose {
  const breath = 0.5 - 0.5 * Math.cos((2 * Math.PI * tMs) / o.breathPeriodMs); // 0..1, starts at 0
  const float = Math.sin((2 * Math.PI * tMs) / o.floatPeriodMs);
  return {
    breathScale: 1 + o.breathAmp * breath * intensity,
    floatY: -o.floatAmpPx * float,
  };
}
