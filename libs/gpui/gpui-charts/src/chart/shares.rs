//! Parts of a whole as one bar of small square cells. Each part fills its share of the bar in its own hue, its cells
//! lit at a few levels a fixed hash picks, so the texture reads as grain and holds still at rest; the space no part
//! holds is the bar's faint empty grid. Three motions, each a share the caller eases (a card's cue):
//!
//! - [`Shares::reveal`]: the scan. The parts appear from the left behind a front of bright cells.
//! - [`Shares::focus`]: one part keeps its light, the others dim to [`DIM`].
//! - [`Shares::from`]: the shift from an earlier reading. Each part's span moves from where it was, a new part grows from
//!   its left edge, and a part that shrank or left burns back from its right edge, shedding sparks that rise and fade
//!   ([`MAX_SPARKS`] in a frame at most).
//!
//! Library-shaped: keys, numbers and colors in, nothing about what a part is. The caller names the chart, says its point
//! in words and draws its legend. At reveal 1, no focus and no earlier reading the chart is still, so a card at rest asks
//! for no frame. The bar stands on the box's bottom; the top [`HEADROOM`] px are where sparks rise.

use std::collections::HashMap;

use gpui::Rgba;

use super::fx::mix;
use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// A cell's pitch and the gap between two cells, px.
pub const PITCH: f32 = 6.0;
pub const GAP: f32 = 1.0;
/// The scan's run, the shift's run and the focus's run, seconds (a card's cues; the chart takes eased shares).
pub const SCAN_S: f64 = 0.9;
pub const SHIFT_S: f64 = 0.7;
pub const FOCUS_S: f64 = 0.16;
/// What an unfocused part keeps of its light.
pub const DIM: f32 = 0.3;
/// The bright columns at the scan's front.
pub const FRONT_COLUMNS: usize = 2;
/// The most sparks a frame draws, every part's together.
pub const MAX_SPARKS: usize = 240;
/// A spark's life as a share of the shift, and how far it rises and drifts in that life, px.
pub const SPARK_LIFE: f32 = 0.4;
pub const SPARK_RISE: f32 = 22.0;
pub const SPARK_DRIFT: f32 = 16.0;
/// The least a part must lose between two readings to burn in sparks, px (two cells): a smaller change only slides, so
/// a reading that wobbles a little from one poll to the next does not spark.
pub const SPARK_FROM: f32 = 2.0 * PITCH;
/// Room above the bar for the sparks, px (at most a quarter of the box).
pub const HEADROOM: f32 = 12.0;
/// The bar's corner radius in the Flat and CRT looks, and the space between the bar's edge and its cells, px.
pub const RADIUS: f32 = 5.0;
pub const INSET: f32 = 3.0;

/// One part: its identity across readings, its size in the whole's unit, its hue.
#[derive(Clone, Debug, PartialEq)]
pub struct Portion {
    pub key: String,
    pub value: f32,
    pub color: Rgba,
}

impl Portion {
    pub fn new(key: impl Into<String>, value: f32, color: Rgba) -> Portion {
        Portion {
            key: key.into(),
            value,
            color,
        }
    }
}

/// A part's place on the bar, px from the box's left edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub key: String,
    pub color: Rgba,
    pub x0: f32,
    pub x1: f32,
}

impl Band {
    pub fn width(&self) -> f32 {
        (self.x1 - self.x0).max(0.0)
    }
}

/// One spark this frame: a small square, px, and how much of it is left (1 at its birth).
#[derive(Clone, Debug, PartialEq)]
pub struct Ember {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub color: Rgba,
    pub alpha: f32,
}

/// Parts of a whole as one bar of cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Shares {
    /// Left to right.
    pub parts: Vec<Portion>,
    /// The whole; a whole that is not a positive number is the parts' sum.
    pub total: f32,
    /// The bar's ground.
    pub track: Rgba,
    /// The scan front's and the empty grid's ink (near white on a dark card).
    pub edge: Rgba,
    /// How far the scan has gone (0..1 of the parts' length; 1: all of it, no front).
    pub reveal: f32,
    /// The part that keeps its light and how far the others have dimmed (0..1).
    pub focus: Option<(String, f32)>,
    /// The reading this one replaced, its whole, and how far the shift from it has gone (1: at this reading).
    pub before: Option<(Vec<Portion>, f32, f32)>,
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn size(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        0.0
    }
}

/// FNV-1a of a key: a part's grain is its own and stays with it as it moves.
pub fn seed(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A hash of three numbers to 0..1 (splitmix64's finaliser).
fn hash01(seed: u64, a: u64, b: u64) -> f32 {
    let mut z =
        seed ^ a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 40) as f32 / (1_u64 << 24) as f32
}

/// A cell's light (0..1), fixed by the part's seed and the cell's column (counted from the part's left edge) and row:
/// about one cell in seven bright, about half at the part's body, the rest low or nearly off.
pub fn level(seed: u64, column: u32, row: u32) -> f32 {
    let v = hash01(seed, u64::from(column), u64::from(row));
    if v < 0.14 {
        1.0
    } else if v < 0.62 {
        0.55
    } else if v < 0.9 {
        0.32
    } else {
        0.12
    }
}

/// Each part's span along a bar `w` px wide: its share of the whole, in order, from the left edge. A part that is not
/// a positive number takes no room; parts past the whole stop at the right edge.
pub fn spans(parts: &[Portion], total: f32, w: f32) -> Vec<Band> {
    let sum: f32 = parts.iter().map(|p| size(p.value)).sum();
    let whole = if size(total) > 0.0 { total } else { sum };
    let mut at = 0.0_f32;
    parts
        .iter()
        .map(|p| {
            let len = if whole > 0.0 {
                size(p.value) / whole * w
            } else {
                0.0
            };
            let x0 = at.min(w);
            at += len;
            Band {
                key: p.key.clone(),
                color: p.color,
                x0,
                x1: at.min(w),
            }
        })
        .collect()
}

impl Shares {
    /// `parts` of `total`, at rest: fully revealed, nothing focused, no earlier reading.
    pub fn new(parts: Vec<Portion>, total: f32, track: Rgba, edge: Rgba) -> Shares {
        Shares {
            parts,
            total,
            track,
            edge,
            reveal: 1.0,
            focus: None,
            before: None,
        }
    }

    /// The scan has gone `reveal` (0..1) of the way.
    pub fn reveal(mut self, reveal: f32) -> Shares {
        self.reveal = unit(reveal);
        self
    }

    /// `key` keeps its light; the others have dimmed `t` (0..1) of the way to [`DIM`].
    pub fn focus(mut self, key: impl Into<String>, t: f32) -> Shares {
        self.focus = Some((key.into(), unit(t)));
        self
    }

    /// The shift from `before` (an earlier reading of `before_total`, laid out on its own whole), `t` (0..1) of the
    /// way; at 1 the chart is this reading.
    pub fn from(mut self, before: Vec<Portion>, before_total: f32, t: f32) -> Shares {
        self.before = Some((before, before_total, unit(t)));
        self
    }

    /// The bar's top and height in a box `h` px tall (the headroom above it is where the sparks rise).
    pub fn bar(h: f32) -> (f32, f32) {
        let top = HEADROOM.min(h * 0.25);
        (top, (h - top).max(0.0))
    }

    /// Each part's span this frame: at this reading, or moved [`Shares::from`]'s share of the way from the earlier one
    /// (a part only in the earlier reading closes on its left edge; one only in this reading grows from its own).
    pub fn spans(&self, w: f32) -> Vec<Band> {
        let now = spans(&self.parts, self.total, w);
        let Some((before, before_total, t)) = &self.before else {
            return now;
        };
        let t = *t;
        if t >= 1.0 {
            return now;
        }
        let was = spans(before, *before_total, w);
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        let by_key: HashMap<&str, &Band> = was.iter().map(|s| (s.key.as_str(), s)).collect();
        let mut out: Vec<Band> = now
            .iter()
            .map(|s| match by_key.get(s.key.as_str()) {
                Some(b) => Band {
                    x0: lerp(b.x0, s.x0),
                    x1: lerp(b.x1, s.x1),
                    ..s.clone()
                },
                None => Band {
                    x1: s.x0 + (s.x1 - s.x0) * t,
                    ..s.clone()
                },
            })
            .collect();
        for b in was {
            if now.iter().all(|s| s.key != b.key) {
                out.push(Band {
                    x1: b.x1 + (b.x0 - b.x1) * t,
                    ..b
                });
            }
        }
        out
    }

    /// The scan front's x this frame (none once the scan is done): its share of where the parts end.
    pub fn front(&self, w: f32) -> Option<f32> {
        if self.reveal >= 1.0 {
            return None;
        }
        let end = self.spans(w).iter().map(|s| s.x1).fold(0.0_f32, f32::max);
        Some(end * self.reveal)
    }

    /// How much of its light a part keeps: all of it, or the dimmed share while another is focused.
    pub fn light_of(&self, key: &str) -> f32 {
        match &self.focus {
            Some((k, t)) if k != key => 1.0 - (1.0 - DIM) * t,
            _ => 1.0,
        }
    }

    /// The sparks this frame: shed along the right edge of every part that shrank or left since the earlier reading,
    /// each born when the edge passed its place, rising and drifting right as it fades. None at rest.
    pub fn sparks(&self, w: f32, h: f32) -> Vec<Ember> {
        let Some((before, before_total, t)) = &self.before else {
            return Vec::new();
        };
        let t = *t;
        if t <= 0.0 || t >= 1.0 {
            return Vec::new();
        }
        let (top, bar_h) = Shares::bar(h);
        let rows = ((bar_h - 2.0 * INSET) / PITCH).floor().max(1.0);
        let now = spans(&self.parts, self.total, w);
        let mut out = Vec::new();
        for b in spans(before, *before_total, w) {
            let after = now.iter().find(|s| s.key == b.key);
            let lost = b.width() - after.map_or(0.0, Band::width);
            if lost < SPARK_FROM {
                continue;
            }
            // The right edge at shift share s: where it was, moved toward where it goes (its new right edge, or its
            // own left edge when the part has gone).
            let goal = after.map_or(b.x0, |a| a.x1);
            let edge = |s: f32| b.x1 + (goal - b.x1) * s;
            let n = ((lost / PITCH) * rows * 0.6).ceil() as usize;
            let grain = seed(&b.key);
            for i in 0..n {
                if out.len() >= MAX_SPARKS {
                    return out;
                }
                let i64_ = i as u64;
                let born = 0.75 * (i as f32 + hash01(grain, i64_, 1)) / n as f32;
                if t < born {
                    continue;
                }
                let age = (t - born) / SPARK_LIFE;
                if age >= 1.0 {
                    continue;
                }
                let row = (hash01(grain, i64_, 2) * rows).floor();
                let rise = SPARK_RISE * (0.4 + 0.6 * hash01(grain, i64_, 3));
                let drift = SPARK_DRIFT * (0.3 + 0.7 * hash01(grain, i64_, 4));
                let side = (PITCH - GAP) * (1.0 - 0.5 * age);
                let x = (edge(born) - side + drift * age).clamp(0.0, (w - side).max(0.0));
                let y0 = top + INSET + (row + 0.5) * PITCH - side / 2.0;
                let y = (y0 - rise * age).clamp(0.0, (h - side).max(0.0));
                out.push(Ember {
                    x,
                    y,
                    size: side,
                    color: mix(b.color, self.edge, 0.55),
                    alpha: 1.0 - age,
                });
            }
        }
        out
    }

    /// Each part's share of the whole (0..1), in order: what a caller's words say.
    pub fn shares(&self) -> Vec<(String, f32)> {
        let sum: f32 = self.parts.iter().map(|p| size(p.value)).sum();
        let whole = if size(self.total) > 0.0 {
            self.total
        } else {
            sum
        };
        self.parts
            .iter()
            .map(|p| {
                let share = if whole > 0.0 {
                    size(p.value) / whole
                } else {
                    0.0
                };
                (p.key.clone(), share)
            })
            .collect()
    }
}

/// The 4x4 Bayer thresholds (0..1): the Dither look lights a cell only where its light passes its threshold.
const BAYER: [[f32; 4]; 4] = [
    [0.0, 8.0, 2.0, 10.0],
    [12.0, 4.0, 14.0, 6.0],
    [3.0, 11.0, 1.0, 9.0],
    [15.0, 7.0, 13.0, 5.0],
];

fn bayer(column: usize, row: usize) -> f32 {
    (BAYER[row % 4][column % 4] + 0.5) / 16.0
}

/// A cell of the grid: its column and row, and its square, px.
struct Cell {
    column: usize,
    row: usize,
    x: f32,
    y: f32,
    side: f32,
}

/// The grid of cells in the bar: whole cells of [`PITCH`] inside the bar's inset, centred.
fn grid(w: f32, h: f32) -> Vec<Cell> {
    let (top, bar_h) = Shares::bar(h);
    let cols = ((w - 2.0 * INSET) / PITCH + 0.01).floor().max(0.0) as usize;
    let rows = ((bar_h - 2.0 * INSET) / PITCH + 0.01).floor().max(0.0) as usize;
    let ox = (w - cols as f32 * PITCH) / 2.0;
    let oy = top + (bar_h - rows as f32 * PITCH) / 2.0;
    let mut cells = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for column in 0..cols {
            cells.push(Cell {
                column,
                row,
                x: ox + column as f32 * PITCH + GAP / 2.0,
                y: oy + row as f32 * PITCH + GAP / 2.0,
                side: PITCH - GAP,
            });
        }
    }
    cells
}

impl Chart for Shares {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let spans = self.spans(w);
        let front = self.front(w);
        if look == PaintMode::Ascii {
            return self.ascii(&spans, front, w, h);
        }
        let (top, bar_h) = Shares::bar(h);
        let shown = |x: f32| front.is_none_or(|f| x <= f);
        let square = matches!(look, PaintMode::Pixel | PaintMode::Dither);
        let dots = look == PaintMode::DotMatrix;
        let mut out = Vec::new();
        // The ground: the bar, and its empty grid where no part shows.
        if !dots {
            out.push(Figure::Rect {
                x: 0.0,
                y: top,
                w,
                h: bar_h,
                color: self.track,
                radius: if square { 0.0 } else { RADIUS },
            });
        }
        let mut lit = Vec::new();
        let mut bright = Vec::new();
        let mut reflections = Vec::new();
        for c in grid(w, h) {
            let (cx, cy) = (c.x + c.side / 2.0, c.y + c.side / 2.0);
            let mark = |color: Rgba| {
                if dots {
                    Figure::Dot {
                        x: cx,
                        y: cy,
                        r: c.side / 2.0,
                        color,
                    }
                } else {
                    Figure::Rect {
                        x: c.x,
                        y: c.y,
                        w: c.side,
                        h: c.side,
                        color,
                        radius: if square { 0.0 } else { 1.0 },
                    }
                }
            };
            let owner = spans
                .iter()
                .find(|s| cx >= s.x0 && cx < s.x1)
                .filter(|_| shown(cx));
            match owner {
                None => out.push(mark(with_alpha(self.edge, 0.05))),
                Some(s) => {
                    if let Some(f) = front
                        && cx > f - FRONT_COLUMNS as f32 * PITCH
                    {
                        bright.push(mark(mix(s.color, self.edge, 0.8)));
                        continue;
                    }
                    let column = ((cx - s.x0) / PITCH).floor().max(0.0) as u32;
                    let v = level(seed(&s.key), column, c.row as u32) * self.light_of(&s.key);
                    if look == PaintMode::Flat {
                        reflections.push(Figure::Rect {
                            x: c.x + 0.5,
                            y: c.y + 0.5,
                            w: c.side - 1.,
                            h: 1.,
                            color: with_alpha(mix(s.color, self.edge, 0.74), v * 0.85),
                            radius: 0.5,
                        });
                    }
                    if look == PaintMode::Dither {
                        // One bit: the hue at full light, or the empty grid.
                        if v > bayer(c.column, c.row) {
                            lit.push(mark(s.color));
                        } else {
                            out.push(mark(with_alpha(self.edge, 0.05)));
                        }
                    } else {
                        lit.push(mark(with_alpha(s.color, s.color.a * v)));
                    }
                }
            }
        }
        // Each part's wash and rim, under its cells.
        if !dots {
            for s in &spans {
                let x1 = front.map_or(s.x1, |f| s.x1.min(f));
                if x1 - s.x0 < 1.0 {
                    continue;
                }
                let light = self.light_of(&s.key);
                out.push(Figure::Rect {
                    x: s.x0,
                    y: top + 1.0,
                    w: x1 - s.x0,
                    h: (bar_h - 2.0).max(0.0),
                    color: with_alpha(s.color, 0.10 * light),
                    radius: 0.0,
                });
                let (x0, x1, y0, y1) = (s.x0 + 0.5, x1 - 0.5, top + 0.5, top + bar_h - 0.5);
                out.push(Figure::Line {
                    points: vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)],
                    width: 1.0,
                    color: with_alpha(s.color, 0.85 * light),
                    dashed: false,
                });
            }
        }
        out.extend(lit);
        out.extend(reflections);
        // The front: a soft band of light behind its bright columns.
        if let Some(f) = front
            && f > 0.0
            && !dots
        {
            let x0 = (f - (FRONT_COLUMNS as f32 + 1.0) * PITCH).max(0.0);
            out.push(Figure::Rect {
                x: x0,
                y: top,
                w: ((f + PITCH).min(w) - x0).max(0.0),
                h: bar_h,
                color: with_alpha(self.edge, 0.16),
                radius: 2.0,
            });
            if look == PaintMode::Flat && bar_h > 2. {
                for (width, opacity) in [(7., 0.16), (3., 0.46), (1., 0.95)] {
                    if f >= width * 0.5 && f + width * 0.5 <= w {
                        out.push(Figure::Line {
                            points: vec![(f, top + 1.), (f, top + bar_h - 1.)],
                            color: with_alpha(self.edge, opacity),
                            width,
                            dashed: false,
                        });
                    }
                }
            }
        }
        out.extend(bright);
        for s in self.sparks(w, h) {
            let color = with_alpha(s.color, s.color.a * s.alpha);
            out.push(if dots {
                Figure::Dot {
                    x: s.x + s.size / 2.0,
                    y: s.y + s.size / 2.0,
                    r: s.size / 2.0,
                    color,
                }
            } else {
                Figure::Rect {
                    x: s.x,
                    y: s.y,
                    w: s.size,
                    h: s.size,
                    color,
                    radius: 0.0,
                }
            });
        }
        if look == PaintMode::Crt {
            out = look::crt(out, w, h);
        }
        out
    }
}

impl Shares {
    /// The ASCII look: the bar's rows of glyph cells, each part a run of the ramp's glyphs at its light, the empty bar
    /// quiet dots, the front's columns full blocks.
    fn ascii(&self, spans: &[Band], front: Option<f32>, w: f32, h: f32) -> Vec<Figure> {
        let tune = look::AsciiTune::DEFAULT;
        let (top, bar_h) = Shares::bar(h);
        let cells = look::Cells::floor(tune.cell, w, bar_h);
        let mut out = Vec::new();
        let ink = |who: Option<usize>| match who {
            Some(i) => with_alpha(
                spans[i].color,
                spans[i].color.a * self.light_of(&spans[i].key),
            ),
            None => with_alpha(self.edge, 0.25),
        };
        for row in 0..cells.rows {
            // Runs of one owner along the row: (first column, owner, glyphs).
            let mut runs: Vec<(usize, Option<usize>, String)> = Vec::new();
            for c in 0..cells.cols {
                let cx = cells.x(c) + tune.cell.0 / 2.0;
                let who = spans
                    .iter()
                    .position(|s| cx >= s.x0 && cx < s.x1)
                    .filter(|_| front.is_none_or(|f| cx <= f));
                let glyph = match (who, front) {
                    (Some(_), Some(f)) if cx > f - FRONT_COLUMNS as f32 * tune.cell.0 => '\u{2588}',
                    (Some(i), _) => {
                        let column = ((cx - spans[i].x0) / tune.cell.0).floor().max(0.0) as u32;
                        look::ramp(0.2 + 0.7 * level(seed(&spans[i].key), column, row as u32))
                    }
                    (None, _) => '\u{00b7}',
                };
                match runs.last_mut() {
                    Some((_, owner, text)) if *owner == who => text.push(glyph),
                    _ => runs.push((c, who, glyph.to_string())),
                }
            }
            for (c0, who, text) in runs {
                out.push(Figure::Text {
                    x: cells.x(c0),
                    y: top + cells.y(row),
                    text,
                    size: tune.text_size(),
                    color: ink(who),
                });
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "shares_tests.rs"]
mod tests;
