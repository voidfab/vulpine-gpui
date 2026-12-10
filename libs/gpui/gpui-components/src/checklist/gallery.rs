//! The setup widgets' gallery: a step rail beside a page with three download bars (resumed, still working, done) and a
//! grouped checklist, in the Fox tokens. The native gate (`tests/setup_kit_gate.rs`) draws it headless and captures its
//! states; `examples/kit-gallery.rs --setup` is its window. Every word is a fixture; nothing is read and nothing runs.

use std::rc::Rc;

use gpui::{
    div, px, AppContext, Context, Entity, IntoElement, ParentElement, Render, Role, SharedString,
    Styled, Window,
};

use super::{checklist_keyed, Item, OnRow, State};
use crate::a11y::labeled;
use crate::steps::{progress_bar, step_rail, OnStep, Progress, Step, StepState};
use crate::theme::{self, ink, rgb, Theme, Tone};

/// The fixture rows: a doctor part-way through.
pub fn sample_items() -> Vec<Item> {
    vec![
        Item::new(
            "launchd:gateway",
            "the agent is registered but not running",
            State::Needed,
        )
        .chip("MISSING")
        .action("Start the gateway")
        .detail(
            "launchd starts the gateway at login; Start asks it to start now. Nothing is written.",
        )
        .group("Runtime"),
        Item::new(
            "port:gateway",
            "follows launchd:gateway (localhost)",
            State::Waiting,
        )
        .chip("WAIT")
        .group("Runtime"),
        Item::new(
            "gateway:signature",
            "Developer ID, the pinned team",
            State::Ready,
        )
        .chip("OK")
        .group("Runtime"),
        Item::new("model:parakeet-coreml", "verified by sha256", State::Ready)
            .chip("OK")
            .group("Models and voice"),
        Item::new(
            "model:tts-codec",
            "downloading, 0.29 GB left",
            State::Needed,
        )
        .chip("MISSING")
        .action("Show download")
        .group("Models and voice"),
        Item::new(
            "brain:provider",
            "pi runs, but no model provider is signed in",
            State::Note,
        )
        .chip("NOTE")
        .action("Sign in")
        .detail("A note never fails setup: the brain cannot answer until a provider is signed in.")
        .group("Brain"),
    ]
}

/// The fixture rail: seven steps, the fifth current.
pub fn sample_steps() -> Vec<Step> {
    let s = |key: &'static str, title: &'static str, hint: &'static str, state| {
        Step::new(key, title, hint, state)
    };
    vec![
        s("welcome", "Welcome", "what this Mac runs", StepState::Done),
        s(
            "permissions",
            "Permissions",
            "one at a time",
            StepState::Done,
        ),
        s("runtime", "Runtime", "gateway and helpers", StepState::Done),
        s("models", "Models", "voices and speech", StepState::Done),
        s("doctor", "Doctor", "until all green", StepState::Current),
        s("first-turn", "First turn", "say hello", StepState::Waiting),
        s("done", "Done", "pair a device", StepState::Waiting),
    ]
}

/// The gallery: the rail, the bars and the checklist; a fix pressed turns its row (and the rows that follow it) ready.
pub struct SetupGallery {
    items: Vec<Item>,
    steps: Vec<Step>,
    looking_at: SharedString,
    pressed: Vec<SharedString>,
    theme: Theme,
}

impl SetupGallery {
    pub fn new() -> Self {
        SetupGallery {
            items: sample_items(),
            steps: sample_steps(),
            looking_at: "doctor".into(),
            pressed: Vec::new(),
            theme: Theme::fox(),
        }
    }

    /// The rows as drawn now.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The step the page shows (a press on a reached step moves it).
    pub fn looking_at(&self) -> &SharedString {
        &self.looking_at
    }

    /// The actions pressed so far, by row key.
    pub fn pressed(&self) -> &[SharedString] {
        &self.pressed
    }

    fn press(&mut self, key: &SharedString) {
        self.pressed.push(key.clone());
        let follows = format!("follows {key}");
        for item in &mut self.items {
            if &item.key == key || item.words.starts_with(&follows) {
                item.state = State::Ready;
                item.chip = "OK".into();
                item.action = None;
                if &item.key == key {
                    item.words = "fixed from this window".into();
                }
            }
        }
    }
}

impl Default for SetupGallery {
    fn default() -> Self {
        SetupGallery::new()
    }
}

fn press_handlers(this: Entity<SetupGallery>) -> (OnRow, OnStep) {
    let rows = this.clone();
    let on_action: OnRow = Rc::new(move |key, _, cx| {
        rows.update(cx, |g, cx| {
            g.press(key);
            cx.notify();
        })
    });
    let on_step: OnStep = Rc::new(move |key, _, cx| {
        this.update(cx, |g, cx| {
            g.looking_at = key.clone();
            cx.notify();
        })
    });
    (on_action, on_step)
}

impl Render for SetupGallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::set_active(Some(&self.theme));
        let (on_action, on_step) = press_handlers(cx.entity());
        let position = self
            .steps
            .iter()
            .position(|s| s.key == self.looking_at)
            .unwrap_or(0);
        let title = self.steps.get(position).map_or("", |s| s.title.as_ref());
        let eyebrow = format!(
            "Step {} of {} \u{b7} {title}",
            position + 1,
            self.steps.len()
        );

        let sidebar = div()
            .w(px(crate::steps::RAIL_WIDTH + 2.0 * theme::space::L))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(theme::space::L))
            .p(px(theme::space::L))
            .bg(rgb(theme::role::SUNKEN))
            .border_r_1()
            .border_color(rgb(theme::role::LINE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_family(theme::MONO)
                            .text_size(px(theme::SIZE_HEADING))
                            .text_color(ink(Tone::Strong))
                            .child("SETUP KIT"),
                    )
                    .child(theme::eyebrow("checklist \u{b7} steps \u{b7} progress")),
            )
            .child(step_rail("rail", "Setup steps", &self.steps, on_step));

        let bars = div()
            .flex()
            .flex_col()
            .gap(px(theme::space::M))
            .p(px(theme::space::L))
            .rounded(px(theme::RADIUS))
            .border_1()
            .border_color(rgb(theme::role::LINE))
            .bg(rgb(theme::role::RAISED))
            .child(theme::eyebrow("downloads"))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(theme::space::XL))
                    .child(div().flex_1().child(progress_bar(
                        "bar-talker",
                        "Qwen3-TTS talker",
                        &Progress::bytes(612_000_000, 992_615_488).resumed_at(400_000_000),
                        612_000_000.0 / 992_615_488.0,
                        Tone::Accent,
                    )))
                    .child(div().flex_1().child(progress_bar(
                        "bar-hash",
                        "Parakeet hash check",
                        &Progress::unknown(),
                        0.0,
                        Tone::Info,
                    )))
                    .child(div().flex_1().child(progress_bar(
                        "bar-cuelight",
                        "CueLight-Nano",
                        &Progress::bytes(2_859_564, 2_859_564),
                        1.0,
                        Tone::Ok,
                    ))),
            );

        let checks = div()
            .flex()
            .flex_col()
            .p(px(theme::space::L))
            .rounded(px(theme::RADIUS))
            .border_1()
            .border_color(rgb(theme::role::LINE))
            .bg(rgb(theme::role::RAISED))
            .child(checklist_keyed(
                "doctor",
                "The doctor",
                &self.items,
                window,
                cx,
                on_action,
            ));

        let page = labeled("setup-page", Role::Region, "Setup page")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(theme::space::L))
            .p(px(theme::PAD))
            .child(theme::eyebrow(&eyebrow))
            .child(
                div()
                    .text_size(px(theme::SIZE_TITLE + 4.0))
                    .text_color(ink(Tone::Strong))
                    .child("Checking everything works"),
            )
            .child(
                div()
                    .text_size(px(theme::SIZE_BODY))
                    .text_color(ink(Tone::Soft))
                    .child("Each row is a checklist item. A safe fix is a button; anything else says what to do in words."),
            )
            .child(bars)
            .child(checks);

        div()
            .size_full()
            .flex()
            .flex_row()
            .bg(rgb(theme::role::GROUND))
            .font_family(theme::SANS)
            .text_size(px(theme::SIZE_BODY))
            .text_color(ink(Tone::Plain))
            .child(sidebar)
            .child(page)
    }
}

/// A window's root for the gallery (the example and the gate open it the same way).
pub fn open(cx: &mut gpui::App) -> Entity<SetupGallery> {
    cx.new(|_| SetupGallery::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pressed_fix_turns_its_row_and_its_followers_ready() {
        let mut g = SetupGallery::new();
        let before = super::super::Summary::of(g.items());
        g.press(&"launchd:gateway".into());
        let after = super::super::Summary::of(g.items());
        assert_eq!(after.ready, before.ready + 2, "the row and port:gateway");
        assert_eq!(g.pressed(), &[SharedString::from("launchd:gateway")][..]);
        assert!(g
            .items()
            .iter()
            .find(|i| i.key == "launchd:gateway")
            .is_some_and(|i| i.action.is_none()));
    }
}
