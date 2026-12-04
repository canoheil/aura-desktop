import { describe, expect, it } from 'vitest';
import { ambientAt } from './ambient';
import { buildMask, maskHit } from './hitmask';

function rgbaWith(width: number, height: number, opaque: Array<[number, number]>, alpha = 255) {
  const px = new Uint8ClampedArray(width * height * 4);
  for (const [x, y] of opaque) px[(y * width + x) * 4 + 3] = alpha;
  return px;
}

describe('hit mask', () => {
  it('marks the cell containing an opaque pixel', () => {
    const m = buildMask(rgbaWith(10, 10, [[5, 6]]), 10, 10, 4);
    expect(m.cols).toBe(3);
    expect(m.rows).toBe(3);
    expect(maskHit(m, 4, 4)).toBe(true); // same 4×4 cell as (5,6)
    expect(maskHit(m, 7, 7)).toBe(true);
    expect(maskHit(m, 0, 0)).toBe(false);
    expect(maskHit(m, 9, 9)).toBe(false);
  });

  it('ignores pixels at or below the alpha threshold', () => {
    const m = buildMask(rgbaWith(8, 8, [[1, 1]], 40), 8, 8, 4, 40);
    expect(maskHit(m, 1, 1)).toBe(false);
  });

  it('is false outside the frame', () => {
    const m = buildMask(rgbaWith(4, 4, [[0, 0]]), 4, 4, 4);
    expect(maskHit(m, -1, 0)).toBe(false);
    expect(maskHit(m, 0, 4)).toBe(false);
    expect(maskHit(m, NaN, 0)).toBe(false);
  });

  it('rejects wrong buffer sizes', () => {
    expect(() => buildMask(new Uint8Array(10), 4, 4)).toThrow(/expected 64/);
  });
});

describe('ambient', () => {
  it('starts at rest pose and peaks at half the breath period', () => {
    expect(ambientAt(0).breathScale).toBe(1);
    expect(ambientAt(2000).breathScale).toBeCloseTo(1.008, 6);
    expect(ambientAt(4000).breathScale).toBeCloseTo(1, 6);
  });
  it('floats within ±3px and damps breathing by intensity', () => {
    for (let t = 0; t < 6000; t += 137) expect(Math.abs(ambientAt(t).floatY)).toBeLessThanOrEqual(3);
    expect(ambientAt(2000, 0.5).breathScale).toBeCloseTo(1.004, 6);
  });
});
