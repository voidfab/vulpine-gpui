//! Where a multi-step flow stands, and how far a long job has got (a setup window's left rail and its download bars).
//!
//! - [`StepState`] and [`Step`]: done, current, waiting, blocked. A reached step (done, current, blocked) is a
//!   `Role::Button` a press or the keyboard can go back to; a waiting one is a `Role::ListItem`, never a tab stop.
//! - [`step_rail`]: the rail, `Role::List` named by the caller, "Step 5 of 7" its value; the current step lit (its
//!   ground), a focused step ringed in the accent.
//! - [`progress_bar`]: `Role::ProgressIndicator`, determinate with its bytes in words ("612 MB of 993 MB"),
//!   indeterminate, and a "resumed at" mark: the share a resumed download kept is drawn dimmer, a tick where it
//!   resumed.
//! - [`ProgressMotion`]: the bar's value eased to each new reading over [`EASE`] seconds; a frame is asked only while
//!   it moves, so a bar whose value does not change draws 0 frames; with reduced motion it snaps. The first reading
//!   is drawn where it is. An indeterminate bar is a still pattern (busy, not animated: it has no value to move to).
//! - [`meter`]: the bare track and fill, for a summary's share.
//!
//! Library-shaped: words, numbers and callbacks in; no clock of its own (the caller passes seconds) and no app types.

use std::rc::Rc;

use gpui::{
    div, px, relative, App, Div, ElementId, InteractiveElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::a11y::{labeled, Name, Node};
use crate::theme::{self, ink, rgb, Tone};

// ------------------------------------------------------------------------------------------------ the step rail

/// Where a step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepState {
    Done,
    Current,
    /// Not reached yet.
    Waiting,
    /// Reached, and cannot go on until something is fixed.
    Blocked,
}

impl StepState {
    /// Whether the step has been reached (and so can be gone back to).
    pub const fn reached(self) -> bool {
        !matches!(self, StepState::Waiting)
    }

    /// The step's word, its value for a screen reader.
    pub const fn word(self) -> &'static str {
        match self {
            StepState::Done => "done",
            StepState::Current => "current",
            StepState::Waiting => "waiting",
            StepState::Blocked => "blocked",
        }
    }

    /// The mark beside the title.
    pub const fn mark(self) -> &'static str {
        match self {
            StepState::Done => "\u{2713}",
            StepState::Current => "\u{25cf}",
            StepState::Waiting => "\u{25cb}",
            StepState::Blocked => "!",
        }
    }

    /// The mark's tone.
    pub const fn tone(self) -> Tone {
        match self {
            StepState::Done => Tone::Ok,
            StepState::Current => Tone::Accent,
            StepState::Waiting => Tone::Muted,
            StepState::Blocked => Tone::Bad,
        }
    }
}

/// One step's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Stable ("models"); the element id and the key a press reports.
    pub key: SharedString,
    /// The step's name ("Models").
    pub title: SharedString,
    /// One short line under it ("voices and speech").
    pub hint: SharedString,
    pub state: StepState,
}

impl Step {
    pub fn new(
        key: impl Into<SharedString>,
        title: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        state: StepState,
    ) -> Self {
        Step {
            key: key.into(),
            title: title.into(),
            hint: hint.into(),
            state,
        }
    }
}

/// A press of a reached step, with its key.
pub type OnStep = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// "Step 5 of 7": the current (or first blocked) step's place, or "Step 7 of 7" once every step is done.
pub fn position_words(steps: &[Step]) -> String {
    let at = steps
        .iter()
        .position(|s| matches!(s.state, StepState::Current | StepState::Blocked))
        .or_else(|| steps.iter().rposition(|s| s.state == StepState::Done))
        .map_or(0, |i| i + 1);
    format!("Step {at} of {}", steps.len())
}

/// The width the rail is drawn at.
pub const RAIL_WIDTH: f32 = 248.0;

/// One step: a button when reached (a press runs `on_step` with its key), a list item when not.
pub fn step_row(id: impl Into<SharedString>, step: &Step, on_step: Option<OnStep>) -> Node {
    let id: SharedString = id.into();
    let current = step.state == StepState::Current;
    let words = div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(
            div()
                .text_size(px(theme::SIZE_HEADING + 1.0))
                .text_color(ink(match step.state {
                    StepState::Current => Tone::Strong,
                    StepState::Waiting => Tone::Muted,
                    _ => Tone::Plain,
                }))
                .child(step.title.clone()),
        )
        .child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink(Tone::Muted))
                .child(step.hint.clone()),
        );
    let mark = div()
        .w(px(theme::space::L))
        .flex_none()
        .text_size(px(theme::SIZE_SMALL))
        .text_color(ink(step.state.tone()))
        .child(step.state.mark());
    let role = if step.state.reached() {
        Role::Button
    } else {
        Role::ListItem
    };
    let row = labeled(ElementId::Name(id), role, Name::from(step.title.clone()))
        .value(step.state.word())
        .description(step.hint.clone())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme::space::M))
        .px(px(theme::space::M))
        .py(px(theme::space::S + 2.0))
        .rounded(px(theme::RADIUS - 2.0))
        .border_1()
        .border_color(gpui::transparent_black())
        .when_current(current)
        .child(mark)
        .child(words);
    match (step.state.reached(), on_step) {
        (true, Some(on_step)) => {
            let key = step.key.clone();
            row.cursor_pointer()
                .hover(|s| s.bg(rgb(theme::role::RAISED)))
                .focus(|s| s.border_color(ink(Tone::Accent)))
                .on_click(move |_, window, cx| on_step(&key, window, cx))
        }
        (true, None) => row.focus(|s| s.border_color(ink(Tone::Accent))),
        (false, _) => row,
    }
}

/// The current step's lit ground and accent edge.
trait CurrentStyle {
    fn when_current(self, current: bool) -> Self;
}

impl CurrentStyle for Node {
    fn when_current(self, current: bool) -> Self {
        if current {
            // A lit ground only: the accent edge is the keyboard focus's ring, so the two never look alike.
            self.bg(rgb(theme::INDIGO_ACTIVE))
        } else {
            self
        }
    }
}

/// The rail: `Role::List` named `name`, [`position_words`] its value, one [`step_row`] per step.
pub fn step_rail(
    id: impl Into<SharedString>,
    name: impl Into<Name>,
    steps: &[Step],
    on_step: OnStep,
) -> Node {
    let id: SharedString = id.into();
    let mut rail = labeled(ElementId::Name(id.clone()), Role::List, name)
        .value(position_words(steps))
        .w(px(RAIL_WIDTH))
        .flex()
        .flex_col()
        .gap(px(theme::space::XS));
    for step in steps {
        rail = rail.child(step_row(
            format!("{id}-{}", step.key),
            step,
            Some(on_step.clone()),
        ));
    }
    rail
}

// ------------------------------------------------------------------------------------------------ progress

/// Bytes in the setup window's words: "2.9 MB", "993 MB", "1.28 GB" (decimal units, as a download's size is said).
pub fn bytes_words(bytes: u64) -> String {
    const K: f64 = 1_000.0;
    let b = bytes as f64;
    if b < K {
        format!("{bytes} B")
    } else if b < K * K {
        format!("{:.0} KB", b / K)
    } else if b < 10.0 * K * K {
        format!("{:.1} MB", b / (K * K))
    } else if b < K * K * K {
        format!("{:.0} MB", b / (K * K))
    } else {
        format!("{:.2} GB", b / (K * K * K))
    }
}

/// What the bar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// `done` of `total` bytes.
    Bytes { done: u64, total: u64 },
    /// Busy, no measure yet (a hash being read, a size not yet known).
    Unknown,
}

/// A bar's reading: its fill and, for a resumed job, the bytes it already had when it resumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub fill: Fill,
    pub resumed_at: Option<u64>,
}

impl Progress {
    pub fn bytes(done: u64, total: u64) -> Self {
        Progress {
            fill: Fill::Bytes { done, total },
            resumed_at: None,
        }
    }

    pub fn unknown() -> Self {
        Progress {
            fill: Fill::Unknown,
            resumed_at: None,
        }
    }

    /// The job resumed with `kept` bytes already on disk.
    pub fn resumed_at(mut self, kept: u64) -> Self {
        self.resumed_at = Some(kept);
        self
    }

    /// The done share, 0 to 1, or None when unknown.
    pub fn fraction(&self) -> Option<f32> {
        match self.fill {
            Fill::Bytes { total: 0, .. } => Some(0.0),
            Fill::Bytes { done, total } => Some((done.min(total) as f64 / total as f64) as f32),
            Fill::Unknown => None,
        }
    }

    /// Where the resumed mark sits, 0 to 1.
    pub fn resumed_fraction(&self) -> Option<f32> {
        match (self.fill, self.resumed_at) {
            (Fill::Bytes { total, .. }, Some(kept)) if total > 0 => {
                Some((kept.min(total) as f64 / total as f64) as f32)
            }
            _ => None,
        }
    }

    /// The bar's words, its value: "612 MB of 993 MB (61 %), resumed at 400 MB", or "working".
    pub fn words(&self) -> String {
        match self.fill {
            Fill::Unknown => "working".into(),
            Fill::Bytes { done, total } => {
                let pct = (self.fraction().unwrap_or(0.0) * 100.0).floor();
                let mut w = format!(
                    "{} of {} ({pct:.0} %)",
                    bytes_words(done.min(total)),
                    bytes_words(total)
                );
                if let Some(kept) = self.resumed_at {
                    w.push_str(&format!(", resumed at {}", bytes_words(kept.min(total))));
                }
                w
            }
        }
    }
}

/// How long the drawn fill takes to reach a new reading, in seconds.
pub const EASE: f64 = 0.24;

/// The drawn fill, eased toward each new reading (ease-out cubic); the host asks a frame only while
/// [`ProgressMotion::moving`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressMotion {
    from: f32,
    to: f32,
    start: f64,
    shown: f32,
    seen: bool,
    reduce_motion: bool,
}

impl ProgressMotion {
    /// At rest at 0, nothing seen yet; `reduce_motion` is the viewer's setting.
    pub fn new(reduce_motion: bool) -> Self {
        ProgressMotion {
            from: 0.0,
            to: 0.0,
            start: 0.0,
            shown: 0.0,
            seen: false,
            reduce_motion,
        }
    }

    /// Reduced motion on or off; turning it on snaps a fill in flight to its reading.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
        if on {
            self.shown = self.to;
            self.from = self.to;
        }
    }

    /// A reading at `now` (seconds on the caller's clock). The first reading, and every one under reduced motion, is
    /// drawn where it is; the same reading again changes nothing.
    pub fn set(&mut self, fraction: f32, now: f64) {
        let fraction = fraction.clamp(0.0, 1.0);
        if !self.seen || self.reduce_motion {
            self.seen = true;
            self.from = fraction;
            self.to = fraction;
            self.shown = fraction;
            return;
        }
        if (fraction - self.to).abs() < f32::EPSILON {
            return;
        }
        self.from = self.shown;
        self.to = fraction;
        self.start = now;
    }

    /// Advance to `now`; true while the fill still moves (a frame is wanted).
    pub fn step(&mut self, now: f64) -> bool {
        if (self.shown - self.to).abs() < f32::EPSILON {
            self.shown = self.to;
            return false;
        }
        let t = ((now - self.start) / EASE).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.shown = self.from + (self.to - self.from) * eased as f32;
        if t >= 1.0 {
            self.shown = self.to;
            self.from = self.to;
            return false;
        }
        true
    }

    pub fn moving(&self) -> bool {
        (self.shown - self.to).abs() >= f32::EPSILON
    }

    /// The fill to draw, 0 to 1.
    pub fn shown(&self) -> f32 {
        self.shown
    }

    /// [`ProgressMotion::set`] and [`ProgressMotion::step`], one frame asked of GPUI while the fill moves; the fill
    /// to draw now. An unknown reading leaves the fill where it was.
    pub fn drive(&mut self, progress: &Progress, now: f64, window: &mut Window) -> f32 {
        if let Some(f) = progress.fraction() {
            self.set(f, now);
        }
        if self.step(now) {
            window.request_animation_frame();
        }
        self.shown
    }
}

/// The bar's height, in points.
pub const BAR_HEIGHT: f32 = 6.0;

fn track() -> Div {
    div()
        .relative()
        .w_full()
        .h(px(BAR_HEIGHT))
        .rounded(px(BAR_HEIGHT / 2.0))
        .overflow_hidden()
        .bg(rgb(theme::role::LINE))
}

/// The bare meter: a track and a fill of `fraction` in `tone`'s ink.
pub fn meter(fraction: f32, tone: Tone) -> Div {
    let f = fraction.clamp(0.0, 1.0);
    track().child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .w(relative(f))
            .rounded(px(BAR_HEIGHT / 2.0))
            .bg(ink(tone)),
    )
}

/// How many still segments an unknown bar draws.
const SEGMENTS: usize = 24;

/// The bar: `Role::ProgressIndicator` named `name`, [`Progress::words`] its value; the fill drawn at `shown` (the
/// caller's [`ProgressMotion::shown`], or the reading itself), the words under it.
pub fn progress_bar(
    id: impl Into<SharedString>,
    name: impl Into<Name>,
    progress: &Progress,
    shown: f32,
    tone: Tone,
) -> Node {
    let id: SharedString = id.into();
    let words = progress.words();
    let bar = match progress.fill {
        Fill::Unknown => {
            // Busy, drawn still: every other segment lit, so it reads as working without asking a frame.
            let mut row = div()
                .flex()
                .flex_row()
                .gap(px(2.0))
                .w_full()
                .h(px(BAR_HEIGHT));
            for i in 0..SEGMENTS {
                row = row.child(div().flex_1().h_full().rounded(px(1.0)).bg(if i % 2 == 0 {
                    ink(tone)
                } else {
                    rgb(theme::role::LINE)
                }));
            }
            row
        }
        Fill::Bytes { .. } => {
            let shown = shown.clamp(0.0, 1.0);
            let mut bar = track().child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(relative(shown))
                    .bg(ink(tone)),
            );
            if let Some(kept) = progress.resumed_fraction() {
                // The share the partial file already held, dimmer, and a tick where the job took up again.
                bar = bar
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(relative(kept.min(shown)))
                            .bg(rgb(theme::role::EDGE))
                            .opacity(0.7),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .h_full()
                            .left(relative(kept))
                            .w(px(2.0))
                            .bg(ink(Tone::Strong)),
                    );
            }
            bar
        }
    };
    labeled(ElementId::Name(id), Role::ProgressIndicator, name)
        .value(words.clone())
        .flex()
        .flex_col()
        .gap(px(theme::space::XS))
        .w_full()
        .child(bar)
        .child(
            div()
                .font_family(theme::MONO)
                .text_size(px(theme::SIZE_TINY))
                .text_color(ink(Tone::Muted))
                .child(words),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    fn rail() -> Vec<Step> {
        vec![
            Step::new("welcome", "Welcome", "what this Mac runs", StepState::Done),
            Step::new("models", "Models", "voices and speech", StepState::Done),
            Step::new("doctor", "Doctor", "until all green", StepState::Current),
            Step::new("done", "Done", "pair a device", StepState::Waiting),
        ]
    }

    #[test]
    fn a_reached_step_is_a_button_and_a_waiting_one_is_not_a_tab_stop() {
        let steps = rail();
        let done = read_back(step_row("s", &steps[1], None)).expect("a node");
        assert_eq!(
            (done.role(), done.label(), done.value(), done.description()),
            (
                Role::Button,
                Some("Models"),
                Some("done"),
                Some("voices and speech")
            )
        );
        let current = read_back(step_row("s", &steps[2], None)).expect("a node");
        assert_eq!(
            (current.role(), current.value()),
            (Role::Button, Some("current"))
        );
        let waiting = read_back(step_row("s", &steps[3], None)).expect("a node");
        assert_eq!(
            (waiting.role(), waiting.value()),
            (Role::ListItem, Some("waiting"))
        );
        assert!(!crate::a11y::role_requires_keyboard_focus(Role::ListItem));
        let blocked = Step::new("hw", "Welcome", "Intel Mac", StepState::Blocked);
        assert!(blocked.state.reached());
        let rail_node = read_back(step_rail("r", "Setup steps", &steps, Rc::new(|_, _, _| {})))
            .expect("a node");
        assert_eq!(
            (rail_node.role(), rail_node.value()),
            (Role::List, Some("Step 3 of 4"))
        );
    }

    #[test]
    fn the_position_is_the_current_or_blocked_step_else_the_last_done() {
        let mut steps = rail();
        assert_eq!(position_words(&steps), "Step 3 of 4");
        steps[2].state = StepState::Done;
        steps[3].state = StepState::Done;
        assert_eq!(position_words(&steps), "Step 4 of 4");
        steps[0].state = StepState::Blocked;
        assert_eq!(position_words(&steps), "Step 1 of 4");
        assert_eq!(position_words(&[]), "Step 0 of 0");
    }

    #[test]
    fn bytes_read_as_a_download_says_them() {
        assert_eq!(bytes_words(512), "512 B");
        assert_eq!(bytes_words(10_968), "11 KB");
        assert_eq!(bytes_words(2_859_564), "2.9 MB");
        assert_eq!(bytes_words(483_103_089), "483 MB");
        assert_eq!(bytes_words(992_615_488), "993 MB");
        assert_eq!(bytes_words(1_280_000_000), "1.28 GB");
    }

    #[test]
    fn a_bar_says_its_bytes_and_where_it_resumed() {
        let p = Progress::bytes(612_000_000, 992_615_488).resumed_at(400_000_000);
        assert_eq!(p.words(), "612 MB of 993 MB (61 %), resumed at 400 MB");
        assert!((p.resumed_fraction().unwrap() - 0.403).abs() < 0.001);
        let node = read_back(progress_bar("p", "Qwen3-TTS talker", &p, 0.6, Tone::Accent))
            .expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (
                Role::ProgressIndicator,
                Some("Qwen3-TTS talker"),
                Some("612 MB of 993 MB (61 %), resumed at 400 MB")
            )
        );
        let busy = read_back(progress_bar(
            "u",
            "Hashing",
            &Progress::unknown(),
            0.0,
            Tone::Info,
        ))
        .expect("a node");
        assert_eq!(busy.value(), Some("working"));
        assert_eq!(Progress::unknown().fraction(), None);
        assert_eq!(Progress::bytes(5, 0).fraction(), Some(0.0));
        assert_eq!(
            Progress::bytes(9, 4).fraction(),
            Some(1.0),
            "never past full"
        );
    }

    #[test]
    fn the_fill_eases_to_a_new_reading_then_asks_no_frame() {
        let mut m = ProgressMotion::new(false);
        m.set(0.25, 0.0);
        assert!(!m.step(0.0), "the first reading is drawn where it is");
        assert_eq!(m.shown(), 0.25);
        m.set(0.75, 1.0);
        assert!(m.step(1.0));
        assert!(m.step(1.0 + EASE / 2.0));
        let mid = m.shown();
        assert!(mid > 0.5 && mid < 0.75, "{mid}");
        assert!(!m.step(1.0 + EASE + 0.001));
        assert_eq!(m.shown(), 0.75);
        for i in 0..60 {
            assert!(!m.step(2.0 + f64::from(i) / 60.0), "at rest: 0 frames");
        }
        // The same reading again moves nothing (a poll that answers the same bytes).
        m.set(0.75, 3.0);
        assert!(!m.step(3.0));
    }

    #[test]
    fn reduced_motion_snaps_a_new_reading_and_one_in_flight() {
        let mut m = ProgressMotion::new(true);
        m.set(0.1, 0.0);
        m.set(0.9, 1.0);
        assert!(!m.step(1.0));
        assert_eq!(m.shown(), 0.9);

        let mut m = ProgressMotion::new(false);
        m.set(0.1, 0.0);
        m.set(0.9, 1.0);
        m.step(1.05);
        assert!(m.moving());
        m.set_reduce_motion(true);
        assert!(!m.step(1.06));
        assert_eq!(m.shown(), 0.9);
    }
}
