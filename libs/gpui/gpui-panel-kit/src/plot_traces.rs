//! Time rails. A read may light a track, but only real marks get endpoints.
//! Positions are in design points. The host owns time zones and the labels.
use super::*;
use std::f32::consts::{PI, TAU};

/// Key the read, not a clock or the ages displayed next to it. Preserve all
/// 64 bits of each timestamp; f32 milliseconds lose short events.
pub fn sweep(
    id: &str,
    stamps: impl IntoIterator<Item = u64>,
    now: Option<f64>,
    w: &mut Window,
    cx: &mut App,
) -> f32 {
    let state = w.use_keyed_state(ElementId::Name(format!("{id}-scan").into()), cx, |_, _| {
        std::cell::RefCell::new(Run {
            sample: None,
            start: None,
        })
    });
    let p = state
        .read(cx)
        .borrow_mut()
        .tick(stamps.into_iter().collect::<Vec<_>>(), now);
    if p < 1. {
        w.request_animation_frame();
    }
    p
}

pub fn position(at: u64, start: u64, end: u64, width: f32) -> f32 {
    if end <= start {
        return width;
    }
    ((at.clamp(start, end) - start) as f64 / (end - start) as f64) as f32 * width
}

/// Preserve chronology when several events occupy a single pixel. Fit the
/// chain back against its upper bound, then the lower, without re-sorting.
pub fn spread(xs: &mut [f32], end: f32, pitch: f32) {
    let step = pitch.min(end / xs.len().saturating_sub(1).max(1) as f32);
    for i in 1..xs.len() {
        xs[i] = xs[i].max(xs[i - 1] + step);
    }
    let mut limit = end;
    for x in xs.iter_mut().rev() {
        *x = x.min(limit).max(0.);
        limit = *x - step;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RailGlyph {
    Bed,
    Rule,
    Stretch,
    Pending,
    Gap,
    Edge,
    Pin,
    Tick,
    Clip,
    Cue,
    Miss,
}

#[derive(Clone, Copy, Debug)]
pub struct RailMark {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub ink: Rgba,
    pub finish: RailGlyph,
}

impl RailMark {
    pub fn new(finish: RailGlyph, x: f32, y: f32, width: f32, height: f32, ink: Rgba) -> Self {
        Self {
            x,
            y,
            width,
            height,
            ink,
            finish,
        }
    }

    pub fn rail(width: f32, y: f32, t: Tones) -> Self {
        Self::new(RailGlyph::Rule, 0., y - 0.5, width, 1., t.line)
    }

    pub fn pin(x: f32, y: f32, d: f32, ink: Rgba) -> Self {
        Self::new(RailGlyph::Pin, x - d / 2., y - d / 2., d, d, ink)
    }
}

/// Split a clip exactly at the playhead. The perforations below distinguish
/// a recorded span from a cue, and never pretend to be amplitude samples.
pub fn clip(out: &mut Vec<RailMark>, start: f32, end: f32, now: f32, y: f32, h: f32, ink: Rgba) {
    if end - start < 1. {
        return;
    }
    let split = now.clamp(start, end);
    for (a, b, opacity) in [(start, split, 0.75), (split, end, 0.3)] {
        if b > a {
            out.push(RailMark::new(
                RailGlyph::Clip,
                a,
                y,
                b - a,
                h,
                alpha(ink, opacity),
            ));
        }
    }
}

pub fn wait(width: f32, height: f32, x: f32, d: f32, ink: Rgba, t: Tones) -> Vec<RailMark> {
    let y = height * 0.5;
    vec![
        RailMark::rail(width, y, t),
        RailMark::new(RailGlyph::Edge, width - 1., 6., 1., height - 12., t.muted),
        RailMark::new(
            RailGlyph::Pending,
            x,
            y - 2.5,
            (width - x).max(1.),
            5.,
            t.warn,
        ),
        RailMark::pin(x, y, d, ink),
    ]
}

fn slab(w: &mut Window, p: Point<Pixels>, width: f32, height: f32, radius: f32, ink: Rgba) {
    if width > 0. && height > 0. && ink.a > 0. {
        w.paint_quad(
            fill(Bounds::new(p, size(px(width), px(height))), ink)
                .corner_radii(px(radius.min(width * 0.5).min(height * 0.5))),
        );
    }
}

fn smooth(t: f32) -> f32 {
    let u = t.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

/// A fine phosphor edge leads a fixed-width reflection; the base remains
/// visible throughout. Empty stretches and quiet masks are never scanned as data.
pub fn rail(marks: Vec<RailMark>, t: Tones, phase: f32) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let o = b.origin;
            let width = f32::from(b.size.width);
            let scan = (width + 64.) * smooth(phase) - 18.;
            let pulse = (phase * PI).sin().max(0.);
            for m in marks {
                let RailMark {
                    x,
                    y,
                    width: dx,
                    height: dy,
                    ink,
                    finish,
                } = m;
                let p = at(o, x, y);
                let mid = at(p, dx * 0.5, dy * 0.5);
                // Give even a single event at the edge time to catch the
                // light. A spatial-only beam often skipped it in one frame.
                let seat = ((x + dx * 0.5) / width.max(1.)).clamp(0., 1.);
                let age = (phase - seat * 0.54) / 0.46;
                let hit = (PI * age.clamp(0., 1.)).sin().max(0.).powi(2);
                match finish {
                    RailGlyph::Rule => {
                        slab(w, p, dx, 1., 0., ink);
                        for i in 0..=12 {
                            let h = if i % 3 == 0 { 7. } else { 3. };
                            slab(
                                w,
                                at(p, (dx - 1.) * i as f32 / 12., -h * 0.5),
                                1.,
                                h,
                                0.,
                                t.edge,
                            );
                        }
                    }
                    RailGlyph::Bed => {
                        slab(w, p, dx, dy, 6., ink);
                        slab(w, at(p, 3., dy - 1.), dx - 6., 1., 0., t.edge);
                    }
                    RailGlyph::Edge => {
                        for k in 0..(dy / 6.).floor() as usize {
                            slab(w, at(p, 0., 6. * k as f32), dx, 3., 0., ink);
                        }
                    }
                    RailGlyph::Gap => {
                        slab(w, p, dx, dy, 2., ink);
                        for i in 0..(dx / 7.).floor() as usize {
                            let a = at(p, i as f32 * 7., dy - 1.);
                            beam(w, [a, at(a, 5., 2. - dy)], 1., alpha(t.soft, 0.42));
                        }
                    }
                    RailGlyph::Pin => {
                        if hit > 0. {
                            let r = dx * (0.6 + age);
                            let ring = (0..=24).map(|j| {
                                let a = TAU * j as f32 / 24.;
                                at(mid, a.cos() * r, a.sin() * r)
                            });
                            beam(w, ring, 1.3, alpha(ink, hit * 0.84));
                        }
                        dot(w, mid, dx * 0.5, t.sunken);
                        dot(w, mid, dx * 0.48, ink);
                        dot(w, mid, dx * 0.29, t.sunken);
                        spark(w, mid, dx * 0.21, ink, t.strong, 0.7 + 0.3 * hit);
                        if hit > 0. {
                            spark(w, mid, dx * 0.5, ink, t.strong, hit);
                        }
                    }
                    RailGlyph::Tick => {
                        let gain = (0.5 + 0.5 * smooth((scan - x) / 12.)).min(1.);
                        slab(
                            w,
                            at(p, -2., -1.),
                            dx + 4.,
                            dy + 2.,
                            3.,
                            alpha(ink, 0.1 + hit * 0.24),
                        );
                        slab(w, p, dx, dy, 1., mix(t.line, ink, gain));
                        slab(w, p, dx, 2., 1., mix(ink, t.strong, 0.68));
                        spark(w, mid, 3., ink, t.strong, hit);
                    }
                    RailGlyph::Cue | RailGlyph::Miss => {
                        slab(w, p, dx, dy, 4., ink);
                        slab(w, at(p, 1., 1.), dx - 2., dy - 2., 3., t.sunken);
                        if finish == RailGlyph::Miss {
                            for sign in [-1., 1.] {
                                beam(
                                    w,
                                    [at(mid, -3., -3. * sign), at(mid, 3., 3. * sign)],
                                    1.5,
                                    ink,
                                );
                            }
                        } else {
                            for i in [-1., 0., 1.] {
                                let h = if i == 0. { 13. } else { 7. };
                                slab(w, at(mid, 3. * i - 1., -h * 0.5), 2., h, 1., ink);
                            }
                        }
                        spark(w, mid, 5., ink, t.strong, hit);
                    }
                    RailGlyph::Clip | RailGlyph::Stretch | RailGlyph::Pending => {
                        let radius = if finish == RailGlyph::Clip { 5. } else { 3. };
                        let h = dy * 0.5;
                        slab(w, p, dx, dy, radius, alpha(ink, ink.a * 0.22));
                        let len = (scan - x).clamp(0., dx);
                        slab(w, p, len, dy, radius, alpha(ink, ink.a * 0.65));
                        slab(w, at(p, 1., 1.), len - 2., 1., 0., mix(ink, t.strong, 0.42));
                        slab(w, at(p, 0., h - 0.75), dx, 1.5, 0., ink);
                        if finish == RailGlyph::Clip {
                            for i in 0..(dx / 9.).floor() as usize {
                                for y in [3., dy - 5.] {
                                    slab(
                                        w,
                                        at(p, 4. + i as f32 * 9., y),
                                        3.,
                                        2.,
                                        0.5,
                                        alpha(t.sunken, 0.62),
                                    );
                                }
                            }
                        }
                        if len > 0. && pulse > 0. {
                            let tail = len.min(46.);
                            let gain = pulse * (1. - (scan - x - dx).max(0.) / 48.).max(0.);
                            for k in 0..8 {
                                let u = k as f32 / 8.;
                                slab(
                                    w,
                                    at(p, len - tail * (1. - u), 1.),
                                    tail * 0.125,
                                    dy - 2.,
                                    0.,
                                    alpha(t.strong, gain * u * u * 0.63),
                                );
                            }
                            spark(
                                w,
                                at(p, len, h),
                                3.,
                                ink,
                                t.strong,
                                pulse * (1. - (scan - x - dx).max(0.) / 24.).max(0.),
                            );
                        }
                    }
                }
            }
        },
    )
}

/// Discrete column-major status matrix, ordered by the caller's legend.
pub fn cells(
    groups: Vec<(u64, Rgba)>,
    rows: u64,
    side: f32,
    gap: f32,
    t: Tones,
    phase: f32,
) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let mut index = 0;
            let step = side + gap;
            let rows = rows.max(1);
            let scan = smooth(phase) * (f32::from(b.size.width) + 80.) - 24.;
            let cap = (f32::from(b.size.width) / step).ceil() as u64 * rows;
            for (count, ink) in groups {
                for _ in 0..count.min(cap.saturating_sub(index)) {
                    let (col, row) = ((index / rows) as f32, (index % rows) as f32);
                    let p = at(b.origin, col * step, row * step);
                    let delta = scan - col * step - row * 1.8;
                    let hit = (1. - delta.abs() / 26.).max(0.) * (PI * phase).sin().max(0.);
                    let tone = mix(ink, t.strong, hit * 0.85);
                    slab(w, p, side, side, 2., tone);
                    slab(
                        w,
                        at(p, 1., 1.),
                        side - 2.,
                        1.,
                        0.,
                        alpha(t.strong, 0.35 * tone.a),
                    );
                    slab(
                        w,
                        at(p, 1., side - 2.),
                        side - 2.,
                        1.,
                        0.,
                        alpha(t.sunken, 0.35),
                    );
                    if hit > 0. {
                        spark(w, at(p, side * 0.5, side * 0.5), 3.5, ink, t.strong, hit);
                    }
                    index += 1;
                }
            }
        },
    )
}

pub const RAYS: usize = 64;
pub const LONGEST: usize = 10;
pub const INNER: f32 = 44.;

/// Index by sector, not by a synthetic waveform. Dim spokes have equal
/// lengths; only a reported selection extends to the outer rim.
pub fn rays(sectors: &[(Rgba, bool)], side: f32, t: Tones) -> Vec<((f32, f32), Rgba)> {
    let mut dots = Vec::new();
    for i in 0..RAYS {
        let (s, c) = (i as f32 / RAYS as f32 * TAU).sin_cos();
        let (n, ink) = match sectors.get(i * sectors.len() / RAYS) {
            Some(&(ink, true)) => (LONGEST, ink),
            Some(&(ink, false)) => (4, alpha(ink, 0.45)),
            None => (3, alpha(t.muted, 0.6)),
        };
        for k in 0..n {
            let r = (INNER + k as f32 * 5.) * side / 196.;
            dots.push(((side * 0.5 + s * r, side * 0.5 - c * r), ink));
        }
    }
    dots
}

pub fn burst(dots: Vec<((f32, f32), Rgba)>, t: Tones, phase: f32) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let o = b.origin;
            let c = b.size.width * 0.5;
            let center = o + point(c, c);
            let scan = smooth(phase) * 1.25 - 0.1;
            for ((x, y), ink) in dots {
                let dx = x - f32::from(c);
                let dy = y - f32::from(c);
                let r = dx.hypot(dy);
                let turn = dx.atan2(-dy).rem_euclid(TAU) / TAU;
                let hit = (1. - (scan - turn).abs() * 9.).max(0.);
                let p = at(o, x, y);
                if ink.a >= 1. && r > 87. {
                    beam(
                        w,
                        [center + point(px(dx * 0.5), px(dy * 0.5)), p],
                        3.,
                        alpha(ink, 0.22),
                    );
                    spark(w, p, 2.3, ink, t.strong, 0.65 + 0.35 * hit);
                }
                dot(w, p, 1.6 + 0.8 * hit, mix(ink, t.strong, hit * 0.82));
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_and_event_bounds() {
        let t = Tones::slate();
        let mut marks = Vec::new();
        clip(&mut marks, 10., 70., 30., 0., 24., t.good);
        assert_eq!((marks[0].width, marks[1].width), (20., 40.));
        assert!(marks[0].ink.a > marks[1].ink.a);
        assert_eq!(position(6, 3, 9, 400.), 200.);
        let mut xs = vec![359.; 80];
        spread(&mut xs, 357., 4.);
        assert!(xs[0] >= 0. && xs[79] == 357.);
        assert!(xs.windows(2).all(|p| p[1] - p[0] >= 4.));
    }
}
