//! A caller-clocked mechanical count. The image has one accessible value;
//! glyphs crossing a drum are paint, not additional readings.
use super::{named, with_alpha, Input};
use gpui::{
    canvas, div, fill, font, linear_color_stop, linear_gradient, point, px, size, Bounds, Div,
    ElementId, ParentElement, Role, SharedString, Styled, TextAlign, TextRun,
};

#[derive(Clone, Copy, Debug)]
pub struct Counter {
    from: f64,
    target: u32,
    phase: f32,
}

impl Counter {
    pub fn new(value: u32) -> Self {
        Self {
            from: value.into(),
            target: value,
            phase: 1.,
        }
    }

    pub fn set(&mut self, target: u32, reduced: bool) {
        if reduced {
            *self = Self::new(target);
        } else if self.target != target {
            self.from = self.position();
            self.target = target;
            self.phase = 0.;
        }
    }

    /// Seconds since the last draw. Stop stepping when this returns false.
    pub fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        self.phase = if reduced {
            1.
        } else {
            (self.phase + dt.max(0.) / 0.58).min(1.)
        };
        self.phase < 1.
    }

    pub fn position(&self) -> f64 {
        let t = f64::from(self.phase);
        self.from + (f64::from(self.target) - self.from) * t * t * (3. - 2. * t)
    }

    /// One drum per decimal place. Only carry into the next drum on 9 → 0.
    pub fn drum(&self, place: u32) -> f32 {
        let v = self.position();
        let scale = 10_f64.powi(place.min(10) as i32);
        let digit = (v / scale).floor() % 10.;
        (digit + (v % scale - (scale - 1.)).max(0.)) as f32
    }

    /// Dark inset wheels, a brief accent on the turning digit, and a ruled
    /// baseline that follows the change. The host supplies the final caption.
    pub fn hero(
        &self,
        input: &Input<'_>,
        id: impl Into<ElementId>,
        caption: impl Into<SharedString>,
    ) -> Div {
        if input.reduced_motion && self.phase < 1. {
            return Self::new(self.target).hero(input, id, caption);
        }
        let t = input.tones;
        let em = input.fonts.title * 2.45;
        let h = em * 1.38;
        let w = em * 0.98;
        let count = self
            .target
            .max(self.position().ceil() as u32)
            .max(1)
            .ilog10()
            + 1;
        let pulse = 4. * self.phase * (1. - self.phase);
        let reverse = self.from > f64::from(self.target);
        let signal = if reverse { t.warn } else { t.good };
        let mut drums = named(id, Role::Image, self.target.to_string())
            .flex()
            .gap(px(3.));
        for place in (0..count).rev() {
            let drum = self.drum(place);
            let fraction = drum.fract();
            let motion = 4. * fraction * (1. - fraction);
            let face = input.fonts.mono.clone();
            let ink = t.strong;
            let accent = if place == 0 { signal } else { t.info };
            let wheel = canvas(
                |_, _, _| (),
                move |b, (), window, cx| {
                    let hair = px(1. / window.scale_factor());
                    let project = |u: f32| 0.54 * h * (1.08 * u).sin();
                    let ramp = |angle, ink, alpha, stop| {
                        linear_gradient(
                            angle,
                            linear_color_stop(with_alpha(ink, alpha), 0.),
                            linear_color_stop(with_alpha(ink, 0.), stop),
                        )
                    };
                    let radius = px(7.);
                    window.paint_quad(
                        fill(b, ramp(180., accent, 0.48 * motion, 0.85)).corner_radii(radius),
                    );
                    window.paint_quad(fill(b, ramp(0., ink, 0.17, 0.53)).corner_radii(radius));
                    for j in 0..=1 {
                        let u = j as f32 - fraction;
                        if u.abs() >= 1. {
                            continue;
                        }
                        let y = project(u);
                        let depth = u * u;
                        let glyph_em = (em * (1. - 0.46 * depth)).round();
                        let digit = (drum.floor() as u32 + j) % 10;
                        let text: SharedString = digit.to_string().into();
                        let run = TextRun {
                            len: 1,
                            font: font(face.clone()),
                            color: with_alpha(ink, 1. - depth).into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line =
                            window
                                .text_system()
                                .shape_line(text, px(glyph_em), &[run], None);
                        let origin = b.origin + point((b.size.width - line.width) * 0.5, px(y));
                        let _ = line.paint(origin, px(h), TextAlign::Left, None, window, cx);
                    }
                    // The seam rides the wheel, crossing the fixed pointers at half-step.
                    let mid = b.size.height * 0.5;
                    if motion > 0. {
                        let joint = Bounds::new(
                            b.origin + point(px(4.), mid + px(project(0.5 - fraction))),
                            size(b.size.width - px(8.), hair),
                        );
                        window.paint_quad(fill(joint, with_alpha(t.sunken, motion)));
                        let lip = Bounds::new(joint.origin + point(px(0.), hair), joint.size);
                        window.paint_quad(fill(lip, with_alpha(ink, 0.4 * motion)));
                    }
                    for angle in [0., 180.] {
                        window.paint_quad(
                            fill(b, ramp(angle, t.sunken, 0.94, 0.31)).corner_radii(radius),
                        );
                    }
                    window.paint_quad(
                        fill(b, with_alpha(ink, 0.))
                            .corner_radii(radius)
                            .border_widths(hair)
                            .border_color(with_alpha(t.soft, 0.33)),
                    );
                    for x in [px(3.), b.size.width - px(3.)] {
                        for i in -2_i32..=2 {
                            let length = if i == 0 { 5. } else { 2. };
                            let origin = b.origin
                                + point(x - px(length / 2.), mid + px(6. * i as f32) - hair);
                            let tick = Bounds::new(origin, size(px(length), hair * 2.));
                            let color = if i == 0 && motion > 0. {
                                with_alpha(accent, 0.35 + 0.65 * motion)
                            } else {
                                with_alpha(t.soft, 0.35)
                            };
                            window.paint_quad(fill(tick, color));
                        }
                    }
                    for (height, intensity) in [(9., 0.12), (5., 0.35), (2., 1.)] {
                        let y = if place > 0 {
                            px(3.)
                        } else {
                            b.size.height - px(3.)
                        };
                        let lamp = Bounds::new(
                            b.origin + point(b.size.width * 0.22, y - px(height / 2.)),
                            size(b.size.width * 0.56, px(height)),
                        );
                        window.paint_quad(
                            fill(lamp, with_alpha(accent, intensity * motion)).corner_radii(px(4.)),
                        );
                    }
                },
            );
            drums = drums.child(
                div()
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(7.))
                    .overflow_hidden()
                    .bg(t.raised)
                    .child(wheel.absolute().inset_0()),
            );
        }
        div().flex().items_center().gap(px(16.)).child(drums).child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_size(px(input.fonts.body + 1.))
                .text_color(if input.reduced_motion {
                    t.text
                } else {
                    gpui::Rgba {
                        r: t.text.r + (t.strong.r - t.text.r) * pulse,
                        g: t.text.g + (t.strong.g - t.text.g) * pulse,
                        b: t.text.b + (t.strong.b - t.text.b) * pulse,
                        ..t.text
                    }
                })
                .child(caption.into())
                .child(
                    // A traveling highlight leads the teeth, reversing with the count.
                    canvas(|_, _, _| (), {
                        let phase = self.phase;
                        move |b, (), window, _| {
                            let n = (f32::from(b.size.width) / 6.).clamp(1., 72.) as usize;
                            if pulse > 0. {
                                let front = if reverse { 1. - phase } else { phase };
                                let center =
                                    b.origin + point(b.size.width * front, b.size.height * 0.5);
                                for (r, a) in [(20., 0.045), (14., 0.1), (8., 0.22), (4., 0.58)] {
                                    let halo = Bounds::new(
                                        center - point(px(r), px(r)),
                                        size(px(2. * r), px(2. * r)),
                                    );
                                    window.paint_quad(
                                        fill(halo, with_alpha(signal, a * pulse))
                                            .corner_radii(px(r)),
                                    );
                                }
                            }
                            for i in 0..=n {
                                let x = i as f32 / n as f32;
                                let lag = phase - if reverse { 1. - x } else { x };
                                let force = pulse
                                    * (1. - lag.abs() * if lag < 0. { 9. } else { 2.8 })
                                        .max(0.)
                                        .powi(2);
                                let height = px(if i % 5 == 0 { 5. } else { 2.5 } + 12. * force);
                                let p = b.origin
                                    + point(
                                        (b.size.width - px(2.)) * x,
                                        (b.size.height - height) * 0.5,
                                    );
                                let tick = Bounds::new(p, size(px(2.), height));
                                window.paint_quad(fill(tick, t.edge).corner_radii(px(1.)));
                                if force > 0. {
                                    window.paint_quad(
                                        fill(
                                            tick,
                                            linear_gradient(
                                                180.,
                                                linear_color_stop(
                                                    with_alpha(t.strong, force.sqrt()),
                                                    0.,
                                                ),
                                                linear_color_stop(
                                                    with_alpha(signal, force.sqrt()),
                                                    0.72,
                                                ),
                                            ),
                                        )
                                        .corner_radii(px(1.)),
                                    );
                                }
                            }
                        }
                    })
                    .w_full()
                    .h(px(16.)),
                ),
        )
    }
}
