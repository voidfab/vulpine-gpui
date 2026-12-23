//! Small, clock-free signal displays. Place alongside the actual reading:
//! the trace is decoration, not a substitute for the accessible text.

use gpui::{
    canvas, fill, point, px, size, Bounds, IntoElement, PathBuilder, Pixels, Point, Rgba, Styled,
    Window,
};

use crate::theme::{ink, Tone};

fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a: c.a * a, ..c }
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0., 1.);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn lamp(w: &mut Window, at: Point<Pixels>, radius: f32, c: Rgba) {
    let r = px(radius);
    w.paint_quad(fill(Bounds::new(at - point(r, r), size(r * 2., r * 2.)), c).corner_radii(r));
}

fn wire(w: &mut Window, points: &[Point<Pixels>], width: f32, color: Rgba) {
    if points.len() < 2 {
        return;
    }
    let mut p = PathBuilder::stroke(px(width));
    p.move_to(points[0]);
    for at in &points[1..] {
        p.line_to(*at);
    }
    if let Ok(path) = p.build() {
        w.paint_path(path, color);
    }
}

/// The path a signal takes to a peer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SignalRoute {
    Direct,
    Relay,
    Offline,
}

/// One circuit between two sockets. A relay lifts the middle of the
/// conductor; an open circuit reflects the pulse at the break. `phase`
/// runs from zero to one on a change; pass one for a still.
pub fn route_trace(route: SignalRoute, phase: f32) -> impl IntoElement {
    let c = ink(match route {
        SignalRoute::Direct => Tone::Ok,
        SignalRoute::Relay => Tone::Warn,
        SignalRoute::Offline => Tone::Bad,
    });
    let ground = ink(Tone::Muted);
    let white = ink(Tone::Strong);
    canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            let width = f32::from(b.size.width);
            let height = f32::from(b.size.height);
            let k = (height / 42.).min(width / 130.);
            if k <= 0. {
                return;
            }
            let t = phase.clamp(0., 1.);
            let rise = (t * 4.).min(1.);
            let bend = if route == SignalRoute::Relay {
                rise * rise * (3. - 2. * rise)
            } else {
                0.
            };
            let at = |x: f32, y: f32| {
                b.origin
                    + point(
                        px(10. * k + (width - 20. * k) * x),
                        px(height * 0.5 + y * k),
                    )
            };
            let track = |u: f32| {
                let shoulder = ((0.29 - (u - 0.5).abs()) / 0.16).clamp(0., 1.);
                at(
                    u,
                    bend * (5. - 13. * shoulder * shoulder * (3. - 2. * shoulder)),
                )
            };
            for i in 1..24 {
                let u = i as f32 / 24.;
                lamp(window, at(u, 0.), 0.9 * k, alpha(ground, 0.48));
            }
            let offline = route == SignalRoute::Offline;
            let left = if offline { 0.42 } else { 1. };
            let path: [_; 49] = std::array::from_fn(|i| track(left * i as f32 / 48.));
            for (weight, a) in [(7., 0.07), (3., 0.18), (1.35, 0.95)] {
                wire(window, &path, weight * k, alpha(c, a));
            }
            if offline {
                wire(
                    window,
                    &[track(0.58), track(1.)],
                    1.4 * k,
                    alpha(ground, 0.55),
                );
                let p = track(0.5);
                for s in [-1., 1.] {
                    let offset = point(px(4. * k), px(s * 4. * k));
                    wire(window, &[p - offset, p + offset], 1.8 * k, c);
                }
            }
            let run = (t - 0.11) / 0.71;
            if route == SignalRoute::Relay {
                let p = track(0.5);
                let contact = (1. - (run - 0.5).abs() * 5.).max(0.);
                lamp(
                    window,
                    p,
                    (10. + contact * 5.) * k,
                    alpha(c, contact * 0.27),
                );
                let r = px(6. * k);
                let x = point(r, px(0.));
                let y = point(px(0.), r);
                wire(window, &[p - x, p - y, p + x, p + y, p - x], 1.5 * k, c);
                lamp(window, p, 2.6 * k, c);
            }
            let hit = if offline { 0.5 } else { 1. };
            let flare = (1. - (run - hit).abs() * 6.).max(0.) * ((1. - t) * 7.).min(1.);
            for (u, color) in [(0., c), (1., if offline { ground } else { c })] {
                let p = track(u);
                if u == 1. && offline {
                    lamp(window, p, 3.6 * k, alpha(ground, 0.55));
                    continue;
                }
                let color = if u == 0. {
                    color
                } else {
                    mix(ground, color, ((run - 0.90) * 10.).clamp(0., 1.))
                };
                lamp(window, p, 7. * k, alpha(color, 0.18));
                lamp(window, p, 3.6 * k, color);
                if u == 0. || run >= 1. {
                    lamp(window, p, 1.6 * k, white);
                }
            }
            if flare > 0. {
                lamp(
                    window,
                    track(left),
                    (8. + 7. * (1. - flare)) * k,
                    alpha(c, flare * 0.32),
                );
            }
            // Each tail sample takes the same route, including the reflection.
            if run > 0. && run < 1.22 {
                let packet = |q: f32| {
                    track(if offline {
                        left * (1. - (2. * q - 1.).abs())
                    } else {
                        q
                    })
                };
                for i in 0..20 {
                    let a = i as f32 / 20.;
                    let q = run - (1. - a) * 0.22;
                    if q > 0. && q < 1. {
                        lamp(
                            window,
                            packet(q),
                            k * (1. + a * 1.4),
                            alpha(mix(c, white, a * a), a),
                        );
                    }
                }
                if run < 1. {
                    for (r, color) in [(10., alpha(c, 0.18)), (5., c), (3., white)] {
                        lamp(window, packet(run), r * k, color);
                    }
                }
            }
        },
    )
    .size_full()
}

/// A decorative voiceprint for a determinate download. The same envelope
/// is engraved into the empty track. Only the bars behind `shown` light up;
/// the retained part of a resumed transfer keeps a quieter finish.
/// `scan` sweeps a highlight over the *filled* portion; one is at rest.
pub fn voiceprint(shown: f32, retained: f32, scan: f32) -> impl IntoElement {
    let start = ink(Tone::Info);
    let finish = ink(Tone::Ok);
    let white = ink(Tone::Strong);
    let dim = ink(Tone::Muted);
    canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            let w = f32::from(b.size.width);
            let h = f32::from(b.size.height);
            if w < 8. || h < 8. {
                return;
            }
            let n = (w / 5.).clamp(8., 160.) as usize;
            let step = w / n as f32;
            let f = shown.clamp(0., 1.);
            for i in 0..n {
                let u = (i as f32 + 0.5) / n as f32;
                let peak = |at: f32, span: f32| (-((u - at) / span).powi(2)).exp();
                let wave = peak(0.14, 0.067) * 0.62
                    + peak(0.35, 0.10) * 0.93
                    + peak(0.62, 0.048) * 0.71
                    + peak(0.78, 0.085) * 0.82
                    + peak(0.92, 0.035) * 0.32;
                let amp = wave * (0.4 + 0.6 * (u * 98. + (u * 63.).sin()).cos().abs());
                let lit = u <= f;
                let rim = if lit && f < 1. {
                    (1. - (f - u) * 18.).max(0.)
                } else {
                    0.
                };
                let flash = if lit && scan < 1. {
                    (1. - (scan * 1.3 - 0.15 - u).abs() * 7.).max(0.)
                } else {
                    0.
                };
                let gain = rim.max(flash);
                let color = if !lit {
                    alpha(dim, 0.35)
                } else if u < retained {
                    alpha(start, 0.52)
                } else {
                    mix(mix(start, finish, u), white, gain)
                };
                let height = (h * (0.085 + amp * 0.78 + 0.16 * rim + 0.38 * flash)).min(h);
                let center = b.origin + point(px(u * w), px(h / 2.));
                for (width, a) in [(1.9, 0.09), (0.65, 1.)] {
                    if a < 1. && !lit {
                        continue;
                    }
                    let half = point(px(step * width * 0.5), px(height * 0.5));
                    window.paint_quad(
                        fill(
                            Bounds::new(center - half, size(half.x * 2., half.y * 2.)),
                            alpha(color, a),
                        )
                        .corner_radii(half.x),
                    );
                }
            }
        },
    )
    .size_full()
}
