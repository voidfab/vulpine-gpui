//! Honeycomb components: hexagon cells painted fast, three ways, plus the small pieces of motion and color every hex
//! widget shares (a staggered reveal, a ripple's wave, a heat ramp, a meter's fill).
//!
//! Library-shaped: the grid math is the engine's ([`vulpine_gpui_surface::hex`], where callers name it), the cells are the caller's.
//! A widget turns its numbers into [`Cell`]s (pure, so a test checks them without a window), [`marks`] turns cells
//! into batched geometry for a [`Paint`] mode (pure too), and [`paint`] hands the batches to GPUI. Cells of one color
//! share one path, built from triangles directly (no tessellator), so a full-pane honeycomb of two thousand cells is a
//! few dozen draws.
//!
//! The three paint modes are the hex-native looks: flat hexagons, a one-bit ordered dither across the cells (Bayer
//! 4x4 indexed by the cell's axial coordinates, after `vulpine_gpui_looks::dither`), and a dot-matrix board of round LEDs.
//! The shader looks (ASCII cells, CRT glass) apply over any honeycomb as a subtree effect (`vulpine_gpui_looks::effect::over`).
//! Nothing here animates by itself: time is the caller's, so a widget at rest draws 0 frames.

use std::collections::BTreeMap;

use gpui::{point, px, Bounds, Path, Rgba, Window};

use vulpine_gpui_surface::hex::{Hex, Layout};

use vulpine_gpui_looks::color::{self, Oklab};

/// How a honeycomb's cells are drawn. The cells and their numbers never change with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Paint {
    /// Filled hexagons, sized by each cell's scale.
    #[default]
    Flat,
    /// One bit per cell: a cell is lit at full size or not drawn, by an ordered (Bayer 4x4) threshold of its coverage.
    Dither,
    /// A board of round LEDs, one per cell, lit in four steps; the dark ones still show.
    Dots,
}

impl Paint {
    /// Every mode, in the order a picker shows them.
    pub const ALL: [Paint; 3] = [Paint::Flat, Paint::Dither, Paint::Dots];

    /// The mode's name in words.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Paint::Flat => "Flat",
            Paint::Dither => "Dither",
            Paint::Dots => "Dot matrix",
        }
    }

    /// The mode's key (a remembered choice, a capture's name).
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Paint::Flat => "flat",
            Paint::Dither => "dither",
            Paint::Dots => "dots",
        }
    }

    /// The mode a key names.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Paint> {
        Paint::ALL.into_iter().find(|p| p.key() == key)
    }
}

/// One cell to draw: where it is, how big (1 is the grid's full size, so 0.9 leaves a gap) and its color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub hex: Hex,
    pub scale: f32,
    pub color: Rgba,
}

impl Cell {
    #[must_use]
    pub const fn new(hex: Hex, scale: f32, color: Rgba) -> Cell {
        Cell { hex, scale, color }
    }

    /// How much light the cell gives: its color's luma times its alpha times its area.
    #[must_use]
    pub fn coverage(&self) -> f32 {
        let c = self.color;
        let luma = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        (luma * c.a * self.scale.clamp(0.0, 1.0).powi(2)).clamp(0.0, 1.0)
    }
}

/// The batched geometry of a honeycomb: hexagons grouped by color (six corners each), and round dots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    /// One entry per color: the color and the corners of every hexagon in it, six points per hexagon.
    pub fills: Vec<(Rgba, Vec<(f32, f32)>)>,
    /// Round marks: center, radius, color.
    pub dots: Vec<((f32, f32), f32, Rgba)>,
}

impl Marks {
    /// How many hexagons the fills hold.
    #[must_use]
    pub fn hexagons(&self) -> usize {
        self.fills.iter().map(|(_, p)| p.len() / 6).sum()
    }

    /// How many draws [`paint`] makes for these marks (a path per color and chunk, a quad per dot).
    #[must_use]
    pub fn draws(&self) -> usize {
        self.fills
            .iter()
            .map(|(_, p)| (p.len() / 6).div_ceil(CHUNK))
            .sum::<usize>()
            + self.dots.len()
    }
}

/// Hexagons per path: four triangles each, so a path stays far under GPUI's per-path vertex budget.
const CHUNK: usize = 2048;
/// Color steps per channel when cells share a path (6 bits: the steps a gradient of cells cannot show apart).
const STEPS: f32 = 63.0;
/// The dark LED a dot-matrix board shows where a cell is off.
const LED_OFF: Rgba = Rgba {
    r: 0.07,
    g: 0.08,
    b: 0.11,
    a: 1.0,
};

/// Rounds a color to the batching steps, and its key.
fn quantize(c: Rgba) -> (u32, Rgba) {
    let q = |v: f32| (v.clamp(0.0, 1.0) * STEPS).round();
    let (r, g, b, a) = (q(c.r), q(c.g), q(c.b), q(c.a));
    let key = ((r as u32) << 18) | ((g as u32) << 12) | ((b as u32) << 6) | a as u32;
    let back = |v: f32| v / STEPS;
    (
        key,
        Rgba {
            r: back(r),
            g: back(g),
            b: back(b),
            a: back(a),
        },
    )
}

/// The Bayer 4x4 threshold of a cell, in `(0, 1)`, indexed by its row and its column in the row (offset coordinates:
/// indexing the skewed axial `q` directly turns the matrix into diagonal stripes on a honeycomb).
#[must_use]
pub fn threshold(hex: Hex) -> f32 {
    let col = hex.q + (hex.r - (hex.r & 1)) / 2;
    let x = col.rem_euclid(4) as u32;
    let y = hex.r.rem_euclid(4) as u32;
    (vulpine_gpui_looks::dither::bayer(2, x, y) as f32 + 0.5) / 16.0
}

/// The geometry of `cells` on `layout` drawn as `mode`, batched by color. Cells with no size or no alpha are left out.
#[must_use]
pub fn marks(cells: &[Cell], layout: &Layout, mode: Paint) -> Marks {
    let mut fills: BTreeMap<u32, (Rgba, Vec<(f32, f32)>)> = BTreeMap::new();
    let mut dots = Vec::new();
    let mut hexagon = |color: Rgba, hex: Hex, scale: f32| {
        let (key, color) = quantize(color);
        if color.a <= 0.0 || scale <= 0.0 {
            return;
        }
        let entry = fills.entry(key).or_insert_with(|| (color, Vec::new()));
        entry.1.extend(layout.corners(hex, scale));
    };
    for cell in cells {
        match mode {
            Paint::Flat => hexagon(cell.color, cell.hex, cell.scale),
            Paint::Dither => {
                if cell.coverage() > threshold(cell.hex) {
                    hexagon(
                        Rgba {
                            a: 1.0,
                            ..cell.color
                        },
                        cell.hex,
                        0.9,
                    );
                }
            }
            Paint::Dots => {
                let level = (cell.coverage() * 4.0).round() / 4.0;
                let lit = Rgba {
                    a: 1.0,
                    ..cell.color
                };
                let color = if level <= 0.0 {
                    LED_OFF
                } else {
                    mix(LED_OFF, lit, 0.25 + 0.75 * level)
                };
                let radius = 0.62 * layout.size.0.min(layout.size.1);
                dots.push((layout.center(cell.hex), radius, color));
            }
        }
    }
    Marks {
        fills: fills.into_values().collect(),
        dots,
    }
}

/// Paints `marks` with the grid's origin at `origin` (window points). Call it from a canvas's paint.
pub fn paint(marks: &Marks, origin: (f32, f32), window: &mut Window) {
    let (ox, oy) = origin;
    let at = |(x, y): (f32, f32)| point(px(ox + x), px(oy + y));
    let solid = (point(0.0, 1.0), point(0.0, 1.0), point(0.0, 1.0));
    for (color, corners) in &marks.fills {
        for chunk in corners.chunks(6 * CHUNK) {
            let Some(first) = chunk.first() else {
                continue;
            };
            let mut path = Path::new(at(*first));
            for hex in chunk.as_chunks::<6>().0 {
                let c0 = at(hex[0]);
                for i in 1..5 {
                    path.push_triangle((c0, at(hex[i]), at(hex[i + 1])), solid);
                }
            }
            window.paint_path(path, *color);
        }
    }
    for &((x, y), r, color) in &marks.dots {
        let bounds = Bounds::new(at((x - r, y - r)), gpui::size(px(2.0 * r), px(2.0 * r)));
        window.paint_quad(gpui::fill(bounds, color).corner_radii(px(r)));
    }
}

/// Where a cell is in a staggered move: 0 before its turn, 1 after. `delay` is the cell's place in the order
/// (`reveal::*`, 0 to 1), `t` the move's progress (0 to 1) and `spread` how much of the move the delays take up (0 moves
/// every cell together, 0.8 lets each cell take the last fifth).
#[must_use]
pub fn stagger(delay: f32, t: f32, spread: f32) -> f32 {
    let spread = spread.clamp(0.0, 0.99);
    ((t - delay.clamp(0.0, 1.0) * spread) / (1.0 - spread)).clamp(0.0, 1.0)
}

/// Cubic ease-out (fast, then settling).
#[must_use]
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Cubic ease-in-out.
#[must_use]
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// A ripple's height at `distance` cells from where it started, `age` seconds after: a ring travelling at `speed`
/// cells a second, `width` cells wide, fading as it ages. 0 to 1.
#[must_use]
pub fn ripple(distance: f32, age: f32, speed: f32, width: f32) -> f32 {
    if age < 0.0 {
        return 0.0;
    }
    let front = age * speed;
    let d = (distance - front) / width.max(0.01);
    (-d * d).exp() * (-age * 1.2).exp()
}

/// `a` to `b` by `t`, in OKLab (an even step in lightness and hue), clipped to sRGB.
#[must_use]
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let (x, y) = (color::rgba_to_oklab(a), color::rgba_to_oklab(b));
    let lerp = |p: f32, q: f32| p + (q - p) * t;
    let m = Oklab {
        l: lerp(x.l, y.l),
        a: lerp(x.a, y.a),
        b: lerp(x.b, y.b),
    };
    color::clipped_srgb(color::oklab(m.l, m.a, m.b, lerp(a.a, b.a)))
}

/// A color ramp through `stops` (evenly spaced) at `t` in 0 to 1, in OKLab. An empty ramp is transparent.
#[must_use]
pub fn ramp(stops: &[Rgba], t: f32) -> Rgba {
    match stops {
        [] => Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        },
        [one] => *one,
        _ => {
            let x = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
            let i = (x.floor() as usize).min(stops.len() - 2);
            mix(stops[i], stops[i + 1], x - i as f32)
        }
    }
}

/// A meter of `cells` cells filled to `value` (0 to 1): each cell's fill, 1 for the full ones, the boundary cell's
/// share, 0 after it.
#[must_use]
pub fn meter(cells: usize, value: f32) -> Vec<f32> {
    let filled = value.clamp(0.0, 1.0) * cells as f32;
    (0..cells)
        .map(|i| (filled - i as f32).clamp(0.0, 1.0))
        .collect()
}

/// A stretched hexagon (a badge's outline: flat top and bottom, pointed ends) inside `(x, y, w, h)`, its points `inset`
/// in from the box; the six corners from the left point clockwise.
#[must_use]
pub fn badge_outline(rect: (f32, f32, f32, f32), inset: f32) -> [(f32, f32); 6] {
    let (x, y, w, h) = rect;
    let (x, y, w, h) = (x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset);
    let tip = (h / 2.0) / 3f32.sqrt();
    [
        (x, y + h / 2.0),
        (x + tip, y),
        (x + w - tip, y),
        (x + w, y + h / 2.0),
        (x + w - tip, y + h),
        (x + tip, y + h),
    ]
}

/// Paints a filled six-point polygon (as [`badge_outline`] gives) at `origin`.
pub fn paint_polygon(
    corners: &[(f32, f32); 6],
    origin: (f32, f32),
    color: Rgba,
    window: &mut Window,
) {
    let marks = Marks {
        fills: vec![(color, corners.to_vec())],
        dots: Vec::new(),
    };
    paint(&marks, origin, window);
}

#[cfg(test)]
#[path = "hex_tests.rs"]
mod tests;
