//! A picture's arrival and its moves, for any body: the in-frame chart's choreography ([`super::chart_frame::Reveal`])
//! made generic, so every picture a card holds arrives, moves and rests the way a forecast does.
//! [`super::chart_frame::Reveal`] is an [`Arrival`] of a chart.
//!
//! - **One arrival, the host's to step.** Asked where the motion is each time the picture's element is built
//!   ([`Arrival::at`]), it answers the body to draw, how far its arrival has run (`intro`, 1 the whole picture) and
//!   [`Wake::Frame`] while it runs (the host asks its window for one more frame), then [`Wake::Idle`] for good after
//!   [`super::chart::INTRO_S`]: a window at rest draws nothing. Reduce Motion ([`Unveil::Still`]) is whole at once.
//! - **Started when seen.** The clock starts at the picture's first paint inside its clip ([`Arrival::seen`]; the
//!   host learns of it from [`crate::gpu_view::gpu_view_seen`]), not when its element is first built: a card built
//!   and measured off screen arrives when it scrolls into view.
//! - **A new body moves once.** [`Arrival::refresh`] takes a body that replaces the one shown: the picture slides
//!   from what it shows to the new body over the same time ([`Morph::between`]), started when next seen, then rests
//!   on the new body's whole picture. A body of another shape arrives afresh; Reduce Motion swaps it at once.

use super::chart::Unveil;
use vulpine_gpui_surface::Wake;

/// A body that can slide to another of its shape.
pub trait Morph: Clone + PartialEq {
    /// `self` moved `t` (0..=1) of the way to `to`, or `None` when the two do not share a shape (the new body then
    /// arrives afresh). `t` 0 is `self` and 1 is `to`, exactly.
    fn between(&self, to: &Self, t: f32) -> Option<Self>;
}

/// One picture's motion: its arrival, or its move from a body it replaced to the new one; started when the picture
/// is first seen ([`Arrival::seen`]), run for the intro, then at rest for good.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrival<T> {
    motion: Unveil,
    /// The body the motion ends on (the newest).
    body: T,
    /// The body it moves from (a refresh), or `None` (the arrival).
    from: Option<T>,
    /// When the motion's clock started: the picture's first sight since it began (`None`: not seen yet).
    start: Option<f64>,
}

/// One frame of an [`Arrival`]: the body to draw, how far its arrival has run (1 the whole picture), how far a move
/// has run (`None`: no move, the body is the newest), and whether the host asks its window for another frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Step<T> {
    pub body: T,
    pub intro: f32,
    /// A move's eased progress, 0..=1, while the picture slides from a replaced body or waits to (a value word
    /// counts with it).
    pub moved: Option<f32>,
    pub wake: Wake,
}

impl<T: Morph> Arrival<T> {
    /// `body`'s arrival, waiting to be seen; `motion` is the window's (Reduce Motion: [`Unveil::Still`]).
    pub fn new(motion: Unveil, body: T) -> Arrival<T> {
        Arrival {
            motion,
            body,
            from: None,
            start: None,
        }
    }

    /// The body the motion ends on.
    pub fn body(&self) -> &T {
        &self.body
    }

    /// The body a move began from, while it runs or waits to be seen.
    pub fn from(&self) -> Option<&T> {
        self.from.as_ref()
    }

    /// The picture was painted inside its clip at `now` (seconds on the host's monotonic clock): a motion waiting
    /// to be seen starts here; one already running is not moved.
    pub fn seen(&mut self, now: f64) {
        self.start.get_or_insert(now);
    }

    /// Whether the motion waits for the picture's first sight (the host watches its next paint).
    pub fn waiting(&self) -> bool {
        self.motion == Unveil::Intro && self.start.is_none()
    }

    /// `body` replaces the one shown, at `now`. A picture at rest or mid-move slides from what it shows now to it
    /// (its clock starts when next seen); a picture still arriving, or not seen yet, arrives as the new body; a body
    /// of another shape arrives afresh. Reduce Motion: the new body at once. The same body changes nothing.
    pub fn refresh(&mut self, body: T, now: f64) {
        if body == self.body {
            return;
        }
        let arriving = self.from.is_none()
            && self
                .start
                .is_none_or(|s| self.motion.answer(now, s) == Wake::Frame);
        if self.motion != Unveil::Intro || arriving {
            self.body = body;
            return;
        }
        let shown = self.step(now).body;
        let slides = shown.between(&body, 0.5).is_some();
        self.from = slides.then_some(shown);
        self.body = body;
        self.start = None;
    }

    /// The frame at `now`: what to draw and whether the host asks for another frame ([`Wake::Frame`] while the
    /// motion runs, [`Wake::Idle`] at rest and while it waits to be seen).
    pub fn at(&mut self, now: f64) -> Step<T> {
        let step = self.step(now);
        if step.wake == Wake::Idle && self.start.is_some() {
            self.from = None;
        }
        step
    }

    fn step(&self, now: f64) -> Step<T> {
        let still = |body: &T, intro, moved, wake| Step {
            body: body.clone(),
            intro,
            moved,
            wake,
        };
        let Some(start) = self.start.filter(|_| self.motion == Unveil::Intro) else {
            return match (self.motion, &self.from) {
                (Unveil::Intro, Some(from)) => still(from, 1.0, Some(0.0), Wake::Idle),
                (Unveil::Intro, None) => still(&self.body, 0.0, None, Wake::Idle),
                (motion, _) => still(&self.body, 1.0, None, motion.answer(now, now)),
            };
        };
        let (eased, wake) = (
            self.motion.intro(now, start),
            self.motion.answer(now, start),
        );
        match &self.from {
            Some(from) => Step {
                body: from
                    .between(&self.body, eased)
                    .unwrap_or_else(|| self.body.clone()),
                intro: 1.0,
                moved: (wake == Wake::Frame).then_some(eased),
                wake,
            },
            None => still(&self.body, eased, None, wake),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::chart::INTRO_S;
    use super::{Arrival, Morph, Unveil, Wake};

    /// A body of one number per slot.
    #[derive(Clone, Debug, PartialEq)]
    struct Levels(Vec<f32>);

    impl Morph for Levels {
        fn between(&self, to: &Self, t: f32) -> Option<Self> {
            (self.0.len() == to.0.len()).then(|| {
                Levels(
                    self.0
                        .iter()
                        .zip(&to.0)
                        .map(|(a, b)| a + (b - a) * t)
                        .collect(),
                )
            })
        }
    }

    #[test]
    fn any_body_arrives_when_seen_then_rests_for_good() {
        let mut arrival = Arrival::new(Unveil::Intro, Levels(vec![0.2, 0.8]));
        assert!(arrival.waiting());
        let unseen = arrival.at(5.0);
        assert_eq!(
            (unseen.intro, unseen.wake),
            (0.0, Wake::Idle),
            "built off screen"
        );
        arrival.seen(9.0);
        let half = arrival.at(9.0 + INTRO_S / 2.0);
        assert!((half.intro - 0.5).abs() < 1e-6);
        assert_eq!((half.moved, half.wake), (None, Wake::Frame));
        let rest = arrival.at(9.0 + INTRO_S);
        assert_eq!((rest.intro, rest.wake), (1.0, Wake::Idle));
        assert_eq!(arrival.at(9_000.0).wake, Wake::Idle, "never again");
    }

    #[test]
    fn a_new_body_of_the_shape_slides_and_says_how_far() {
        let mut arrival = Arrival::new(Unveil::Intro, Levels(vec![0.0, 1.0]));
        arrival.seen(0.0);
        arrival.at(INTRO_S);
        arrival.refresh(Levels(vec![1.0, 0.0]), 4.0);
        let waiting = arrival.at(4.0);
        assert_eq!(
            waiting.body,
            Levels(vec![0.0, 1.0]),
            "the old body until seen"
        );
        assert_eq!((waiting.moved, waiting.wake), (Some(0.0), Wake::Idle));
        assert_eq!(arrival.from(), Some(&Levels(vec![0.0, 1.0])));
        arrival.seen(4.0);
        let mid = arrival.at(4.0 + INTRO_S / 2.0);
        assert_eq!(mid.body, Levels(vec![0.5, 0.5]));
        assert_eq!(
            (mid.intro, mid.moved, mid.wake),
            (1.0, Some(0.5), Wake::Frame)
        );
        let rest = arrival.at(4.0 + INTRO_S);
        assert_eq!(rest.body, Levels(vec![1.0, 0.0]));
        assert_eq!((rest.moved, rest.wake), (None, Wake::Idle));
        assert_eq!(arrival.from(), None, "at rest the move is over");
    }

    #[test]
    fn another_shape_arrives_afresh_and_reduce_motion_swaps() {
        let mut arrival = Arrival::new(Unveil::Intro, Levels(vec![0.0, 1.0]));
        arrival.seen(0.0);
        arrival.at(INTRO_S);
        arrival.refresh(Levels(vec![0.3]), 2.0);
        assert!(arrival.waiting());
        arrival.seen(2.0);
        let first = arrival.at(2.0);
        assert_eq!((first.body, first.intro), (Levels(vec![0.3]), 0.0));
        let mut still = Arrival::new(Unveil::Still, Levels(vec![0.1]));
        assert!(!still.waiting());
        still.refresh(Levels(vec![0.9]), 1.0);
        let swapped = still.at(1.0);
        assert_eq!(
            (swapped.body, swapped.intro, swapped.moved, swapped.wake),
            (Levels(vec![0.9]), 1.0, None, Wake::Idle)
        );
    }
}
