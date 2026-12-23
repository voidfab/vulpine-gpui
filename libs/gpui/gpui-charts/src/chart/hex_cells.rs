//! A honeycomb drawn in any [`PaintMode`], the piece every hex chart shares (the meters, the hexbin, the voice
//! backdrop).
//!
//! A hex chart says what each cell is ([`HexMark`]: where, how big, its flat color, how lit and in what ink, how much
//! it glows) on one grid ([`Honeycomb`]); [`Honeycomb::paint`] turns that into a [`HexPaint`] for a look:
//!
//! - flat: filled hexagons, each glowing cell over a wider faint hexagon of its ink (the selective treatment: only the
//!   cells the chart marks glow);
//! - CRT: the flat cells with a halo under every lit one and the faint phosphor raster beneath the data;
//! - dot matrix: one round LED per cell, lit to its level, a bloom under the glowing ones;
//! - dither: each hexagon's area on the dither look's grid, lit to its level against the look's threshold (so the
//!   grain meets across cells), the track as a sparse grain when the chart asks for one;
//! - pixel: each hexagon stepped on the pixel look's 6 px grid;
//! - ASCII: the box's glyph grid, each glyph the density ramp's for the cell under it, in that cell's ink.
//!
//! The hexagons themselves go out as batched [`Cell`]s (one GPUI path per color, `vulpine_gpui_components::hex::paint`), not one shape
//! each, so a honeycomb of a thousand cells is a few draws; [`hex_chart`] paints them, and [`HexPaint::into_shapes`]
//! gives the same picture as plain [`Figure`]s for a [`Chart`] (tests, a caller that mixes charts).
//!
//! Library-shaped: cells, numbers and colors in; nothing here knows what a cell means.

use std::collections::BTreeMap;

use gpui::{canvas, App, ContentMask, ElementId, ParentElement, Rgba, Role, Styled, Window};

use vulpine_gpui_components::a11y::{labeled, Name, Node};
use vulpine_gpui_components::hex::{self as cells, Cell};
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;
use vulpine_gpui_surface::hex::{Hex, Layout};

/// One cell of a hex chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HexMark {
    pub hex: Hex,
    /// Its size, 1 for the grid's full cell (the honeycomb's gap is taken off after).
    pub scale: f32,
    /// Its color in the flat look.
    pub flat: Rgba,
    /// How lit it is, 0..1: the dither's coverage, the LED's brightness, the glyph's density.
    pub level: f32,
    /// The lit ink the textured looks draw it in.
    pub ink: Rgba,
    /// How much it glows, 0..1 (0 for most cells: the treatment is selective).
    pub glow: f32,
}

impl HexMark {
    /// A cell lit to `level` in `ink` over `track`: its flat color the two mixed by the level.
    #[must_use]
    pub fn lit(hex: Hex, level: f32, ink: Rgba, track: Rgba) -> HexMark {
        let level = unit(level);
        HexMark {
            hex,
            scale: 1.0,
            flat: cells::mix(track, ink, level),
            level,
            ink,
            glow: 0.0,
        }
    }

    /// The same cell glowing by `glow`.
    #[must_use]
    pub fn glowing(self, glow: f32) -> HexMark {
        HexMark {
            glow: unit(glow),
            ..self
        }
    }

    /// The same cell at `scale`.
    #[must_use]
    pub fn sized(self, scale: f32) -> HexMark {
        HexMark {
            scale: scale.max(0.0),
            ..self
        }
    }
}

/// A honeycomb to draw: the grid, its cells and the track (the unlit cells' color).
#[derive(Clone, Debug, PartialEq)]
pub struct Honeycomb {
    pub layout: Layout,
    pub marks: Vec<HexMark>,
    pub track: Rgba,
    /// The share of a cell its hexagon fills (0.9 leaves a seam).
    pub gap: f32,
    /// The dither and ASCII looks' coverage for an unlit cell (0: unlit cells are not drawn there).
    pub grain: f32,
}

impl Honeycomb {
    /// `marks` on `layout` over `track`, a 0.9 seam, no grain.
    #[must_use]
    pub fn new(layout: Layout, marks: Vec<HexMark>, track: Rgba) -> Honeycomb {
        Honeycomb {
            layout,
            marks,
            track,
            gap: 0.9,
            grain: 0.0,
        }
    }

    /// The same honeycomb with the unlit cells drawn as a grain of `coverage` in the textured looks.
    #[must_use]
    pub fn grain(self, coverage: f32) -> Honeycomb {
        Honeycomb {
            grain: unit(coverage),
            ..self
        }
    }

    /// The honeycomb in `look` inside a `w` x `h` box.
    #[must_use]
    pub fn paint(&self, look: PaintMode, w: f32, h: f32) -> HexPaint {
        let mut out = HexPaint::new(self.layout);
        if !(w > 0.0 && h > 0.0) {
            return out;
        }
        match look {
            PaintMode::Flat => self.flat(&mut out, 0.22, w, h),
            PaintMode::Crt => {
                self.flat(&mut out, 0.0, w, h);
                // A phosphor halo under every lit cell, the stronger the brighter; then the raster over the box.
                for m in &self.marks {
                    let halo = m.level.max(m.glow);
                    if halo > 0.35 && m.scale > 0.0 {
                        out.under.push(Cell::new(
                            m.hex,
                            m.scale * 1.32,
                            with_alpha(m.ink, 0.16 * halo),
                        ));
                    }
                }
                // As in the kit CRT, a single device pixel of faint phosphor on the glass,
                // below the opaque cells. Black stripes over the data drown light surfaces.
                if let Some(cell) = out.cells.first() {
                    let tune = look::CrtTune::DEFAULT;
                    let mut y = tune.pitch / 2.0;
                    while y < h {
                        out.shapes.push(Figure::Rect {
                            x: 0.0,
                            y: y - 0.25,
                            w,
                            h: 0.5,
                            radius: 0.0,
                            color: with_alpha(cell.color, tune.raster),
                        });
                        y += tune.pitch;
                    }
                }
            }
            PaintMode::DotMatrix => self.leds(&mut out, w, h),
            PaintMode::Dither => self.dither(&mut out, w, h),
            PaintMode::Pixel => self.pixels(&mut out, w, h),
            PaintMode::Ascii => self.ascii(&mut out, w, h),
        }
        out
    }

    /// Whether `m`'s centre lies in the box (a cell across the edge is drawn and clipped by [`hex_chart`]).
    fn shown(&self, m: &HexMark, w: f32, h: f32) -> bool {
        let (x, y) = self.layout.center(m.hex);
        m.scale > 0.0 && (0.0..=w).contains(&x) && (0.0..=h).contains(&y)
    }

    fn flat(&self, out: &mut HexPaint, glow_alpha: f32, w: f32, h: f32) {
        for m in &self.marks {
            if !self.shown(m, w, h) {
                continue;
            }
            if m.glow > 0.0 && glow_alpha > 0.0 {
                out.under.push(Cell::new(
                    m.hex,
                    m.scale * 1.38,
                    with_alpha(m.ink, glow_alpha * m.glow),
                ));
            }
            out.cells.push(Cell::new(m.hex, m.scale * self.gap, m.flat));
        }
    }

    fn leds(&self, out: &mut HexPaint, w: f32, h: f32) {
        let tune = look::DotTune::DEFAULT;
        let r = 0.5 * self.gap * self.layout.size.0.min(self.layout.size.1);
        for m in &self.marks {
            if !self.shown(m, w, h) {
                continue;
            }
            let (x, y) = self.layout.center(m.hex);
            let radius = (r * m.scale.min(1.0)).max(0.5);
            if m.glow > 0.2 {
                out.shapes.push(Figure::Dot {
                    x,
                    y,
                    r: radius * tune.bloom.0,
                    color: with_alpha(m.ink, tune.bloom.1 * m.glow),
                });
            }
            let color = if m.level > 0.0 {
                with_alpha(m.ink, tune.off + (1.0 - tune.off) * m.level)
            } else {
                with_alpha(self.track, self.track.a.max(tune.off))
            };
            out.shapes.push(Figure::Dot {
                x,
                y,
                r: radius,
                color,
            });
        }
    }

    /// Visit only the cells near this hex, but sample on the box's common centred lattice.
    fn raster(&self, m: &HexMark, grid: look::Cells, mut visit: impl FnMut(usize, usize)) {
        let scale = m.scale * self.gap;
        if scale <= 0.0 {
            return;
        }
        let (cx, cy) = self.layout.center(m.hex);
        let (rx, ry) = (self.layout.size.0 * scale, self.layout.size.1 * scale);
        let range = |mid: f32, r: f32, start: f32, p: f32, n: usize| {
            ((mid - r - start) / p).floor() as usize
                ..(((mid + r - start) / p).ceil() as usize).min(n)
        };
        let cols = range(cx, rx, grid.x0, grid.cell.0, grid.cols);
        for gy in range(cy, ry, grid.y0, grid.cell.1, grid.rows) {
            for gx in cols.clone() {
                let (px, py) = grid.centre(gx, gy);
                if inside(&self.layout, m.hex, scale, px, py) {
                    visit(gx, gy);
                }
            }
        }
    }

    fn dither(&self, out: &mut HexPaint, w: f32, h: f32) {
        let tune = look::DitherTune::chosen();
        let grid = look::Cells::square(tune.cell, w, h);
        for m in &self.marks {
            let (coverage, color) = if m.level > 0.0 {
                (m.level, m.ink)
            } else {
                (self.grain, self.track)
            };
            if coverage < tune.floor {
                continue;
            }
            self.raster(m, grid, |gx, gy| {
                let col = gx.min(grid.cols - 1 - gx) as u32;
                let level = look::dither_level(&tune, coverage, col, gy as u32);
                out.shapes.extend(look::dither_cell_at(
                    &tune,
                    (grid.x(gx), grid.y(gy)),
                    level,
                    color,
                ));
            });
        }
    }

    fn pixels(&self, out: &mut HexPaint, w: f32, h: f32) {
        // A bin narrower than a pixel must not vanish between two rows. Subdivide the common
        // grid (rather than shifting individual hexes) when the diagonal no longer fits.
        let diameter = self.layout.size.0.min(self.layout.size.1) * self.gap;
        let q = if diameter < look::PIXEL {
            look::PIXEL / 2.0
        } else {
            look::PIXEL
        };
        let grid = look::Cells::square(q, w, h);
        for m in &self.marks {
            if m.level <= 0.0 && self.track.a <= 0.02 {
                continue;
            }
            self.raster(m, grid, |gx, gy| {
                out.shapes.push(Figure::Rect {
                    x: grid.x(gx),
                    y: grid.y(gy),
                    w: q - 1.0,
                    h: q - 1.0,
                    color: m.flat,
                    radius: 0.0,
                });
            });
        }
    }

    fn ascii(&self, out: &mut HexPaint, w: f32, h: f32) {
        let mut tune = look::AsciiTune::DEFAULT;
        // A full glyph is twice as tall as it is wide. Fit that diagonal inside a hex to ensure
        // a visible sample even when a small bin is centred between four glyphs.
        let pitch = (self.layout.size.0.min(self.layout.size.1) * 0.75).clamp(3.0, tune.cell.0);
        tune.cell = (pitch, 2.0 * pitch);
        let cells = look::Cells::middle(tune.cell, w, h);
        let (cols, rows) = (cells.cols, cells.rows);
        if cols == 0 || rows == 0 {
            return;
        }
        let by_hex: BTreeMap<Hex, &HexMark> = self.marks.iter().map(|m| (m.hex, m)).collect();
        // One text row per ink: each glyph goes in the row of its cell's ink (quantized, so a ramp is a few rows).
        let mut inks: BTreeMap<u32, (Rgba, Vec<Vec<char>>)> = BTreeMap::new();
        for row in 0..rows {
            for col in 0..cols {
                let (px, py) = cells.centre(col, row);
                let hex = self.layout.cell_at(px, py);
                let Some(m) = by_hex.get(&hex) else {
                    continue;
                };
                if m.scale <= 0.0 {
                    continue;
                }
                let (glyph, color) = if m.level > 0.0 {
                    (look::ramp(0.12 + 0.88 * m.level), m.ink)
                } else if self.grain > 0.0 {
                    ('·', self.track)
                } else {
                    continue;
                };
                if glyph == ' ' {
                    continue;
                }
                let (key, color) = bucket(color);
                let grid = &mut inks
                    .entry(key)
                    .or_insert_with(|| (color, vec![vec![' '; cols]; rows]))
                    .1;
                grid[row][col] = glyph;
            }
        }
        for (color, grid) in inks.into_values() {
            let lines = grid.into_iter().map(|r| r.into_iter().collect()).collect();
            out.shapes
                .extend(cells.place(look::ascii_rows(&tune, lines, color)));
        }
    }
}

/// Whether (`x`, `y`) lies in `hex`'s hexagon on `layout` shrunk to `scale`: in cube coordinates the hexagon is the
/// points whose pairwise coordinate differences are all within `scale` (its edges' midpoints and its corners sit at 1).
#[must_use]
pub fn inside(layout: &Layout, hex: Hex, scale: f32, x: f32, y: f32) -> bool {
    let f = layout.locate(x, y);
    let (dq, dr) = (f.q - f64::from(hex.q), f.r - f64::from(hex.r));
    let ds = -dq - dr;
    let reach = (dq - dr).abs().max((dr - ds).abs()).max((ds - dq).abs());
    // The lattice is f32 even though locate widens it to f64. Treat the last few ulps on a
    // shared edge identically for mirrored bins.
    reach <= f64::from(scale) + 1e-5
}

/// A color rounded to 16 steps a channel, and its key (the ASCII look's ink rows).
fn bucket(c: Rgba) -> (u32, Rgba) {
    let q = |v: f32| (unit(v) * 15.0).round();
    let (r, g, b, a) = (q(c.r), q(c.g), q(c.b), q(c.a));
    let key = ((r as u32) << 12) | ((g as u32) << 8) | ((b as u32) << 4) | a as u32;
    (
        key,
        Rgba {
            r: r / 15.0,
            g: g / 15.0,
            b: b / 15.0,
            a: a / 15.0,
        },
    )
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// What a hex chart paints in one look, bottom to top: the cells' halos, the shapes under the cells (LEDs, dither
/// grains, pixels, glyphs), the cells, the shapes over them (a raster, the words). Points from the box's top-left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HexPaint {
    pub layout: Option<Layout>,
    pub under: Vec<Cell>,
    pub shapes: Vec<Figure>,
    pub cells: Vec<Cell>,
    pub over: Vec<Figure>,
}

impl HexPaint {
    fn new(layout: Layout) -> HexPaint {
        HexPaint {
            layout: Some(layout),
            ..HexPaint::default()
        }
    }

    /// Adds `other` on top of this (its layers after this one's, layer by layer; one grid per paint, so the cells of
    /// `other` must share this paint's grid or be empty).
    pub fn extend(&mut self, other: HexPaint) {
        if self.layout.is_none() {
            self.layout = other.layout;
        }
        self.under.extend(other.under);
        self.shapes.extend(other.shapes);
        self.cells.extend(other.cells);
        self.over.extend(other.over);
    }

    /// How many hexagons it fills (halos included).
    #[must_use]
    pub fn hexagons(&self) -> usize {
        self.under.len() + self.cells.len()
    }

    /// The same picture as plain shapes: each hexagon a six-point area (slower to paint than the batched cells).
    #[must_use]
    pub fn into_shapes(self) -> Vec<Figure> {
        let hexagons = |cells: Vec<Cell>, layout: &Layout| -> Vec<Figure> {
            cells
                .into_iter()
                .filter(|c| c.scale > 0.0 && c.color.a > 0.0)
                .map(|c| Figure::Area {
                    points: layout.corners(c.hex, c.scale).to_vec(),
                    color: c.color,
                })
                .collect()
        };
        let mut out = Vec::new();
        if let Some(layout) = self.layout {
            out.extend(hexagons(self.under, &layout));
            out.extend(self.shapes);
            out.extend(hexagons(self.cells, &layout));
        } else {
            out.extend(self.shapes);
        }
        out.extend(self.over);
        out
    }

    /// Paints it with the box's top-left at `origin` (window points).
    pub fn paint(&self, origin: (f32, f32), window: &mut Window, cx: &mut App) {
        let flat = |cells: &[Cell], window: &mut Window| {
            if let (Some(layout), false) = (self.layout, cells.is_empty()) {
                let marks = cells::marks(cells, &layout, cells::Paint::Flat);
                cells::paint(&marks, origin, window);
            }
        };
        flat(&self.under, window);
        super::cell_paint::squares(&self.shapes, origin, window, cx);
        flat(&self.cells, window);
        look::paint(&self.over, origin, window, cx);
    }
}

/// A chart drawn as a honeycomb: what it paints in a look inside a `w` x `h` box.
pub trait HexChart {
    fn hex_paint(&self, look: PaintMode, w: f32, h: f32) -> HexPaint;
}

/// `chart` as an element: `Role::Image` named `name`, its value `says`, painted in `look` with its cells batched.
pub fn hex_chart(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    says: impl Into<String>,
    look: PaintMode,
    chart: impl HexChart + 'static,
) -> Node {
    labeled(id, Role::Image, name).value(says.into()).child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window: &mut Window, cx: &mut App| {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                let paint = chart.hex_paint(look, w, h);
                // Edge cells and halos reach past the box: clip them to it.
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    paint.paint(origin, window, cx);
                });
            },
        )
        .size_full(),
    )
}

/// Every corner a shape names within `margin` px of a `w` x `h` box (the hex charts' test helper: an edge cell may
/// reach past the box, where [`hex_chart`] clips it).
#[cfg(test)]
pub(crate) fn within(shapes: &[Figure], w: f32, h: f32, margin: f32) -> Result<(), String> {
    for shape in shapes {
        let corners: Vec<(f32, f32)> = match shape {
            Figure::Line { points, .. } | Figure::Area { points, .. } => points.clone(),
            Figure::Rect { x, y, w, h, .. } => vec![(*x, *y), (x + w, y + h)],
            Figure::Dot { x, y, .. } | Figure::Text { x, y, .. } => vec![(*x, *y)],
        };
        for (x, y) in corners {
            if !((-margin..=w + margin).contains(&x) && (-margin..=h + margin).contains(&y)) {
                return Err(format!(
                    "({x}, {y}) past {w}x{h} by more than {margin}: {shape:?}"
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "hex_cells_tests.rs"]
mod tests;
