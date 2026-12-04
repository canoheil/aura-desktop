#!/usr/bin/env python3
"""Stabilize Aura's AI-generated sprite frames into clean runtime frames.

Why: every generated frame is a fresh drawing of the whole character. Hair strands,
dress folds and boots "boil" from frame to frame, the body jitters 2-5 px and the
head jumps randomly, which reads as flipping slides instead of animation
(see docs/SPRITES.md, stabilization section).

What it does, per frame:
  1. places the frame on the master canvas by its feet anchor,
  2. registers it against the master on the lower body (removes body jitter),
  3. keeps the master's body and takes from the frame only what should move:
       - the face (eyes + mouth), re-aligned onto the master face (removes head jumps)
       - for actions with real body motion (MOTION_REGIONS, e.g. wave), a fixed region
         covering the moving limb in every frame, plus any large coherent difference
         found automatically (blurred-diff motion mask),
  4. composites in premultiplied space with feathered masks.
Also writes the rest-rig images (rest/base.png, rest/blink.png) used by the
code-driven idle, and a v2 manifest with QA numbers.

Usage:
    python tools/stabilize_sprites.py [assets/sprites/aura] [public/sprites/aura]

Requires: pillow, numpy, scipy  (pip install -r tools/requirements.txt)
"""
from __future__ import annotations

import json
import shutil
import sys
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage

SCHEMA = "aura.sprites.v2"
MASTER = ("idle", 0)
BLINK_SOURCE = ("talk", 5)  # eyes closed, measured by eye

# Geometry in master-frame pixels (idle_00, canvas 271x456, feet anchor 140,451).
FACE = {"cx": 137.0, "cy": 52.0, "rx": 22.0, "ry": 16.0, "feather": 5.0}  # eyes y~44-48, mouth y~58, chin y~66
EYES = {"cx": 137.0, "cy": 46.0, "rx": 22.0, "ry": 8.0, "feather": 4.0}
FACE_REG = (28, 76, 108, 168)    # y0, y1, x0, x1: window for aligning faces
BODY_REG = (300, 446, 95, 186)   # legs, skirt and boots: should never move
MAX_SHIFT = 12                   # px; larger estimates are rejected as unreliable

# Actions whose bodies really move, with the region the motion covers (x0, x1, y0, y1, feather).
# Everything else is a facial expression. The region must cover BOTH where the limb goes and
# where it was in the master, or the master's limb stays visible next to the moving one
# (measured for wave: change above boil level in x 170-245, y 40-200; master's hand at ~216,220;
# the lowered sleeve in frames 5-8 hangs to y~290).
MOTION_REGIONS = {"wave": (165, 271, 0, 300, 12.0)}
MOTION_ACTIONS = set(MOTION_REGIONS)
# Each image is blurred BEFORE diffing: boil is fine-grained texture and averages out, a moved
# limb is a coarse structure and does not. Measured on batch 1 (sigma 6): boil peaks at ~66
# (idle, worst pixel over all frames), the raised arm in wave is 100-200.
MOTION_SIGMA = 6.0
MOTION_THRESHOLD = 70.0  # mean |diff| of blurred premultiplied RGBA, 0..255
MOTION_MIN_AREA = 300    # px; drop isolated specks
MOTION_GROW = 8          # px dilation: blur shrinks the detected blob, and the limb outline must be covered
MOTION_FEATHER = 4.0     # px gaussian feather

# Play order per action, when the generated order doesn't work. Only the face is taken from each frame (the
# head stays the master's), so a frame whose drawn head is TILTED pastes a rotated face onto an upright head.
# Batch 1 `listening` alternates upright/tilted every 100 ms (raw 1, 3, 5 tilt to alternating sides; face
# distance to every other frame 9-11 vs ~6 inside the upright group), which reads as the head twitching
# left-right while the user types. Raw 2 and 4 are upright but open-mouthed (reads as talking).
# Fix: the upright closed-mouth frames only (0 ~ rest, 6/7 softer attentive eyes), held longer, and frame
# steps cross-dissolved (`blend_ms`) so the slow changes don't pop. Frames left out are not shipped (the raw
# ones stay in assets/).
SEQUENCES: dict[str, dict] = {
    "listening": {"order": [0, 6, 7, 6], "durations_ms": [700, 500, 900, 500], "blend_ms": 300},
    # Same problem: raw 1, 2 (glance + tilt), 3 (face distance ~9 to the rest) and 5 (tilted, eyes half shut).
    "thinking": {"order": [0, 4, 6, 7, 6, 4], "durations_ms": [600, 500, 600, 900, 500, 500], "blend_ms": 250},
}


def load(path: Path) -> np.ndarray:
    """Premultiplied float RGBA in 0..1."""
    f = np.asarray(Image.open(path).convert("RGBA")).astype(np.float32) / 255.0
    f[..., :3] *= f[..., 3:]
    return f


def save(pm: np.ndarray, path: Path) -> None:
    a = pm[..., 3:]
    rgb = np.where(a > 1e-6, pm[..., :3] / np.maximum(a, 1e-6), 0.0)
    out = np.concatenate([rgb, a], -1)
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(np.clip(np.round(out * 255), 0, 255).astype(np.uint8), "RGBA").save(path, optimize=True)


def place(f: np.ndarray, anchor: tuple[int, int], canvas: tuple[int, int], master_anchor: tuple[int, int]) -> np.ndarray:
    """Put frame `f` on the master canvas so its anchor lands on the master anchor."""
    w, h = canvas
    out = np.zeros((h, w, 4), np.float32)
    dx, dy = master_anchor[0] - anchor[0], master_anchor[1] - anchor[1]
    ys, xs = slice(max(0, dy), min(h, dy + f.shape[0])), slice(max(0, dx), min(w, dx + f.shape[1]))
    out[ys, xs] = f[ys.start - dy : ys.stop - dy, xs.start - dx : xs.stop - dx]
    return out


def shift(f: np.ndarray, dx: int, dy: int) -> np.ndarray:
    """Integer translation with transparent fill (keeps pixels crisp)."""
    out = np.zeros_like(f)
    h, w = f.shape[:2]
    ys, yd = (slice(0, h - dy), slice(dy, h)) if dy >= 0 else (slice(-dy, h), slice(0, h + dy))
    xs, xd = (slice(0, w - dx), slice(dx, w)) if dx >= 0 else (slice(-dx, w), slice(0, w + dx))
    out[yd, xd] = f[ys, xs]
    return out


def estimate_shift(ref: np.ndarray, mov: np.ndarray, box: tuple[int, int, int, int]) -> tuple[int, int]:
    """Integer (dx, dy) that moves `mov` onto `ref` inside `box` (phase correlation on luminance)."""
    y0, y1, x0, x1 = box
    lum = lambda f: (f[y0:y1, x0:x1, :3] @ np.array([0.299, 0.587, 0.114], np.float32)) + (1 - f[y0:y1, x0:x1, 3]) * 0.5
    a, b = lum(ref), lum(mov)
    win = np.outer(np.hanning(a.shape[0]), np.hanning(a.shape[1])).astype(np.float32)
    A, B = np.fft.fft2((a - a.mean()) * win), np.fft.fft2((b - b.mean()) * win)
    r = np.fft.ifft2(A * np.conj(B) / (np.abs(A * np.conj(B)) + 1e-9)).real
    dy, dx = np.unravel_index(int(r.argmax()), r.shape)
    dy = dy - a.shape[0] if dy > a.shape[0] // 2 else dy
    dx = dx - a.shape[1] if dx > a.shape[1] // 2 else dx
    if abs(dx) > MAX_SHIFT or abs(dy) > MAX_SHIFT:
        return 0, 0
    return int(dx), int(dy)


def ellipse_mask(shape: tuple[int, int], e: dict) -> np.ndarray:
    yy, xx = np.mgrid[0 : shape[0], 0 : shape[1]].astype(np.float32)
    # signed distance (approx., in px) from the ellipse boundary; feather across it
    d = (np.sqrt(((xx - e["cx"]) / e["rx"]) ** 2 + ((yy - e["cy"]) / e["ry"]) ** 2) - 1.0) * min(e["rx"], e["ry"])
    return np.clip(0.5 - d / e["feather"], 0.0, 1.0)


def rect_mask(shape: tuple[int, int], x0: float, x1: float, y0: float, y1: float, feather: float) -> np.ndarray:
    yy, xx = np.mgrid[0 : shape[0], 0 : shape[1]].astype(np.float32)
    ramp = lambda v: np.clip(0.5 + v / feather, 0.0, 1.0)
    sx = np.minimum(ramp(xx - x0), ramp(x1 - xx)) if x1 < shape[1] else ramp(xx - x0)
    sy = np.minimum(ramp(yy - y0), ramp(y1 - yy)) if y0 > 0 else ramp(y1 - yy)
    return sx * sy


def motion_mask(master: np.ndarray, frames: list[np.ndarray]) -> np.ndarray:
    """Union of large, coherent differences against the master (boil is small and scattered)."""
    blur = lambda f: np.stack([ndimage.gaussian_filter(f[..., c], MOTION_SIGMA) for c in range(4)], -1)
    union = np.zeros(master.shape[:2], bool)
    gm = blur(master)
    for f in frames:
        d = np.abs(blur(f) - gm).mean(-1) * 255.0
        blobs, n = ndimage.label(d > MOTION_THRESHOLD)
        if n:
            sizes = ndimage.sum(np.ones_like(d), blobs, range(1, n + 1))
            union |= np.isin(blobs, np.nonzero(sizes >= MOTION_MIN_AREA)[0] + 1)
    union = ndimage.binary_dilation(union, iterations=MOTION_GROW)
    return np.clip(ndimage.gaussian_filter(union.astype(np.float32), MOTION_FEATHER) * 1.5, 0.0, 1.0)


def mean_step(frames: list[np.ndarray]) -> float:
    return float(np.mean([np.abs(frames[i + 1] - frames[i]).mean() for i in range(len(frames) - 1)]) * 255) if len(frames) > 1 else 0.0


def main() -> None:
    src = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("assets/sprites/aura")
    dst = Path(sys.argv[2]) if len(sys.argv) > 2 else Path("public/sprites/aura")
    raw = json.loads((src / "manifest.json").read_text())
    actions = raw["actions"]
    m_def = actions[MASTER[0]]
    canvas, anchor = tuple(m_def["canvas"]), tuple(m_def["anchor"])
    master = load(src / m_def["frames"][MASTER[1]])
    shape = master.shape[:2]
    face_m = ellipse_mask(shape, FACE)[..., None]
    eyes_m = ellipse_mask(shape, EYES)[..., None]

    if dst.exists():
        shutil.rmtree(dst)
    out_actions: dict[str, dict] = {}
    print(f"{'action':10s} {'frames':>6s} {'step raw':>9s} {'step new':>9s} {'outside-mask':>12s} {'body shift (px)':>16s}")
    for name, d in actions.items():
        placed = [place(load(src / fr), tuple(d["anchor"]), canvas, anchor) for fr in d["frames"]]
        body = [estimate_shift(master, f, BODY_REG) for f in placed]
        aligned = [shift(f, dx, dy) for f, (dx, dy) in zip(placed, body)]
        mask = face_m
        if name in MOTION_ACTIONS:
            region = rect_mask(shape, *MOTION_REGIONS[name])
            mask = np.maximum(face_m, np.maximum(region, motion_mask(master, aligned))[..., None])
        out = []
        for f in aligned:
            fdx, fdy = estimate_shift(master, f, FACE_REG)
            face = shift(f, fdx, fdy)
            # face from the face-aligned frame, moving body parts from the body-aligned frame, rest = master
            layer = face * face_m + f * (mask - face_m).clip(0, 1)
            out.append(master * (1 - mask) + layer)
        outside = mask[..., 0] < 0.01
        leak = max(float(np.abs(o - master)[outside].max()) * 255 for o in out)
        print(f"{name:10s} {len(out):6d} {mean_step(placed):9.2f} {mean_step(out):9.2f} {leak:12.2f} {str(sorted({b for b in body})):>16s}"[:120])
        seq = SEQUENCES.get(name)
        if seq:
            order, durations = seq["order"], seq["durations_ms"]
            if len(order) != len(durations) or not all(0 <= i < len(out) for i in order):
                raise SystemExit(f"SEQUENCES[{name!r}]: bad order/durations")
        else:
            order, durations = list(range(len(out))), d["durations_ms"]
        for i in sorted(set(order)):
            save(out[i], dst / d["frames"][i])
        played = [out[i] for i in order]
        out_actions[name] = {
            "frames": [d["frames"][i] for i in order],
            "durations_ms": list(durations),
            "total_ms": int(sum(durations)),
            "loop": d["loop"],
            "canvas": list(canvas),
            "anchor": list(anchor),
            "mode": "motion" if name in MOTION_ACTIONS else "face",
            "qa": {"mean_step_raw": round(mean_step(placed), 2), "mean_step": round(mean_step(played), 2)},
        }
        if seq:
            out_actions[name]["blend_ms"] = seq["blend_ms"]

    # Rest rig: clean base + blink overlay. The overlay is ONLY the closed eyes (premultiplied, feathered,
    # transparent elsewhere): the renderer draws it over the base with weight w, which is an exact
    # base->closed-eyes blend because the base is fully opaque under it. A full-frame overlay would
    # double-composite (darken/thicken) every semi-transparent edge pixel while blinking.
    b_def = actions[BLINK_SOURCE[0]]
    b = place(load(src / b_def["frames"][BLINK_SOURCE[1]]), tuple(b_def["anchor"]), canvas, anchor)
    b = shift(b, *estimate_shift(master, b, BODY_REG))
    b = shift(b, *estimate_shift(master, b, FACE_REG))
    save(master, dst / "rest" / "base.png")
    if master[..., 3][eyes_m[..., 0] > 0].min() < 1.0:
        raise SystemExit("blink patch overlaps a non-opaque part of the base; shrink EYES")
    save(b * eyes_m, dst / "rest" / "blink.png")

    manifest = {
        "schema": SCHEMA,
        "character": raw.get("character", "aura"),
        "source_imported_at": raw.get("imported_at"),
        "stabilized_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "rest": {"base": "rest/base.png", "blink": "rest/blink.png", "canvas": list(canvas), "anchor": list(anchor)},
        "actions": out_actions,
    }
    (dst / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"\n-> {dst} (rest rig + {sum(len(set(a['frames'])) for a in out_actions.values())} frames)")


if __name__ == "__main__":
    main()
