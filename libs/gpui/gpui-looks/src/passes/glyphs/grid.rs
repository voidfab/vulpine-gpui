//! The ramp mode's cell grid on the CPU: which glyph each whole cell of a frame should show ([`ramp_levels`],
//! [`ramp_grid`], the twin of `fs_glyphs`: the cell's four taps of the source, its coverage and light, its step), and
//! which glyph each whole cell of a drawn frame does show ([`read_grid`]). A test or a receipt holds the pass to the
//! twin ([`agree`]); a window never reads either.
//!
//! The source is the texture the scene drew into under the look (RGBA bytes, premultiplied as drawn, the size
//! [`super::source_size`] gives); the drawn frame is the drawable under a look without a backdrop, where a dot's alpha
//! is its ink (a lit dot at least 0.9, an unlit one at most 0.12).

use super::{bits, GlyphStyle, GLYPHS};

/// One frame's whole cells, row after row: each one's ramp step (0 blank to 9 `@`), `None` for a drawn cell whose
/// dots are no ramp glyph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RampSteps {
    pub cols: u32,
    pub rows: u32,
    pub steps: Vec<Option<u8>>,
}

impl RampSteps {
    /// The grid as text: each cell's glyph, `?` where a drawn cell is no ramp glyph, one line a row.
    pub fn text(&self) -> String {
        let mut out = String::with_capacity(self.steps.len() + self.rows as usize);
        for row in self.steps.chunks(self.cols.max(1) as usize) {
            out.extend(row.iter().map(|s| s.map_or('?', |s| GLYPHS[s as usize].0)));
            out.push('\n');
        }
        out
    }

    /// How many different glyphs the grid shows.
    pub fn distinct(&self) -> usize {
        let mut seen = [false; 10];
        for s in self.steps.iter().flatten() {
            seen[*s as usize] = true;
        }
        seen.iter().filter(|s| **s).count()
    }
}

/// A cell's width and height in device pixels (the shader's `cw`, `ch`).
pub fn cell_size(look: &GlyphStyle, scale: f32) -> (f32, f32) {
    let cw = look.cell_px(scale);
    (cw, cw * 1.2)
}

/// The whole cells a drawable of `size` holds (a cell cut by the right or bottom edge is not counted).
pub fn whole_cells(size: (u32, u32), look: &GlyphStyle, scale: f32) -> (u32, u32) {
    let (cw, ch) = cell_size(look, scale);
    (
        (size.0 as f32 / cw).floor() as u32,
        (size.1 as f32 / ch).floor() as u32,
    )
}

/// `source` at `uv` (0..1 across it) as a linear sampler reads an 8-bit unorm texture, clamped to its edge: the four
/// nearest texels' bytes over 255, weighted by distance from their centers.
fn sample(source: &[u8], size: (u32, u32), uv: (f32, f32)) -> [f32; 4] {
    let (w, h) = (size.0.max(1) as i64, size.1.max(1) as i64);
    let x = uv.0 * w as f32 - 0.5;
    let y = uv.1 * h as f32 - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let texel = |tx: i64, ty: i64| -> [f32; 4] {
        let at = ((ty.clamp(0, h - 1) * w + tx.clamp(0, w - 1)) * 4) as usize;
        std::array::from_fn(|c| f32::from(source.get(at + c).copied().unwrap_or(0)) / 255.0)
    };
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (a, b, c, d) = (
        texel(x0, y0),
        texel(x0 + 1, y0),
        texel(x0, y0 + 1),
        texel(x0 + 1, y0 + 1),
    );
    std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bottom = c[i] + (d[i] - c[i]) * fx;
        top + (bottom - top) * fy
    })
}

/// Each whole cell's level (0..1, the coverage-and-light the ramp steps on) from `source` (`source_size` RGBA bytes)
/// for a drawable of `size` at `scale`: the shader's four taps a quarter cell from the cell's center, averaged.
pub fn ramp_levels(
    source: &[u8],
    source_size: (u32, u32),
    size: (u32, u32),
    look: &GlyphStyle,
    scale: f32,
) -> Vec<f32> {
    let (cw, ch) = cell_size(look, scale);
    let (cols, rows) = whole_cells(size, look, scale);
    let res = (size.0.max(1) as f32, size.1.max(1) as f32);
    let (ox, oy) = (cw * 0.25 / res.0, ch * 0.25 / res.1);
    let mut levels = Vec::with_capacity(cols as usize * rows as usize);
    for row in 0..rows {
        for col in 0..cols {
            let cx = (col as f32 + 0.5) * cw / res.0;
            let cy = (row as f32 + 0.5) * ch / res.1;
            let mut c = [0.0f32; 4];
            for (dx, dy) in [(-ox, -oy), (ox, -oy), (-ox, oy), (ox, oy)] {
                let s = sample(source, source_size, (cx + dx, cy + dy));
                for i in 0..4 {
                    c[i] += s[i] * 0.25;
                }
            }
            let light = c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114;
            levels.push((c[3] * (0.25 + light * 1.1)).clamp(0.0, 1.0));
        }
    }
    levels
}

/// A level's ramp step (`fs_glyphs`: `min(u32(level * 9.99), 9)`).
pub fn step_of_level(level: f32) -> u8 {
    ((level * 9.99) as u32).min(9) as u8
}

/// The grid the ramp mode should draw over `source` ([`ramp_levels`], each stepped).
pub fn ramp_grid(
    source: &[u8],
    source_size: (u32, u32),
    size: (u32, u32),
    look: &GlyphStyle,
    scale: f32,
) -> RampSteps {
    let (cols, rows) = whole_cells(size, look, scale);
    let steps = ramp_levels(source, source_size, size, look, scale)
        .into_iter()
        .map(|l| Some(step_of_level(l)))
        .collect();
    RampSteps { cols, rows, steps }
}

/// The grid a drawn frame shows (`drawn`: `size` RGBA bytes of the drawable under a look without a backdrop): each
/// whole cell's 5 x 6 dots read at their centers' pixels, a dot ink where its alpha is over half, the dots matched to
/// the ramp's glyphs.
pub fn read_grid(drawn: &[u8], size: (u32, u32), look: &GlyphStyle, scale: f32) -> RampSteps {
    let (cw, ch) = cell_size(look, scale);
    let (cols, rows) = whole_cells(size, look, scale);
    let glyphs: Vec<u32> = GLYPHS.iter().map(|(_, rows)| bits(rows)).collect();
    let mut steps = Vec::with_capacity(cols as usize * rows as usize);
    for row in 0..rows {
        for col in 0..cols {
            let mut dots = 0u32;
            for gy in 0..6u32 {
                for gx in 0..5u32 {
                    let x = (col as f32 * cw + (gx as f32 + 0.5) * cw / 5.0).floor() as u32;
                    let y = (row as f32 * ch + (gy as f32 + 0.5) * ch / 6.0).floor() as u32;
                    let (x, y) = (
                        x.min(size.0.saturating_sub(1)) as usize,
                        y.min(size.1.saturating_sub(1)) as usize,
                    );
                    let at = (y * size.0 as usize + x) * 4 + 3;
                    if drawn.get(at).copied().unwrap_or(0) > 127 {
                        dots |= 1 << (gy * 5 + gx);
                    }
                }
            }
            steps.push(glyphs.iter().position(|g| *g == dots).map(|s| s as u8));
        }
    }
    RampSteps { cols, rows, steps }
}

/// How a drawn grid agrees with the twin's levels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agreement {
    /// Cells that show the twin's step.
    pub exact: usize,
    /// Cells one step off where the twin's level lies within the slack of the step between them (the GPU's filtering
    /// rounds where the CPU's does not).
    pub on_edge: usize,
    /// Every other cell: (column, row, the twin's step, the drawn step).
    pub wrong: Vec<(u32, u32, u8, Option<u8>)>,
}

/// `drawn` against `levels` (the twin's, [`ramp_levels`] over the same cells), forgiving a cell one step off only
/// where its level is within `slack` (in level units) of the boundary between the two steps.
pub fn agree(levels: &[f32], drawn: &RampSteps, slack: f32) -> Agreement {
    let mut out = Agreement::default();
    let cols = drawn.cols.max(1);
    for (i, (level, got)) in levels.iter().zip(&drawn.steps).enumerate() {
        let want = step_of_level(*level);
        match *got {
            Some(got) if got == want => out.exact += 1,
            Some(got) if got.abs_diff(want) == 1 => {
                // the boundary between the two steps, in level units
                let edge = f32::from(want.max(got)) / 9.99;
                if (level - edge).abs() <= slack {
                    out.on_edge += 1;
                } else {
                    out.wrong
                        .push((i as u32 % cols, i as u32 / cols, want, Some(got)));
                }
            }
            got => out
                .wrong
                .push((i as u32 % cols, i as u32 / cols, want, got)),
        }
    }
    out
}
