//! A monospace font drawn into cell-sized alpha bitmaps, by swash (the version the library's lock already resolves, a
//! crates.io dependency under its own licence): the font file is the caller's bytes, so the
//! grid draws the face it is given on any Mac without asking CoreText for an installed family. Hinted outlines, 8-bit
//! coverage, each glyph placed on the cell's baseline and clipped to its cell (a cell is one column; a glyph wider than
//! it is cut).

use std::sync::Arc;

use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;
use swash::{CacheKey, FontRef};

/// A font file, shared cheaply (the atlas is rebuilt from it at every backing scale).
#[derive(Clone)]
pub struct Face {
    data: Arc<[u8]>,
    offset: u32,
    key: CacheKey,
}

impl std::fmt::Debug for Face {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Face")
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// Where a face's cells and strokes fall at one size, in whole device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    /// A cell's width (the face's advance, rounded) and height (ascent, descent and line gap, rounded up).
    pub cell: (u32, u32),
    /// The baseline, pixels from the cell's top.
    pub baseline: u32,
    /// The underline's top and thickness, pixels from the cell's top.
    pub underline: (u32, u32),
    /// The strikethrough's top and thickness.
    pub strike: (u32, u32),
}

impl Face {
    /// The first face in a TrueType or OpenType file.
    pub fn new(data: impl Into<Arc<[u8]>>) -> Result<Face, String> {
        let data: Arc<[u8]> = data.into();
        let font = FontRef::from_index(&data, 0).ok_or("not a font file")?;
        let (offset, key) = (font.offset, font.key);
        Ok(Face { data, offset, key })
    }

    fn font(&self) -> FontRef<'_> {
        FontRef {
            data: &self.data,
            offset: self.offset,
            key: self.key,
        }
    }

    /// Whether the face draws `ch` (a character it lacks draws its missing-glyph box).
    pub fn has(&self, ch: char) -> bool {
        self.font().charmap().map(ch) != 0
    }

    /// The cells and strokes at `px` device pixels to the em.
    pub fn metrics(&self, px: f32) -> Metrics {
        let font = self.font();
        let px = px.max(1.0);
        let m = font.metrics(&[]).scale(px);
        let advance = font
            .glyph_metrics(&[])
            .scale(px)
            .advance_width(font.charmap().map('M'));
        let w = advance.round().max(1.0) as u32;
        let h = (m.ascent + m.descent + m.leading).ceil().max(1.0) as u32;
        let baseline = (m.leading * 0.5 + m.ascent).round();
        let stroke = m.stroke_size.round().max(1.0) as u32;
        let at = |offset: f32| (baseline - offset).round().clamp(0.0, (h - 1) as f32) as u32;
        Metrics {
            cell: (w, h),
            baseline: baseline.clamp(0.0, h as f32) as u32,
            underline: (at(m.underline_offset), stroke),
            strike: (at(m.strikeout_offset), stroke),
        }
    }

    /// The grid's size in points for `cols` x `rows` cells of a `font_pt` face on a screen of `scale` pixels a point
    /// (the cells are whole device pixels, so the size depends on the scale).
    pub fn grid_pt(&self, font_pt: f32, scale: f32, cols: u16, rows: u16) -> [f32; 2] {
        let scale = scale.max(0.01);
        let (w, h) = self.metrics(font_pt * scale).cell;
        [
            (w * u32::from(cols)) as f32 / scale,
            (h * u32::from(rows)) as f32 / scale,
        ]
    }
}

/// A face at one size, drawing a character into its cell.
pub struct Raster {
    context: ScaleContext,
    face: Face,
    px: f32,
    metrics: Metrics,
}

impl Raster {
    pub fn new(face: Face, px: f32) -> Raster {
        let metrics = face.metrics(px);
        Raster {
            context: ScaleContext::new(),
            face,
            px: px.max(1.0),
            metrics,
        }
    }

    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    /// Device pixels to the em.
    pub fn px(&self) -> f32 {
        self.px
    }

    pub fn face(&self) -> &Face {
        &self.face
    }

    /// `ch` as coverage, cell-sized, row after row (blank for whitespace and control characters).
    pub fn glyph(&mut self, ch: char) -> Vec<u8> {
        let (w, h) = self.metrics.cell;
        let mut out = vec![0u8; (w * h) as usize];
        if ch.is_whitespace() || ch.is_control() {
            return out;
        }
        let font = self.face.font();
        let glyph = font.charmap().map(ch);
        let mut scaler = self.context.builder(font).size(self.px).hint(true).build();
        let Some(image) = Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .render(&mut scaler, glyph)
        else {
            return out;
        };
        let p = image.placement;
        let top = self.metrics.baseline as i32 - p.top;
        for row in 0..p.height as i32 {
            let y = top + row;
            if y < 0 || y >= h as i32 {
                continue;
            }
            for col in 0..p.width as i32 {
                let x = p.left + col;
                if x < 0 || x >= w as i32 {
                    continue;
                }
                let src = image.data[(row * p.width as i32 + col) as usize];
                let dst = &mut out[(y * w as i32 + x) as usize];
                *dst = (*dst).max(src);
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "raster_tests.rs"]
mod tests;
