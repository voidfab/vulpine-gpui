//! level_bars: a voice-level meter, bars with caps that hang and fall, over an unlit backdrop that shows the colour
//! each height will reach. The motion is `vulpine_gpui_motion::ballistics` (an instant rise, a steady fall, caps on a
//! compounding velocity, the same at any frame rate); the colour is a `vulpine_gpui_motion::ballistics::Ramp`, a
//! function of height on the meter, never of a bar's own level.
//!
//! - Each bar is a column of [`LevelBars::cells`] cells; a cell under its bar's top is lit in the ramp's colour at its
//!   height, the rest are the same colour dimmed ([`UNLIT`]); the cap is a bright line at its own height.
//! - **0 frames at rest.** It asks for a frame only while a bar or a cap is above 0 ([`LevelBars::frames_asked`]).
//! - **Reduce Motion** (its own switch, `App::reduce_motion`, or a native gate's `presence::land_at_once`): no caps, and
//!   the bars show the level as it is, asking no frame of their own.
//!
//! Levels and colours in, no app types. Drawing only: the host's words say the level.

use std::rc::Rc;
use std::time::Instant;

use gpui::{
    canvas, div, point, px, size, Bounds, Context, IntoElement, ParentElement, Pixels, Render,
    Rgba, Styled, Window,
};
use vulpine_gpui_motion::ballistics::{Ballistics, Ramp};

#[path = "level_phosphor.rs"]
mod phosphor;

/// The unlit backdrop's strength, of the ramp's colour.
pub const UNLIT: f32 = 0.16;
/// A step longer than this is read as this (a stall resumes calmly).
const MAX_STEP: f32 = 0.05;

/// The meter's default ramp: cool at the floor, the accent in the middle, hot at the top.
pub fn default_ramp() -> Ramp {
    Ramp::new(&[
        (0.0, [0.37, 0.78, 0.75, 1.0]),
        (0.6, [0.65, 0.55, 1.0, 1.0]),
        (1.0, [1.0, 0.48, 0.24, 1.0]),
    ])
}

/// Where a meter reads its levels each draw (a host's voice), instead of [`LevelBars::set_levels`].
pub type Source = Rc<dyn Fn() -> Vec<f32>>;

/// A bar meter over `bins` levels.
pub struct LevelBars {
    source: Option<Source>,
    meter: Ballistics,
    levels: Vec<f32>,
    ramp: Ramp,
    phosphor: bool,
    cells: usize,
    /// How many times the default meter's pixel lengths (the gaps, the cap's line) this one draws.
    scale: f32,
    reduced: bool,
    manual: bool,
    last: Option<Instant>,
    pending_dt: f32,
    frames_asked: usize,
}

impl LevelBars {
    /// `bins` bars, the formulas' falloffs (a bar falls `falloff / 16` a reference frame, a cap starts at
    /// `peak_falloff / 16`), the default ramp, 12 cells a bar.
    pub fn new(bins: usize, falloff: f32, peak_falloff: f32) -> LevelBars {
        LevelBars {
            source: None,
            meter: Ballistics::new(falloff, peak_falloff),
            levels: vec![0.0; bins],
            ramp: default_ramp(),
            phosphor: false,
            cells: 12,
            scale: 1.0,
            reduced: false,
            manual: false,
            last: None,
            pending_dt: 0.0,
            frames_asked: 0,
        }
    }

    /// Reads its levels from `source` at each draw, and asks frames while the source is not silent or a bar or cap is
    /// still up; a host notifies the meter when its voice starts.
    pub fn with_source(mut self, source: impl Fn() -> Vec<f32> + 'static) -> Self {
        self.source = Some(Rc::new(source));
        self
    }

    pub fn with_ramp(mut self, ramp: Ramp) -> Self {
        self.ramp = ramp;
        self
    }

    pub fn with_cells(mut self, cells: usize) -> Self {
        self.cells = cells.max(1);
        self
    }

    /// Light each segment like a recessed diode. The afterimage spans only
    /// the gap between a falling bar and its peak, with no independent clock.
    pub fn with_phosphor(mut self) -> Self {
        self.phosphor = true;
        self
    }

    /// The meter's fixed lengths (the gap between bars and cells, the cap's 2 px line) drawn `scale` times as large,
    /// for a meter laid out much larger than a status row's: at 1 it is the meter as it was.
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale.max(0.01);
        self
    }

    /// [`LevelBars::with_scale`] on a live view (a stage that was resized); a change draws once.
    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        let scale = scale.max(0.01);
        if (scale - self.scale).abs() > f32::EPSILON {
            self.scale = scale;
            cx.notify();
        }
    }

    pub fn with_reduced_motion(mut self, on: bool) -> Self {
        self.reduced = on;
        self
    }

    /// Time moves only through [`LevelBars::advance`].
    pub fn with_manual_clock(mut self) -> Self {
        self.manual = true;
        self
    }

    /// The levels now (0..1, one a bar; fewer or more bars follow).
    pub fn set_levels(&mut self, levels: &[f32], cx: &mut Context<Self>) {
        if levels != self.levels.as_slice() {
            self.levels = levels.to_vec();
            cx.notify();
        }
    }

    /// `dt` seconds on (a manual clock's only time).
    pub fn advance(&mut self, dt: f32, cx: &mut Context<Self>) {
        self.pending_dt += dt.max(0.0);
        cx.notify();
    }

    pub fn cells(&self) -> usize {
        self.cells
    }

    /// Every bar and cap at 0 and no level in.
    pub fn at_rest(&self) -> bool {
        self.meter.at_rest() && self.levels.iter().all(|&l| l <= 0.0)
    }

    pub fn frames_asked(&self) -> usize {
        self.frames_asked
    }

    /// The bars' and caps' heights now.
    pub fn heights(&self) -> (&[f32], &[f32]) {
        (self.meter.bars(), self.meter.caps())
    }
}

impl Render for LevelBars {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // a gate holds a live meter still; a manual clock is driven by its host, which a gate does not hold
        let gate_holds = !self.manual && crate::presence::gate_lands_at_once();
        let reduced = self.reduced || cx.reduce_motion() || gate_holds;
        let dt = if self.manual {
            std::mem::take(&mut self.pending_dt)
        } else {
            let now = Instant::now();
            let dt = self
                .last
                .map_or(0.0, |l| now.duration_since(l).as_secs_f32());
            self.last = Some(now);
            dt
        };
        let dt = dt.clamp(0.0, MAX_STEP);
        if let Some(source) = &self.source {
            self.levels = source();
        }
        let sounding = self.levels.iter().any(|&l| l > 0.0);
        let (bars, caps): (Vec<f32>, Vec<f32>) = if reduced {
            self.meter.clear();
            let bars: Vec<f32> = self.levels.iter().map(|l| l.clamp(0.0, 1.0)).collect();
            (bars, Vec::new())
        } else {
            self.meter.step(&self.levels, dt);
            (self.meter.bars().to_vec(), self.meter.caps().to_vec())
        };
        if !reduced && (!self.meter.at_rest() || (self.source.is_some() && sounding)) {
            self.frames_asked += 1;
            window.request_animation_frame();
        } else if !self.manual {
            self.last = None;
        }
        let ramp = self.ramp.clone();
        let cells = self.cells;
        let scale = self.scale;
        let phosphor = self.phosphor;
        div().size_full().child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    paint_meter(window, bounds, &bars, &caps, &ramp, cells, scale, phosphor)
                },
            )
            .size_full(),
        )
    }
}

fn rgba(c: [f32; 4], alpha: f32) -> Rgba {
    Rgba {
        r: c[0],
        g: c[1],
        b: c[2],
        a: c[3] * alpha,
    }
}

/// The bars, their caps and the unlit backdrop into `bounds`.
pub fn paint(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    bars: &[f32],
    caps: &[f32],
    ramp: &Ramp,
    cells: usize,
) {
    paint_scaled(window, bounds, bars, caps, ramp, cells, 1.0);
}

/// The gap between two bars and between two cells, and the cap's thickness (px), for a meter `w` by `h` of `n` bars
/// and `cells` cells at `scale`: at 1, the meter's lengths as they always were.
pub fn lengths(w: f32, h: f32, n: usize, cells: usize, scale: f32) -> (f32, f32, f32) {
    let gap = (w / n.max(1) as f32 * 0.25).clamp(scale, 6.0 * scale);
    let cell_gap = (h / cells.max(1) as f32 * 0.2).clamp(scale, 3.0 * scale);
    (gap, cell_gap, 2.0 * scale)
}

/// [`paint`] with the meter's fixed lengths `scale` times as large ([`LevelBars::with_scale`]).
pub fn paint_scaled(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    bars: &[f32],
    caps: &[f32],
    ramp: &Ramp,
    cells: usize,
    scale: f32,
) {
    paint_meter(window, bounds, bars, caps, ramp, cells, scale, false);
}

#[allow(clippy::too_many_arguments)]
fn paint_meter(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    bars: &[f32],
    caps: &[f32],
    ramp: &Ramp,
    cells: usize,
    scale: f32,
    phosphor: bool,
) {
    let n = bars.len().max(1);
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if w <= 0.0 || h <= 0.0 || cells == 0 {
        return;
    }
    let (gap, cell_gap, cap_h) = lengths(w, h, n, cells, scale);
    let bar_w = (w - gap * (n as f32 - 1.0)) / n as f32;
    let cell_h = (h - cell_gap * (cells as f32 - 1.0)) / cells as f32;
    if phosphor && (bar_w <= 0. || cell_h <= 0.) {
        return;
    }
    let (left, bottom) = (f32::from(bounds.left()), f32::from(bounds.bottom()));
    for (i, &bar) in bars.iter().enumerate() {
        let x = left + i as f32 * (bar_w + gap);
        for c in 0..cells {
            // a cell's height on the meter is its middle's: the colour a bar reaching it will show
            let at = (c as f32 + 0.5) / cells as f32;
            let lit = (c as f32 + 1.0) / cells as f32 <= bar + 0.5 / cells as f32;
            let y = bottom - (c as f32 + 1.0) * cell_h - c as f32 * cell_gap;
            let colour = if lit {
                rgba(ramp.at(at), 1.0)
            } else {
                rgba(ramp.unlit(at, UNLIT), 1.0)
            };
            let rect = Bounds::new(point(px(x), px(y)), size(px(bar_w), px(cell_h)));
            if phosphor {
                phosphor::cell(window, rect, colour, lit, scale);
            } else {
                window.paint_quad(gpui::fill(rect, colour));
            }
        }
        if let Some(&cap) = caps.get(i).filter(|c| **c > 0.0) {
            if phosphor {
                let column = Bounds::new(point(px(x), bounds.top()), size(px(bar_w), px(h)));
                phosphor::peak(window, column, bar, cap, rgba(ramp.at(cap), 1.), scale);
                continue;
            }
            let y = bottom - cap * h;
            window.paint_quad(gpui::fill(
                Bounds::new(point(px(x), px(y - cap_h)), size(px(bar_w), px(cap_h))),
                rgba(ramp.at(cap), 1.0),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ramp_colours_by_height_cool_to_hot() {
        let ramp = default_ramp();
        let (floor, top) = (ramp.at(0.0), ramp.at(1.0));
        assert!(floor[2] > floor[0], "cool at the floor");
        assert!(top[0] > top[2], "hot at the top");
        assert_eq!(&ramp.unlit(0.3, UNLIT)[..3], &ramp.at(0.3)[..3]);
    }

    #[test]
    fn a_scale_of_one_keeps_the_meters_lengths_and_a_larger_one_grows_them() {
        // The status row's meter (40 by 16, 5 bars, 12 cells) and a wide one, as they were before the scale
        assert_eq!(lengths(40.0, 16.0, 5, 12, 1.0), (2.0, 1.0, 2.0));
        assert_eq!(lengths(640.0, 240.0, 16, 12, 1.0), (6.0, 3.0, 2.0));
        // three times the lengths on a stage three times the size: the same meter, enlarged
        assert_eq!(lengths(1920.0, 720.0, 16, 12, 3.0), (18.0, 9.0, 6.0));
        // nothing divides by zero
        let (gap, cell_gap, cap) = lengths(0.0, 0.0, 0, 0, 1.0);
        assert!(gap.is_finite() && cell_gap.is_finite() && cap == 2.0);
    }
}
