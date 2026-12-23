//! The same die in all three phases. No hitbox, animation timer, or text overlay.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, point, px, size, Bounds, IntoElement,
    PathBuilder, Pixels, Point, Rgba, Styled, Window,
};

use super::{blend, Mark, Resolution};

fn tint(c: Rgba, a: f32) -> Rgba {
    Rgba { a: c.a * a, ..c }
}

fn ease(t: f32) -> f32 {
    let u = t.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

pub(super) fn seal(mark: Mark, t: f32, accent: Rgba, ground: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let mut die = Die {
                window,
                center: bounds.center(),
                accent,
            };
            die.face(ground, mark, t);
            match mark {
                Mark::Review => die.review(t),
                Mark::Sending => die.orbit(t),
                Mark::Answer(outcome) => die.stamp(outcome, t),
            }
        },
    )
    .size(px(88.))
    .flex_none()
}

struct Die<'a> {
    window: &'a mut Window,
    center: Point<Pixels>,
    accent: Rgba,
}

fn disc(center: Point<Pixels>, radius: f32) -> Bounds<Pixels> {
    let r = px(radius);
    Bounds::new(center - point(r, r), size(r * 2., r * 2.))
}

impl Die<'_> {
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.center + point(px(x), px(y))
    }

    fn radial(&self, angle: f32, radius: f32) -> Point<Pixels> {
        self.at(radius * angle.sin(), -radius * angle.cos())
    }

    fn dot(&mut self, center: Point<Pixels>, radius: f32, alpha: f32) {
        if alpha > 0. && radius > 0. {
            self.window.paint_quad(
                fill(disc(center, radius), tint(self.accent, alpha)).corner_radii(px(radius)),
            );
        }
    }

    fn stroke(&mut self, path: PathBuilder, alpha: f32) {
        if let Ok(path) = path.build() {
            self.window.paint_path(path, tint(self.accent, alpha));
        }
    }

    fn arc(&mut self, radius: f32, from: f32, sweep: f32, width: f32, alpha: f32) {
        if sweep <= 0. || alpha <= 0. {
            return;
        }
        let mut path = PathBuilder::stroke(px(width));
        path.move_to(self.radial(from, radius));
        let segments = (sweep * 12.).ceil() as usize;
        for i in 1..=segments {
            path.line_to(self.radial(from + sweep * i as f32 / segments as f32, radius));
        }
        self.stroke(path, alpha);
    }

    fn face(&mut self, ground: Rgba, mark: Mark, t: f32) {
        let catch = (PI * t).sin().max(0.);
        for i in 0..7 {
            self.dot(self.center, 43. - i as f32 * 3., 0.014 + catch * 0.019);
        }
        let enamel = linear_gradient(
            155.,
            linear_color_stop(blend(ground, self.accent, 0.24), 0.),
            linear_color_stop(ground, 0.95),
        );
        self.window.paint_quad(
            fill(disc(self.center, 23.), enamel)
                .corner_radii(px(23.))
                .border_widths(px(1.))
                .border_color(tint(self.accent, 0.37)),
        );
        self.arc(29., 0., TAU, 1., 0.18);
        let opening = if mark == Mark::Review {
            ease(t * 1.4)
        } else {
            1.
        };
        let mut ticks = PathBuilder::stroke(px(1.2));
        for i in 0..48 {
            let a = TAU * i as f32 / 48.;
            if a > TAU * opening {
                break;
            }
            let r = if i % 6 == 0 { 38. } else { 35. };
            ticks.move_to(self.radial(a, 33.));
            ticks.line_to(self.radial(a, r));
        }
        self.stroke(ticks, 0.55);
    }

    fn review(&mut self, t: f32) {
        // Four leaves open out from the center and lock into a diamond.
        let open = ease(t * 1.35);
        for i in 0..4 {
            let a = i as f32 * FRAC_PI_2 + (1. - open) * 0.9;
            self.arc(29., a + 0.09, (FRAC_PI_2 - 0.18) * open, 2., 0.86);
            let mut leaf = PathBuilder::stroke(px(2.));
            let tip = self.radial(a, 6. + 7. * open);
            leaf.move_to(self.radial(a - 0.60, 5. + 4. * open));
            leaf.line_to(tip);
            leaf.line_to(self.radial(a + 0.60, 5. + 4. * open));
            self.stroke(leaf, 0.96);
            self.dot(self.radial(a, 29.), 1.6, 1.);
        }
        self.dot(self.center, 3. + 3. * (PI * t).sin(), 1.);
    }

    fn orbit(&mut self, t: f32) {
        // Two opposing comets, never a filling ring. Leave an ellipsis on a long wait.
        let phase = TAU * (t + 0.5 * ease(t));
        let energy = 1. - ease((t - 0.68) / 0.32);
        for offset in [0., PI] {
            let angle = phase + offset;
            for j in 0..6 {
                let a = angle - (j + 1) as f32 * 0.31;
                self.arc(29., a, 0.31, 2.2, (1. - j as f32 / 6.) * energy);
            }
            let lead = self.radial(angle, 29.);
            self.dot(lead, 6., 0.18 * energy);
            self.dot(lead, 2.65, energy);
        }
        for i in -1..=1 {
            let x = i as f32;
            let pulse = (phase * 2. - x * 1.45).sin() * energy;
            self.dot(
                self.at(x * 9., -2.5 * pulse),
                2.55 + pulse * 0.7,
                0.85 + 0.15 * pulse,
            );
        }
    }

    fn stamp(&mut self, outcome: Resolution, t: f32) {
        let done = outcome == Resolution::Done;
        let impact = ease(t * 2.);
        self.arc(29., 0., TAU * impact, 2.1, 0.96);
        let reveal = ease((t - 0.12) * 2.);
        let mut path = PathBuilder::stroke(px(3.3));
        if done {
            let first = (reveal / 0.34).min(1.);
            path.move_to(self.at(-11., 0.));
            path.line_to(self.at(-11. + 8. * first, 8. * first));
            if reveal > 0.34 {
                let u = (reveal - 0.34) / 0.66;
                path.line_to(self.at(-3. + 15. * u, 8. - 17. * u));
            }
            let burst = ease((t - 0.35) / 0.65);
            for i in 0..8 {
                let a = i as f32 * TAU / 8.;
                self.dot(
                    self.radial(a, 32. + 10. * burst),
                    2.,
                    (PI * burst).sin().max(0.),
                );
            }
        } else {
            // A stop bar, not a shaken card or a celebratory burst.
            path.move_to(self.at(-10. * reveal, 0.));
            path.line_to(self.at(10. * reveal, 0.));
        }
        if reveal > 0. {
            self.stroke(path, 1.);
        }
    }
}
