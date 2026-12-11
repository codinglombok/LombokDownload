#!/usr/bin/env python3
"""Render the LombokDownload desktop icon as PNG + Windows .ico.

Run from the repo root:  python3 packaging/icon/generate_icons.py

Draws the same design as packaging/icon/lombokdownload.svg with PIL
primitives (PIL cannot rasterize SVG), then writes:
  * packaging/icon/lombokdownload_256.png  (high-res marketing/screenshot)
  * packaging/icon/lombokdownload.ico      (Inno Setup / Windows shell)
"""

from pathlib import Path

from PIL import Image, ImageDraw

ICON_DIR = Path(__file__).resolve().parent

BLUE_TOP = (34, 113, 227)   # #2271E3
BLUE_BOTTOM = (22, 74, 154)  # #164a9a
WHITE = (255, 255, 255)


def gradient_rect(size: int) -> Image.Image:
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    grad = Image.new("RGBA", (1, size))
    for y in range(size):
        t = y / max(1, size - 1)
        c = tuple(round(BLUE_TOP[i] + (BLUE_BOTTOM[i] - BLUE_TOP[i]) * t) for i in range(3))
        grad.putpixel((0, y), (*c, 255))
    grad = grad.resize((size, size))
    mask = Image.new("L", (size, size), 0)
    d = ImageDraw.Draw(mask)
    d.rounded_rectangle([size // 16, size // 16, size - size // 16, size - size // 16],
                        radius=size // 5, fill=255)
    img.paste(grad, (0, 0), mask)
    return img


def draw_glyph(img: Image.Image) -> Image.Image:
    d = ImageDraw.Draw(img)
    size = img.width
    u = size / 128  # design units from the SVG viewBox
    w = round(12 * u)
    half = w // 2
    # Vertical shaft of the arrow (28..72) and head (58..80).
    d.rectangle([round(64 * u) - half, round(28 * u), round(64 * u) + half, round(66 * u)], fill=WHITE)
    d.line([(round(42 * u), round(58 * u)), (round(64 * u), round(80 * u))], fill=WHITE, width=w)
    d.line([(round(64 * u), round(80 * u)), (round(86 * u), round(58 * u))], fill=WHITE, width=w)
    # Progress tray bar at the bottom.
    d.rounded_rectangle([round(36 * u), round(92 * u), round(92 * u), round(102 * u)],
                        radius=round(5 * u), fill=(255, 255, 255, 217))
    return img


def main() -> None:
    ICON_DIR.mkdir(parents=True, exist_ok=True)
    big = draw_glyph(gradient_rect(256))
    png_path = ICON_DIR / "lombokdownload_256.png"
    big.save(png_path)
    ico_path = ICON_DIR / "lombokdownload.ico"
    frames = [draw_glyph(gradient_rect(s)) for s in (256, 64, 48, 32, 16)]
    frames[0].save(ico_path, format="ICO", sizes=[(s, s) for s in (64, 48, 32, 16)],
                   append_images=frames[1:])
    for p in (png_path, ico_path):
        print(p, p.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
