//! A measured sidebar-to-card connection. Only the two endpoints participate in
//! layout. The light is paint, never an input target or a copy of the old content.

use std::cell::{Cell, RefCell};

use gpui::{canvas, fill, point, size, Bounds, PathBuilder, Pixels, Point};

use super::*;
use crate::look::with_alpha;
use crate::{card::Card, presence};

/// One render's connection. Its list ID keys the flight across renders, so a new
/// destination card can replace the old one without losing the traveling light.
pub struct Relay {
    id: SharedString,
    key: Option<SharedString>,
    edge: Rgba,
    source: Rc<Cell<Option<Point<Pixels>>>>,
}

impl Relay {
    pub(super) fn new(id: &str, current: Option<&Entry>, edge: Rgba) -> Self {
        Self {
            id: format!("{id}-relay").into(),
            key: current.map(|entry| entry.key.clone()),
            edge,
            source: Rc::default(),
        }
    }

    pub(super) fn source(&self) -> impl IntoElement + use<> {
        let source = self.source.clone();
        canvas(
            move |bounds, window, _| {
                let tip = point(bounds.right(), bounds.center().y);
                source.set(window.content_mask().bounds.contains(&tip).then_some(tip));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Draw the selected page's card to the right of the sidebar. The card's own
    /// region, actions, focus and contents change immediately, even mid-flight.
    pub fn card(self, card: Card, window: &mut Window, cx: &mut App) -> Node {
        let Self {
            id,
            key,
            source,
            edge,
        } = self;
        let flight =
            window.use_keyed_state(ElementId::Name(id), cx, |_, _| RefCell::new(None::<Flight>));
        card.into_node().child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let mut state = flight.read(cx).borrow_mut();
                    let (Some(start), Some(key)) = (source.get(), key.as_ref()) else {
                        *state = None;
                        return;
                    };
                    if start.x + px(12.) > bounds.left() {
                        *state = None;
                        return;
                    }
                    let end = point(bounds.left(), bounds.center().y);
                    let offset = f32::from(start.y - end.y);
                    let now = presence::clock_ms();
                    let motion = state.get_or_insert_with(|| Flight::rest(key, offset));
                    let (y, elapsed) = motion.sample(key, offset, now, presence::lands_at_once(cx));
                    if elapsed < DURATION {
                        presence::ask_frame(window);
                    }
                    paint(
                        window,
                        bounds,
                        point(start.x, end.y + px(y)),
                        start.y,
                        end,
                        edge,
                        elapsed,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

const DURATION: f32 = 1040.;

struct Flight {
    key: SharedString,
    from: f32,
    to: f32,
    since: Option<f64>,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Flight {
    fn rest(key: &SharedString, offset: f32) -> Self {
        Self {
            key: key.clone(),
            from: offset,
            to: offset,
            since: None,
        }
    }

    fn sample(&mut self, key: &SharedString, offset: f32, now: f64, still: bool) -> (f32, f32) {
        let elapsed = self.since.map_or(DURATION, |t| (now - t).max(0.) as f32);
        let y = self.from + (self.to - self.from) * ease(elapsed / 260.);
        if still || (&self.key == key && self.to != offset) {
            // A scroll or layout change, not navigation: follow the measured row.
            *self = Self::rest(key, offset);
        } else if &self.key != key {
            self.key = key.clone();
            self.from = y;
            self.to = offset;
            self.since = Some(now);
            return (y, 0.);
        } else if elapsed < DURATION {
            return (y, elapsed);
        } else {
            self.since = None;
        }
        (offset, DURATION)
    }
}

fn paint(
    window: &mut Window,
    card: Bounds<Pixels>,
    start: Point<Pixels>,
    selected_y: Pixels,
    end: Point<Pixels>,
    edge: Rgba,
    ms: f32,
) {
    let tint = |a| Rgba {
        a: edge.a * a,
        ..edge
    };
    let gap = end.x - start.x;
    // Cubic with horizontal tangents, identical for the wire and the moving tip.
    let at = |t: f32| {
        point(
            start.x + gap * (1.5 * t - 1.5 * t * t + t * t * t),
            start.y + (end.y - start.y) * ease(t),
        )
    };
    let middle = start.x + gap * 0.5;
    let mut wire = PathBuilder::stroke(px(1.25));
    wire.move_to(start);
    wire.cubic_bezier_to(end, point(middle, start.y), point(middle, end.y));
    if let Ok(path) = wire.build() {
        window.paint_path(path, tint(0.56));
    }
    let disc = |window: &mut Window, p: Point<Pixels>, r: f32, color| {
        let r = px(r);
        let rect = Bounds::new(point(p.x - r, p.y - r), size(r * 2., r * 2.));
        window.paint_quad(fill(rect, color).corner_radii(r));
    };
    for p in [start, end] {
        disc(window, p, 5., tint(0.16));
        disc(window, p, 2.5, edge);
    }
    if ms >= DURATION {
        return;
    }
    let energy = ease(ms / 90.) * (1. - ease((ms - 420.) / 130.));
    // The switch leaves a foreshortened trail pointing to its new socket.
    let dy = f32::from(selected_y - start.y).clamp(-38., 38.);
    if dy.abs() > 1. {
        for i in 1..=12 {
            let t = i as f32 / 12.;
            disc(
                window,
                start + point(px(0.), px(t * dy)),
                2.5 - t,
                tint(energy * (1. - t) * 0.56),
            );
        }
    }
    // A near page and a distant one get the same length of trailing light.
    let t = ((ms - 170.) / 270.).clamp(0., 1.);
    let mut distances = [0_f32; 33];
    for i in 1..=32 {
        let a = at((i - 1) as f32 / 32.);
        let b = at(i as f32 / 32.);
        distances[i] = distances[i - 1] + f32::from(b.x - a.x).hypot(f32::from(b.y - a.y));
    }
    let along = |distance: f32| {
        let d = distance.clamp(0., distances[32]);
        let i = distances.partition_point(|x| *x < d).clamp(1, 32);
        let f = (d - distances[i - 1]) / (distances[i] - distances[i - 1]).max(0.001);
        at((i as f32 - 1. + f) / 32.)
    };
    let tip = along(t * distances[32]);
    let ice = presence::blend(edge, gpui::rgb(0x4af5ff), 0.74);
    if energy > 0. {
        for i in 1..=16 {
            let u = i as f32 / 16.;
            let behind = t * distances[32] - 29. * u;
            if behind > 0. {
                disc(
                    window,
                    along(behind),
                    3. - u,
                    with_alpha(ice, (1. - u) * energy),
                );
            }
        }
        disc(window, tip, 16., tint(0.1 * energy));
        disc(window, tip, 9., with_alpha(ice, 0.28 * energy));
        disc(window, tip, 5., with_alpha(ice, 0.96 * energy));
        disc(window, tip, 2.8, with_alpha(gpui::rgb(0xffffff), energy));
    }
    // On contact, two pulses turn the card's corners and travel its rails.
    let sweep = ease((ms - 430.) / 470.);
    if sweep <= 0. {
        return;
    }
    let half = f32::from(card.size.height) * 0.5;
    let width = f32::from(card.size.width);
    let r = theme::RADIUS.min(half).min(width * 0.5);
    if r <= 0. {
        return;
    }
    let straight = half - r;
    let turn = r * std::f32::consts::FRAC_PI_2;
    let across = width - 2. * r;
    let perimeter = 2. * (straight + turn) + across;
    let reach = sweep * perimeter;
    let fade = 1. - ease((ms - 900.) / (DURATION - 900.));
    let lit = presence::blend(ice, edge, ease((sweep - 0.45) * 2.));
    // The two strokes meet on the far edge, rather than evaporating
    // independently. The gathered light collapses into the border.
    let joined = ease((ms - 850.) / 65.) * fade;
    if joined > 0. {
        let socket = point(card.right(), end.y);
        for (r, alpha) in [(20., 0.07), (13., 0.14), (7., 0.34)] {
            disc(window, socket, r * joined, tint(alpha * joined));
        }
    }
    for sign in [-1., 1.] {
        let rail = |d: f32| {
            // Mirror the first corner so the second has exactly the same radius.
            let s = d.min(perimeter - d);
            let (x, y) = if s <= straight {
                (0., s)
            } else if s <= straight + turn {
                let a = (s - straight) / r;
                (r * (1. - a.cos()), straight + r * a.sin())
            } else {
                (r + s - straight - turn, half)
            };
            let x = if d > perimeter * 0.5 { width - x } else { x };
            end + point(px(x), px(y * sign))
        };
        for (length, weight, alpha, color) in [
            (perimeter, 1.5, 0.46, edge),
            (170., 11., 0.09, lit),
            (116., 5., 0.22, lit),
            (82., 2., 0.94, lit),
            (24., 1., 1., gpui::rgb(0xffffff)),
        ] {
            let from = (reach - length * fade).max(0.);
            let mut path = PathBuilder::stroke(px(weight));
            path.move_to(rail(from));
            let steps = ((reach - from) / 3.).ceil().clamp(2., 260.) as usize;
            for j in 1..=steps {
                path.line_to(rail(from + (reach - from) * j as f32 / steps as f32));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, with_alpha(color, alpha * fade));
            }
        }
        disc(window, rail(reach), 11., with_alpha(lit, 0.17 * fade));
        disc(window, rail(reach), 4., with_alpha(lit, 0.9 * fade));
        disc(
            window,
            rail(reach),
            2.,
            with_alpha(gpui::rgb(0xffffff), fade),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversal_starts_at_the_visible_point_and_scroll_is_not_navigation() {
        let a = "home".into();
        let b = "rooms".into();
        let mut f = Flight::rest(&a, -60.);
        assert_eq!(f.sample(&a, -60., 0., false), (-60., DURATION));
        assert_eq!(f.sample(&b, 60., 100., false), (-60., 0.));
        let (mid, _) = f.sample(&b, 60., 230., false);
        assert_eq!(mid, 0.);
        assert_eq!(f.sample(&a, -60., 230., false), (mid, 0.));
        assert_eq!(f.sample(&a, -80., 245., false), (-80., DURATION));
        assert_eq!(f.sample(&b, 40., 260., true), (40., DURATION));
        assert_eq!(f.sample(&b, 40., 270., false), (40., DURATION));
    }
}
