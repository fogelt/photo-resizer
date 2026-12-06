#!/usr/bin/env python3
"""Draw the Photo Resizer app icon and export PNG/ICO sizes.

A minimal near-black rounded square (macOS app-icon proportions, so it sits
correctly in the Dock) with a thin white line glyph that reads as "resize": a
photo frame with a small corner bracket and a diagonal arrow scaling it out
through the frame's open top-right corner. The style matches the stone/black
tiles of the photographer's website and the Collage Editor icon.

It is rendered at 4x and downsampled with Lanczos so the strokes stay crisp at
taskbar and tray sizes.

Usage:
    py tools/make_icon.py
    py tools/make_icon.py --output-dir assets/icons

Requires Pillow:
    py -m pip install pillow
"""

from __future__ import annotations

import argparse
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

SCALE = 4
SIZE = 1024
CANVAS = SIZE * SCALE

# Tailwind stone-900 and white, as used on the website.
INK = (28, 25, 23, 255)
WHITE = (255, 255, 255, 255)

# Apple's icon grid: an 824 px rounded square centred on a 1024 px canvas.
TILE = 824 / 1024
TILE_RADIUS = 0.225  # fraction of the tile edge

# The glyph is drawn on a 24-unit grid like a lucide icon.
GLYPH = 0.46  # glyph edge as a fraction of the canvas
STROKE_UNITS = 1.6
CORNER_UNITS = 2.4


def px(value: float) -> int:
    """Converts a fraction of the canvas into pixels at render scale."""
    return round(value * CANVAS)


def arc(cx: float, cy: float, r: float, start: float, end: float, steps: int = 24):
    """Points along a circular arc (degrees, screen coordinates, y down)."""
    return [
        (
            cx + r * math.cos(math.radians(start + (end - start) * i / steps)),
            cy + r * math.sin(math.radians(start + (end - start) * i / steps)),
        )
        for i in range(steps + 1)
    ]


def draw_icon() -> Image.Image:
    icon = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))

    inset = (1 - TILE) / 2
    tile_box = (px(inset), px(inset), px(1 - inset), px(1 - inset))

    # The faintest contact shadow keeps the tile from looking pasted on in the
    # Dock without adding visual weight.
    shadow = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle(
        (tile_box[0], tile_box[1] + px(0.008), tile_box[2], tile_box[3] + px(0.008)),
        radius=px(TILE * TILE_RADIUS),
        fill=(0, 0, 0, 70),
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(px(0.012)))
    icon = Image.alpha_composite(icon, shadow)

    draw = ImageDraw.Draw(icon)
    draw.rounded_rectangle(tile_box, radius=px(TILE * TILE_RADIUS), fill=INK)

    origin = (1 - GLYPH) / 2
    unit = GLYPH / 24
    stroke = px(unit * STROKE_UNITS)

    def point(x: float, y: float) -> tuple[int, int]:
        return (px(origin + x * unit), px(origin + y * unit))

    def polyline(points: list[tuple[float, float]]) -> None:
        draw.line([point(x, y) for x, y in points], fill=WHITE, width=stroke, joint="curve")
        # Round caps at both ends, like a lucide icon.
        r = stroke / 2
        for x, y in (points[0], points[-1]):
            cx, cy = point(x, y)
            draw.ellipse((cx - r, cy - r, cx + r, cy + r), fill=WHITE)

    # The photo frame, open at the top-right corner where the arrow exits.
    c = CORNER_UNITS
    polyline(
        [(12, 3)]
        + arc(3 + c, 3 + c, c, 270, 180)
        + arc(3 + c, 21 - c, c, 180, 90)
        + arc(21 - c, 21 - c, c, 90, 0)
        + [(21, 12)]
    )

    # The small frame being scaled up: a corner bracket at the bottom-left.
    polyline([(9, 9.5), (9, 15), (14.5, 15)])

    # The diagonal arrow towards the open corner.
    polyline([(9, 15), (21, 3)])
    polyline([(15, 3), (21, 3), (21, 9)])

    return icon.resize((SIZE, SIZE), Image.Resampling.LANCZOS)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path(__file__).resolve().parent.parent / "assets" / "icons",
        help="Where to write the generated icons (default: assets/icons)",
    )
    args = parser.parse_args()
    args.output_dir.mkdir(parents=True, exist_ok=True)

    icon = draw_icon()

    icon.save(args.output_dir / "icon.png")
    for edge in (512, 256, 128, 64, 32):
        icon.resize((edge, edge), Image.Resampling.LANCZOS).save(
            args.output_dir / f"icon-{edge}.png"
        )

    icon.save(
        args.output_dir / "icon.ico",
        format="ICO",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )

    print(f"Wrote icons to {args.output_dir}")


if __name__ == "__main__":
    main()
