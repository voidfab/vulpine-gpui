//! A colored dither field without a material or an animation clock.
//! Use `element` behind content, or pass the same `pixels` to an optical effect.
//! A fixed phase is a still. The host owns playback and reduced motion.

use gpui::{canvas, fill, point, px, size, Bounds, Canvas, Rgba};
use std::sync::Arc;
use vulpine_gpui_looks::dither_family::Technique;
use vulpine_gpui_looks::dither_field::{runs, CellPattern, DotBloom, PixelGrid};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DitherBackdrop {
    field: CellPattern,
    dark: bool,
    accent: [f32; 3],
}

impl DitherBackdrop {
    /// Logical cells, independent of the display scale.
    pub const GRID: [usize; 2] = [112, 32];

    pub fn new(field: CellPattern, dark: bool, accent: [f32; 3]) -> Self {
        Self {
            field,
            dark,
            accent: accent.map(|c| if c.is_finite() { c.clamp(0., 1.) } else { 0. }),
        }
    }

    /// Straight sRGB samples in row-major order.
    pub fn pixels(self, time: f32) -> Arc<[[f32; 3]]> {
        let time = if time.is_finite() { time } else { 0. };
        let [w, h] = Self::GRID;
        let grid = PixelGrid::new(w, h, self.field, Technique::Bayer8, time, DotBloom::Low);
        let (ground, zenith, flare) = if self.dark {
            ([0.035, 0.041, 0.14], [0.21, 0.12, 0.55], [0.25, 1., 0.88])
        } else {
            ([1., 0.96, 0.87], [0.82, 0.79, 1.], [0.17, 0.33, 0.83])
        };
        let mix =
            |a: [f32; 3], b: [f32; 3], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
        let mut pixels = vec![ground; w * h];
        for run in grid.runs() {
            let y = run.y as f32 / h as f32;
            let horizon = mix(zenith, ground, y.sqrt());
            for x in run.x..run.x + run.len {
                let u = x as f32 / w as f32;
                let arc = 0.5 + 0.5 * (5.7 * u + 2.2 * y - time * 0.87).sin();
                let tint = mix(self.accent, flare, arc);
                let glow = grid.source()[run.y * w + x];
                let strength = 0.29 * glow + run.level as f32 / 255. * (0.38 + 0.32 * glow);
                pixels[run.y * w + x] = mix(
                    horizon,
                    tint,
                    if self.dark { strength } else { 0.69 * strength },
                );
            }
        }
        pixels.into()
    }

    pub fn element(self, time: f32) -> Canvas<()> {
        pixel_canvas(self.pixels(time), Self::GRID)
    }
}

/// Paint an already sampled grid. Adjacent cells share snapped boundaries, so
/// a fractional layout or a narrow window cannot leave a hairline gap.
pub fn pixel_canvas(pixels: Arc<[[f32; 3]]>, [w, h]: [usize; 2]) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if bounds.is_empty() || w == 0 || h == 0 || w.checked_mul(h) != Some(pixels.len()) {
                return;
            }
            let scale = window.scale_factor();
            let edge = |t: usize, extent: f32, count: usize| {
                px((t as f32 * extent * scale / count as f32).round() / scale)
            };
            let x = |i| edge(i, bounds.size.width.into(), w);
            let y = |i| edge(i, bounds.size.height.into(), h);
            for run in runs(&pixels, w) {
                let [r, g, b] = run.level;
                let left = x(run.x);
                let top = y(run.y);
                let rect = Bounds::new(
                    bounds.origin + point(left, top),
                    size(x(run.x + run.len) - left, y(run.y + 1) - top),
                );
                if !rect.is_empty() {
                    window.paint_quad(fill(rect, Rgba { r, g, b, a: 1. }));
                }
            }
        },
    )
}
