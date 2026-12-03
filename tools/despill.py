#!/usr/bin/env python3
"""Remove green-screen spill from Aura's sprite frames.

The sprites were keyed off a green background, which leaves a grey-green
outline on the lavender hair (and a few pure-green pixels). This script:
  1. measures the lavender G/R ratio inside the character,
  2. pulls G down to that ratio in the outer edge band, and on any greenish
     pixel anywhere in the figure (Aura's palette contains no green),
  3. recolors leftover pure-green pixels from the nearest clean pixel
     (keeping alpha, so no holes),
  4. recolors grey-teal "trapped background" slivers inside hair curls
     (hue 95-222 deg with G > R, plus their grey core) to the surrounding hair
     color, slightly darker, keeping each pixel's luminance. Only pixels in a
     hair neighborhood qualify, so clothing and crystals are never touched.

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
# Step 4 (measured on batch 1): hair is lavender (hue 230-270, G <= R); the trapped green-screen
# slivers inside curls are grey-teal (hue 95-222, G > R) with an almost colorless grey core.
# Hue alone overlaps the light-blue clothing, so candidates must also sit in a hair neighborhood.
HAIR_HUE = (230.0, 270.0)
HAIR_WINDOW = 9            # px, neighborhood for the hair-density test
HAIR_DENSITY = 0.45        # fraction of hair pixels around a candidate
TEAL_HUE = (95.0, 222.0)
TEAL_SAT = (0.12, 0.5)     # whites/highlights are below, saturated crystals above
TEAL_MAX_B_OVER_G = 40.0   # blue crystals: B-G ~50-80; teal slivers: B-G ~13-32
TEAL_G_OVER_R = 6.0        # G above the lavender ratio, in 0..255 units
GREY_MAX_SAT = 0.10
GREY_MAX_LUM = 190.0       # leave bright hair highlights alone
SHADOW = 0.92


def hue_sat(rgb: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Hue in degrees and HSV saturation for float RGB in 0..255."""
    x = rgb / 255.0
    mx, mn = x.max(-1), x.min(-1)
    d = mx - mn + 1e-9
    r, g, b = x[..., 0], x[..., 1], x[..., 2]
    h = np.where(mx == r, ((g - b) / d) % 6, np.where(mx == g, (b - r) / d + 2, (r - g) / d + 4)) * 60
    return h, d / (mx + 1e-9)


def _lum(c: np.ndarray) -> np.ndarray:
    return c[..., 0] * 0.299 + c[..., 1] * 0.587 + c[..., 2] * 0.114


def teal_mask(f: np.ndarray, k: float = 0.95) -> np.ndarray:
    """Pixels of trapped background inside hair (float RGBA 0..255)."""
    vis = f[..., 3] > 64
    r, g, b = f[..., 0], f[..., 1], f[..., 2]
    h, s = hue_sat(f[..., :3])
    hair = vis & (h >= HAIR_HUE[0]) & (h < HAIR_HUE[1]) & (s > 0.12)
    in_hair = ndimage.uniform_filter(hair.astype(np.float32), HAIR_WINDOW) > HAIR_DENSITY
    teal = (
        vis & in_hair
        & (h >= TEAL_HUE[0]) & (h < TEAL_HUE[1])
        & (s >= TEAL_SAT[0]) & (s < TEAL_SAT[1])
        & (g > r * k + TEAL_G_OVER_R)
        & (b - g < TEAL_MAX_B_OVER_G)
    )
    grey = vis & in_hair & (s < GREY_MAX_SAT) & (_lum(f[..., :3]) < GREY_MAX_LUM)
    return teal | (grey & ndimage.binary_dilation(teal, iterations=2))


def recolor_teal(f: np.ndarray, k: float = 0.95) -> tuple[np.ndarray, int]:
    """Step 4: recolor trapped slivers to the nearest clean hair color, slightly darker, keeping luminance."""
    region = teal_mask(f, k)
    if not region.any():
        return f, 0
    h, s = hue_sat(f[..., :3])
    clean = ~region & (f[..., 3] > 200) & (h >= HAIR_HUE[0]) & (h < HAIR_HUE[1]) & (s > 0.12)
    _, (iy, ix) = ndimage.distance_transform_edt(~clean, return_indices=True)
    src = f[..., :3][iy, ix]
    # Keep the pixel's luminance (shading), bounded so a dark neighbor can't blow a pixel out.
    scale = np.clip(_lum(f[..., :3]) / np.maximum(_lum(src), 1.0), 0.0, 1.6)[..., None] * SHADOW
    out = f.copy()
    out[..., :3] = np.where(region[..., None], np.clip(src * scale, 0, 255), f[..., :3])
    return out, int(region.sum())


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
    # 4) trapped grey-teal background inside hair curls -> dark hair color
    out, teal = recolor_teal(out, k)
    stats = {"ratio": round(k, 3), "edge_fixed": int(sp.sum()), "green_recolored": int(pure.sum()), "teal_recolored": teal}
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
