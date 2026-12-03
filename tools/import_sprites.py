#!/usr/bin/env python3
"""Import an Aura sprite export bundle into the app.

Takes the `exports/` folder of a sprite bundle (Agent Sprite Forge layout:
`sequences/<action>/<action>_NN.png` + `metadata/animation-index.json` +
`engine/<action>/engine-export.json`), removes green-screen spill from every
frame, and writes the raw sprite layout (input of tools/stabilize_sprites.py):

    assets/sprites/aura/   (raw, despilled; then run tools/stabilize_sprites.py -> public/sprites/aura/)
    ├── manifest.json                 <- frames, per-frame durations, loop, anchor
    └── <action>/<action>_NN.png      <- despilled RGBA frames

It also prints a QA table per action (spill left, loop seam, foot slide).

Usage:
    python tools/import_sprites.py <bundle>/assets/aura/exports [--out assets/sprites/aura]
    python tools/import_sprites.py ... --only sleepy,annoyed     # add a new batch, keep the rest

Requires: pillow, numpy, scipy  (pip install -r tools/requirements.txt)
"""
from __future__ import annotations

import argparse
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).parent))
from despill import despill  # noqa: E402

MANIFEST_SCHEMA = "aura.sprites.v1"


def frame_durations(exports: Path, action: str, meta: dict) -> list[int]:
    """Per-frame durations in ms (engine export is exact; fall back to fps)."""
    eng = exports / "engine" / action / "engine-export.json"
    if eng.exists():
        clip = json.loads(eng.read_text())["clips"].get(action)
        if clip and clip.get("duration_ms"):
            return [int(d) for d in clip["duration_ms"]]
    return [round(1000 / meta["fps"])] * meta["frames"]


def qa(frames: list[np.ndarray]) -> dict:
    """Cheap checks that caught real problems in batch 1."""
    green = 0
    foot_x = []
    for f in frames:
        r, g, b, a = (f[..., i].astype(int) for i in range(4))
        green += int(((g > r + 15) & (g > b) & (a > 40)).sum())
        ys, xs = np.where(a > 128)
        foot_x.append(xs[ys >= ys.max() - 15].mean())

    def diff(x, y):
        m = x[..., 3] > 128
        return float(np.abs(x[..., :3].astype(int) - y[..., :3].astype(int))[m].mean())

    steps = [diff(frames[i], frames[i + 1]) for i in range(len(frames) - 1)]
    mean_step = float(np.mean(steps)) if steps else 0.0
    seam = diff(frames[-1], frames[0]) if len(frames) > 1 else 0.0
    return {
        "green_px": green,
        "mean_step": round(mean_step, 1),
        "seam_ratio": round(seam / mean_step, 2) if mean_step else 0.0,
        "foot_slide_px": round(float(max(foot_x) - min(foot_x)), 1),
    }


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("exports", type=Path, help="path to the bundle's assets/aura/exports folder")
    ap.add_argument("--out", type=Path, default=Path("assets/sprites/aura"))
    ap.add_argument("--only", default="", help="comma-separated actions to (re)import")
    args = ap.parse_args()

    index = json.loads((args.exports / "metadata" / "animation-index.json").read_text())["actions"]
    only = {a for a in args.only.split(",") if a}
    manifest_path = args.out / "manifest.json"
    manifest = json.loads(manifest_path.read_text()) if manifest_path.exists() else {"actions": {}}

    print(f"{'action':10} {'frames':>6} {'green':>6} {'step':>6} {'seam×':>6} {'slide':>6}")
    for action, meta in index.items():
        if only and action not in only:
            continue
        src = sorted((args.exports / "sequences" / action).glob("*.png"))
        if len(src) != meta["frames"]:
            sys.exit(f"{action}: index says {meta['frames']} frames, found {len(src)}")
        dst_dir = args.out / action
        dst_dir.mkdir(parents=True, exist_ok=True)
        for old in dst_dir.glob("*.png"):
            old.unlink()

        files, arrays = [], []
        for i, p in enumerate(src):
            img, _ = despill(Image.open(p))
            name = f"{action}_{i:02d}.png"
            img.save(dst_dir / name, optimize=True)
            files.append(f"{action}/{name}")
            arrays.append(np.asarray(img))

        durations = frame_durations(args.exports, action, meta)
        report = qa(arrays)
        manifest["actions"][action] = {
            "frames": files,
            "durations_ms": durations,
            "total_ms": sum(durations),
            "loop": bool(meta["loop"]),
            "canvas": meta["canvas"],
            "anchor": meta["anchor_px"],
            "qa": report,
        }
        print(f"{action:10} {len(files):>6} {report['green_px']:>6} {report['mean_step']:>6} "
              f"{report['seam_ratio']:>6} {report['foot_slide_px']:>6}")

    manifest = {
        "schema": MANIFEST_SCHEMA,
        "character": "aura",
        "imported_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "rest": {"action": "idle", "frame": 0},
        "actions": dict(sorted(manifest["actions"].items())),
    }
    manifest_path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n")
    print(f"\nwrote {manifest_path}")


if __name__ == "__main__":
    main()
