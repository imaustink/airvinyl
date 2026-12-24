#!/usr/bin/env python3
"""Generates the airvinyl logo SVGs next to this file. No dependencies.

The mark is a record with a V-shaped slice of its grooves lifted out. The
record is smooth (analog). The slice turns into blocks (digital) that shrink
as they rise, so the grooves become broadcast waves.

    python3 assets/logo/build.py

The PNG and ICO files are renders of these SVGs; re-export them after a change.
"""
import math
from pathlib import Path

OUT = Path(__file__).parent
INK, PAPER, ORANGE = "#1c1b19", "#f5f3ee", "#b0432a"
FULL = [(5.5, 7), (8.5, 10), (11.5, 13)]  # grooves: inner and outer radius
SMALL = [(6.5, 8.5), (10.8, 13)]          # fewer, thicker grooves for tiny sizes
LIFT = 4.5                                # how far the slice moves up
BLOCKS_PER_UNIT = 2
BLOCK_SIZE = (0.84, 0.68, 0.52)           # per wave, as a share of the grid cell
WAVE_OPACITY = (1, 0.7, 0.45)             # the same fade for the smooth version


def arc(cx, cy, r, width, color, wave, opacity=1):
    """The 90 degree slice (wave) or the other 270 degrees (record) of a groove."""
    q = r * math.sqrt(0.5)
    flags = "0 1" if wave else "1 0"
    fade = f' opacity="{opacity}"' if opacity < 1 else ""
    return (f'<path d="M{cx - q:.2f} {cy - q:.2f}A{r:.2f} {r:.2f} 0 {flags} {cx + q:.2f} {cy - q:.2f}" '
            f'fill="none" stroke="{color}" stroke-width="{width:.2f}"{fade}/>')


def wave_blocks(cx, cy, unit, inner, outer, size, color):
    k, cell = BLOCKS_PER_UNIT, unit / BLOCKS_PER_UNIT
    n = math.ceil(outer * k)
    cells = {(i, j) for i in range(-n, n) for j in range(-n, 0)
             if inner <= math.hypot(i + .5, j + .5) / k < outer and -(j + .5) >= abs(i + .5)}
    # Drop single blocks dangling from the cut ends
    cells = {(i, j) for i, j in cells
             if sum((i + a, j + b) in cells for a, b in ((1, 0), (-1, 0), (0, 1), (0, -1))) >= 2}
    s = size * cell
    d = "".join(f"M{cx + (i + .5) * cell - s / 2:.2f} {cy + (j + .5) * cell - s / 2:.2f}h{s:.2f}v{s:.2f}h-{s:.2f}z"
                for i, j in sorted(cells))
    return f'<path d="{d}" fill="{color}"/>'


def mark(size, extent, grooves, line, blocks):
    """The mark, `extent` tall and centered in a square of `size`."""
    unit = extent / (2 * 13 + LIFT)
    cx, cy = size / 2, size / 2 + LIFT * unit / 2
    out = [f'<circle cx="{cx:g}" cy="{cy:.2f}" r="{2.5 * unit:.2f}" fill="none" '
           f'stroke="{ORANGE}" stroke-width="{3 * unit:.2f}"/>']
    for n, (inner, outer) in enumerate(grooves):
        r, width = (inner + outer) / 2 * unit, (outer - inner) * unit
        out.append(arc(cx, cy, r, width, line, wave=False))
        if blocks:
            out.append(wave_blocks(cx, cy - LIFT * unit, unit, inner, outer, BLOCK_SIZE[n], line))
        else:
            out.append(arc(cx, cy - LIFT * unit, r, width, line, wave=True, opacity=WAVE_OPACITY[n]))
    return "\n".join(out)


def svg(name, size, body, corner=None):
    """corner: None for a transparent background, else the tile's corner radius."""
    tile = "" if corner is None else f'<rect width="{size}" height="{size}" rx="{corner}" fill="{INK}"/>\n'
    (OUT / name).write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" role="img" aria-label="airvinyl">\n'
        f'{tile}{body}\n</svg>\n')


if __name__ == "__main__":
    svg("airvinyl-icon.svg", 512, mark(512, 416, FULL, PAPER, True), corner=0)
    svg("airvinyl-icon-rounded.svg", 512, mark(512, 416, FULL, PAPER, True), corner=112)
    svg("airvinyl-icon-maskable.svg", 512, mark(512, 360, FULL, PAPER, True), corner=0)
    svg("airvinyl-mark-on-dark.svg", 512, mark(512, 496, FULL, PAPER, True))
    svg("airvinyl-mark-on-light.svg", 512, mark(512, 496, FULL, INK, True))
    svg("airvinyl-small.svg", 64, mark(64, 58, SMALL, PAPER, False), corner=13)
