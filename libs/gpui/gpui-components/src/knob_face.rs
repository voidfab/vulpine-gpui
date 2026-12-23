//! The dial's illuminated scale. All geometry follows the displayed value, including
//! during a captured drag. No clock, additional element or independent animation.

use super::*;
use gpui::{fill, linear_color_stop, linear_gradient, size, Background};

const ARC_RADIUS: f32 = 17.5;
const ARC_STROKE: f32 = 2.5;
const TICK_STROKE: f32 = 2.0;
// Seven o'clock clockwise to five o'clock, zero at twelve.
const ARC_START: f32 = -3.0 * std::f32::consts::FRAC_PI_4;
const ARC_SWEEP: f32 = 3.0 * std::f32::consts::FRAC_PI_2;

fn arc_point(center: Point<Pixels>, radius: f32, angle: f32) -> Point<Pixels> {
    point(
        center.x + px(radius * angle.sin()),
        center.y - px(radius * angle.cos()),
    )
}

/// An arc as cubic segments of at most 90 degrees, angles in radians clockwise from twelve o'clock.
fn arc_path(builder: &mut PathBuilder, center: Point<Pixels>, radius: f32, from: f32, to: f32) {
    let sweep = to - from;
    if sweep.abs() < f32::EPSILON {
        return;
    }
    builder.move_to(arc_point(center, radius, from));
    let segments = (sweep.abs() / std::f32::consts::FRAC_PI_2).ceil() as u32;
    for i in 1..=segments {
        let a = from + sweep * (i - 1) as f32 / segments as f32;
        let b = from + sweep * i as f32 / segments as f32;
        let k = 4.0 / 3.0 * ((b - a) / 4.0).tan() * radius;
        let start = arc_point(center, radius, a);
        let end = arc_point(center, radius, b);
        builder.cubic_bezier_to(
            end,
            point(start.x + px(a.cos() * k), start.y + px(a.sin() * k)),
            point(end.x - px(b.cos() * k), end.y - px(b.sin() * k)),
        );
    }
}

fn stroke(window: &mut Window, color: Rgba, width: f32, build: impl FnOnce(&mut PathBuilder)) {
    let mut builder = PathBuilder::stroke(px(width));
    build(&mut builder);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn disc(window: &mut Window, at: Point<Pixels>, radius: f32, color: impl Into<Background>) {
    let r = px(radius);
    let bounds = Bounds::new(point(at.x - r, at.y - r), size(r * 2.0, r * 2.0));
    window.paint_quad(fill(bounds, color).corner_radii(r));
}

impl Dial {
    pub(super) fn paint_face(&self, center: Point<Pixels>, window: &mut Window, cx: &App) {
        let state = self.state.read(cx);
        let shown = state.shown(self.value);
        let position = self.range.position(shown);
        let fine = state.drag.is_some_and(|drag| drag.fine);
        let engaged = state.dragging() && !self.disabled;
        let seated = self.magnetic && !fine && shown == self.range.value(0.5);
        let k = self.scale;
        let angle = |p: f32| ARC_START + ARC_SWEEP * p;
        let from = angle(if self.bipolar { 0.5 } else { 0.0 });
        let to = angle(position);
        let (track, light, index) = if self.disabled {
            (
                rgb(theme::SLATE_800),
                rgb(theme::SLATE_500),
                rgb(theme::SLATE_500),
            )
        } else {
            (rgb(theme::SLATE_700), ink(Tone::Accent), ink(Tone::Strong))
        };
        let tint = |a| Rgba { a, ..light };
        let arc = |b: &mut PathBuilder| arc_path(b, center, ARC_RADIUS * k, from, to);
        if engaged {
            stroke(window, tint(0.22), 5.0 * k, arc);
        }
        stroke(window, track, ARC_STROKE * k, |b| {
            arc_path(b, center, ARC_RADIUS * k, ARC_START, ARC_START + ARC_SWEEP)
        });
        stroke(window, light, ARC_STROKE * k, arc);

        // One path for the entire scale. Keep minor graduations apart even at row size.
        let divisions = if k < 0.9 {
            12
        } else if fine && k >= 1.5 {
            48
        } else {
            24
        };
        stroke(window, if engaged { light } else { track }, 0.65 * k, |b| {
            for i in 0..=divisions {
                let theta = angle(i as f32 / divisions as f32);
                let major = i % (divisions / 6) == 0;
                b.move_to(arc_point(center, 15.0 * k, theta));
                b.line_to(arc_point(
                    center,
                    if major { 12.5 } else { 13.8 } * k,
                    theta,
                ));
            }
        });

        // A bright shoulder above a recessed cap. Its center light marks the magnetic stop.
        let ramp = |top: Rgba, bottom: Rgba| {
            linear_gradient(
                165.0,
                linear_color_stop(top, 0.0),
                linear_color_stop(bottom, 1.0),
            )
        };
        let base = rgb(theme::SLATE_800);
        disc(
            window,
            center,
            11.2 * k,
            ramp(track.blend(gpui::rgba(0xffffff55)), base),
        );
        disc(
            window,
            center,
            10.5 * k,
            ramp(track, base.blend(gpui::rgba(0x00000066))),
        );
        if seated && !self.disabled {
            disc(window, center, 4.0 * k, tint(0.24));
            disc(window, center, 2.0 * k, light);
        }
        let tip = arc_point(center, ARC_RADIUS * k, to);
        stroke(window, index, TICK_STROKE * k, |b| {
            b.move_to(arc_point(center, 6.5 * k, to));
            b.line_to(tip);
        });
        if engaged {
            disc(window, tip, 3.0 * k, tint(0.4));
        }
        disc(window, tip, 1.6 * k, index);
    }
}
