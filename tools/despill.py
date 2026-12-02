#!/usr/bin/env python3
"""Remove green-screen spill from Aura's sprite frames.

The sprites were keyed off a green background, which leaves a grey-green
outline on the lavender hair (and a few pure-green pixels). This script:
  1. measures the lavender G/R ratio inside the character,
  2. pulls G down to that ratio in the outer edge band, and on any greenish
     pixel anywhere in the figure (Aura's palette contains no green),
  3. recolors leftover pure-green pixels from the nearest clean pixel
     (keeping alpha, so no holes).

Usage:  python tools/despill.py <input_dir_or_png> [<output_dir>]
        (writes to <output_dir>, defaults to "<input>_despilled"; sources are never overwritten)
Requires: pillow, numpy, scipy
"""
import sys
from pathlib import Path
import numpy as np
from PIL import Image
from scipy import ndimage

EDGE_BAND_PX = 5


def despill(img: Image.Image) -> tuple[Image.Image, dict]:
    f = np.asarray(img.convert("RGBA")).astype(np.float32)
    r, g, b, a = f[..., 0], f[..., 1], f[..., 2], f[..., 3]
    vis = a > 8
    band = vis & ~ndimage.binary_erosion(vis, iterations=EDGE_BAND_PX)
    interior = ndimage.binary_erosion(vis, iterations=8)
    lav = interior & (r > 90) & (b > r * 0.9)
    k = float(np.median(g[lav] / np.maximum(r[lav], 1))) if lav.any() else 0.95

    out = f.copy()
    # 1) pure chroma leftovers -> nearest clean color
    pure = vis & (g > r + 40) & (g > b + 20)
    if pure.any():
        clean = vis & ~pure & ~band | (vis & ~pure & (g <= r * k))
        _, (iy, ix) = ndimage.distance_transform_edt(~clean, return_indices=True)
        for c in range(3):
            out[..., c] = np.where(pure, f[..., c][iy, ix], out[..., c])
    # 2) spill -> lavender ratio, preserve some luminance.
    #    Edge band: any G above the lavender ratio. Whole figure: only pixels
    #    that are actually greenish (G above both R-ratio and B) - Aura's
    #    palette has no green, so this never touches skin, white, black or blue.
    r2, g2, b2 = out[..., 0], out[..., 1], out[..., 2]
    sp = (band & (g2 > r2 * k)) | (vis & (g2 > b2) & (g2 > r2 * k + 4))
    lost = np.where(sp, g2 - r2 * k, 0)
    out[..., 1] = np.where(sp, r2 * k, g2)
    out[..., 0] = np.minimum(r2 + lost * 0.25, 255)
    out[..., 2] = np.minimum(b2 + lost * 0.5, 255)
    stats = {"ratio": round(k, 3), "edge_fixed": int(sp.sum()), "green_recolored": int(pure.sum())}
    return Image.fromarray(np.clip(out, 0, 255).astype(np.uint8), "RGBA"), stats


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    src = Path(sys.argv[1])
    files = sorted(src.rglob("*.png")) if src.is_dir() else [src]
    root = src if src.is_dir() else src.parent
    dst = Path(sys.argv[2]) if len(sys.argv) > 2 else root.with_name(root.name + "_despilled")
    for p in files:
        out, s = despill(Image.open(p))
        target = dst / p.relative_to(root)
        target.parent.mkdir(parents=True, exist_ok=True)
        out.save(target, optimize=True)
        print(f"{p.relative_to(root)}  {s}")
    print(f"\n{len(files)} files -> {dst}")


if __name__ == "__main__":
    main()
