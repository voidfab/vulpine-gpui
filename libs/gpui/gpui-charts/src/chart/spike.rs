//! Bars with a spike. Thin bars from zero, a run of them called out in a second color (the spike), a dashed threshold
//! across, a small marker over the spike. The spike is where the treatment goes: its bars glow, and as they pop up past
//! their height and settle, a phosphor ghost holds the overshoot for a moment.
//!
//! `pop` scales the spike's bars (an overshooting curve gives 0 to about 1.1 and back to 1); `afterglow` (0..1) is the
//! ghost's strength, which a caller lets fade after the pop.

use gpui::Rgba;

use vulpine_gpui_looks::light::{Bloom, Emitter, Light, Trail};

use super::fx::{self, glow, persistence, GlowPath};
use super::{share, Chart};
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

#[derive(Clone, Debug, PartialEq)]
pub struct SpikeBars {
    pub values: Vec<f32>,
    pub top: f32,
    pub color: Rgba,
    /// The called-out bars (first, last, inclusive) and their color.
    pub spike: Option<(usize, usize, Rgba)>,
    pub threshold: Option<(f32, Rgba)>,
    pub pop: f32,
    pub afterglow: f32,
    /// The spike's light painted (a halo and a ghost of the overshoot) or on the GPU (a bloom, and a phosphor trail of
    /// the bars' tops while `trail` is set).
    pub fx: GlowPath,
    /// While the spike moves: its trail's key and the card's clock (GPU light only).
    pub trail: Option<(u64, f64)>,
}

/// The spike's GPU bloom: the painted halo's 3 px at 40 %, as a close lobe and a spill.
pub const SPIKE_BLOOM: Bloom = Bloom {
    tight: 1.4,
    tight_gain: 0.5,
    wide: 4.5,
    wide_gain: 0.3,
};

/// How far an overshoot's ghost reaches above the spike's height.
pub const OVERSHOOT: f32 = 1.12;

impl SpikeBars {
    pub fn new(values: Vec<f32>, top: f32, color: Rgba) -> Self {
        SpikeBars {
            values,
            top,
            color,
            spike: None,
            threshold: None,
            pop: 1.0,
            afterglow: 0.0,
            fx: GlowPath::Painted,
            trail: None,
        }
    }

    pub fn fx(mut self, fx: GlowPath) -> Self {
        self.fx = fx;
        self
    }

    /// Keep the spike's trail under `key` at the card's clock `now` (seconds), while it moves.
    pub fn trail(mut self, key: u64, now: f64) -> Self {
        self.trail = Some((key, now));
        self
    }

    fn pop_scale(&self) -> f32 {
        if self.pop.is_finite() {
            self.pop.max(0.0)
        } else {
            1.0
        }
    }

    /// The spike's bars at their current pop, as rects (x, y, w, h) with their color.
    fn lit_bars(&self, w: f32, h: f32) -> Vec<(f32, f32, f32, f32, Rgba)> {
        let pop = self.pop_scale();
        (0..self.values.len())
            .filter_map(|i| {
                self.in_spike(i).map(|color| {
                    let (x, y, bw, bh) = self.bar(i, pop.min(OVERSHOOT), w, h);
                    (x, y, bw, bh, color)
                })
            })
            .collect()
    }

    pub fn spike(mut self, first: usize, last: usize, color: Rgba) -> Self {
        self.spike = Some((first, last.max(first), color));
        self
    }

    pub fn threshold(mut self, value: f32, color: Rgba) -> Self {
        self.threshold = Some((value, color));
        self
    }

    pub fn pop(mut self, pop: f32) -> Self {
        self.pop = pop;
        self
    }

    pub fn afterglow(mut self, afterglow: f32) -> Self {
        self.afterglow = afterglow;
        self
    }

    fn in_spike(&self, i: usize) -> Option<Rgba> {
        self.spike
            .and_then(|(a, b, color)| (a..=b).contains(&i).then_some(color))
    }

    /// Bar `i`'s rect in a `w` x `h` box at a height scale: (x, y, width, height).
    pub fn bar(&self, i: usize, scale: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let slot = w / self.values.len().max(1) as f32;
        let v = self.values.get(i).copied().unwrap_or(0.0);
        let bh = (h * share(v, (0.0, self.top)) * scale).clamp(0.0, h);
        let bw = (slot * 0.62).max(1.0);
        (i as f32 * slot + (slot - bw) / 2.0, h - bh, bw, bh)
    }
}

impl Chart for SpikeBars {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.values.is_empty() {
            return Vec::new();
        }
        let pop = self.pop_scale();
        let gpu = look == PaintMode::Flat && self.fx.is_gpu();
        if look == PaintMode::Ascii {
            let (cols, rows, _, _) = look::ascii_grid(w, h, look::ASCII_SIZE);
            if cols == 0 || rows == 0 {
                return Vec::new();
            }
            let shares: Vec<f32> = (0..cols)
                .map(|c| {
                    let i = (c * self.values.len() / cols).min(self.values.len() - 1);
                    let scale = if self.in_spike(i).is_some() { pop } else { 1.0 };
                    share(self.values[i], (0.0, self.top)) * scale
                })
                .collect();
            let lines = look::ascii_columns(&shares, rows);
            return fx::ascii_at(lines, 0.0, 0.0, self.color);
        }
        let (mut bars, mut lit, mut ghost) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..self.values.len() {
            match self.in_spike(i) {
                Some(color) => {
                    let (x, y, bw, bh) = self.bar(i, pop.min(OVERSHOOT), w, h);
                    lit.push(Figure::Rect {
                        x,
                        y,
                        w: bw,
                        h: bh,
                        color,
                        radius: 0.5,
                    });
                    let (gx, gy, gw, gh) = self.bar(i, OVERSHOOT, w, h);
                    ghost.push(Figure::Rect {
                        x: gx,
                        y: gy,
                        w: gw,
                        h: gh,
                        color,
                        radius: 0.5,
                    });
                }
                None => {
                    let (x, y, bw, bh) = self.bar(i, 1.0, w, h);
                    bars.push(Figure::Rect {
                        x,
                        y,
                        w: bw,
                        h: bh,
                        color: self.color,
                        radius: 0.5,
                    });
                }
            }
        }
        let mut out = Vec::new();
        if let Some((value, color)) = self.threshold {
            let y = (h * (1.0 - share(value, (0.0, self.top)))).clamp(0.5, h - 0.5);
            out.extend(fx::relook(
                vec![Figure::Line {
                    points: vec![(0.0, y), (w, y)],
                    width: 1.0,
                    color,
                    dashed: true,
                }],
                look,
                w,
                h,
            ));
        }
        let a = if self.afterglow.is_finite() {
            self.afterglow.clamp(0.0, 1.0)
        } else {
            0.0
        };
        // On the GPU the trail is the ghost and the bloom the halo (`light`).
        if a > 0.0 && !gpu {
            out.extend(fx::relook(persistence(&[ghost], 0.35 * a), look, w, h));
        }
        out.extend(fx::relook(bars, look, w, h));
        if look == PaintMode::Flat && !gpu {
            out.extend(glow(&lit, 3.0, 0.4, w, h));
        }
        // The spike's marker: a small triangle over its middle, at the top edge.
        if let Some((first, last, color)) = self.spike {
            let (x0, _, _, _) = self.bar(first, 1.0, w, h);
            let (x1, _, bw, _) = self.bar(last.min(self.values.len() - 1), 1.0, w, h);
            let mid = ((x0 + x1 + bw) / 2.0).clamp(4.0, w - 4.0);
            out.extend(fx::relook(
                vec![Figure::Area {
                    points: vec![(mid - 4.0, 0.0), (mid + 4.0, 0.0), (mid, 5.0)],
                    color: with_alpha(color, color.a.min(1.0) * pop.min(1.0)),
                }],
                look,
                w,
                h,
            ));
        }
        out.extend(fx::relook(lit, look, w, h));
        out
    }

    fn light(&self, look: PaintMode, w: f32, h: f32) -> Option<Light> {
        if look != PaintMode::Flat || !self.fx.is_gpu() || w <= 0.0 || h <= 0.0 {
            return None;
        }
        let emitters = self
            .lit_bars(w, h)
            .into_iter()
            .filter(|(.., bh, _)| *bh > 0.0)
            .map(|(x, y, bw, bh, color)| Emitter::rect(x, y, bw, bh, color))
            .collect();
        let light = Light::new(emitters, SPIKE_BLOOM);
        let light = match self.trail {
            Some((key, now)) => light.trail(Trail::P31, key, now),
            None => light,
        };
        (!light.is_dark()).then_some(light)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn bars() -> SpikeBars {
        let values = (0..48)
            .map(|i| {
                1.0 + 0.5 * (i as f32 * 0.4).sin() + if (33..36).contains(&i) { 1.6 } else { 0.0 }
            })
            .collect();
        SpikeBars::new(values, 4.0, rgb(0xa8d84a))
            .spike(33, 35, rgb(0xff7a3d))
            .threshold(2.5, rgb(0xff5a4e))
    }

    #[test]
    fn the_spike_pops_past_its_height_and_its_ghost_holds_the_overshoot() {
        let b = bars();
        let (_, _, _, rest) = b.bar(34, 1.0, 300.0, 100.0);
        let (_, _, _, over) = b.bar(34, OVERSHOOT, 300.0, 100.0);
        assert!(over > rest);
        assert_eq!(b.bar(34, 0.0, 300.0, 100.0).3, 0.0);
        let without = bars().shapes(PaintMode::Flat, 300.0, 100.0).len();
        let with = bars()
            .afterglow(1.0)
            .shapes(PaintMode::Flat, 300.0, 100.0)
            .len();
        assert_eq!(with, without + 3);
    }

    #[test]
    fn on_the_gpu_the_spike_drops_its_painted_halo_and_ghost_and_lights_its_bars() {
        let painted = bars().pop(1.1).afterglow(0.8);
        let gpu = painted.clone().fx(GlowPath::Gpu).trail(9, 1.25);
        let (p, g) = (
            painted.shapes(PaintMode::Flat, 300.0, 100.0).len(),
            gpu.shapes(PaintMode::Flat, 300.0, 100.0).len(),
        );
        assert_eq!(
            p,
            g + 3 + 6,
            "three ghosts and two halo layers of three bars fewer"
        );
        if cfg!(target_os = "macos") {
            let light = gpu.light(PaintMode::Flat, 300.0, 100.0).expect("a light");
            assert_eq!(light.emitters.len(), 3, "the three spike bars");
            assert_eq!((light.key, light.time), (9, 1.25));
            assert!(light.trail.is_some());
        }
        assert!(
            gpu.light(PaintMode::Crt, 300.0, 100.0).is_none(),
            "the CRT look carries its own"
        );
        assert!(painted.light(PaintMode::Flat, 300.0, 100.0).is_none());
    }

    #[test]
    fn every_look_paints_inside_the_box_and_only_ascii_writes() {
        for look in PaintMode::ALL {
            let shapes = bars().pop(1.1).afterglow(0.6).shapes(look, 320.0, 110.0);
            assert!(!shapes.is_empty(), "{look:?}");
            fx::inside(&shapes, 320.0, 110.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
            assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
        }
    }
}
