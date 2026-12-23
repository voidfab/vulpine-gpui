//! Read-only indicators. Quantities travel on a scale; categorical readings
//! change immediately, with a single inspection light to call out the change.
use super::*;
use crate::Input;
use gpui::{div, FontWeight, ParentElement};

#[path = "plot_faces.rs"]
mod faces;
pub use faces::{layers, Flower, Petal};

#[path = "plot_rails.rs"]
mod rails;
pub use rails::{milestones, segments, Milestone, StatusTrace, BAR, COLUMN};

fn tile(w: &mut Window, o: Point<Pixels>, width: f32, height: f32, r: f32, c: Rgba) {
    if width > 0. && height > 0. {
        w.paint_quad(
            fill(Bounds::new(o, size(px(width), px(height))), c)
                .corner_radii(px(r.min(width.min(height) * 0.5))),
        );
    }
}

fn flare(u: f32) -> f32 {
    (1. - (u * 2. - 1.).abs()).max(0.)
}

/// Equal divisions where they fit; beyond that, one continuous gauge.
/// Never allocate a primitive per possible unit of the budget.
fn divisions(total: u64, width: f32) -> usize {
    if total as f32 * 9. <= width {
        total as usize
    } else {
        1
    }
}

/// One lit cell per unit spent, with a partial cell only in transit.
pub fn allowance(
    id: &str,
    spent: u64,
    total: u64,
    t: Tones,
    now: Option<f64>,
    window: &mut Window,
    app: &mut App,
) -> impl IntoElement + use<> {
    let share = spent.min(total) as f32 / total.max(1) as f32;
    let m = travel(id, &[share, total as f32], now, window, app);
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let width = f32::from(b.size.width);
            if total == 0 || width < 2. {
                return;
            }
            let n = divisions(total, width);
            let pitch = (width + 4.) / n as f32;
            for i in 0..n {
                let o = at(b.origin, pitch * i as f32, 3.);
                let f = (m.levels[0] * n as f32 - i as f32).clamp(0., 1.);
                let dx = pitch - 4.;
                let ink = mix(t.info, t.accent, (i as f32 + 0.5) / n as f32);
                tile(w, o, dx, 22., 5., t.edge);
                tile(w, at(o, 1., 1.), dx - 2., 20., 4., t.raised);
                tile(w, o, f * dx, 22., 5., ink);
                tile(w, at(o, 2., 2.), f * dx - 4., 2., 1., alpha(t.strong, 0.52));
                // Embossed diagonal grooves, also visible without color.
                let mut grooves = PathBuilder::stroke(px(1.5));
                for j in 0..((dx - 8.) / 9.).max(0.) as usize {
                    let x = 4. + 9. * j as f32;
                    grooves.move_to(at(o, x, 17.));
                    grooves.line_to(at(o, x + 5., 6.));
                }
                if dx >= 17.
                    && let Ok(path) = grooves.build()
                {
                    w.paint_path(path, alpha(t.sunken, 0.21));
                }
                if f > 0. && f < 1. {
                    spark(w, at(o, dx * f, 11.), 3., ink, t.strong, flare(m.phase));
                }
            }
        },
    )
    .w_full()
    .h(px(28.))
}

/// A set of keycap meters on the same scale. The leader sets full scale
/// once per keyboard, not once per key.
pub struct Meters {
    motion: MotionSample,
    tones: Tones,
}

impl Meters {
    pub fn new(
        id: &str,
        counts: &[u64],
        t: Tones,
        now: Option<f64>,
        window: &mut Window,
        app: &mut App,
    ) -> Self {
        let peak = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
        let ratios: Vec<_> = counts.iter().map(|n| *n as f32 / peak).collect();
        Self {
            motion: travel(id, &ratios, now, window, app),
            tones: t,
        }
    }

    pub fn key(&self, index: usize, leader: bool) -> impl IntoElement + use<> {
        let t = self.tones;
        let value = self.motion.levels.get(index).copied().unwrap_or_default();
        let gain = flare(self.motion.phase);
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let o = b.origin;
                let ink = if leader { t.accent } else { t.info };
                let x = value * 68.;
                for i in 0..14 {
                    let p = at(o, 2. + 5. * i as f32, 2.);
                    tile(w, p, 3., 8., 1., t.edge);
                    let dx = (x - 5. * i as f32).clamp(0., 3.);
                    tile(w, p, dx, 8., 1., mix(ink, t.strong, i as f32 / 40.));
                }
                if x > 0. {
                    spark(w, at(o, 2. + x, 6.), 1.8, ink, t.strong, 0.6 + 0.4 * gain);
                }
            },
        )
        .w(px(72.))
        .h(px(12.))
    }
}

fn position(on: Option<bool>) -> f32 {
    match on {
        Some(true) => -1.,
        Some(false) => 1.,
        None => 0.,
    }
}

/// A three-position, read-only bank. Unreported is never in transit: the
/// hatched contact parks in the center as soon as its reading disappears.
pub fn switches(
    id: &str,
    states: &[Option<bool>],
    input: &Input<'_>,
    now: Option<f64>,
    window: &mut Window,
    app: &mut App,
) -> impl IntoElement + use<> {
    let positions: Vec<_> = states.iter().copied().map(position).collect();
    let m = travel(id, &positions, now, window, app);
    let t = input.tones;
    div()
        .flex()
        .flex_wrap()
        .gap(px(7.))
        .children(states.iter().enumerate().map(|(i, &on)| {
            let ink = match on {
                Some(true) => t.accent,
                Some(false) => t.soft,
                None => t.muted,
            };
            let y = if on.is_some() { m.levels[i] } else { 0. };
            let slot = canvas(
                |_, _, _| (),
                move |b, (), w, _| {
                    let o = b.origin;
                    tile(w, o, 25., 54., 5., mix(t.edge, ink, 0.32));
                    tile(w, at(o, 1., 1.), 23., 52., 4., t.sunken);
                    for j in 0..9 {
                        tile(w, at(o, 6., 6. + 5. * j as f32), 13., 1., 0., t.edge);
                    }
                    let p = at(o, 4., 18. + 14. * y);
                    tile(w, at(p, 0., 2.), 17., 18., 3., mix(ink, t.sunken, 0.56));
                    tile(w, p, 17., 18., 3., ink);
                    for j in 0..3 {
                        let q = at(p, 3., 5. + 4. * j as f32);
                        beam(
                            w,
                            [q, at(q, 11., if on.is_some() { 0. } else { -3. })],
                            1.5,
                            t.sunken,
                        );
                    }
                    if on == Some(true) {
                        spark(w, at(p, 8.5, 0.), 2.1, ink, t.strong, 1.);
                    }
                },
            )
            .w(px(25.))
            .h(px(54.));
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(slot)
                .child(
                    div()
                        .font_family(input.fonts.mono.clone())
                        .text_size(px(input.fonts.tiny))
                        .text_color(ink)
                        .child((i + 1).to_string()),
                )
        }))
}

#[test]
fn no_fictitious_switch_state_or_unbounded_ticks() {
    assert_eq!([Some(true), None, Some(false)].map(position), [-1., 0., 1.]);
    assert_eq!(divisions(0, 500.), 0);
    assert_eq!(divisions(6, 500.), 6);
    assert_eq!(divisions(u64::MAX, 500.), 1);
    assert_eq!(divisions(6, 36.), 1);
}
