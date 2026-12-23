#!/usr/bin/env python3
"""Writes the lens flare's `.lens` files from three patents' tables.

    python3 lenses.py           compare the files beside this script with what it would write
    python3 lenses.py --write   write them

WHAT IS THE PATENTS' AND WHAT IS OURS. Every radius, thickness, index and Abbe number below is typed from the patent
named beside it. A patent gives no clear apertures, and one of the three gives no stop. Those are worked out here, and
they are estimates, not measurements of any lens that was made:

- The stop. Where the patent places it, there. US 1,998,704 shows none, so it stands in the middle of the lens's widest
  gap (15 mm between the two cemented groups; the only other one is 0.4 mm wide).
- The axial beam. A ray parallel to the axis enters at a height of focal length / (2 x f-number) and is refracted by
  Snell's law at every surface, on the d line. Its height at a surface is the least that surface has to pass, and its
  height at the stop is the stop's semi-aperture, so the stop alone limits a beam on the axis.
- The vignetting margin. Every surface but the stop is MARGIN wider than that ray. A beam from off the axis crosses
  the outer surfaces away from their middles, so it loses light at their rims, more the farther off it comes from:
  mechanical vignetting, as a fast lens has it. A wider margin would vignette less.
- The limits. A semi-aperture is clipped at RIM of its surface's radius (a sphere ends at 1), and a design whose
  neighbors would come closer than EDGE at the rim is refused.
- The back focus, the last row's thickness: where a ray close to the axis crosses it, traced through the same numbers.
- The coating column. No patent says; a surface into glass is coated (1), the cemented
  glass-to-glass surfaces included, and a surface where the light leaves the glass is bare (0).
"""

from __future__ import annotations

import argparse
import math
import sys
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
MARGIN = 0.10
RIM = 0.95
EDGE = 0.05
AIR = (1.0, 0.0)
STOP = "stop"


@dataclass(frozen=True)
class Design:
    file: str
    name: str
    source: tuple[str, ...]
    focal: float
    f_number: float
    # radius (0: flat; STOP: the aperture stop), distance to the next surface, (index, Abbe number) of what follows.
    # The last distance is None: the back focus, worked out below.
    rows: tuple[tuple[float | str, float | None, tuple[float, float]], ...]


CROWN, FLINT, REAR = (1.58315, 59.3), (1.58215, 42.0), (1.67110, 47.3)
TESSAR = Design(
    "tessar-100mm-f5.6.lens",
    "Tessar type, 100 mm f/5.6 (US 1,849,681, first example)",
    (
        "US patent 1,849,681 (Willy Merté and Ernst Wandersleb, for Carl Zeiss, Jena; March 15, 1932), first example,",
        "figure 1: radii, thicknesses, glasses and the stop's place (b1 and b2). The aperture ratio is the one the",
        "patent's text names, 1 : 5.657, the f/5.6 mark.",
    ),
    100.0,
    4.0 * math.sqrt(2.0),
    (
        (23.4, 4.3, CROWN),
        (0.0, 2.3, AIR),
        (-81.3, 2.5, FLINT),
        (22.4, 4.2, AIR),
        (STOP, 1.3, AIR),
        (-322.0, 0.6, FLINT),
        (27.6, 4.7, REAR),
        (-48.3, None, AIR),
    ),
)

SONNAR = Design(
    "sonnar-100mm-f2.lens",
    "Sonnar type, 100 mm f/2 (US 1,998,704, example I)",
    (
        "US patent 1,998,704 (Ludwig Bertele, for Zeiss Ikon AG, Dresden; April 23, 1935), example I, figure 1: radii,",
        "thicknesses, glasses and the aperture ratio, 1 : 2. The patent shows no stop: ours stands in the middle of the",
        "15 mm gap l2, the one place in the lens with room for it.",
    ),
    100.0,
    2.0,
    (
        (57.0, 8.0, (1.6185, 60.5)),
        (146.3, 0.4, AIR),
        (36.2, 10.0, (1.6711, 47.3)),
        (110.0, 6.0, (1.4645, 65.7)),
        (-300.0, 6.8, (1.6890, 31.2)),
        (23.7, 15.0 / 2.0, AIR),
        (STOP, 15.0 / 2.0, AIR),
        (200.0, 2.0, (1.5647, 55.8)),
        (30.7, 12.0, (1.6711, 47.3)),
        (-152.64, None, AIR),
    ),
)

NIKKOR = Design(
    "nikkor-50mm-f1.2.lens",
    "Nikkor type, 51.6 mm f/1.2 (US 4,621,909, third embodiment)",
    (
        "US patent 4,621,909 (Yoshinari Hamanishi, for Nippon Kogaku KK; November 11, 1986), third embodiment, table 3,",
        "focused at infinity: radii, thicknesses, glasses, the aperture ratio, 1 : 1.2, and the stop's place (8.7 mm",
        "ahead of surface r7, in the 17.6 mm gap d6).",
    ),
    51.6,
    1.2,
    (
        (47.07, 5.3, (1.79668, 45.5)),
        (184.282, 0.6, AIR),
        (29.92, 7.15, (1.79631, 41.0)),
        (50.5, 2.0, AIR),
        (60.5, 1.0, (1.71736, 29.5)),
        (17.728, 17.6 - 8.7, AIR),
        (STOP, 8.7, AIR),
        (-17.5, 1.3, (1.75520, 27.6)),
        (1000.0, 8.45, (1.77279, 49.4)),
        (-28.0, 0.1, AIR),
        (-142.0, 6.8, (1.77279, 49.4)),
        (-35.94, 0.516, AIR),
        (92.0, 3.3, (1.7443, 49.5)),
        (-277.852, None, AIR),
    ),
)

DESIGNS = (TESSAR, SONNAR, NIKKOR)


def curve(radius: float | str) -> float:
    """A row's radius as a number: the stop is flat."""
    return 0.0 if isinstance(radius, str) else radius


def paraxial(design: Design) -> tuple[float, float]:
    """The focal length and the back focus of the numbers as typed, from a ray close to the axis."""
    height, angle, before = 1.0, 0.0, 1.0
    for radius, thickness, (after, _abbe) in design.rows:
        r = curve(radius)
        angle = (before * angle - (height * (after - before) / r if r else 0.0)) / after
        before = after
        if thickness is not None:
            height += angle * thickness
    return -1.0 / angle, -height / angle


def sag(radius: float, height: float) -> float:
    """How far a surface has bent from its vertex plane at `height` (toward the sensor: positive)."""
    return radius - math.copysign(math.sqrt(radius * radius - height * height), radius) if radius else 0.0


def marginal(design: Design) -> list[float]:
    """The height at which the axial beam's outermost ray crosses each surface."""
    y, z = design.focal / (2.0 * design.f_number), 0.0
    dy, dz = 0.0, 1.0
    before = 1.0
    heights = []
    for radius, thickness, (after, _abbe) in design.rows:
        r = curve(radius)
        # to the surface (z runs from its vertex), and the normal there, facing the ray
        if r:
            b = y * dy + (z - r) * dz
            root = math.sqrt(b * b - (y * y + (z - r) ** 2 - r * r))
            t = -b - math.copysign(root, r)
            y, z = y + t * dy, z + t * dz
            ny, nz = y / r, (z - r) / r
        else:
            t = -z / dz
            y, z = y + t * dy, 0.0
            ny, nz = 0.0, -1.0
        if ny * dy + nz * dz > 0.0:
            ny, nz = -ny, -nz
        heights.append(abs(y))
        eta = before / after
        cos_in = -(ny * dy + nz * dz)
        cos_out = math.sqrt(1.0 - eta * eta * (1.0 - cos_in * cos_in))
        dy, dz = eta * dy + (eta * cos_in - cos_out) * ny, eta * dz + (eta * cos_in - cos_out) * nz
        before = after
        z -= thickness or 0.0
    return heights


def room(design: Design, i: int, height: float) -> float:
    """What is left between surface `i` and the next at `height`."""
    (a, thickness, _), (b, _, _) = design.rows[i], design.rows[i + 1]
    return (thickness or 0.0) + sag(curve(b), height) - sag(curve(a), height)


def semi_apertures(design: Design) -> list[float]:
    """Each surface's clear semi-aperture, by the rules at the top of this file."""
    out = []
    for (radius, _, _), height in zip(design.rows, marginal(design), strict=True):
        if radius == STOP:
            out.append(height)
            continue
        r = abs(curve(radius))
        out.append(min(height * (1.0 + MARGIN), r * RIM if r else math.inf))
    for i in range(len(out) - 1):
        # both rims reach the smaller of the two heights
        if room(design, i, min(out[i], out[i + 1])) < EDGE:
            raise ValueError(f"{design.file}: surfaces {i} and {i + 1} meet at the rim")
    return out


def text(design: Design) -> str:
    focal, back = paraxial(design)
    lines = [
        f"# {design.name}",
        "#",
        *(f"# {line}" for line in design.source),
        "#",
        "# Ours, not the patent's (estimates; lenses.py beside this file works them out):",
        f"# - every semi-aperture: the axial beam at f/{design.f_number:.4g} and, but at the stop, a {MARGIN:.0%} margin",
        *(["# - the stop's place"] if design is SONNAR else []),
        f"# - the back focus, the last row's distance: {back:.3f} mm, at the {focal:.2f} mm these numbers focus at",
        "# - which surfaces are coated",
        "",
        f"name: {design.name}",
        f"focal_length: {design.focal:.2f}",
        "",
        "surfaces:",
        "# radius       thickness    ior      abbe     semi_ap   coating",
    ]
    for (radius, thickness, (ior, abbe)), semi in zip(design.rows, semi_apertures(design), strict=True):
        shown = STOP if isinstance(radius, str) else (f"{radius:.4f}" if radius else "0")
        gap = back if thickness is None else thickness
        # rounded down: a rounded-up rim could touch its neighbor
        clear = math.floor(semi * 1000.0) / 1000.0
        lines.append(f"  {shown:<13}{gap:<13.4f}{ior:<9.5f}{abbe:<9.2f}{clear:<10.3f}{int(ior > 1.0)}")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n")[0])
    parser.add_argument("--write", action="store_true", help="write the files instead of comparing them")
    write = parser.parse_args().write
    stale = []
    for design in DESIGNS:
        path, want = HERE / design.file, text(design)
        if write:
            path.write_text(want, encoding="utf-8")
        elif not path.exists() or path.read_text(encoding="utf-8") != want:
            stale.append(design.file)
    if stale:
        print(f"not what the patents' numbers give: {', '.join(stale)} (run with --write)", file=sys.stderr)
    return 1 if stale else 0


if __name__ == "__main__":
    raise SystemExit(main())
