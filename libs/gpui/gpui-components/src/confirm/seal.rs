//! A confirmation that keeps its place from question to receipt. Presentation only:
//! the host owns the decision, its work, and the answer. No animation advances the state.

use gpui::{linear_color_stop, linear_gradient, FontWeight};

use super::*;
use crate::presence::{self, blend};

#[path = "seal_paint.rs"]
mod paint;

/// The state to show in an action row. Pass the same card ID through all three states.
/// This is an alternative to the ordinary confirmation, not a substitute for a risk prompt.
#[derive(Clone, Copy, Debug)]
pub enum SealState<'a> {
    Review(&'a Plan),
    Sending(&'a Plan),
    Answer(&'a Receipt),
}

impl<P> Confirm<P> {
    /// Project a single control's current state without retaining the payload or a dropped plan.
    pub fn decision(&self) -> Option<SealState<'_>> {
        match self.step() {
            Step::Asking(plan, _) => Some(SealState::Review(plan)),
            Step::Sending(plan) => Some(SealState::Sending(plan)),
            Step::Idle => self.receipt().map(SealState::Answer),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Review,
    Sending,
    Answer(Resolution),
}

impl Mark {
    fn duration(self) -> f32 {
        match self {
            Self::Review => 0.56,
            Self::Sending => 1.8,
            Self::Answer(_) => 0.68,
        }
    }

    fn tone(self) -> Tone {
        match self {
            Self::Review => Tone::Warn,
            Self::Sending => Tone::Info,
            Self::Answer(Resolution::Done) => Tone::Ok,
            Self::Answer(Resolution::NotDone) => Tone::Bad,
        }
    }
}

struct Strike {
    plan: SharedString,
    mark: Mark,
    start: f64,
    landed: bool,
}

impl Strike {
    fn sample(&mut self, plan: &SharedString, mark: Mark, now: f64, still: bool) -> f32 {
        if self.plan != *plan || self.mark != mark {
            self.plan = plan.clone();
            self.mark = mark;
            self.start = now;
            self.landed = false;
        }
        let progress = ((now - self.start) as f32 / mark.duration()).clamp(0., 1.);
        self.landed |= still || progress >= 1.;
        if self.landed {
            1.
        } else {
            progress
        }
    }
}

#[test]
fn seal_switching_plans_restarts_but_redrawing_the_same_plan_does_not() {
    let a = SharedString::from("a");
    let b = SharedString::from("b");
    let mut s = Strike {
        plan: a.clone(),
        mark: Mark::Review,
        start: 0.,
        landed: false,
    };
    assert!(s.sample(&a, Mark::Review, 0.2, false) > 0.);
    assert_eq!(s.sample(&b, Mark::Review, 0.2, false), 0.);
    assert_eq!(s.sample(&b, Mark::Sending, 0.25, false), 0.);
    assert_eq!(s.sample(&b, Mark::Sending, 0.3, true), 1.);
    assert_eq!(s.sample(&b, Mark::Sending, 0.4, false), 1.);
    assert_eq!(
        s.sample(&b, Mark::Answer(Resolution::NotDone), 0.4, false),
        0.
    );
}

impl SealState<'_> {
    /// Draw the plan or answer now, even on the first frame of a transition.
    /// Only Review mounts the two actions. Neither closure runs from a timer.
    pub fn card(
        self,
        id: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut App,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
        on_keep: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Node {
        let id = id.into();
        let (key, mark, name, value, title, words) = match self {
            Self::Review(plan) => (
                &plan.id,
                Mark::Review,
                plan.title.clone(),
                "asking",
                plan.title.clone(),
                SharedString::from(plan.said()),
            ),
            Self::Sending(plan) => (
                &plan.id,
                Mark::Sending,
                plan.title.clone(),
                "sending",
                "Sending…".into(),
                plan.title.clone(),
            ),
            Self::Answer(receipt) => {
                let (value, title) = match receipt.outcome {
                    Resolution::Done => ("done", "Done"),
                    Resolution::NotDone => ("not done", "Not done"),
                };
                (
                    &receipt.plan,
                    Mark::Answer(receipt.outcome),
                    "Last change".into(),
                    value,
                    title.into(),
                    receipt.words.clone(),
                )
            }
        };
        let now = presence::clock_secs();
        let reduced = presence::lands_at_once(cx);
        let strike = window.use_keyed_state(
            ElementId::Name(format!("{id}-strike").into()),
            cx,
            |_, _| Strike {
                plan: key.clone(),
                mark,
                start: now,
                landed: false,
            },
        );
        let t = strike.update(cx, |s, _| s.sample(key, mark, now, reduced));
        if t < 1. {
            presence::ask_frame(window);
        }
        let accent = ink(mark.tone());
        let ground = theme::rgb(theme::role::GROUND);
        let mut copy = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(5.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(theme::SIZE_HEADING + 2.))
                    .text_color(ink(Tone::Strong))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(theme::SIZE_SMALL))
                    .text_color(ink(Tone::Soft))
                    .child(words.clone()),
            );
        if let Self::Review(plan) = self {
            let send = button(
                ElementId::Name(format!("{id}-send").into()),
                plan.confirm.to_string(),
                plan.confirm.clone(),
            )
            .on_click(move |_, window, cx| on_confirm(window, cx));
            let keep = button(
                ElementId::Name(format!("{id}-keep").into()),
                format!("Keep: {}", plan.title),
                "Keep",
            )
            .on_click(move |_, window, cx| on_keep(window, cx));
            copy = copy.child(
                div()
                    .pt(px(5.))
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(send)
                    .child(keep),
            );
        }
        let role = if matches!(self, Self::Answer(_)) {
            Role::Status
        } else {
            Role::Region
        };
        labeled(ElementId::Name(id), role, name)
            .description(words)
            .value(value)
            .rounded(px(14.))
            .border_1()
            .border_color(blend(ground, accent, 0.36))
            .bg(linear_gradient(
                115.,
                linear_color_stop(blend(ground, accent, 0.125), 0.),
                linear_color_stop(ground, 0.78),
            ))
            .flex()
            .items_center()
            .min_h(px(148.))
            .gap(px(12.))
            .px(px(16.))
            .py(px(14.))
            .child(paint::seal(mark, t, accent, ground))
            .child(copy)
    }
}
