//! Presentation-only instruments. No feed names, host clock or domain model.
//! Each plot takes a stable id, its reading and an optional animation time.

use crate::{parts::with_alpha as alpha, Tones};
use gpui::{
    canvas, fill, point, px, size, App, Bounds, ElementId, IntoElement, PathBuilder, Pixels, Point,
    Rgba, Styled, Window,
};

#[path = "plot_distributions.rs"]
pub mod distributions;
#[path = "plot_funnel.rs"]
mod flow;
#[path = "plot_indicators.rs"]
pub mod indicators;
#[path = "plot_matrix.rs"]
pub mod matrix;
#[path = "plot_network.rs"]
mod network;
#[path = "plot_scope.rs"]
mod polar;
#[path = "plot_radial.rs"]
mod radial;
#[path = "plot_summaries.rs"]
pub mod summaries;
#[path = "plot_traces.rs"]
pub mod traces;
pub use flow::{funnel, heights, COL, FUNNEL_H, FUNNEL_W, THIN};
pub use network::{Branch, Network, WeightedLink};
pub use polar::{reach, RadarScope, Return, ScopeEcho};
pub use radial::{signal_cells, Radial};

/// A sample, not its paint or the host's frame timestamp, starts the clock.
/// Parking cancels the run, so lifting Reduce Motion cannot revive it.
struct Run<K> {
    sample: Option<K>,
    start: Option<f64>,
}

impl<K: PartialEq> Run<K> {
    fn tick(&mut self, key: K, now: Option<f64>) -> f32 {
        if self.sample.as_ref() != Some(&key) {
            self.sample = Some(key);
            self.start = now;
        }
        if let (Some(start), Some(now)) = (self.start, now) {
            let phase = (now - start) / 1.24;
            if (0.0..1.).contains(&phase) {
                return phase as f32;
            }
        }
        self.start = None;
        1.
    }
}

fn phase<K: PartialEq + 'static>(
    id: &'static str,
    key: K,
    now: Option<f64>,
    window: &mut Window,
    app: &mut App,
) -> f32 {
    let held = window.use_keyed_state(ElementId::Name(format!("{id}-plot").into()), app, |_, _| {
        std::cell::RefCell::new(Run {
            sample: None,
            start: None,
        })
    });
    let t = held.read(app).borrow_mut().tick(key, now);
    if t < 1. {
        window.request_animation_frame();
    }
    t
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let u = t.clamp(0., 1.);
    Rgba {
        r: a.r + (b.r - a.r) * u,
        g: a.g + (b.g - a.g) * u,
        b: a.b + (b.b - a.b) * u,
        a: a.a + (b.a - a.a) * u,
    }
}

#[derive(Default)]
struct Travel {
    target: Vec<f32>,
    origin: Vec<f32>,
    start: Option<f64>,
    opening: bool,
}

impl Travel {
    fn phase(&self, now: Option<f64>) -> f32 {
        self.start.zip(now).map_or(1., |(start, now)| {
            let elapsed = now - start;
            if (0.0..0.9).contains(&elapsed) {
                (elapsed / 0.9) as f32
            } else {
                1.
            }
        })
    }

    fn sample(&self, phase: f32) -> Vec<f32> {
        if phase >= 1. {
            return self.target.clone();
        }
        let u = phase * phase * (3. - 2. * phase);
        self.origin
            .iter()
            .zip(&self.target)
            .map(|(a, b)| a * (1. - u) + b * u)
            .collect()
    }

    fn tick(&mut self, values: &[f32], now: Option<f64>) -> Vec<f32> {
        if self.target != values {
            self.opening = self.target.is_empty();
            self.origin = self.sample(self.phase(now));
            self.origin.resize(values.len(), 0.);
            self.target.clear();
            self.target.extend_from_slice(values);
            self.start = now;
        }
        let phase = self.phase(now);
        if phase >= 1. {
            self.start = None;
        }
        self.sample(phase)
    }
}

/// Interpolated marks. Text, accessibility values and decisions always use
/// the actual sample. Keep indices stable across samples, or key per item.
pub struct MotionSample {
    pub levels: Vec<f32>,
    pub phase: f32,
    pub opening: bool,
}

/// A parked clock never requests another frame. A new target starts from
/// the current reading, not the previous destination.
pub fn travel(
    id: &str,
    values: &[f32],
    now: Option<f64>,
    window: &mut Window,
    app: &mut App,
) -> MotionSample {
    let held = window.use_keyed_state(
        ElementId::Name(format!("{id}-travel").into()),
        app,
        |_, _| std::cell::RefCell::new(Travel::default()),
    );
    let mut run = held.read(app).borrow_mut();
    let valid = values.iter().all(|x| x.is_finite());
    let clean;
    let values = if valid {
        values
    } else {
        clean = values
            .iter()
            .map(|&v| if v.is_finite() { v } else { 0. })
            .collect::<Vec<_>>();
        &clean
    };
    let levels = run.tick(values, now);
    let phase = run.phase(now);
    if phase < 1. {
        window.request_animation_frame();
    }
    MotionSample {
        levels,
        phase,
        opening: run.opening,
    }
}

fn at(o: Point<Pixels>, x: f32, y: f32) -> Point<Pixels> {
    o + point(px(x), px(y))
}

fn dot(w: &mut Window, p: Point<Pixels>, r: f32, c: Rgba) {
    let r = px(r);
    w.paint_quad(fill(Bounds::new(p - point(r, r), size(r * 2., r * 2.)), c).corner_radii(r));
}

fn beam(w: &mut Window, pts: impl IntoIterator<Item = Point<Pixels>>, width: f32, c: Rgba) {
    let mut points = pts.into_iter();
    let Some(p) = points.next() else { return };
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(p);
    for q in points {
        path.line_to(q)
    }
    if let Ok(path) = path.build() {
        w.paint_path(path, c);
    }
}

fn spark(w: &mut Window, p: Point<Pixels>, r: f32, c: Rgba, light: Rgba, gain: f32) {
    if gain <= 0. {
        return;
    }
    for (scale, a, ink) in [
        (3.8, 0.055, c),
        (2.5, 0.12, c),
        (1.6, 0.38, c),
        (1., 1., c),
        (0.54, 1., light),
    ] {
        dot(w, p, r * scale, alpha(ink, a * gain));
    }
}

#[cfg(test)]
mod tests {
    use super::flow::profile;
    use super::network::Cable;
    use super::*;

    #[test]
    fn new_event_keeps_existing_positions() {
        let mut m = Travel::default();
        m.tick(&[0.2, 0.7], None);
        assert_eq!(&m.tick(&[0.2, 0.7, 1.], Some(1.))[..2], &[0.2, 0.7]);
    }

    #[test]
    fn comparison_reverses_from_current_position() {
        let mut m = Travel::default();
        m.tick(&[90., 10.], Some(0.));
        let mid = m.tick(&[90., 10.], Some(0.4));
        assert!(mid[0] > 0. && mid[0] < 90.);
        assert_eq!(m.tick(&[10., 90.], Some(0.4)), mid);
    }

    #[test]
    fn area_does_not_collapse_on_rebalance() {
        let mut m = Travel::default();
        m.tick(&[0.2, 0.8], None);
        m.tick(&[0.6, 0.4], Some(0.));
        let mid = m.tick(&[0.6, 0.4], Some(0.45));
        assert!((mid.iter().sum::<f32>() - 1.).abs() < 1e-5);
    }

    #[test]
    fn indicator_parks_without_a_late_wake() {
        let mut m = Travel::default();
        m.tick(&[1.], Some(0.));
        assert_eq!(m.tick(&[1.], Some(0.95)), [1.]);
        assert_eq!(m.start, None);
        assert_eq!(m.tick(&[0.5], None), [0.5]);
        assert_eq!(m.tick(&[0.5], Some(1.)), [0.5]);
        assert_eq!(m.start, None);
    }

    #[test]
    fn spark_plots_interrupt_and_park_without_a_restart() {
        let mut run = Run {
            sample: None,
            start: None,
        };
        assert_eq!(run.tick(1, Some(0.)), 0.);
        assert!(run.tick(1, Some(0.5)) > 0.);
        assert_eq!(run.tick(2, Some(0.6)), 0.);
        assert_eq!(run.tick(2, None), 1.);
        assert_eq!(run.tick(2, Some(0.7)), 1.);
        assert_eq!(run.tick(3, Some(1.)), 0.);
        assert_eq!(run.tick(3, Some(2.5)), 1.);
        assert!(run.start.is_none());
    }

    #[test]
    fn ports_meet_and_travel_never_backtracks() {
        let curve = Cable::new([80., 20.], [170., 220.]);
        assert_eq!(curve.at(0.), [80., 20.]);
        assert_eq!(curve.at(1.), [170., 220.]);
        let mut prev = curve.at(0.);
        for i in 1..=30 {
            let p = curve.at(i as f32 / 30.);
            let d = (p[0] - prev[0]).hypot(p[1] - prev[1]);
            assert!(p[0] > prev[0] && (d - curve.length() / 30.).abs() < 0.35);
            prev = p;
        }
    }

    #[test]
    fn loss_closes_without_a_phantom_tail() {
        let h = heights(&[200, 100, 1, 0]);
        assert_eq!(h, [FUNNEL_H, FUNNEL_H * 0.5, THIN, 0.]);
        assert_eq!(heights(&[0; 4]), [0.; 4]);
        assert_eq!(profile(1., h[2], h[3]), 0.);
    }

    #[test]
    fn scope_respects_thresholds_and_bounded_scores() {
        assert!(reach(0.7) < reach(0.4));
        assert_eq!(reach(-0.1), 1.);
        assert_eq!(reach(1.2), 0.12);
    }
}
