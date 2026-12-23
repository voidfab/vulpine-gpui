//! Exploded stack and five-petal instrument. Labels use the same coordinates
//! as the canvas; only the light moves, never the type.
use super::super::polar::{arc, polar};
use super::*;
use std::f32::consts::{PI, TAU};

const STACK_W: f32 = 360.;
const STACK_H: f32 = 228.;
const DISC_W: f32 = 150.;
const DISC_H: f32 = 34.;
const DEPTH: f32 = 9.;

fn disc_at(i: usize) -> (f32, f32) {
    (40., 22. + 46. * i as f32)
}

/// Four levels of a stack, with a locator that settles on the limiting one.
/// Unselected faces are neutral, not votes of confidence.
pub fn layers(
    id: &'static str,
    labels: [&'static str; 4],
    limit: Option<usize>,
    input: &Input<'_>,
    now: Option<f64>,
    window: &mut Window,
    app: &mut App,
) -> impl IntoElement + use<> {
    let t = input.tones;
    let u = phase(id, limit, now, window, app);
    let image = canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let o = b.origin;
            for j in 0..11 {
                for k in 0..12 {
                    dot(
                        w,
                        at(o, 12. + 20. * k as f32, 14. + 20. * j as f32),
                        0.9,
                        t.edge,
                    );
                }
            }
            for i in (0..4).rev() {
                let (x, y) = disc_at(i);
                let c = at(o, x + DISC_W * 0.5, y + DISC_H * 0.5);
                let selected = limit == Some(i);
                let ink = if selected {
                    t.warn
                } else {
                    mix(t.info, t.accent, i as f32 / 3.)
                };
                let v = (u * 2. - i as f32 / 3.).clamp(0., 1.);
                let hit = flare(v);
                let ellipse = |a: f32, scale: f32, d: f32| {
                    at(
                        c,
                        scale * DISC_W * 0.5 * a.cos(),
                        scale * DISC_H * 0.5 * a.sin() + d,
                    )
                };
                let rim = |scale: f32, d: f32| {
                    (0..=80).map(move |j| ellipse(TAU * j as f32 / 80., scale, d))
                };
                // Projected rim and the ribs on its exposed half.
                beam(w, rim(1., DEPTH), 2., mix(t.edge, ink, 0.64));
                for j in 0..33 {
                    let a = PI * j as f32 / 32.;
                    tile(
                        w,
                        at(ellipse(a, 1., 0.), -0.7, 0.),
                        1.4,
                        DEPTH,
                        0.,
                        alpha(ink, 0.48),
                    );
                }
                for j in -16..=16 {
                    let h = j as f32 / 17.;
                    let r = DISC_W * 0.5 * (1. - h * h).sqrt();
                    tile(
                        w,
                        at(c, -r, j as f32 - 0.5),
                        2. * r,
                        1.1,
                        0.,
                        mix(t.raised, ink, if selected { 0.48 } else { 0.15 }),
                    );
                }
                beam(w, rim(1., 0.), if selected { 3. } else { 1.4 }, ink);
                for s in [0.42, 0.75] {
                    beam(w, rim(s, 0.), 1., alpha(ink, 0.7));
                }
                dot(w, c, 6., t.sunken);
                spark(w, c, if selected { 4.5 } else { 2.8 }, ink, t.strong, 1.);
                let p = ellipse(0., 1., 0.);
                beam(
                    w,
                    [p, at(p, 72., 0.)],
                    if selected { 2. } else { 1. },
                    mix(t.edge, ink, 0.62),
                );
                dot(w, at(p, 72., 0.), if selected { 4. } else { 2. }, ink);
                spark(w, ellipse(TAU * v, 1., 0.), 4., ink, t.strong, hit);
            }
        },
    )
    .absolute()
    .inset_0();
    div()
        .relative()
        .w(px(STACK_W))
        .h(px(STACK_H))
        .flex_none()
        .rounded(px(8.))
        .bg(t.ground)
        .child(image)
        .children(labels.into_iter().enumerate().map(|(i, name)| {
            let (x, y) = disc_at(i);
            div()
                .absolute()
                .left(px(x + DISC_W + 84.))
                .top(px(y + DISC_H * 0.5 - 8.))
                .font_family(input.fonts.mono.clone())
                .text_size(px(input.fonts.small))
                .text_color(if limit == Some(i) { t.warn } else { t.soft })
                .child(name)
        }))
}

const FLOWER: f32 = 380.;
const REACH: f32 = 121.;
fn petal_centres() -> [(f32, f32); 5] {
    let c = FLOWER / 2.;
    std::array::from_fn(|i| {
        let a = i as f32 * TAU / 5.;
        (c + REACH * a.sin(), c - REACH * a.cos())
    })
}

pub struct Petal {
    pub value: String,
    pub caption: &'static str,
    /// No arc at all for a bare count or a missing denominator.
    pub share: Option<f32>,
    pub ink: Rgba,
}

pub struct Flower {
    pub petals: [Petal; 5],
    pub centre: (String, &'static str),
    pub attention: bool,
}

impl Flower {
    pub fn draw(
        self,
        id: &str,
        input: &Input<'_>,
        now: Option<f64>,
        window: &mut Window,
        app: &mut App,
    ) -> impl IntoElement + use<> {
        let t = input.tones;
        let levels = self
            .petals
            .each_ref()
            .map(|p| p.share.filter(|x| x.is_finite()).map(|x| x.clamp(0., 1.)));
        let motion = travel(id, &levels.map(Option::unwrap_or_default), now, window, app);
        let inks = self.petals.each_ref().map(|p| p.ink);
        let centres = petal_centres();
        let hub = if self.attention { t.warn } else { t.strong };
        let face = canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let c = at(b.origin, FLOWER * 0.5, FLOWER * 0.5);
                for (i, (x, y)) in centres.into_iter().enumerate() {
                    let p = at(b.origin, x, y);
                    let ink = inks[i];
                    let a = TAU * i as f32 / 5. - PI * 0.5;
                    // Twin stems converge at each petal's shoulders.
                    for side in [-1., 1.] {
                        beam(
                            w,
                            [
                                polar(c, a + side * 0.36, 42.),
                                polar(c, a + side * 0.22, 62.),
                                polar(c, a, 92.),
                            ],
                            2.,
                            alpha(ink, 0.62),
                        );
                    }
                    dot(w, p, 64., mix(t.sunken, ink, 0.14));
                    dot(w, p, 56., mix(t.sunken, ink, 0.07));
                    beam(w, arc(p, 64., 0., TAU), 1., alpha(ink, 0.52));
                    if levels[i].is_none() {
                        continue;
                    }
                    let start = a - PI * 0.83;
                    let span = PI * 1.66;
                    beam(w, arc(p, 60., start, start + span), 5., t.edge);
                    for k in 0..=10 {
                        let tick = start + span * k as f32 / 10.;
                        beam(w, [polar(p, tick, 63.), polar(p, tick, 66.)], 1., ink);
                    }
                    let v = motion.levels[i];
                    if v > 0. {
                        let end = start + span * v;
                        beam(w, arc(p, 60., start, end), 5., ink);
                        spark(
                            w,
                            polar(p, end, 60.),
                            3. + 1.5 * flare(motion.phase),
                            ink,
                            t.strong,
                            1.,
                        );
                    }
                }
                dot(w, c, 48., mix(t.raised, hub, 0.10));
                dot(w, c, 42., t.ground);
                beam(w, arc(c, 43., 0., TAU), 1.6, hub);
            },
        )
        .absolute()
        .inset_0();
        let label = |(x, y): (f32, f32), value: String, caption: &'static str, ink: Rgba| {
            div()
                .absolute()
                .left(px(x - 53.))
                .top(px(y - 40.))
                .w(px(106.))
                .h(px(80.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .text_center()
                .child(
                    div()
                        .text_size(px(input.fonts.heading))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink)
                        .child(value),
                )
                .child(
                    div()
                        .text_size(px(input.fonts.tiny))
                        .text_color(t.soft)
                        .child(caption),
                )
        };
        div()
            .relative()
            .size(px(FLOWER))
            .flex_none()
            .child(face)
            .children(
                self.petals
                    .into_iter()
                    .zip(centres)
                    .map(|(p, c)| label(c, p.value, p.caption, t.strong)),
            )
            .child(label(
                (FLOWER * 0.5, FLOWER * 0.5),
                self.centre.0,
                self.centre.1,
                hub,
            ))
    }
}

#[test]
fn the_layers_stack_top_to_bottom_inside_the_frame() {
    for i in 0..4 {
        let (x, y) = disc_at(i);
        assert!(x + DISC_W + 84.0 + 70.0 <= STACK_W, "the name fits");
        assert!(y + DEPTH + DISC_H <= STACK_H, "layer {i} fits");
        if i > 0 {
            assert!(disc_at(i - 1).1 + DISC_H + DEPTH < y);
        }
    }
}

#[test]
fn the_petals_go_round_from_the_top_without_overlap() {
    let c = petal_centres();
    assert!((c[0].0 - FLOWER / 2.0).abs() < 1e-3 && c[0].1 < FLOWER / 2.0);
    assert!(c[1].0 > FLOWER / 2.0, "clockwise");
    for (i, (x, y)) in c.into_iter().enumerate() {
        let (u, v) = c[(i + 1) % 5];
        assert!((x - u).hypot(y - v) > 132.);
        assert!([x, y].iter().all(|p| (66.0..=FLOWER - 66.).contains(p)));
    }
}
