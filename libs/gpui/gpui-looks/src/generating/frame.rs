//! A card's state and the drawing of one of its frames: the mosaic grid, each cell's two colours, and how far the
//! picture has come through it.
//!
//! [`Card`] is what a host keeps per picture: the preset, a seed, when it was first shown and when the picture
//! arrived (with a small copy of it: the palette read from it and the cell colours of its chunky blocks).
//! [`Card::frame`] draws a frame at a time on the card's clock into a [`Mosaic`]: plain numbers that [`super::view`]
//! paints as quads and [`super::compose`] rasterizes on the CPU (the tests' twin). [`Card::wake`] says when the next
//! frame is wanted, and None once the picture stands.

use vulpine_gpui_motion::cellfx::{self, Corner, Grid, Spread};

use super::field::Ctx;
use super::palette::{downsample, palette_from_image, ChannelOrder, Sampled, GRID};
use super::{Mask, Params, Rgb};
use vulpine_gpui_motion::easing::smoothstep;

/// The edge, in points, at which a preset's cell size gives its canonical cell count (img-fx's REF_DIM): cells keep
/// their size in points, so a larger card gets more of them.
pub const REF_DIM: f32 = 320.0;
/// The mosaic's frame rate while a picture loads (img-fx's cap: its presets drift slowly).
pub const LOADING_FPS: f64 = 10.0;
/// The frame rate while a picture resolves (the drop-out reads as motion, not a slideshow).
pub const RESOLVING_FPS: f64 = 30.0;
/// How long the mosaic takes to wear the arriving picture's colours, seconds.
pub const RECOLOR_SECS: f64 = 0.6;
/// Reduce Motion's plain fade from the still mosaic to the picture, seconds.
pub const FADE_SECS: f64 = 0.3;
/// The drop-out's band: the share of the drop-out's order a cell takes to melt (img-fx's soft band, twice 0.07).
pub const DROP_BAND: f32 = 0.14;
/// The longest edge, in pixels, of the copy of an arriving picture a card keeps for its blocks' colours.
pub const THUMB_EDGE: usize = 160;
/// The most cells a mosaic has along either side: past it a larger card gets larger cells, so a zoomed or full-width
/// picture never grows the quads a frame draws without bound.
pub const MAX_SIDE: usize = 64;
/// How long a card animates while nothing arrives, seconds; then it holds a still (a fetch nobody answers).
pub const LOADING_LIMIT: f64 = 60.0;

/// Where a card is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No picture yet: the mosaic.
    Loading,
    /// The picture came: the mosaic resolves into it.
    Resolving,
    /// The picture alone, at rest.
    Shown,
}

/// One mosaic cell of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// The gap ring's colour and the square's, each already laid over the card's ground (opaque).
    pub gap: Rgb,
    pub inner: Rgb,
    /// The square's inset on each side, a share of the cell (0: the square fills it).
    pub inset: f32,
    /// How much of the cell the arriving picture's layer covers: 0 the mosaic, 1 the picture's layer.
    pub shown: f32,
    /// Of that layer, how much is still the chunky block (1) rather than the picture itself (0).
    pub block: f32,
    /// The block's colour: the picture's mean over the cell.
    pub block_color: Rgb,
}

/// One frame of a card: its grid and cells (row after row, row 0 at the top), or the picture alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Mosaic {
    pub cols: usize,
    pub rows: usize,
    /// The card's size, points.
    pub size: (f32, f32),
    /// The ground under the mosaic.
    pub ground: Rgb,
    /// Empty when [`Mosaic::whole`].
    pub cells: Vec<Cell>,
    /// The picture alone: nothing of the mosaic is left (the host may draw its own picture element).
    pub whole: bool,
}

impl Mosaic {
    /// The edges of the grid's columns and rows in points, snapped to the device pixels of `scale` so neighbours
    /// share an edge exactly (no seam of ground between two cells): `cols + 1` x edges, `rows + 1` y edges.
    pub fn edges(&self, scale: f32) -> (Vec<f32>, Vec<f32>) {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        self.edges_into(scale, &mut xs, &mut ys);
        (xs, ys)
    }

    /// [`Mosaic::edges`] into buffers a painter keeps, so a frame allocates nothing once they have grown.
    pub fn edges_into(&self, scale: f32, xs: &mut Vec<f32>, ys: &mut Vec<f32>) {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let snap = |out: &mut Vec<f32>, of: usize, len: f32| {
            out.clear();
            out.extend(
                (0..=of).map(|i| ((i as f32) * len * scale / of.max(1) as f32).round() / scale),
            );
        };
        snap(xs, self.cols, self.size.0);
        snap(ys, self.rows, self.size.1);
    }

    /// A frame of nothing yet (a card's buffer before its first frame).
    pub fn empty() -> Mosaic {
        Mosaic {
            cols: 0,
            rows: 0,
            size: (0.0, 0.0),
            ground: Rgb::BLACK,
            cells: Vec::new(),
            whole: false,
        }
    }

    /// Cell (`col`, `row`), if it is in the grid.
    pub fn cell(&self, col: usize, row: usize) -> Option<&Cell> {
        if col >= self.cols {
            return None;
        }
        self.cells.get(row * self.cols + col)
    }
}

/// The mosaic's cell counts for a `width` by `height` point card at a preset's cell size (img-fx's gridCounts): at
/// least 2 each way, cells square in points, and at most [`MAX_SIDE`] each way (past it the cells grow instead, both
/// sides by the same factor, so they stay square).
pub fn grid_counts(cell_size: f32, width: f32, height: f32) -> (usize, usize) {
    let base = 6.0 + cell_size * 74.0;
    let raw = |len: f32| {
        let n = (base * len.max(0.0) / REF_DIM).floor();
        if n.is_finite() {
            n.max(0.0)
        } else {
            0.0
        }
    };
    let (w, h) = (raw(width), raw(height));
    let longest = w.max(h);
    let k = if longest > MAX_SIDE as f32 {
        MAX_SIDE as f32 / longest
    } else {
        1.0
    };
    let fit = |n: f32| ((n * k).floor() as usize).clamp(2, MAX_SIDE);
    (fit(w), fit(h))
}

/// img-fx's flicker hash: `fract(sin(i * 127.1 + s * 17.23) * 43758.5453)`, in f64 as its JavaScript has it.
fn flicker_hash(i: usize, step: f64) -> f32 {
    let x = ((i as f64) * 127.1 + step * 17.23).sin() * 43_758.545_3;
    (x - x.floor()) as f32
}

/// The flicker clock at `secs` of a card's life: (this step, the next, the blend between them), wrapped at 1024 as
/// img-fx's.
fn flicker_clock(secs: f64, speed: f32) -> (f64, f64, f32) {
    let t = secs * f64::from(speed.max(2.0)) * 1.6;
    let raw = t.floor();
    let step = raw.rem_euclid(1024.0);
    let fz = (t - raw) as f32;
    (
        step,
        (step + 1.0).rem_euclid(1024.0),
        fz * fz * (3.0 - 2.0 * fz),
    )
}

/// What a card keeps of its picture.
#[derive(Clone, Debug)]
struct Arrived {
    at: f64,
    sampled: Option<Sampled>,
    /// A small RGBA copy (four bytes a pixel), its width and height.
    thumb: Vec<u8>,
    thumb_size: (usize, usize),
    /// The blocks' colours for the last grid asked.
    blocks: Option<(usize, usize, Vec<Rgb>)>,
}

/// One picture's generating card: a host keeps one per picture and asks it for frames.
#[derive(Clone, Debug)]
pub struct Card {
    params: Params,
    seed: u32,
    born: f64,
    reduced: bool,
    recolor: bool,
    loading_limit: f64,
    arrived: Option<Arrived>,
    /// The frame buffer [`Card::frame`] fills and lends out (its cells reused frame after frame).
    out: Mosaic,
}

impl Card {
    /// A card drawing `params`, first shown at `now` (seconds on the host's clock), its noise phase and drop-out
    /// order picked by `seed` (a hash of the picture's key, so two cards loading at once differ).
    pub fn new(params: Params, seed: u32, now: f64) -> Card {
        Card {
            params,
            seed,
            born: now,
            reduced: false,
            recolor: true,
            loading_limit: LOADING_LIMIT,
            arrived: None,
            out: Mosaic::empty(),
        }
    }

    /// How long the mosaic moves while nothing arrives (default [`LOADING_LIMIT`]); then it holds a still.
    pub fn with_loading_limit(mut self, secs: f64) -> Card {
        self.loading_limit = if secs.is_nan() { 0.0 } else { secs.max(0.0) };
        self
    }

    /// Reduce Motion: the mosaic is a still and the picture arrives by a plain fade.
    pub fn reduced(mut self, on: bool) -> Card {
        self.reduced = on;
        self
    }

    /// Whether the mosaic takes the arriving picture's colours (on by default).
    pub fn recolored(mut self, on: bool) -> Card {
        self.recolor = on;
        self
    }

    pub fn set_reduced(&mut self, on: bool) {
        self.reduced = on;
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    /// Whether the picture has arrived.
    pub fn has_arrived(&self) -> bool {
        self.arrived.is_some()
    }

    /// The palette read from the arrived picture, if any.
    pub fn sampled(&self) -> Option<Sampled> {
        self.arrived.as_ref().and_then(|a| a.sampled)
    }

    /// The picture arrived at `now`: `bytes` is `width` by `height`, four bytes a pixel in `order`. The card keeps a
    /// copy at most [`THUMB_EDGE`] pixels on its longer side and reads the palette from it; a second call is ignored.
    /// The copy reads a bounded number of the source's pixels (`palette::MAX_TAPS` squared a copy pixel), so a
    /// 40-megapixel picture costs what a small one does.
    pub fn arrive(
        &mut self,
        now: f64,
        bytes: &[u8],
        width: usize,
        height: usize,
        order: ChannelOrder,
    ) {
        if self.arrived.is_some() {
            return;
        }
        let long = width.max(height).max(1);
        let (tw, th) = if long > THUMB_EDGE {
            (
                (width * THUMB_EDGE / long).max(1),
                (height * THUMB_EDGE / long).max(1),
            )
        } else {
            (width, height)
        };
        let thumb: Vec<u8> = downsample(bytes, width, height, order, tw, th).concat();
        let sampled = if self.recolor && !thumb.is_empty() {
            let grid = downsample(
                &thumb,
                tw,
                th,
                ChannelOrder::Rgba,
                GRID.min(tw),
                GRID.min(th),
            );
            palette_from_image(&grid, &self.params.colors)
        } else {
            None
        };
        self.arrived = Some(Arrived {
            at: now,
            sampled,
            thumb,
            thumb_size: (tw, th),
            blocks: None,
        });
    }

    /// Where the card is at `now`.
    pub fn phase(&self, now: f64) -> Phase {
        match &self.arrived {
            None => Phase::Loading,
            // a nanosecond's slack: a clock in f64 seconds lands a hair short of a round duration
            Some(a) if now - a.at < self.settle_secs() - 1e-9 => Phase::Resolving,
            Some(_) => Phase::Shown,
        }
    }

    /// Whether the picture stands alone at `now`.
    pub fn resolved(&self, now: f64) -> bool {
        self.phase(now) == Phase::Shown
    }

    fn settle_secs(&self) -> f64 {
        if self.reduced {
            FADE_SECS
        } else {
            f64::from(self.params.settle_secs())
        }
    }

    /// Seconds from `now` until the card wants its next frame, or None: at rest (the picture stands, or a still
    /// mosaic under Reduce Motion). A loading card wants 10 frames a second, a resolving one 30.
    pub fn wake(&self, now: f64) -> Option<f64> {
        match self.phase(now) {
            Phase::Shown => None,
            Phase::Loading if self.reduced => None,
            // a fetch nobody answers: a minute of mosaic, then a still
            Phase::Loading if now - self.born >= self.loading_limit => None,
            // a tenth of a second from any frame: cards loading side by side share one redraw a window
            Phase::Loading => Some(1.0 / LOADING_FPS),
            Phase::Resolving => Some(1.0 / RESOLVING_FPS),
        }
    }

    /// The field's clock at `now`: the card's age times the preset's speed (held still under Reduce Motion, and
    /// held at the 10-a-second tick while loading, so a frame drawn between two ticks is the same frame), with a
    /// phase from the seed.
    fn field_time(&self, now: f64) -> f32 {
        let phase = f64::from(self.seed % 997) * 0.731;
        let age = if self.reduced {
            0.0
        } else if self.arrived.is_none() {
            ((now - self.born).clamp(0.0, self.loading_limit) * LOADING_FPS).floor() / LOADING_FPS
        } else {
            (now - self.born).max(0.0)
        };
        ((age + phase) * f64::from(self.params.speed)) as f32
    }

    /// The preset with its palette and ground moved toward the picture's at `now`.
    fn frame_params(&self, now: f64) -> Params {
        let mut p = self.params.clone();
        if let Some(Arrived {
            at,
            sampled: Some(s),
            ..
        }) = &self.arrived
        {
            let k = if self.reduced {
                0.0
            } else {
                super::Ease::OutCubic.at(((now - at) / RECOLOR_SECS) as f32)
            };
            for n in 0..7 {
                p.colors[n] = p.colors[n].mix(s.colors[n], k);
            }
            p.card_bg = p.card_bg.mix(s.card_bg, k);
        }
        p
    }

    /// Fills the blocks' colours for a `cols` by `rows` grid (the arrived picture's mean over each cell), unless they
    /// are already the ones for that grid.
    fn ensure_blocks(&mut self, cols: usize, rows: usize) {
        let Some(a) = self.arrived.as_mut() else {
            return;
        };
        if a.blocks
            .as_ref()
            .is_some_and(|(c, r, _)| *c == cols && *r == rows)
        {
            return;
        }
        let (tw, th) = a.thumb_size;
        let blocks: Vec<Rgb> = downsample(&a.thumb, tw, th, ChannelOrder::Rgba, cols, rows)
            .into_iter()
            .map(|p| Rgb::from_u8([p[0], p[1], p[2]]))
            .collect();
        a.blocks = Some((cols, rows, blocks));
    }

    /// The card's frame at `now`, `width` by `height` points, in the card's own buffer: after the first frames have
    /// grown it, a frame allocates nothing.
    pub fn frame(&mut self, now: f64, width: f32, height: f32) -> &Mosaic {
        let p = self.frame_params(now);
        let (cols, rows) = grid_counts(p.cell_size, width, height);
        let since = self.arrived.as_ref().map(|a| (now - a.at).max(0.0));
        let whole = since.is_some() && self.resolved(now);
        if since.is_some() && !whole {
            self.ensure_blocks(cols, rows);
        }
        let t = self.field_time(now);
        let (reduced, seed, born) = (self.reduced, self.seed, self.born);
        let blocks: &[Rgb] = match &self.arrived {
            Some(Arrived {
                blocks: Some((_, _, blocks)),
                ..
            }) => blocks,
            _ => &[],
        };
        let frame = &mut self.out;
        frame.cols = cols;
        frame.rows = rows;
        frame.size = (width.max(0.0), height.max(0.0));
        frame.ground = p.card_bg;
        frame.whole = whole;
        frame.cells.clear();
        if whole {
            return &self.out;
        }
        let aspect = if height > 0.0 { width / height } else { 1.0 };
        let ctx = Ctx {
            p: &p,
            grid: (cols as f32, rows as f32),
        };
        // the reveal's progress: the mask's and the drop-out's (0 while loading)
        let (eased, drop_t) = match since {
            Some(s) if reduced => (((s / FADE_SECS) as f32).clamp(0.0, 1.0), 1.0),
            Some(s) => (
                p.reveal_ease.at(s as f32 / p.reveal_secs.max(0.05)),
                p.drop_ease.at(s as f32 / p.drop_secs.max(0.05)),
            ),
            None => (0.0, 0.0),
        };
        let grid = Grid::square(
            cols.min(u16::MAX as usize) as u16,
            rows.min(u16::MAX as usize) as u16,
        );
        let flicker = (p.flicker > 0.003 && !reduced).then(|| {
            let age = (now - born).max(0.0);
            flicker_clock(age, p.speed)
        });
        let target = match p.mask {
            Mask::FieldColor(n) => Some(p.colors[n.min(4)]),
            Mask::Sweep => None,
        };
        frame.cells.reserve(cols * rows);
        for row in 0..rows {
            for col in 0..cols {
                let i = row * cols + col;
                let uv = (
                    (col as f32 + 0.5) / cols as f32,
                    1.0 - (row as f32 + 0.5) / rows as f32,
                );
                let base = ctx.effect_color(uv, aspect, t);
                let hl = ctx.cell_highlight(uv, aspect, t);
                let center = (uv.0 * width, (1.0 - uv.1) * height);
                let mut cell = shade(&p, base, hl, center, (width, height));
                if since.is_some() {
                    let fade = if reduced { 0.0 } else { eased };
                    cell.gap = cell.gap.mix(p.card_bg, fade);
                    cell.inner = cell.inner.mix(p.card_bg, fade);
                    cell.shown = if reduced {
                        eased
                    } else {
                        let mut m = match target {
                            Some(target) => {
                                // img-fx samples the raw field (its colour to the 1.3 power, vignetted)
                                let raw = Rgb::new(
                                    base.r.max(0.0).powf(1.3),
                                    base.g.max(0.0).powf(1.3),
                                    base.b.max(0.0).powf(1.3),
                                ) * vignette(&p, center, (width, height));
                                let d = raw - target;
                                let near = (-8.0 * d.dot(d)).exp();
                                cellfx::alpha(1.0 - near, eased, p.mask_softness)
                            }
                            None => cellfx::cell_alpha(
                                &Spread::Diagonal {
                                    from: Corner::TopLeft,
                                    band: 1.0,
                                },
                                eased,
                                grid,
                                col as u16,
                                row as u16,
                            ),
                        };
                        if let Some((s0, s1, fz)) = flicker
                            && eased < 1.0
                        {
                            let edge = 4.0 * m * (1.0 - m);
                            let rnd = flicker_hash(i, s0) * (1.0 - fz) + flicker_hash(i, s1) * fz;
                            m = (m + (rnd - 0.5) * p.flicker * 1.6 * edge).clamp(0.0, 1.0);
                        }
                        m
                    };
                    cell.block = if reduced {
                        0.0
                    } else {
                        let place = cellfx::place(
                            &Spread::Shuffle {
                                seed,
                                band: DROP_BAND,
                            },
                            grid,
                            col as u16,
                            row as u16,
                        );
                        let mut b = 1.0 - cellfx::alpha(place, drop_t, DROP_BAND);
                        if let Some((s0, s1, fz)) = flicker
                            && drop_t < 1.0
                        {
                            let prox = 1.0 - (drop_t - place).abs() * 6.25;
                            if prox > 0.0 {
                                let rnd =
                                    flicker_hash(i, s0) * (1.0 - fz) + flicker_hash(i, s1) * fz;
                                b = (b + (rnd - 0.5) * p.flicker * 1.6 * prox).clamp(0.0, 1.0);
                            }
                        }
                        b
                    };
                    cell.block_color = blocks.get(i).copied().unwrap_or(cell.inner);
                }
                frame.cells.push(cell);
            }
        }
        &self.out
    }
}

/// The vignette's multiplier at `center` (points) of a `size` card (img-fx's, by the distance to the nearest edge).
fn vignette(p: &Params, center: (f32, f32), size: (f32, f32)) -> f32 {
    let edge = center
        .0
        .min(size.0 - center.0)
        .min(center.1)
        .min(size.1 - center.1)
        .max(0.0);
    let range = 40.0 * (1.0 + p.vignette * 3.0);
    let vig = smoothstep(0.0, 1.0, (edge * edge) / (range * range));
    1.0 + (vig - 1.0) * (p.vignette * p.vig_opacity)
}

/// img-fx's per-pixel stage, once per cell (pixel mode): the vignette, the colour's alpha, the gap and the square,
/// the highlight and the edge fade, as two opaque colours over the ground.
fn shade(p: &Params, base: Rgb, hl_factor: f32, center: (f32, f32), size: (f32, f32)) -> Cell {
    let mut col = base * vignette(p, center, size);
    let a5 = &p.alphas[..5];
    let mut color_alpha = a5.iter().sum::<f32>() / 5.0;
    if color_alpha < 0.999 {
        let prox: [f32; 5] = std::array::from_fn(|n| {
            let d = col - p.colors[n];
            (-8.0 * d.dot(d)).exp()
        });
        let total: f32 = prox.iter().sum::<f32>() + 0.0001;
        color_alpha = prox.iter().zip(a5).map(|(w, a)| w * a).sum::<f32>() / total;
    }
    let boost = 1.0 + smoothstep(0.2, 0.8, hl_factor) * p.hl_scale * 1.2;
    let gap_w = p.gap * 0.35 / boost;
    let inset = if gap_w > 0.003 { gap_w } else { 0.0 };
    if p.highlight > 0.01 {
        let hl = hl_factor * p.highlight;
        col = col * (1.0 + hl * 2.5) + Rgb::new(1.0, 1.0, 1.0) * (hl * hl * 0.3);
    }
    let edge = center
        .0
        .min(size.0 - center.0)
        .min(center.1)
        .min(size.1 - center.1)
        .max(0.0);
    let mut mask = 1.0;
    if p.edge_fade > 0.5 && p.fade_str > 0.005 {
        let ef = smoothstep(0.0, p.edge_fade, edge);
        mask *= 1.0 + (ef - 1.0) * p.fade_str;
    }
    let gate = smoothstep(0.0, 0.33, (base.luma() - p.card_bg.luma()).abs());
    let a_gap = color_alpha * p.fill_opacity * gate * p.shader_opacity;
    let a_in = color_alpha
        * (p.fill_opacity + (p.dot_opacity - p.fill_opacity) * mask)
        * gate
        * p.shader_opacity;
    let col = col.clamped();
    Cell {
        gap: p.card_bg.mix(col, a_gap.clamp(0.0, 1.0)),
        inner: p.card_bg.mix(col, a_in.clamp(0.0, 1.0)),
        inset,
        shown: 0.0,
        block: 0.0,
        block_color: Rgb::BLACK,
    }
}

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;
