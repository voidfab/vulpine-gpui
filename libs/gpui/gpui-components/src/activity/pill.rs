//! The LED matrix drawn, and the status pill it sits in: round LEDs with a dim unlit grid, a soft halo under each lit
//! one and a white-hot core at full brightness; the pill is a dark capsule with the matrix at its left, the activity's
//! words beside it with a highlight that runs across the letters, and a glow in the activity's tint under the whole
//! pill. A change of activity crossfades: the old words rise and fade as the new ones rise into place, and the LEDs and
//! the glow blend from one tint to the next ([`Shown::mix`]).
//!
//! [`Tour`] plays a list of stops once (thinking, searching, ... done) and holds on the last; [`TourView`] is that tour
//! as a view a host drops in: it asks one timer per 80 ms clock step while it plays and nothing once it holds, and under
//! Reduce Motion it draws the last stop still. Library-shaped: words, a pattern and a tint in; nothing here knows
//! what it reports.

use std::time::Instant;

use gpui::{
    div, point, px, BoxShadow, Context, Div, ElementId, FontWeight, Hsla, IntoElement,
    ParentElement, Render, Rgba, Role, SharedString, Styled, Window,
};

use super::cells::Activity;
use super::clock::{self, Beat, REPRESENTATIVE};
use super::led::{LedLevels, LedPattern, CHECK_STEPS, SIDE};
use super::paint::{color, luma, oklch};
use crate::a11y::{labeled, Name, Node};

#[cfg(all(feature = "pill-card", target_os = "macos"))]
#[path = "notice.rs"]
pub mod notice;

/// Steps a change of activity takes to crossfade (400 ms on the 80 ms clock).
pub const SWITCH: u64 = 5;

/// The pill's height at scale 1, in points; the matrix is a little under it.
pub const PILL_HEIGHT: f32 = 56.0;
const MATRIX: f32 = 40.0;

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a, ..c }
}

const WHITE: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};
const BLACK: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};
/// The words' resting ink, before the highlight lifts a letter toward white.
const INK: Rgba = Rgba {
    r: 0.78,
    g: 0.78,
    b: 0.82,
    a: 1.0,
};
/// The capsule's ground.
const CAPSULE: Rgba = Rgba {
    r: 0.022,
    g: 0.022,
    b: 0.03,
    a: 1.0,
};

/// An LED's colour at brightness `v`: unlit, a dark tint of the colour (the panel's grid stays visible); lit, the tint,
/// running to white in the brightest core.
pub fn led_color(tint: Rgba, v: f32) -> Rgba {
    // The grid's share of the tint falls as the tint brightens, so a yellow grid is as dark as a violet one.
    let share = (0.08 / luma(tint).max(0.01)).min(0.13);
    let dim = Rgba {
        r: 0.025 + tint.r * share,
        g: 0.025 + tint.g * share,
        b: 0.03 + tint.b * share,
        a: 1.0,
    };
    let v = v.clamp(0.0, 1.0);
    let lit = mix(dim, tint, (v / 0.6).min(1.0));
    mix(lit, WHITE, ((v - 0.6) / 0.4).max(0.0) * 0.85)
}

/// A frame of LEDs in `tint`, `size` points square, with no accessibility node (decoration).
pub fn matrix(frame: &LedLevels, tint: Rgba, size: f32) -> Div {
    let pitch = size / SIDE as f32;
    let (dot, halo) = (pitch * 0.74, pitch * 1.6);
    let mut out = div().relative().flex_none().w(px(size)).h(px(size));
    let centre = |i: usize| {
        (
            (i % SIDE) as f32 * pitch + pitch / 2.0,
            (i / SIDE) as f32 * pitch + pitch / 2.0,
        )
    };
    let round = |cx: f32, cy: f32, d: f32, fill: Rgba| {
        div()
            .absolute()
            .left(px(cx - d / 2.0))
            .top(px(cy - d / 2.0))
            .w(px(d))
            .h(px(d))
            .rounded_full()
            .bg(fill)
    };
    // The halos first, under every dot.
    for (i, v) in frame.iter().enumerate().filter(|(_, v)| **v > 0.15) {
        let (cx, cy) = centre(i);
        out = out.child(round(cx, cy, halo, alpha(tint, 0.42 * v)));
    }
    for (i, v) in frame.iter().enumerate() {
        let (cx, cy) = centre(i);
        out = out.child(round(cx, cy, dot, led_color(tint, *v)));
    }
    out
}

/// A pattern's LEDs at clock step `step` (`reduced`: its one representative frame), as decoration.
pub fn decor(pattern: LedPattern, tint: Rgba, step: u64, reduced: bool, size: f32) -> Div {
    matrix(&pattern.frame(pattern.shown(step, reduced)), tint, size)
}

/// One of the eleven activities in LEDs: [`LedPattern::of`] in the activity's own hue, as decoration (the pixel glyph's
/// twin, [`super::decor`]).
pub fn decor_for(activity: Activity, step: u64, reduced: bool, size: f32) -> Div {
    decor(
        LedPattern::of(activity),
        color(activity),
        step,
        reduced,
        size,
    )
}

/// One stop of a pill: what the LEDs draw, the words and the tint.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub pattern: LedPattern,
    pub label: SharedString,
    pub tint: Rgba,
}

impl Stop {
    pub fn new(pattern: LedPattern, label: impl Into<SharedString>, tint: Rgba) -> Stop {
        Stop {
            pattern,
            label: label.into(),
            tint,
        }
    }
}

/// What a pill shows at one moment: the stop it is on (with that stop's own step), the one it leaves while the
/// crossfade runs, and how far the crossfade is (1: done).
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    pub to: (&'a Stop, u64),
    pub from: Option<(&'a Stop, u64)>,
    pub mix: f32,
}

impl<'a> Shown<'a> {
    /// One stop, still or moving on its own step.
    pub fn at(stop: &'a Stop, step: u64) -> Shown<'a> {
        Shown {
            to: (stop, step),
            from: None,
            mix: 1.0,
        }
    }
}

/// The crossfade's progress `steps` into a change: eased, 0 to 1 over [`SWITCH`] steps.
pub fn switch_mix(steps: u64) -> f32 {
    let t = (steps as f32 / SWITCH as f32).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How bright letter `i` of `len` is at step `step`: a highlight runs across the words, then pauses; under
/// `reduced` every letter is the same.
pub fn shimmer(i: usize, len: usize, step: u64, reduced: bool) -> f32 {
    if reduced {
        return 0.82;
    }
    let head = (step % (len as u64 + 8)) as f32 - 2.0;
    let d = i as f32 - head;
    0.58 + 0.42 * (-(d * d) / 1.8).exp()
}

fn hsla(c: Rgba) -> Hsla {
    c.into()
}

/// One line of a stop's words, each letter in its own ink (the highlight), `fade` its opacity and `lift` its offset.
fn words(stop: &Stop, step: u64, fade: f32, lift: f32, floor: f32, reduced: bool, k: f32) -> Div {
    let len = stop.label.chars().count();
    let mut line = div()
        .relative()
        .flex()
        .flex_row()
        .top(px(lift))
        .text_size(px(21.0 * k))
        .font_weight(FontWeight::MEDIUM);
    for (i, ch) in stop.label.chars().enumerate() {
        let v = if floor > 0. {
            shimmer(i, len, step, reduced).max(floor)
        } else {
            0.7
        };
        let ink = mix(INK, WHITE, (v - 0.58) / 0.42);
        line = line.child(
            div()
                .text_color(alpha(ink, (0.45 + 0.55 * v) * fade))
                .child(SharedString::from(ch.to_string())),
        );
    }
    line
}

/// The pill: Role::Status named `name` (stable), the shown stop's words as its value. `reduced`: no highlight runs
/// and the LEDs draw their representative frame (pass a [`Shown`] with no `from` to land a change at once).
pub fn pill(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    shown: Shown<'_>,
    reduced: bool,
    scale: f32,
) -> Node {
    let k = super::rows::row_scale(scale);
    let (tint, emblem, label) = face(shown, reduced, k, false);
    capsule(id, name, shown.to.0, k, tint, emblem, label)
}

fn face(shown: Shown<'_>, reduced: bool, k: f32, expanded: bool) -> (Rgba, Div, Div) {
    let (to, to_step) = shown.to;
    let frame_of = |stop: &Stop, step: u64| {
        let step = if reduced { REPRESENTATIVE } else { step };
        let mut frame = stop.pattern.frame(step);
        if expanded && stop.pattern == LedPattern::Scan {
            // A faint loupe behind the moving search light on the larger surface.
            for i in [1, 2, 3, 7, 11, 14, 18, 21, 25, 29, 30, 31, 32, 40, 48] {
                frame[i] = frame[i].max(0.40);
            }
        }
        frame
    };
    let mut frame = frame_of(to, to_step);
    let mut tint = to.tint;
    if let Some((from, from_step)) = shown.from {
        let old = frame_of(from, from_step);
        for (v, o) in frame.iter_mut().zip(old) {
            *v = o + (*v - o) * shown.mix;
        }
        tint = mix(from.tint, to.tint, shown.mix);
    }
    // The words' box is as wide as the longer of the two lines (an unseen copy sizes it) and clips: the old words roll up
    // out of it, fading fast, as the new ones roll up into place, neither cut short nor drawn over the other.
    let longer = match shown.from {
        Some((from, _)) if shown.mix < 1.0 && from.label.len() > to.label.len() => from,
        _ => to,
    };
    let mut label = div()
        .relative()
        .overflow_hidden()
        .child(words(longer, 0, 0.0, 0.0, 0., true, k))
        .child(div().absolute().left_0().top_0().child(words(
            to,
            to_step,
            shown.mix,
            24.0 * k * (1.0 - shown.mix),
            if expanded { 0.76 } else { 0.58 },
            reduced,
            k,
        )));
    if let Some((from, from_step)) = shown.from.filter(|_| shown.mix < 1.0) {
        label = label.child(div().absolute().left_0().top_0().child(words(
            from,
            from_step,
            (1.0 - shown.mix).powi(3),
            -24.0 * k * shown.mix,
            0.,
            reduced,
            k,
        )));
    }
    (tint, matrix(&frame, tint, MATRIX * k), label)
}

fn capsule(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    to: &Stop,
    k: f32,
    tint: Rgba,
    emblem: Div,
    label: Div,
) -> Node {
    let glow = BoxShadow {
        color: hsla(alpha(tint, 0.30)),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(44.0 * k),
        spread_radius: px(2.0 * k),
        inset: false,
    };
    let drop = BoxShadow {
        color: hsla(alpha(BLACK, 0.55)),
        offset: point(px(0.0), px(8.0 * k)),
        blur_radius: px(24.0 * k),
        spread_radius: px(0.0),
        inset: false,
    };
    labeled(id, Role::Status, name)
        .value(to.label.to_string())
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .h(px(PILL_HEIGHT * k))
        .pl(px(9.0 * k))
        .pr(px(26.0 * k))
        .gap(px(14.0 * k))
        .rounded_full()
        .bg(CAPSULE)
        .border_1()
        .border_color(alpha(WHITE, 0.07))
        .shadow(vec![glow, drop])
        .child(emblem)
        .child(label)
}

/// A list of stops played once, each held for `dwell` steps, then held on the last.
#[derive(Clone, Debug, PartialEq)]
pub struct Tour {
    pub stops: Vec<Stop>,
    pub dwell: u64,
}

/// Where a tour is: the stop it shows (and its own step), the one it leaves and the crossfade's progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At {
    pub to: usize,
    pub to_step: u64,
    pub from: Option<(usize, u64)>,
    pub mix: f32,
}

impl Tour {
    /// The six stops of an agent's turn: thinking, searching, translating, sorting, deploying,
    /// done, each in its own tint, two seconds each.
    pub fn sample() -> Tour {
        Tour {
            stops: vec![
                Stop::new(
                    LedPattern::Constellation,
                    "Thinking",
                    oklch(0.66, 0.20, 292.0),
                ),
                Stop::new(LedPattern::Scan, "Searching", oklch(0.82, 0.13, 205.0)),
                Stop::new(LedPattern::Morph, "Translating", oklch(0.91, 0.17, 105.0)),
                Stop::new(LedPattern::Bars, "Sorting", oklch(0.72, 0.18, 48.0)),
                Stop::new(LedPattern::Rise, "Deploying", oklch(0.66, 0.26, 345.0)),
                Stop::new(LedPattern::Check, "Done", oklch(0.80, 0.17, 158.0)),
            ],
            dwell: 25,
        }
    }

    /// Steps until the tour holds: every stop but the last for its dwell, then the last one's entrance.
    pub fn length(&self) -> u64 {
        let n = self.stops.len() as u64;
        n.saturating_sub(1) * self.dwell + SWITCH.max(CHECK_STEPS) + 1
    }

    /// Whether the tour holds on its last stop at step `s` of its play.
    pub fn finished(&self, s: u64) -> bool {
        s >= self.length()
    }

    /// The last stop, held: its representative frame.
    pub fn still(&self) -> At {
        At {
            to: self.stops.len().saturating_sub(1),
            to_step: REPRESENTATIVE,
            from: None,
            mix: 1.0,
        }
    }

    /// Where the tour is at step `s` of its play.
    pub fn at(&self, s: u64) -> At {
        let n = self.stops.len() as u64;
        if n == 0 || self.finished(s) {
            return self.still();
        }
        let index = (s / self.dwell.max(1)).min(n - 1);
        let local = s - index * self.dwell;
        let leaving =
            (index > 0 && local < SWITCH).then(|| (index as usize - 1, self.dwell + local));
        At {
            to: index as usize,
            to_step: local,
            from: leaving,
            mix: if leaving.is_some() {
                switch_mix(local)
            } else {
                1.0
            },
        }
    }

    /// What the pill draws for `at`.
    pub fn shown(&self, at: At) -> Option<Shown<'_>> {
        let to = self.stops.get(at.to)?;
        Some(Shown {
            to: (to, at.to_step),
            from: at
                .from
                .and_then(|(i, step)| self.stops.get(i).map(|s| (s, step))),
            mix: at.mix,
        })
    }
}

/// When a view's play started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// Not played: the last stop, still.
    Never,
    /// Plays from the view's next draw (a folded section that opens later still sees the first stop).
    OnDraw,
    /// Played from this clock step.
    At(u64),
}

/// A tour as a view: still on its last stop until [`TourView::replay`] (or from its first draw, [`TourView::playing`]),
/// then played once on the shared clock.
pub struct TourView {
    tour: Tour,
    id: ElementId,
    name: &'static str,
    started: Start,
    reduced: bool,
    scale: f32,
    beat: Beat,
    #[cfg(all(feature = "pill-card", target_os = "macos"))]
    notice: Option<notice::Card>,
    /// A gate's or a film's own step of the play (the clock is not read then).
    pub fixed: Option<u64>,
}

impl TourView {
    /// A view of `tour` under the host's element `id`, named `name` for a screen reader, still on its last stop.
    pub fn new(tour: Tour, id: impl Into<ElementId>, name: &'static str) -> TourView {
        TourView {
            tour,
            id: id.into(),
            name,
            started: Start::Never,
            reduced: false,
            scale: 1.0,
            beat: Beat::default(),
            #[cfg(all(feature = "pill-card", target_os = "macos"))]
            notice: None,
            fixed: None,
        }
    }

    /// Plays from the first stop as the view is first drawn.
    pub fn playing(mut self) -> TourView {
        self.started = Start::OnDraw;
        self
    }

    /// Every length times `scale` (kept inside the rows' bounds).
    pub fn scaled(mut self, scale: f32) -> TourView {
        self.scale = scale;
        self
    }

    /// The host's Reduce Motion (the app's own reading is honoured as well).
    pub fn set_reduced(&mut self, reduced: bool) {
        #[cfg(all(feature = "pill-card", target_os = "macos"))]
        if reduced && self.notice.is_some() {
            self.started = Start::Never;
        }
        self.reduced = reduced;
    }

    /// Plays the tour again from its first stop.
    pub fn replay(&mut self, cx: &mut Context<Self>) {
        #[cfg(all(feature = "pill-card", target_os = "macos"))]
        if let Some(card) = &mut self.notice {
            card.interrupt();
        }
        self.started = Start::At(clock::step(Instant::now()));
        cx.notify();
    }

    /// The tour.
    pub fn tour(&self) -> &Tour {
        &self.tour
    }

    /// The step of the play now, if it plays.
    fn elapsed(&self) -> Option<u64> {
        self.fixed.or(match self.started {
            Start::Never => None,
            Start::OnDraw => Some(0),
            Start::At(from) => Some(clock::step(Instant::now()).saturating_sub(from)),
        })
    }

    /// Where the tour is now (`reduced`: the held last stop).
    pub fn at(&self, reduced: bool) -> At {
        match self.elapsed() {
            Some(s) if !reduced => self.tour.at(s),
            _ => self.tour.still(),
        }
    }

    /// Whether the view asks for its next step: it plays, has not finished, and nothing reduces it.
    pub fn moving(&self, reduced: bool) -> bool {
        !reduced && self.fixed.is_none() && self.elapsed().is_some_and(|s| !self.tour.finished(s))
    }

    /// Whether a timer for the next step is pending.
    pub fn scheduled(&self) -> bool {
        self.beat.scheduled()
    }
}

impl Render for TourView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        if self.started == Start::OnDraw {
            self.started = Start::At(clock::step(Instant::now()));
        }
        self.beat.drive(self.moving(reduced), window, cx);
        let at = self.at(reduced);
        let Some(shown) = self.tour.shown(at) else {
            return div().into_any_element();
        };
        #[cfg(all(feature = "pill-card", target_os = "macos"))]
        if self.notice.is_some() {
            return self.draw_notice(at, reduced, window);
        }
        pill(self.id.clone(), self.name, shown, reduced, self.scale).into_any_element()
    }
}

#[cfg(test)]
#[path = "pill_tests.rs"]
mod tests;
