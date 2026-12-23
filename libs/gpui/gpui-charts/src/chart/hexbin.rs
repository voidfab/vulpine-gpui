//! A hexbin, points (or counts already binned) gathered into hexagons over two axes, each cell coloured along a ramp by
//! how many landed in it (the square root of its share of the fullest cell, so a sparse tail still shows). Axis words
//! are drawn in the chart's margin in the mono face.
//!
//! Motion, on the caller's clock: [`HexBin::sweep`] grows the cells in left to right on first data (900 ms,
//! out-cubic per cell, staggered), and [`HexBin::settle_from`] moves every cell from the previous data's colour to the
//! new one (600 ms, in-out-sine), so new data settles rather than flashes. At 1 both are at rest: no frame needed.
//!
//! The densest cells glow (the selective treatment); the rest are plain. Library-shaped: numbers, axes and colours in.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use gpui::Rgba;

use super::hex_cells::{HexChart, HexMark, HexPaint, Honeycomb};
use super::hex_motion::Ease;
use super::{Chart, Figure};
use vulpine_gpui_components::hex as cells;
use vulpine_gpui_looks::paint::PaintMode;
use vulpine_gpui_surface::hex::{reveal, Hex, Layout, Orientation};

/// The sweep-in's length on first data, ms.
pub const SWEEP_MS: f32 = 900.0;
/// The settle's length on new data, ms.
pub const SETTLE_MS: f32 = 600.0;
/// A cell whose shade is past this glows.
pub const GLOW_FROM: f32 = 0.9;
/// The axis words' size, px.
pub const WORDS: f32 = 10.0;

/// How an axis maps its values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scale {
    #[default]
    Linear,
    /// Base-10 logarithmic (a latency axis); values at or under 0 are left out.
    Log,
}

/// One axis: its range, its scale and the words along it (a value and its word).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Axis {
    pub range: (f32, f32),
    pub scale: Scale,
    pub ticks: Vec<(f32, String)>,
}

impl Axis {
    /// A linear axis over `lo..hi`.
    #[must_use]
    pub fn linear(lo: f32, hi: f32) -> Axis {
        Axis {
            range: (lo, hi),
            scale: Scale::Linear,
            ticks: Vec::new(),
        }
    }

    /// A logarithmic axis over `lo..hi` (both above 0).
    #[must_use]
    pub fn log(lo: f32, hi: f32) -> Axis {
        Axis {
            range: (lo, hi),
            scale: Scale::Log,
            ticks: Vec::new(),
        }
    }

    /// The same axis with words at `ticks`.
    #[must_use]
    pub fn ticks(self, ticks: impl IntoIterator<Item = (f32, String)>) -> Axis {
        Axis {
            ticks: ticks.into_iter().collect(),
            ..self
        }
    }

    /// Where `v` sits along the axis, 0..1, or none when it is outside the range or not on the scale.
    #[must_use]
    pub fn share(&self, v: f32) -> Option<f32> {
        let f = |x: f32| match self.scale {
            Scale::Linear => Some(x),
            Scale::Log => (x > 0.0).then(|| x.log10()),
        };
        let (lo, hi, v) = (f(self.range.0)?, f(self.range.1)?, f(v)?);
        let s = (v - lo) / (hi - lo);
        (s.is_finite() && (0.0..=1.0).contains(&s)).then_some(s)
    }
}

/// What a hexbin bins.
#[derive(Clone, Debug, PartialEq)]
pub enum BinData {
    /// One point per event, in the axes' values.
    Points(Vec<(f32, f32)>),
    /// Counts already gathered: a point (a bin's centre, in the axes' values) and how many it stands for.
    Counts(Vec<((f32, f32), u32)>),
}

/// Binned counts, shared by a chart's clones.
type Bins = Arc<BTreeMap<Hex, u32>>;

/// A chart's data and its last binning (kept across clones, so a caller that clones the chart each frame bins once
/// per grid, not per frame).
#[derive(Debug)]
struct Cached {
    data: BinData,
    last: Mutex<Option<([u32; 11], Bins)>>,
}

impl Cached {
    fn new(data: BinData) -> Arc<Cached> {
        Arc::new(Cached {
            data,
            last: Mutex::new(None),
        })
    }
}

impl PartialEq for Cached {
    /// Equal data; the cache is not compared.
    fn eq(&self, other: &Cached) -> bool {
        self.data == other.data
    }
}

/// A hexbin chart.
#[derive(Clone, Debug, PartialEq)]
pub struct HexBin {
    data: Arc<Cached>,
    previous: Option<Arc<Cached>>,
    pub x: Axis,
    pub y: Axis,
    /// A cell's size, px (centre to corner).
    pub cell: f32,
    /// The shade ramp, fewest to most.
    pub ramp: Vec<Rgba>,
    /// The axis words' colour.
    pub words: Rgba,
    sweep: f32,
    settle: f32,
}

/// The default ramp: deep navy, teal, lime, the fox orange (the hex page's).
pub const RAMP: [Rgba; 4] = [rgb(0x14213d), rgb(0x1fa2a8), rgb(0xc6f05a), rgb(0xff7a1a)];

const fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

impl HexBin {
    /// Events at `points` over the axes `x` and `y`, 8 px cells, the default ramp, at rest.
    #[must_use]
    pub fn points(points: Vec<(f32, f32)>, x: Axis, y: Axis) -> HexBin {
        HexBin::new(BinData::Points(points), x, y)
    }

    /// Counts already binned (a point and how many it stands for) over the axes `x` and `y`.
    #[must_use]
    pub fn counts(counts: Vec<((f32, f32), u32)>, x: Axis, y: Axis) -> HexBin {
        HexBin::new(BinData::Counts(counts), x, y)
    }

    fn new(data: BinData, x: Axis, y: Axis) -> HexBin {
        HexBin {
            data: Cached::new(data),
            previous: None,
            x,
            y,
            cell: 8.0,
            ramp: RAMP.to_vec(),
            words: rgb(0x8a97ad),
            sweep: 1.0,
            settle: 1.0,
        }
    }

    /// The same chart with `cell` px cells.
    #[must_use]
    pub fn cell(self, cell: f32) -> HexBin {
        HexBin {
            cell: cell.max(1.0),
            ..self
        }
    }

    /// The same chart shaded along `ramp`.
    #[must_use]
    pub fn ramp(self, ramp: Vec<Rgba>) -> HexBin {
        HexBin { ramp, ..self }
    }

    /// The same chart with its axis words in `color`.
    #[must_use]
    pub fn words(self, color: Rgba) -> HexBin {
        HexBin {
            words: color,
            ..self
        }
    }

    /// The same chart `progress` (0..1) through its sweep-in ([`SWEEP_MS`] long).
    #[must_use]
    pub fn sweep(self, progress: f32) -> HexBin {
        HexBin {
            sweep: unit(progress),
            ..self
        }
    }

    /// The same chart `progress` (0..1) through settling from `previous`'s data ([`SETTLE_MS`] long).
    #[must_use]
    pub fn settle_from(self, previous: &HexBin, progress: f32) -> HexBin {
        HexBin {
            previous: Some(Arc::clone(&previous.data)),
            settle: unit(progress),
            ..self
        }
    }

    /// Whether a frame is still wanted (a sweep or a settle under way).
    #[must_use]
    pub fn moving(&self) -> bool {
        self.sweep < 1.0 || (self.previous.is_some() && self.settle < 1.0)
    }

    /// The plot's box inside a `w` x `h` box (x, y, w, h): margins for the words the axes carry.
    #[must_use]
    pub fn plot(&self, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let left = if self.y.ticks.is_empty() { 2.0 } else { 44.0 };
        let bottom = if self.x.ticks.is_empty() { 2.0 } else { 18.0 };
        // No labels: centre the plot, not just its marks. With labels keep their original margins.
        let (top, right) = if self.x.ticks.is_empty() && self.y.ticks.is_empty() {
            (bottom, left)
        } else {
            (4.0, 4.0)
        };
        (
            left,
            top,
            (w - left - right).max(0.0),
            (h - top - bottom).max(0.0),
        )
    }

    /// The grid in a `w` x `h` box.
    #[must_use]
    pub fn layout(&self, w: f32, h: f32) -> Layout {
        let (x, y, pw, ph) = self.plot(w, h);
        let origin = if self.x.ticks.is_empty() && self.y.ticks.is_empty() {
            (x + pw / 2.0, y + ph / 2.0)
        } else {
            (x, y)
        };
        Layout::new(Orientation::Pointy, self.cell, origin)
    }

    /// What the binning depends on: the box, the cell, the axes and whether they carry words (the margins).
    fn grid_key(&self, w: f32, h: f32) -> [u32; 11] {
        let scale = |a: &Axis| u32::from(a.scale == Scale::Log);
        let words = |a: &Axis| u32::from(a.ticks.is_empty());
        [
            w.to_bits(),
            h.to_bits(),
            self.cell.to_bits(),
            self.x.range.0.to_bits(),
            self.x.range.1.to_bits(),
            self.y.range.0.to_bits(),
            self.y.range.1.to_bits(),
            scale(&self.x),
            scale(&self.y),
            words(&self.x),
            words(&self.y),
        ]
    }

    /// `cached`'s data binned on the grid of a `w` x `h` box, from its cache when the grid is the one it last binned.
    fn binned(&self, cached: &Cached, w: f32, h: f32) -> Bins {
        let key = self.grid_key(w, h);
        let mut last = cached.last.lock().expect("the bin cache lock");
        if let Some((_, bins)) = last.as_ref().filter(|(k, _)| *k == key) {
            return Arc::clone(bins);
        }
        let bins = Arc::new(self.bin(&cached.data, w, h));
        *last = Some((key, Arc::clone(&bins)));
        bins
    }

    /// `data` binned on the grid of a `w` x `h` box: each cell whose centre lies in the plot, and its count.
    fn bin(&self, data: &BinData, w: f32, h: f32) -> BTreeMap<Hex, u32> {
        let (px, py, pw, ph) = self.plot(w, h);
        let layout = self.layout(w, h);
        let at = |(vx, vy): (f32, f32)| -> Option<(f32, f32)> {
            Some((
                px + self.x.share(vx)? * pw,
                py + (1.0 - self.y.share(vy)?) * ph,
            ))
        };
        let mut counts: BTreeMap<Hex, u32> = BTreeMap::new();
        match data {
            BinData::Points(points) => {
                for p in points.iter().filter_map(|p| at(*p)) {
                    *counts.entry(layout.cell_at(p.0, p.1)).or_insert(0) += 1;
                }
            }
            BinData::Counts(counts_in) => {
                for (p, n) in counts_in {
                    if let Some(p) = at(*p) {
                        *counts.entry(layout.cell_at(p.0, p.1)).or_insert(0) += n;
                    }
                }
            }
        }
        counts.retain(|c, _| {
            let (x, y) = layout.center(*c);
            x >= px && x <= px + pw && y >= py && y <= py + ph
        });
        counts
    }

    /// Each binned cell and its shade (0..1) on the grid of a `w` x `h` box, the settle applied.
    #[must_use]
    pub fn shades(&self, w: f32, h: f32) -> Vec<(Hex, f32)> {
        let shade = |bins: &BTreeMap<Hex, u32>| -> BTreeMap<Hex, f32> {
            let most = bins.values().copied().max().unwrap_or(1).max(1) as f32;
            bins.iter()
                .map(|(c, n)| (*c, (*n as f32 / most).sqrt()))
                .collect()
        };
        let now = shade(&self.binned(&self.data, w, h));
        let Some(previous) = self.previous.as_deref().filter(|_| self.settle < 1.0) else {
            return now.into_iter().collect();
        };
        let before = shade(&self.binned(previous, w, h));
        let t = Ease::InOutSine.at(self.settle);
        let cells: BTreeSet<Hex> = now.keys().chain(before.keys()).copied().collect();
        cells
            .into_iter()
            .map(|c| {
                let (a, b) = (
                    before.get(&c).copied().unwrap_or(0.0),
                    now.get(&c).copied().unwrap_or(0.0),
                );
                (c, a + (b - a) * t)
            })
            .filter(|(_, v)| *v > 0.0)
            .collect()
    }

    fn honeycomb(&self, w: f32, h: f32) -> Honeycomb {
        let layout = self.layout(w, h);
        let shades = self.shades(w, h);
        let hexes: Vec<Hex> = shades.iter().map(|(c, _)| *c).collect();
        let delays = reveal::sweep(&hexes, &layout, 0.0);
        let marks = shades
            .iter()
            .zip(delays)
            .map(|((c, v), d)| {
                let grow = Ease::OutCubic.at(cells::stagger(d, self.sweep, 0.75));
                let color = cells::ramp(&self.ramp, *v);
                HexMark {
                    hex: *c,
                    scale: grow,
                    flat: color,
                    level: 0.3 + 0.7 * v,
                    ink: color,
                    glow: ((v - GLOW_FROM) / (1.0 - GLOW_FROM)).clamp(0.0, 1.0),
                }
            })
            .collect();
        let mut comb = Honeycomb::new(layout, marks, self.ramp.first().copied().unwrap_or(RAMP[0]));
        comb.gap = 0.94;
        comb
    }

    /// The axis words as text shapes in the margins.
    fn axis_words(&self, w: f32, h: f32) -> Vec<Figure> {
        let (px, py, pw, ph) = self.plot(w, h);
        let advance = WORDS * vulpine_gpui_components::look::ASCII_ADVANCE;
        let mut out = Vec::new();
        for (v, word) in &self.x.ticks {
            if let Some(s) = self.x.share(*v) {
                let width = word.chars().count() as f32 * advance;
                out.push(Figure::Text {
                    x: (px + s * pw - width / 2.0).clamp(0.0, (w - width).max(0.0)),
                    y: (h - WORDS * 1.4).max(0.0),
                    text: word.clone(),
                    size: WORDS,
                    color: self.words,
                });
            }
        }
        for (v, word) in &self.y.ticks {
            if let Some(s) = self.y.share(*v) {
                let width = word.chars().count() as f32 * advance;
                out.push(Figure::Text {
                    x: (px - 6.0 - width).max(0.0),
                    y: (py + (1.0 - s) * ph - WORDS * 0.7).clamp(0.0, (h - WORDS * 1.4).max(0.0)),
                    text: word.clone(),
                    size: WORDS,
                    color: self.words,
                });
            }
        }
        out
    }
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl HexChart for HexBin {
    fn hex_paint(&self, look: PaintMode, w: f32, h: f32) -> HexPaint {
        if !(w > 0.0 && h > 0.0) {
            return HexPaint::default();
        }
        let mut paint = self.honeycomb(w, h).paint(look, w, h);
        paint.over.extend(self.axis_words(w, h));
        paint
    }
}

impl Chart for HexBin {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        self.hex_paint(look, w, h).into_shapes()
    }
}

#[cfg(test)]
#[path = "hexbin_tests.rs"]
mod tests;
