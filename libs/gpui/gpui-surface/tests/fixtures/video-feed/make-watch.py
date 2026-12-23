#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy==2.3.4"]
# ///
"""The watched feed's synthetic clip and its ground truth, from one set of numbers.

Seven plain shapes (a disc, a square, a triangle, a diamond, a ring, a bar) drift over a procedural ground seen from
above by a slowly swinging view. Every shape's place is a formula of the frame number; the picture is drawn from it and
the sidecar's box is worked out from the same numbers, so the boxes are exact and no detector is ever run. Nothing here
is recorded: no camera, no footage, no person, vehicle or place.

Writes, beside this script (rerun it from anywhere to remake both):
  watch.mp4     640 x 360, 30 fps, 300 frames, 10 s, no sound, under 1 MB. Every motion that crosses the loop's seam has
                the loop's period, so the clip meets itself.
  watch.tracks  the sidecar, `feed-tracks 1` (the format is documented in vulpine-gpui-motion's `feed_overlay`).

The sidecar's bytes depend on this file alone (SEED); the clip's also on the ffmpeg build. License: generated, so as
free as this script (MIT OR Apache-2.0).
"""

import math
import subprocess
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
SEED = 22
W, H, FPS, FRAMES = 640, 360, 30, 300
PAD = 90
TAU = math.tau


def noise(rng: np.random.Generator, h: int, w: int, cell: int) -> np.ndarray:
    """Smooth value noise in 0..1, one random value every `cell` px."""
    grid = rng.random((h // cell + 3, w // cell + 3))
    ys, xs = np.mgrid[0:h, 0:w] / cell
    y0, x0 = ys.astype(int), xs.astype(int)
    fy, fx = ys - y0, xs - x0
    fy, fx = fy * fy * (3 - 2 * fy), fx * fx * (3 - 2 * fx)
    top = grid[y0, x0] * (1 - fx) + grid[y0, x0 + 1] * fx
    foot = grid[y0 + 1, x0] * (1 - fx) + grid[y0 + 1, x0 + 1] * fx
    return top * (1 - fy) + foot * fy


def ground(rng: np.random.Generator) -> np.ndarray:
    """The ground, larger than the view by PAD on each side: soft bands of height with a thin line between them."""
    h, w = H + 2 * PAD, W + 2 * PAD
    z = 0.62 * noise(rng, h, w, 150) + 0.28 * noise(rng, h, w, 62) + 0.1 * noise(rng, h, w, 24)
    z = (z - z.min()) / (z.max() - z.min())
    bands = z * 9
    step = np.floor(bands) / 9
    line = np.clip(1.4 - np.minimum(bands % 1, 1 - bands % 1) * 22, 0, 1)[..., None]
    low, high = np.array([24.0, 38.0, 46.0]), np.array([74.0, 88.0, 82.0])
    colour = low + (high - low) * (0.75 * step + 0.25 * z)[..., None]
    return colour * (1 - line * 0.3) + np.array([120.0, 140.0, 132.0]) * line * 0.3


def view(n: float) -> tuple[float, float]:
    """The view's corner on the ground at frame `n`."""
    p = TAU * n / FRAMES
    return PAD + 46 * math.sin(p), PAD + 20 * (1 - math.cos(p)) - 20


def telemetry(n: float) -> tuple[float, float]:
    """The view's heading (degrees) and height (meters) at frame `n`: invented instruments for the strip."""
    p = TAU * n / FRAMES
    return (92 + 24 * math.sin(p) + 5 * math.sin(3 * p)) % 360, 118 + 9 * math.sin(p + 1.1) + 2 * math.sin(4 * p)


# A slab standing on the ground: what passes under it is lost to the view. Its box in the view's middle, px.
SLAB = (452.0, 196.0, 118.0, 84.0)

# id, name, color, size, first and last frame it is watched, its middle at phase p (whole loop) and frame n, its turn
THINGS = [
    (1, "DISC", (255, 196, 120), 17, 12, 299, lambda p, n: (212 + 118 * math.cos(p + 2.6), 146 + 66 * math.sin(p + 2.6)), 0.0),
    (2, "SQUARE", (238, 240, 232), 15, 27, 299, lambda p, n: (250 - 96 * math.cos(p + 0.4), 214 + 74 * math.sin(p + 0.4)), 1.0),
    (3, "TRIANGLE", (255, 160, 96), 19, 42, 0, lambda p, n: (420 - 118 * math.cos(p + 0.9), 214 - 62 * math.sin(p + 0.9)), 1.0),
    (4, "BAR", (190, 236, 238), 21, 66, 299, lambda p, n: (470 + 58 * math.sin(p), 104 + 28 * math.cos(p)), -2.0),
    (5, "DIAMOND", (250, 222, 150), 17, 0, 0, lambda p, n: (672 - 2.25 * (n - 84), 300 - 0.35 * (n - 84)), 0.0),
    (6, "RING", (224, 232, 255), 18, 0, 0, lambda p, n: (-30 + 2.3 * (n - 128), 98 + 30 * math.sin((n - 128) / 24)), 0.0),
]
# Frames between which a crossing shape exists at all (the loop's seam falls outside them).
LIVES = {5: (84, 286), 6: (128, 290)}


def distance(name: str, x: np.ndarray, y: np.ndarray, r: float) -> np.ndarray:
    """Signed distance to a shape of size `r` round the origin (negative inside)."""
    if name == "DISC":
        return np.hypot(x, y) - r
    if name == "RING":
        return np.abs(np.hypot(x, y) - r * 0.76) - r * 0.24
    if name == "SQUARE":
        return np.maximum(np.abs(x), np.abs(y)) - r * 0.88
    if name == "BAR":
        return np.maximum(np.abs(x) - r, np.abs(y) - r * 0.34)
    if name == "DIAMOND":
        return (np.abs(x) + np.abs(y) - r) * math.sqrt(0.5)
    k = math.sqrt(3) / 2
    return np.maximum(np.maximum(k * np.abs(x) + y * 0.5, -y) - r * 0.5, -r)


def corners(name: str, r: float) -> list[tuple[float, float]] | None:
    """A shape's corners round the origin; None for a round one."""
    if name in ("DISC", "RING"):
        return None
    if name == "SQUARE":
        s = r * 0.88
        return [(-s, -s), (s, -s), (s, s), (-s, s)]
    if name == "BAR":
        return [(-r, -r * 0.34), (r, -r * 0.34), (r, r * 0.34), (-r, r * 0.34)]
    if name == "DIAMOND":
        return [(-r, 0.0), (0.0, -r), (r, 0.0), (0.0, r)]
    k = math.sqrt(3) / 2
    return [(0.0, r), (k * r, -r * 0.5), (-k * r, -r * 0.5)]


def exact_box(name: str, r: float, at: tuple[float, float], turn: float) -> tuple[float, float, float, float]:
    """The box round a turned shape, from its corners."""
    pts = corners(name, r)
    if pts is None:
        return at[0] - r, at[1] - r, at[0] + r, at[1] + r
    c, s = math.cos(turn), math.sin(turn)
    xs = [at[0] + c * x - s * y for x, y in pts]
    ys = [at[1] + s * x + c * y for x, y in pts]
    return min(xs), min(ys), max(xs), max(ys)


def paint(img: np.ndarray, name: str, r: float, at: tuple[float, float], turn: float, colour: tuple) -> None:
    """The shape on the picture, its edge smoothed over a pixel, over a soft shadow."""
    ys, xs = np.mgrid[0:H, 0:W]
    c, s = math.cos(turn), math.sin(turn)
    for dx, dy, ink, soft, alpha in ((5, 7, (6, 10, 14), 5.0, 0.55), (0, 0, colour, 1.0, 1.0)):
        x, y = xs + 0.5 - at[0] - dx, ys + 0.5 - at[1] - dy
        d = distance(name, c * x + s * y, -s * x + c * y, r)
        cover = np.clip(0.5 - d / soft, 0, 1)[..., None] * alpha
        img[:] = img * (1 - cover) + np.array(ink, dtype=float) * cover


def main() -> None:
    rng = np.random.default_rng(SEED)
    land = ground(rng)
    encoder = subprocess.Popen(
        ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24"]
        + ["-s", f"{W}x{H}", "-r", str(FPS), "-i", "-", "-an", "-c:v", "libx264", "-preset", "slow", "-crf", "24"]
        + ["-pix_fmt", "yuv420p", "-profile:v", "high", "-movflags", "+faststart", str(HERE / "watch.mp4")],
        stdin=subprocess.PIPE,
    )
    assert encoder.stdin is not None
    # one track a stretch in view: a shape that goes under the slab and comes out again is watched under a new number
    samples: dict[int, list[str]] = {}
    names: dict[int, str] = {}
    current: dict[int, int] = {}
    fresh = 7
    wobble = rng.random((len(THINGS), 3)) * TAU
    for n in range(FRAMES):
        p = TAU * n / FRAMES
        vx, vy = view(n)
        x0, y0 = int(vx), int(vy)
        fx, fy = vx - x0, vy - y0
        cut = land[y0 : y0 + H + 1, x0 : x0 + W + 1]
        img = (cut[:-1, :-1] * (1 - fx) + cut[:-1, 1:] * fx) * (1 - fy) + (cut[1:, :-1] * (1 - fx) + cut[1:, 1:] * fx) * fy
        # the slab stays on the ground: it slides as the view does
        sx, sy = SLAB[0] - (vx - PAD), SLAB[1] - (vy - PAD)
        for k, (tid, name, colour, r, first, last, path, turns) in enumerate(THINGS):
            born, dies = LIVES.get(tid, (0, FRAMES))
            if not born <= n < dies:
                continue
            at = path(p, n)
            turn = turns * p
            paint(img, name, r, at, turn, colour)
            x1, y1, x2, y2 = exact_box(name, r, at, turn)
            under = sx < at[0] < sx + SLAB[2] and sy < at[1] < sy + SLAB[3]
            inside = min(x2, W) - max(x1, 0) > 0.6 * (x2 - x1) and min(y2, H) - max(y1, 0) > 0.6 * (y2 - y1)
            if n < first or under or not inside:
                current.pop(tid, None)
                continue
            if tid not in current:
                number = tid if tid not in names else fresh
                fresh += number != tid
                current[tid] = number
                names[number], samples[number] = name, []
            x1, y1, x2, y2 = max(x1, 0), max(y1, 0), min(x2, W), min(y2, H)
            score = 0.93 + 0.04 * math.sin(3 * p + wobble[k][0]) + 0.02 * math.sin(7 * p + wobble[k][1])
            samples[current[tid]].append(f"box {n} {x1:.2f} {y1:.2f} {x2 - x1:.2f} {y2 - y1:.2f} {score:.2f}")
        # the slab over whatever is under it: a plain lid with a lit edge
        ys, xs = np.mgrid[0:H, 0:W]
        for grow, ink, alpha in ((9, (8, 12, 16), 0.45), (0, (96, 108, 112), 1.0), (-3, (68, 80, 86), 1.0)):
            d = np.maximum(np.abs(xs + 0.5 - sx - SLAB[2] / 2) - SLAB[2] / 2, np.abs(ys + 0.5 - sy - SLAB[3] / 2) - SLAB[3] / 2)
            cover = np.clip(0.5 - (d - grow) / (8.0 if grow > 0 else 1.0), 0, 1)[..., None] * alpha
            img = img * (1 - cover) + np.array(ink, dtype=float) * cover
        encoder.stdin.write(np.clip(img + 0.5, 0, 255).astype(np.uint8).tobytes())
    encoder.stdin.close()
    if encoder.wait() != 0:
        raise SystemExit("ffmpeg failed")

    lines = [
        "feed-tracks 1",
        "# Synthetic: made by make-watch.py from the numbers that drew watch.mp4. No camera, no footage, no detector.",
        f"clip {W} {H} {FPS} {FRAMES}",
    ]
    for n in [*range(0, FRAMES, 5), FRAMES - 1]:
        heading, height = telemetry(n)
        lines.append(f"view {n} {heading:.2f} {height:.2f}")
    for number, boxes in sorted(samples.items()):
        lines += [f"track {number} {names[number]}", *boxes]
    (HERE / "watch.tracks").write_text("\n".join(lines) + "\n")
    size = (HERE / "watch.mp4").stat().st_size
    print(f"watch.mp4 {size} bytes")
    for number, boxes in sorted(samples.items()):
        print(f"track {number} {names[number]}: frames {boxes[0].split()[1]} to {boxes[-1].split()[1]} ({len(boxes)})")
    if size > 1_000_000:
        raise SystemExit("the clip is over 1 MB")


if __name__ == "__main__":
    main()
