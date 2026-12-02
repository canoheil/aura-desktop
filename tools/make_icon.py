"""Build the 1024px app icon (round face avatar + halo ring) from the character sheet.

Usage: python tools/make_icon.py && pnpm tauri icon assets/icon/aura-icon.png -o src-tauri/icons
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
SHEET = ROOT / "assets/reference/aura-character-sheet.png"
OUT = ROOT / "assets/icon/aura-icon.png"
SIZE = 1024
SS = 4  # supersampling for smooth circle edges

# Face of the large portrait (top-center of the sheet), in sheet pixels.
FACE_BOX = (632, 78, 912, 358)


def main() -> None:
    sheet = Image.open(SHEET).convert("RGBA")
    face = sheet.crop(FACE_BOX).resize((SIZE, SIZE), Image.LANCZOS)

    big = SIZE * SS
    inset = int(big * 0.07)
    mask = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask).ellipse((inset, inset, big - inset, big - inset), fill=255)
    mask = mask.resize((SIZE, SIZE), Image.LANCZOS)

    # Opaque backing so transparent parts of the sheet don't leave holes.
    disc = Image.new("RGBA", (SIZE, SIZE), (38, 32, 78, 255))
    disc.alpha_composite(face)
    disc.putalpha(mask)

    ring = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    d = ImageDraw.Draw(ring)
    w = int(big * 0.028)
    pad = int(big * 0.035)
    d.ellipse((pad, pad, big - pad, big - pad), outline=(170, 185, 255, 255), width=w)
    ring = ring.resize((SIZE, SIZE), Image.LANCZOS)
    glow = ring.filter(ImageFilter.GaussianBlur(14))

    out = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    out.alpha_composite(glow)
    out.alpha_composite(disc)
    out.alpha_composite(ring)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    out.save(OUT, optimize=True)
    print(f"wrote {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
