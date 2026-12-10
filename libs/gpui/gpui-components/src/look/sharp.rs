//! The four signature looks' painters, each with its parameters as one small typed block with tuned defaults
//! ([`DitherTune`], [`CrtTune`], [`DotTune`], [`AsciiTune`]). Pure geometry, like the rest of [`super`]: px in a
//! chart's box in, [`Figure`]s out; [`super::paint`] locks them to the device pixel grid.
//!
//! - **Dither**: three levels (empty, the ink at a middle alpha, the ink), not two, against a void-and-cluster blue
//!   noise threshold (grain, no Bayer crosshatch), the threshold anchored to the cell grid so a still chart never
//!   crawls; the area's edge drawn as solid cells joined column to column (a 1-bit line, not an antialiased stroke over
//!   pixels); a coverage floor so a thin end has no lone crumbs. The threshold is a choice among
//!   `vulpine_gpui_looks::dither_family`'s techniques ([`DITHER_PATTERNS`]: blue noise, Bayer 2/4/8, the 45° halftone,
//!   Atkinson), the window's pick held per thread ([`set_dither_pattern`], read by [`DitherTune::chosen`]).
//! - **CRT**: the beam, after Timothy Lottes' public-domain scan-line shader (a scan line's height follows its
//!   brightness): a lit rectangle becomes beam rows whose height grows with the ink's luminance, under a soft halation;
//!   lines and dots keep a crisp core under a graded three-step halo; a faint phosphor raster on the empty glass in
//!   place of dark scanlines laid over everything; an aperture-grille mask as a choice.
//! - **Dot matrix**: round LEDs on a pitch the paint locks to whole device pixels, the lit body ramping up toward the
//!   value, the top LED full with a bloom, unlit LEDs dim but present.
//! - **ASCII**: a cell grid of whole pixels (8 x 16 px: 16 x 32 device px at 2x, so every glyph lands on the same
//!   pixel phase); a curve's edge in shape-matched glyphs (`_ - ¯` by where the value sits in its cell, `/ \ |` by
//!   slope), the area under it in a perceptual density ramp; block elements drawn as exact rectangles the way terminal
//!   emulators draw them (kitty's, WezTerm's and Ghostty's built-in box drawing), so they tile with no gaps; a colour
//!   per cell band.

use gpui::Rgba;

use std::cell::Cell;

use vulpine_gpui_looks::color::Oklab;
use vulpine_gpui_looks::dither_family;
use vulpine_gpui_looks::dither_family::Technique;

use super::{with_alpha, Cells, Figure};

/// A value as a share, 0..1 (0 when not a number).
pub(crate) fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The ink's luminance as a share of white, perceptual (sRGB decoded to linear light, Rec. 709 weights, encoded
/// back), times its alpha: how bright a phosphor or an LED in this colour reads.
pub fn brightness(color: Rgba) -> f32 {
    let lin = |c: f32| unit(c).powf(2.2);
    let y = 0.2126 * lin(color.r) + 0.7152 * lin(color.g) + 0.0722 * lin(color.b);
    y.powf(1.0 / 2.2) * unit(color.a)
}

// ------------------------------------------------------------------------------------------------ dither

/// The dither look's tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DitherTune {
    /// The cell, px (6 device px at 2x).
    pub cell: f32,
    /// The dark seam between lit cells, px (one device px at 2x).
    pub gap: f32,
    /// The threshold map (`vulpine_gpui_looks::dither_family`'s technique); blue noise by default. Atkinson diffuses over an
    /// area's or a bar's cells ([`dither_area`], [`dither_column_tuned`]); a cell placed on its own takes blue noise.
    pub pattern: Technique,
    /// The middle level's alpha (as a share of the ink's).
    pub mid: f32,
    /// A coverage under this lights nothing.
    pub floor: f32,
    /// How an area's coverage falls with depth below its edge: `peak * (1 - depth)^falloff`.
    pub falloff: f32,
    /// The area's coverage just under its edge: under 0.5 the body is a dim grain at the middle level, so the solid
    /// edge reads as the line.
    pub peak: f32,
}

impl DitherTune {
    pub const DEFAULT: DitherTune = DitherTune {
        cell: 3.0,
        gap: 0.5,
        pattern: Technique::BlueNoise,
        mid: 0.42,
        floor: 0.06,
        falloff: 1.35,
        peak: 0.55,
    };

    /// The default tuning in the pattern the window picked ([`set_dither_pattern`]; blue noise unless it picked one).
    /// Atkinson only inside [`still`] (a chart whose numbers do not move); elsewhere it reads as blue noise, so a live
    /// chart's grain never reshuffles at each reading.
    ///
    /// The pick is per thread, not per window: each window publishes its own pick before it draws (the Gateway app's
    /// shell does, in `looks::publish`), and a window that publishes none draws in the last pick made on its thread.
    pub fn chosen() -> DitherTune {
        let pattern = match dither_pattern_now() {
            Technique::Atkinson if !STILL.with(Cell::get) => Technique::BlueNoise,
            pattern => pattern,
        };
        DitherTune {
            pattern,
            ..DitherTune::DEFAULT
        }
    }
}

thread_local! {
    /// Whether the chart drawing now is still ([`still`]).
    static STILL: Cell<bool> = const { Cell::new(false) };
}

/// Runs `draw` as a still chart's: [`DitherTune::chosen`] keeps Atkinson inside it (`vulpine_gpui_charts::chart::Still`).
pub fn still<R>(draw: impl FnOnce() -> R) -> R {
    let was = STILL.with(|s| s.replace(true));
    let out = draw();
    STILL.with(|s| s.set(was));
    out
}

/// The dither look's patterns a window offers, in the order a picker shows them, blue noise (the look's own) first.
pub const DITHER_PATTERNS: [Technique; 6] = [
    Technique::BlueNoise,
    Technique::Bayer2,
    Technique::Bayer4,
    Technique::Bayer8,
    Technique::Halftone,
    Technique::Atkinson,
];

/// A pattern's plain name (a picker's word; `Technique::word` is a sheet's caption).
pub fn dither_pattern_word(pattern: Technique) -> &'static str {
    match pattern {
        Technique::Source => "None",
        Technique::Bayer2 => "Bayer 2",
        Technique::Bayer4 => "Bayer 4",
        Technique::Bayer8 => "Bayer 8",
        Technique::BlueNoise => "Blue noise",
        Technique::Halftone => "Halftone",
        Technique::Atkinson => "Atkinson",
    }
}

/// The offered pattern a key names (`Technique::id`), or none.
pub fn dither_pattern(key: &str) -> Option<Technique> {
    Technique::parse(key).filter(|t| DITHER_PATTERNS.contains(t))
}

thread_local! {
    /// The window's picked pattern (GPUI draws on one thread), read by every chart's dither through
    /// [`DitherTune::chosen`].
    static PATTERN: Cell<Technique> = const { Cell::new(Technique::BlueNoise) };
}

/// Makes `pattern` the dither look's threshold for every chart drawn on this thread after it (a window calls it
/// before it draws, as it does `crate::theme::set_active`). A pattern a window does not offer reads as blue noise.
pub fn set_dither_pattern(pattern: Technique) {
    let pattern = if DITHER_PATTERNS.contains(&pattern) {
        pattern
    } else {
        Technique::BlueNoise
    };
    PATTERN.with(|p| p.set(pattern));
}

/// The pattern the window picked (blue noise until one is).
pub fn dither_pattern_now() -> Technique {
    PATTERN.with(Cell::get)
}

/// Cell (`gx`, `gy`)'s threshold (0..1): the pattern's, or blue noise's for a technique with none of its own (the
/// source; Atkinson, whose cells are placed by [`atkinson_levels`]).
fn threshold(pattern: Technique, gx: u32, gy: u32) -> f32 {
    pattern
        .threshold(gx, gy)
        .or_else(|| Technique::BlueNoise.threshold(gx, gy))
        .unwrap_or(0.5)
}

/// The level of cell (`gx`, `gy`) at `coverage` (0..1): 0 empty, 1 the middle alpha, 2 the ink. A three-level
/// ordered dither: coverage 0.5 is every cell at the middle level, 1 every cell full; the threshold is the cell's, so
/// the same chart lights the same cells every frame.
pub fn dither_level(tune: &DitherTune, coverage: f32, gx: u32, gy: u32) -> u8 {
    let c = unit(coverage);
    if c < tune.floor {
        return 0;
    }
    let v = c * 2.0;
    let base = v.floor().min(2.0);
    let up = v - base > threshold(tune.pattern, gx, gy);
    (base as u8 + u8::from(up)).min(2)
}

/// The cell (`gx`, `gy`) at `level` in `color`, or nothing at level 0, on a grid from the box's top-left corner.
pub fn dither_cell(tune: &DitherTune, gx: u32, gy: u32, level: u8, color: Rgba) -> Option<Figure> {
    dither_cell_at(
        tune,
        (gx as f32 * tune.cell, gy as f32 * tune.cell),
        level,
        color,
    )
}

/// A cell with its top-left corner at (`x`, `y`) at `level` in `color`, or nothing at level 0 (for a grid that does not
/// start at the box's corner, [`Cells`] and [`super::ring_band`]).
pub fn dither_cell_at(
    tune: &DitherTune,
    (x, y): (f32, f32),
    level: u8,
    color: Rgba,
) -> Option<Figure> {
    let a = match level {
        0 => return None,
        1 => color.a * tune.mid,
        _ => color.a,
    };
    Some(Figure::Rect {
        x,
        y,
        w: tune.cell - tune.gap,
        h: tune.cell - tune.gap,
        color: with_alpha(color, a),
        radius: 0.0,
    })
}

/// The rows a box of height `bottom` holds whole cells for (rows `0..n`).
fn dither_rows(tune: &DitherTune, bottom: f32) -> u32 {
    ((bottom + 0.01) / tune.cell).floor().max(0.0) as u32
}

/// A body cell's coverage at row `gy`: from the tune's peak under `top` to nothing at `bottom`.
fn body_coverage(tune: &DitherTune, gy: u32, top: f32, bottom: f32) -> f32 {
    let span = (bottom - top).max(1.0);
    let depth = ((gy as f32 + 0.5) * tune.cell - top) / span;
    tune.peak * (1.0 - unit(depth)).powf(tune.falloff)
}

/// One column of an area: its grid column, its edge rows (solid) and the line's y over it.
#[derive(Clone, Copy)]
struct Column {
    gx: u32,
    edge: (u32, u32),
    top: f32,
}

/// One column `gx` of a dithered area: its edge cells `edge.0..=edge.1` solid, the cells below them dithered at a
/// coverage that falls from the tune's peak under `top` to nothing at `bottom`.
fn dither_body(tune: &DitherTune, col: Column, bottom: f32, color: Rgba, out: &mut Vec<Figure>) {
    let rows = dither_rows(tune, bottom);
    for gy in col.edge.0..=col.edge.1.min(rows.saturating_sub(1)) {
        out.extend(dither_cell(tune, col.gx, gy, 2, color));
    }
    for gy in col.edge.1 + 1..rows {
        let coverage = body_coverage(tune, gy, col.top, bottom);
        let level = dither_level(tune, coverage, col.gx, gy);
        out.extend(dither_cell(tune, col.gx, gy, level, color));
    }
}

/// Atkinson's three levels for `cols` grid columns of `rows` cells (row after row), from
/// `vulpine_gpui_looks::dither_family::atkinson` (the one rule set: the sheet's CPU twin): each cell's coverage is a
/// lightness, the levels a three-entry palette (empty, the middle, the ink). A column's edge is solid and the cells
/// above it empty whatever error reached them, and a cell under the coverage floor stays empty (no lone crumbs).
/// Deterministic: the same numbers draw the same cells, so a still chart never crawls.
fn atkinson_levels(
    tune: &DitherTune,
    columns: &[Option<Column>],
    rows: u32,
    bottom: f32,
) -> Vec<u8> {
    let (w, h) = (columns.len(), rows as usize);
    let lab = |l: f32| Oklab { l, a: 0.0, b: 0.0 };
    let palette = [lab(0.0), lab(0.5), lab(1.0)];
    let mut cells = vec![lab(0.0); w * h];
    let mut fixed = vec![Some(0u8); w * h];
    for (i, col) in columns.iter().enumerate() {
        let Some(col) = col else { continue };
        for gy in 0..rows {
            let at = gy as usize * w + i;
            if gy < col.edge.0 {
                continue;
            }
            if gy <= col.edge.1 {
                cells[at] = lab(1.0);
                fixed[at] = Some(2);
                continue;
            }
            let c = unit(body_coverage(tune, gy, col.top, bottom));
            if c >= tune.floor {
                cells[at] = lab(c);
                fixed[at] = None;
            }
        }
    }
    // The solid edge, the empty ground and the cells under the floor neither hand nor carry error.
    let picked = dither_family::atkinson_where(&cells, w, h, &palette, |i| fixed[i].is_none());
    fixed
        .iter()
        .zip(picked)
        .map(|(f, p)| f.unwrap_or(p.min(2) as u8))
        .collect()
}

/// The cells of an area's columns: by the tune's ordered threshold, or (Atkinson) diffused over all of them at once.
fn dither_columns(
    tune: &DitherTune,
    columns: &[Option<Column>],
    bottom: f32,
    color: Rgba,
    out: &mut Vec<Figure>,
) {
    if tune.pattern != Technique::Atkinson {
        for col in columns.iter().flatten() {
            dither_body(tune, *col, bottom, color, out);
        }
        return;
    }
    let rows = dither_rows(tune, bottom);
    let levels = atkinson_levels(tune, columns, rows, bottom);
    let w = columns.len();
    for (i, col) in columns.iter().enumerate() {
        let Some(col) = col else { continue };
        for gy in 0..rows {
            let level = levels[gy as usize * w + i];
            out.extend(dither_cell(tune, col.gx, gy, level, color));
        }
    }
}

/// The row of the cell holding `y`, within a box of `rows` rows.
fn dither_row(tune: &DitherTune, y: f32, rows: u32) -> u32 {
    ((y / tune.cell).floor().max(0.0) as u32).min(rows.saturating_sub(1))
}

/// A dithered area under a line: `tops[i]` is the line's y over grid column `i` (px from the box's top); each column's
/// edge is solid and joined to its neighbours' (a stepped 1-bit line with no breaks), the body under it dithered.
pub fn dither_area(tune: &DitherTune, tops: &[f32], bottom: f32, color: Rgba) -> Vec<Figure> {
    let rows = dither_rows(tune, bottom);
    let mut out = Vec::new();
    if rows == 0 {
        return out;
    }
    let row = |y: f32| dither_row(tune, y, rows);
    let mut columns = Vec::with_capacity(tops.len());
    for (i, top) in tops.iter().enumerate() {
        if !top.is_finite() {
            columns.push(None);
            continue;
        }
        let here = row(*top);
        // Join to each neighbour: this column takes the half of the step between its edge and the neighbour's that is
        // nearer its own, so a steep line has no breaks.
        let mut edge = (here, here);
        for n in [i.checked_sub(1), Some(i + 1)].into_iter().flatten() {
            if let Some(t) = tops.get(n).filter(|t| t.is_finite()) {
                let there = row(*t);
                if there > here + 1 {
                    edge.1 = edge.1.max((here + there) / 2);
                } else if there + 1 < here {
                    edge.0 = edge.0.min((here + there).div_ceil(2));
                }
            }
        }
        columns.push(Some(Column {
            gx: i as u32,
            edge,
            top: *top,
        }));
    }
    dither_columns(tune, &columns, bottom, color, &mut out);
    out
}

/// Neighbouring dithered columns, each `(gx, top)` down to `bottom` with its edge cell solid, as one grid: under
/// Atkinson the columns diffuse together (one column at a time drew every column of a bar alike).
pub fn dither_columns_tuned(
    tune: &DitherTune,
    columns: &[(u32, f32)],
    bottom: f32,
    color: Rgba,
) -> Vec<Figure> {
    let rows = dither_rows(tune, bottom);
    let mut out = Vec::new();
    if rows == 0 || !bottom.is_finite() {
        return out;
    }
    let cols: Vec<Option<Column>> = columns
        .iter()
        .map(|(gx, top)| {
            (top.is_finite() && bottom > *top).then(|| {
                let here = dither_row(tune, *top, rows);
                Column {
                    gx: *gx,
                    edge: (here, here),
                    top: *top,
                }
            })
        })
        .collect();
    dither_columns(tune, &cols, bottom, color, &mut out);
    out
}

/// One dithered column `gx` from its edge at `top` down to `bottom`, the edge cell solid (bars, one column at a time).
pub fn dither_column_tuned(
    tune: &DitherTune,
    gx: u32,
    top: f32,
    bottom: f32,
    color: Rgba,
) -> Vec<Figure> {
    let rows = dither_rows(tune, bottom);
    let mut out = Vec::new();
    if rows == 0 || !(top.is_finite() && bottom.is_finite()) || bottom <= top {
        return out;
    }
    let here = dither_row(tune, top, rows);
    let col = Column {
        gx,
        edge: (here, here),
        top,
    };
    dither_columns(tune, &[Some(col)], bottom, color, &mut out);
    out
}

/// A curve's dithered area in a `w` x `h` box, its edge a joined 1-bit line: `level(t)` is the curve's share (0 the
/// bottom, 1 the top) at fraction `t` across the box, sampled at each cell column's centre. The cells are centred
/// across the box and stand on its bottom ([`Cells::floor`]); they used to start at the box's top-left corner, so the
/// area stopped short of the right edge and floated above the baseline by the remainder.
pub fn dither_curve(
    tune: &DitherTune,
    w: f32,
    h: f32,
    level: impl Fn(f32) -> f32,
    color: Rgba,
) -> Vec<Figure> {
    let cells = Cells::square_floor(tune.cell, w, h);
    let tops: Vec<f32> = (0..cells.cols)
        .map(|c| (h * (1.0 - unit(level(cells.t(c)))) - cells.y0).max(0.0))
        .collect();
    cells.place(dither_area(tune, &tops, cells.size().1, color))
}

#[cfg(test)]
#[path = "sharp_tests.rs"]
mod dither_pattern_tests;

// ------------------------------------------------------------------------------------------------ CRT

/// The CRT's shadow mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mask {
    /// No mask: the beam rows alone.
    #[default]
    Off,
    /// An aperture grille: each beam row cut by thin dark wires every [`CrtTune::mask_pitch`].
    Grille,
}

/// The CRT look's tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrtTune {
    /// The scan line pitch, px (6 device px at 2x).
    pub pitch: f32,
    /// A beam row's height as a share of the pitch, at no brightness and at full brightness (the beam widens with the
    /// ink's luminance, as a real beam's spot does).
    pub beam: (f32, f32),
    /// The halo under a line: (px added to the line's width, alpha as a share of the ink's), widest first. Added,
    /// not multiplied, so a thick ring's glow stays as soft as a thin line's.
    pub halo: [(f32, f32); 3],
    /// The glow around a lit rectangle, px, and its alpha at full brightness.
    pub halation: (f32, f32),
    /// The faint phosphor raster on the empty glass: one device px of the ink at this alpha per scan line.
    pub raster: f32,
    pub mask: Mask,
    /// The grille's wire pitch, px.
    pub mask_pitch: f32,
}

impl CrtTune {
    pub const DEFAULT: CrtTune = CrtTune {
        pitch: 3.0,
        beam: (0.42, 0.86),
        halo: [(9.0, 0.05), (5.0, 0.09), (2.2, 0.2)],
        halation: (1.5, 0.12),
        raster: 0.05,
        mask: Mask::Off,
        mask_pitch: 1.5,
    };
}

/// The beam rows of a lit rectangle (x, y, w, h) in `color` on the box's scan lines.
fn beam_rows(
    tune: &CrtTune,
    (x, y, w, h): (f32, f32, f32, f32),
    color: Rgba,
    out: &mut Vec<Figure>,
) {
    let b = brightness(color);
    let (lo, hi) = tune.beam;
    let beam = tune.pitch * (lo + (hi - lo) * b);
    let first = (y / tune.pitch).floor() as i64;
    let last = ((y + h) / tune.pitch).ceil() as i64;
    for k in first..last {
        let centre = (k as f32 + 0.5) * tune.pitch;
        let top = (centre - beam / 2.0).max(y);
        let bottom = (centre + beam / 2.0).min(y + h);
        if bottom - top < 0.25 {
            continue;
        }
        match tune.mask {
            Mask::Off => out.push(Figure::Rect {
                x,
                y: top,
                w,
                h: bottom - top,
                color,
                radius: 0.0,
            }),
            Mask::Grille => {
                let mut sx = x;
                while sx < x + w {
                    let sw = (tune.mask_pitch - 0.5).min(x + w - sx);
                    out.push(Figure::Rect {
                        x: sx,
                        y: top,
                        w: sw,
                        h: bottom - top,
                        color,
                        radius: 0.0,
                    });
                    sx += tune.mask_pitch;
                }
            }
        }
    }
}

/// The CRT look over `shapes` in a `w` x `h` box: the raster on the empty glass first, then each shape as a beam:
/// lines and dots under a graded halo with their core kept crisp, rectangles as beam rows under a halation; a dashed
/// guide, an area and text pass through.
pub fn crt_tuned(tune: &CrtTune, shapes: Vec<Figure>, w: f32, h: f32) -> Vec<Figure> {
    let mut out = Vec::with_capacity(shapes.len() * 4 + (h / tune.pitch) as usize);
    let ink = shapes.iter().find_map(|s| match s {
        Figure::Line {
            color,
            dashed: false,
            ..
        }
        | Figure::Rect { color, .. }
        | Figure::Dot { color, .. } => Some(*color),
        _ => None,
    });
    if let Some(ink) = ink.filter(|_| tune.raster > 0.0) {
        let mut k = 0.0;
        while (k + 0.5) * tune.pitch < h {
            out.push(Figure::Rect {
                x: 0.0,
                y: (k + 0.5) * tune.pitch - 0.25,
                w,
                h: 0.5,
                color: with_alpha(ink, tune.raster),
                radius: 0.0,
            });
            k += 1.0;
        }
    }
    for shape in shapes {
        match shape {
            Figure::Line {
                ref points,
                width,
                color,
                dashed: false,
            } => {
                for (grow, alpha) in tune.halo {
                    out.push(Figure::Line {
                        points: points.clone(),
                        width: width + grow,
                        color: with_alpha(color, color.a * alpha),
                        dashed: false,
                    });
                }
                out.push(shape);
            }
            Figure::Dot { x, y, r, color } => {
                for (grow, alpha) in [(4.5, 0.06), (2.0, 0.16)] {
                    out.push(Figure::Dot {
                        x,
                        y,
                        r: r + grow,
                        color: with_alpha(color, color.a * alpha),
                    });
                }
                out.push(shape);
            }
            Figure::Rect {
                x,
                y,
                w: rw,
                h: rh,
                color,
                ..
            } => {
                let (grow, alpha) = tune.halation;
                let b = brightness(color);
                if b > 0.05 {
                    let (x0, y0) = ((x - grow).max(0.0), (y - grow).max(0.0));
                    out.push(Figure::Rect {
                        x: x0,
                        y: y0,
                        w: (x + rw + grow).min(w) - x0,
                        h: (y + rh + grow).min(h) - y0,
                        color: with_alpha(color, alpha * b),
                        radius: grow,
                    });
                }
                beam_rows(tune, (x, y, rw, rh), color, &mut out);
            }
            other => out.push(other),
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ dot matrix

/// The dot-matrix look's tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DotTune {
    /// The LED pitch, px (10 device px at 2x).
    pub pitch: f32,
    /// An LED's radius, px (a 7 device px LED at 2x, 3 px of dark between).
    pub radius: f32,
    /// An unlit LED's alpha.
    pub off: f32,
    /// A lit LED's alpha at the bottom of its column and just under its top.
    pub body: (f32, f32),
    /// The top LED's bloom: its radius as a multiple of the LED's, and its alpha.
    pub bloom: (f32, f32),
}

impl DotTune {
    pub const DEFAULT: DotTune = DotTune {
        pitch: 5.0,
        radius: 1.75,
        off: 0.1,
        body: (0.3, 0.7),
        bloom: (2.1, 0.18),
    };
}

/// An LED at (`x`, `y`) lit at `alpha` (of `color`'s), with a bloom under it when `bloom`, pushed onto `out` (no
/// allocation per LED: a dot-matrix chart paints thousands of them).
pub fn led(
    tune: &DotTune,
    (x, y): (f32, f32),
    color: Rgba,
    alpha: f32,
    bloom: bool,
    out: &mut Vec<Figure>,
) {
    if bloom {
        out.push(Figure::Dot {
            x,
            y,
            r: tune.radius * tune.bloom.0,
            color: with_alpha(color, color.a * tune.bloom.1),
        });
    }
    out.push(Figure::Dot {
        x,
        y,
        r: tune.radius,
        color: with_alpha(color, color.a * alpha),
    });
}

/// A column of `rows` LEDs centred on `x`, its bottom LED's cell ending at `bottom`, the lower `lit` of them on: the
/// body ramping from the tune's bottom alpha to its top one, the top lit LED full over its bloom, the rest dim.
pub fn led_column_tuned(
    tune: &DotTune,
    x: f32,
    bottom: f32,
    rows: u32,
    lit: u32,
    color: Rgba,
) -> Vec<Figure> {
    let mut out = Vec::with_capacity(rows as usize + 1);
    for r in 0..rows {
        let y = bottom - (r as f32 * tune.pitch + tune.pitch / 2.0);
        let (alpha, bloom) = if r + 1 == lit {
            (1.0, true)
        } else if r < lit {
            let t = r as f32 / (lit.max(2) - 1) as f32;
            (tune.body.0 + (tune.body.1 - tune.body.0) * t, false)
        } else {
            (tune.off, false)
        };
        led(tune, (x, y), color, alpha, bloom, &mut out);
    }
    out
}

// ------------------------------------------------------------------------------------------------ ASCII

/// The ASCII look's tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AsciiTune {
    /// The glyph cell, px: whole pixels at 1x and 2x, so every glyph sits at the same pixel phase.
    pub cell: (f32, f32),
    /// The seam between drawn block cells, px (one device px at 2x; 0 merges them).
    pub seam: f32,
    /// The area's density under its edge (a share of [`RAMP`]).
    pub peak: f32,
    /// How the density falls with depth: `peak * (1 - depth)^falloff`.
    pub falloff: f32,
    /// The fill's alpha (as a share of the ink's); the edge is the ink.
    pub fill: f32,
}

impl AsciiTune {
    pub const DEFAULT: AsciiTune = AsciiTune {
        cell: (8.0, 16.0),
        seam: 0.5,
        peak: 0.62,
        falloff: 1.2,
        fill: 0.78,
    };

    /// The text size whose advance is the cell's width in the mono face.
    pub fn text_size(&self) -> f32 {
        self.cell.0 / super::ASCII_ADVANCE
    }

    /// Columns and rows of whole cells in a `w` x `h` box.
    pub fn grid(&self, w: f32, h: f32) -> (usize, usize) {
        if !(w > 0.0 && h > 0.0) {
            return (0, 0);
        }
        (
            (w / self.cell.0).floor() as usize,
            (h / self.cell.1).floor() as usize,
        )
    }
}

/// A perceptual density ramp, empty to full (Paul Bourke's ten levels): each glyph inks more of its cell than the one
/// before it, so a column of them reads as a luminance.
pub const RAMP: [char; 10] = [' ', '.', ':', '-', '=', '+', '*', '#', '%', '@'];

/// The ramp's glyph for a share (0..1).
pub fn ramp(share: f32) -> char {
    RAMP[(unit(share) * (RAMP.len() - 1) as f32).round() as usize]
}

/// The glyph whose ink best fits a curve crossing one cell: by slope first (rows per column: `/` rising, `\` falling,
/// `|` steeper than two rows a column), else by where the value sits in its cell (`_` low, `-` middle, `¯` high).
pub fn edge_glyph(sub: f32, slope: f32) -> char {
    if slope.abs() > 2.0 {
        '|'
    } else if slope > 0.45 {
        '/'
    } else if slope < -0.45 {
        '\\'
    } else if sub < 0.34 {
        '_'
    } else if sub < 0.67 {
        '-'
    } else {
        '¯'
    }
}

/// A curve as ASCII rows (top row first): the edge rows (the shape-matched glyphs) and the fill rows (the ramp under
/// the edge), `cols` x `rows` cells. `level(t)` is the curve's share (0..1) at fraction `t` across the box.
pub fn ascii_curve(
    tune: &AsciiTune,
    cols: usize,
    rows: usize,
    level: impl Fn(f32) -> f32,
) -> (Vec<String>, Vec<String>) {
    let blank = || vec![vec![' '; cols]; rows];
    let (mut edge, mut fill) = (blank(), blank());
    if cols == 0 || rows == 0 {
        return (Vec::new(), Vec::new());
    }
    let n = rows as f32;
    // The curve in rows from the bottom (0..rows) at the column's left edge, centre and right edge.
    let y = |t: f32| unit(level(t)) * n;
    let top_row = rows - 1;
    let row_of = |v: f32| (v.floor().max(0.0) as usize).min(top_row);
    for c in 0..cols {
        let (l, m, r) = (
            y(c as f32 / cols as f32),
            y((c as f32 + 0.5) / cols as f32),
            y((c as f32 + 1.0) / cols as f32),
        );
        let (lo, hi) = (l.min(m).min(r), l.max(m).max(r));
        let (r_lo, r_hi) = (row_of(lo), row_of((hi - 1e-3).max(lo)));
        let slope = r - l;
        if r_lo == r_hi {
            edge[top_row - r_lo][c] = edge_glyph(m - r_lo as f32, slope);
        } else {
            for row in r_lo..=r_hi {
                edge[top_row - row][c] = edge_glyph(0.5, slope.signum() * slope.abs().max(0.5));
            }
        }
        for row in 0..r_lo {
            let depth = 1.0 - (row as f32 + 0.5) / m.max(0.5);
            let density = tune.peak * unit(1.0 - unit(depth)).powf(tune.falloff);
            fill[top_row - row][c] = ramp(density.max(1.0 / (RAMP.len() - 1) as f32));
        }
    }
    let join = |g: Vec<Vec<char>>| g.into_iter().map(|r| r.into_iter().collect()).collect();
    (join(edge), join(fill))
}

/// Block cells drawn as rectangles on the ASCII grid, the way a terminal draws its block elements (gapless, crisp):
/// glyph column `col` filled from the grid's bottom (`rows` rows) to `share` of its height in eighths of a cell, a
/// seam between cells.
pub fn ascii_blocks(
    tune: &AsciiTune,
    col: usize,
    span: usize,
    rows: usize,
    share: f32,
    color: Rgba,
) -> Vec<Figure> {
    let (cw, ch) = tune.cell;
    let eighths = (unit(share) * rows as f32 * 8.0).round() as usize;
    let bottom = rows as f32 * ch;
    let s = tune.seam;
    let mut out = Vec::new();
    for k in 0..eighths.div_ceil(8) {
        let filled = (eighths - k * 8).min(8) as f32 / 8.0;
        let cell_bottom = bottom - k as f32 * ch;
        // A full cell keeps its seam on top (the one between it and the cell above); a partial top cell needs none.
        let seam = if filled >= 1.0 { s } else { 0.0 };
        let h = ch * filled - seam;
        if h <= 0.0 {
            continue;
        }
        out.push(Figure::Rect {
            x: col as f32 * cw,
            y: cell_bottom - ch * filled + seam,
            w: span as f32 * cw - s,
            h,
            color,
            radius: 0.0,
        });
    }
    out
}

/// Text rows (top row first) on the ASCII grid in `color`, from the box's top-left.
pub fn ascii_rows(tune: &AsciiTune, lines: Vec<String>, color: Rgba) -> Vec<Figure> {
    lines
        .into_iter()
        .enumerate()
        .filter(|(_, text)| !text.trim().is_empty())
        .map(|(i, text)| Figure::Text {
            x: 0.0,
            y: i as f32 * tune.cell.1,
            text,
            size: tune.text_size(),
            color,
        })
        .collect()
}

/// `shapes` drawn on a grid of `rows` whole cells moved down so the grid's bottom sits on the box's (a 72 px box holds
/// four 16 px rows; the 8 px left over go on top, so a chart still stands on its baseline).
pub fn ascii_on_floor(
    tune: &AsciiTune,
    mut shapes: Vec<Figure>,
    rows: usize,
    h: f32,
) -> Vec<Figure> {
    let dy = (h - rows as f32 * tune.cell.1).max(0.0);
    if dy > 0.0 {
        for shape in &mut shapes {
            match shape {
                Figure::Rect { y, .. } | Figure::Text { y, .. } | Figure::Dot { y, .. } => *y += dy,
                Figure::Line { points, .. } | Figure::Area { points, .. } => {
                    for p in points {
                        p.1 += dy;
                    }
                }
            }
        }
    }
    shapes
}

/// A box this many rows tall or fewer draws an ASCII curve as a block sparkline (`▁▂▃▄▅▆▇█` as exact cells): a
/// glyph line in one or two rows has three heights a row and would flatten the Admin's 20 px turn-leg sparklines.
pub const BLOCK_SPARK_ROWS: usize = 2;

/// A curve in ASCII in a `w` x `h` box: its edge in shape-matched glyphs in `color`, the area under it in the density
/// ramp at the tune's fill alpha, and an optional guide at a share of the height (0 bottom, 1 top) as a dotted row of
/// `·` where that row is empty; a box of [`BLOCK_SPARK_ROWS`] rows or fewer, a block sparkline (no guide). `level(t)`
/// is the curve's share at fraction `t` across the box.
pub fn ascii_curve_shapes(
    tune: &AsciiTune,
    w: f32,
    h: f32,
    level: impl Fn(f32) -> f32,
    color: Rgba,
    guide: Option<(f32, Rgba)>,
) -> Vec<Figure> {
    let (cols, rows) = tune.grid(w, h);
    if cols == 0 || rows == 0 {
        return Vec::new();
    }
    if rows <= BLOCK_SPARK_ROWS {
        // Too few rows for a glyph line to show the value: the terminal's block sparkline, eighths of a cell.
        let blocks = (0..cols)
            .flat_map(|c| {
                ascii_blocks(
                    tune,
                    c,
                    1,
                    rows,
                    level((c as f32 + 0.5) / cols as f32),
                    color,
                )
            })
            .collect();
        return Cells::floor(tune.cell, w, h).place(blocks);
    }
    let (edge, fill) = ascii_curve(tune, cols, rows, level);
    let mut out = Vec::new();
    if let Some((share, guide_color)) = guide {
        let row = rows - 1 - ((unit(share) * rows as f32).floor() as usize).min(rows - 1);
        let dots: String = edge[row]
            .chars()
            .zip(fill[row].chars())
            .enumerate()
            .map(|(c, (e, f))| {
                if e == ' ' && f == ' ' && c % 2 == 0 {
                    '·'
                } else {
                    ' '
                }
            })
            .collect();
        let mut lines = vec![String::new(); rows];
        lines[row] = dots;
        out.extend(ascii_rows(tune, lines, guide_color));
    }
    out.extend(ascii_rows(
        tune,
        fill,
        with_alpha(color, color.a * tune.fill),
    ));
    out.extend(ascii_rows(tune, edge, color));
    // On the box's floor as before, and centred across it (the columns' remainder split either side).
    Cells::floor(tune.cell, w, h).place(out)
}
