//! Paint-only layers. The voice bends the filaments; the audio clock moves the reading light.

use std::f32::consts::TAU;
use std::ops::Range;

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, point, px, size, Bounds, IntoElement,
    PathBuilder, Pixels, Point, Rgba, Styled, TextLayout, Window,
};

use super::{blend, ink, Tone};

fn alpha(color: Rgba, a: f32) -> Rgba {
    Rgba {
        a: a * color.a,
        ..color
    }
}

fn bead(window: &mut Window, p: Point<Pixels>, radius: Pixels, color: Rgba) {
    let r = radius;
    window.paint_quad(
        fill(Bounds::new(p - point(r, r), size(r * 2., r * 2.)), color).corner_radii(r),
    );
}

pub(super) fn iris(k: f32, accent: Rgba, level: f32, seconds: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let center = bounds.center();
            let phase = if level > 0. {
                (seconds % 30.) * TAU / 3.
            } else {
                0.
            };
            let (violet, pearl) = (ink(Tone::Accent), ink(Tone::Strong));
            for i in 0..6 {
                bead(
                    window,
                    center,
                    px(k * (31. - i as f32 * 3.)),
                    alpha(accent, 0.018 + level * 0.025),
                );
            }
            // Closed, interlaced strands rather than a spinning disc. With no input
            // the deformation vanishes, including at different sampling rates.
            for i in 0..4 {
                let twist = i as f32 * TAU / 4.;
                let mut strand = PathBuilder::stroke(px(k * (0.85 + level * 0.4)));
                for j in 0..72 {
                    let a = j as f32 * TAU / 72.;
                    let ripple = (3. * a + phase + twist).sin() * 3.9
                        + (5. * a - 2. * phase + twist).cos() * 1.9;
                    let radius = 19.5 + i as f32 * 1.25 + level * (2.75 + ripple);
                    let p = center + point(px(k * a.cos() * radius), px(k * a.sin() * radius));
                    if j == 0 {
                        strand.move_to(p);
                    } else {
                        strand.line_to(p);
                    }
                }
                strand.close();
                let a = if i == 0 { pearl } else { accent };
                let ramp = linear_gradient(
                    50. + 90. * i as f32,
                    linear_color_stop(alpha(a, 0.8 + 0.2 * level), 0.),
                    linear_color_stop(alpha(violet, 0.18 + 0.28 * level), 1.),
                );
                if let Ok(path) = strand.build() {
                    window.paint_path(path, ramp);
                }
            }
            for i in -2..=2 {
                let x = i as f32;
                let amplitude = (1. - 0.22 * x.abs()) * (0.8 + 0.2 * (phase * 3. + x * 1.3).cos());
                let h = k * (4. + level * amplitude * 24.);
                let width = px(2.6 * k);
                let rect = Bounds::new(
                    center + point(px(4.8 * k * x) - width * 0.5, px(-0.5 * h)),
                    size(width, px(h)),
                );
                window.paint_quad(
                    fill(rect, blend(accent, pearl, amplitude * level)).corner_radii(width * 0.5),
                );
            }
        },
    )
    .size(px(68. * k))
    .flex_none()
}

pub(super) enum Trace {
    Arrival { end: usize, flash: f32 },
    Word { bytes: Range<usize>, progress: f32 },
}

impl Trace {
    pub(super) fn paint(self, layout: &TextLayout, k: f32, color: Rgba, window: &mut Window) {
        let (tip, power) = match self {
            Self::Arrival { end, flash } => {
                let Some(at) = layout.position_for_index(end) else {
                    return;
                };
                (at + point(px(8. * k), layout.line_height() * 0.55), flash)
            }
            Self::Word { bytes, progress } => {
                let (Some(a), Some(b)) = (
                    layout.position_for_index(bytes.start),
                    layout.position_for_index(bytes.end),
                ) else {
                    return;
                };
                // Don't bridge lines if a host wraps a long word. The text remains highlighted.
                if a.y != b.y || a.x == b.x {
                    return;
                }
                let start = a + point(px(0.), layout.line_height() - px(k));
                let tip = start + point((b.x - a.x) * progress, px(0.));
                let left = start.x.min(tip.x);
                let width = start.x.max(tip.x) - left;
                if width > px(0.) {
                    let tail = linear_gradient(
                        if a.x < b.x { 90. } else { 270. },
                        linear_color_stop(alpha(color, 0.14), 0.),
                        linear_color_stop(color, 1.),
                    );
                    window.paint_quad(
                        fill(
                            Bounds::new(point(left, start.y - px(k)), size(width, px(2. * k))),
                            tail,
                        )
                        .corner_radii(px(k)),
                    );
                }
                (tip, 1.)
            }
        };
        for (r, a) in [(8., 0.07), (5., 0.16), (2.6, 0.98)] {
            bead(window, tip, px(r * k), alpha(color, power * a));
        }
        bead(window, tip, px(1.35 * k), alpha(ink(Tone::Strong), power));
    }
}
