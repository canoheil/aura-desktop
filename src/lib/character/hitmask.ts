// Downsampled alpha masks for pixel-accurate click-through (docs/ARCHITECTURE.md: Click-through).
// One mask per frame at 1/STEP resolution: 84 frames × ~68×114 cells ≈ 650 KB.

export const MASK_STEP = 4;
export const ALPHA_THRESHOLD = 40;

export interface AlphaMask {
  /** Frame size in px. */
  width: number;
  height: number;
  step: number;
  cols: number;
  rows: number;
  /** 1 = opaque cell. Row-major, cols × rows. */
  cells: Uint8Array;
}

/** A cell is opaque if any pixel in it has alpha > threshold (generous, so thin hair strands stay clickable). */
export function buildMask(rgba: ArrayLike<number>, width: number, height: number, step = MASK_STEP, threshold = ALPHA_THRESHOLD): AlphaMask {
  if (rgba.length !== width * height * 4) throw new Error(`buildMask: expected ${width * height * 4} bytes, got ${rgba.length}`);
  const cols = Math.ceil(width / step);
  const rows = Math.ceil(height / step);
  const cells = new Uint8Array(cols * rows);
  for (let y = 0; y < height; y++) {
    const rowBase = ((y / step) | 0) * cols;
    for (let x = 0; x < width; x++) {
      if (rgba[(y * width + x) * 4 + 3] > threshold) cells[rowBase + ((x / step) | 0)] = 1;
    }
  }
  return { width, height, step, cols, rows, cells };
}

/** Is frame pixel (x, y) opaque? Out-of-bounds → false. */
export function maskHit(mask: AlphaMask, x: number, y: number): boolean {
  if (!(x >= 0 && y >= 0 && x < mask.width && y < mask.height)) return false;
  return mask.cells[((y / mask.step) | 0) * mask.cols + ((x / mask.step) | 0)] === 1;
}
