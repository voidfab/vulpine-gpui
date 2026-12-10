//! A confirm that matches its risk: how deliberate the answer must be, and whether a yes may stand for a while, follow
//! from one [`Risk`] the caller reads from its own description of the action, never from a second table here.
//!
//! Keys: Return or Space answers the focused button only (its own keyboard press), never the card as a whole, so a
//! focused Keep keeps. Cmd+Return on the card confirms, at every risk; Escape keeps.
//!
//! - [`Risk::Low`]: the focused Confirm takes Return; the card offers a standing yes ([`Scope::For`] a while).
//! - [`Risk::Medium`]: the focused Confirm takes Return; every answer is for this once.
//! - [`Risk::High`]: the focused Confirm ignores Return and Space; only Cmd+Return confirms from the keyboard; every
//!   answer is for this once. A pointer press on Confirm still confirms: the button names what it does.
//!
//! A standing yes is a [`Grant`] ([`Grants`] holds them by the caller's key): after it, the card folds to one line
//! that says how long is left and offers Revoke ([`folded_grant`]). The line is static; the caller redraws it when
//! its words change ([`Grant::next_change`]), so a live grant asks for one redraw a minute and none at rest.
//!
//! This card ([`confirm_card`]) is the plain confirm card ([`super::confirm_card`]) with its risk in words and the keys
//! above; the payload `P` stays the caller's. Clean-room after
//! [isonomic-ui](https://github.com/isonomic-org/isonomic-ui) (what, why and what will happen; GPL-3.0-or-later, the
//! technique only, no code taken).

use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    div, px, App, ClickEvent, ElementId, Entity, InteractiveElement, KeyDownEvent, Modifiers,
    ParentElement, Role, SharedString, Styled, Window,
};
use gpui_component::Disableable;

use super::{Confirm, Plan, Step};
use crate::a11y::{labeled, Node};
use crate::elements::button;
use crate::theme::{self, ink, rgb, Tone};

/// How much an action can break, as the confirm treats it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Risk {
    Low,
    Medium,
    High,
}

/// What a key answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Confirm,
    Keep,
}

/// How long a yes stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// This once: nothing stands.
    Once,
    /// Until the app quits.
    Session,
    /// For a while.
    For(Duration),
    /// Until revoked.
    Always,
}

/// The while a Low card offers.
pub const A_WHILE: Duration = Duration::from_secs(15 * 60);

impl Risk {
    /// The risk's word ("low", "medium", "high"), the card's value for a screen reader.
    pub const fn word(self) -> &'static str {
        match self {
            Risk::Low => "low",
            Risk::Medium => "medium",
            Risk::High => "high",
        }
    }

    /// What a key on the card (wherever the focus sits in it) answers: Escape keeps; Cmd+Return confirms, at every
    /// risk. A plain Return answers nothing here: it is the focused button's own press ([`Risk::keyboard_press_confirms`]).
    pub fn answer(self, key: &str, modifiers: Modifiers) -> Option<Answer> {
        match key {
            "escape" if !modifiers.modified() => Some(Answer::Keep),
            "enter" if modifiers.platform && !modifiers.alt && !modifiers.control => {
                Some(Answer::Confirm)
            }
            _ => None,
        }
    }

    /// Whether the Confirm button's keyboard press (Return or Space on the focused button) confirms: not on High.
    pub fn keyboard_press_confirms(self) -> bool {
        self != Risk::High
    }

    /// The scopes a yes may take at this risk: a standing one only for Low.
    pub fn scopes(self) -> &'static [Scope] {
        match self {
            Risk::Low => &[Scope::Once, Scope::For(A_WHILE)],
            Risk::Medium | Risk::High => &[Scope::Once],
        }
    }

    /// The keys, said under the plan.
    pub const fn keys(self) -> &'static str {
        match self {
            Risk::High => "\u{2318}\u{21a9} confirms; \u{21a9} on Confirm does nothing; Esc keeps.",
            Risk::Low | Risk::Medium => {
                "\u{21a9} presses the focused button; \u{2318}\u{21a9} confirms; Esc keeps."
            }
        }
    }

    /// The risk in words over the plan.
    pub const fn says(self) -> &'static str {
        match self {
            Risk::Low => "Low risk",
            Risk::Medium => "Makes a change",
            Risk::High => "High risk: hard to undo",
        }
    }
}

impl Scope {
    /// The scope's words on its button ("Allow for 15 min").
    pub fn words(self) -> String {
        match self {
            Scope::Once => "Once".to_string(),
            Scope::Session => "Allow this session".to_string(),
            Scope::For(d) => format!("Allow for {}", minutes(d)),
            Scope::Always => "Always allow".to_string(),
        }
    }
}

fn minutes(d: Duration) -> String {
    let m = d.as_secs().div_ceil(60);
    if m >= 60 && m.is_multiple_of(60) {
        format!("{} h", m / 60)
    } else {
        format!("{m} min")
    }
}

/// A moment on both clocks: the monotonic one (which stops while the Mac sleeps) and the wall clock (which does not).
/// A grant stands only while both say so, so a lid closed for an hour ends a 15-minute grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub at: Instant,
    pub wall: SystemTime,
}

impl Now {
    /// This moment.
    pub fn current() -> Now {
        Now {
            at: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// `self` moved on by `d` on both clocks (tests and the countdown).
    pub fn after(self, d: Duration) -> Now {
        Now {
            at: self.at + d,
            wall: self.wall + d,
        }
    }
}

/// A standing yes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub scope: Scope,
    /// When it ends ([`Scope::For`] only), on both clocks.
    pub until: Option<Now>,
}

impl Grant {
    /// A grant of `scope` from `now`; none for [`Scope::Once`] (nothing stands).
    pub fn new(scope: Scope, now: Now) -> Option<Grant> {
        match scope {
            Scope::Once => None,
            Scope::For(d) => Some(Grant {
                scope,
                until: Some(now.after(d)),
            }),
            Scope::Session | Scope::Always => Some(Grant { scope, until: None }),
        }
    }

    /// Whether it still stands at `now`: both clocks short of its end.
    pub fn live(&self, now: Now) -> bool {
        self.until
            .is_none_or(|until| now.at < until.at && now.wall < until.wall)
    }

    /// What is left at `now` (the lesser of the two clocks; none for a grant with no end).
    pub fn left(&self, now: Now) -> Option<Duration> {
        self.until.map(|until| {
            let mono = until.at.saturating_duration_since(now.at);
            let wall = until
                .wall
                .duration_since(now.wall)
                .unwrap_or(Duration::ZERO);
            mono.min(wall)
        })
    }

    /// The folded line's words at `now`: "allowed for 14 min", "allowed for under a minute", "allowed this
    /// session", "always allowed", "no longer allowed".
    pub fn words(&self, now: Now) -> String {
        if !self.live(now) {
            return "no longer allowed".to_string();
        }
        match (self.scope, self.left(now)) {
            (Scope::For(_), Some(left)) if left < Duration::from_secs(60) => {
                "allowed for under a minute".to_string()
            }
            // Whole minutes, rounded up: a grant just made reads "15 min", one with 13 min 59 s left reads "14 min".
            (Scope::For(_), Some(left)) => {
                format!("allowed for {} min", left.as_secs().div_ceil(60))
            }
            (Scope::Session, _) => "allowed this session".to_string(),
            (Scope::Always, _) => "always allowed".to_string(),
            _ => "allowed".to_string(),
        }
    }

    /// When [`Grant::words`] next changes from `now` (the minute ticks over, or it ends); none when it never does.
    pub fn next_change(&self, now: Now) -> Option<Duration> {
        let left = self.left(now)?;
        if left.is_zero() {
            return None;
        }
        let secs = left.as_secs_f64();
        let into = secs % 60.0;
        let wait = if secs < 60.0 {
            secs
        } else if into > 0.0 {
            into
        } else {
            60.0
        };
        Some(Duration::from_secs_f64(wait.max(0.001)))
    }
}

/// The standing grants, by the caller's key: the action and what it acts on (its arguments), never the action alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    held: Vec<(SharedString, Grant)>,
}

impl Grants {
    pub const fn new() -> Self {
        Self { held: Vec::new() }
    }

    /// The live grant for `key` at `now`.
    pub fn get(&self, key: &str, now: Now) -> Option<Grant> {
        self.held
            .iter()
            .find(|(k, g)| k == key && g.live(now))
            .map(|(_, g)| *g)
    }

    /// Whether `key` may go without its card at `now`.
    pub fn allows(&self, key: &str, now: Now) -> bool {
        self.get(key, now).is_some()
    }

    /// Grants `key` at `scope` from `now` (replacing any it held); false for [`Scope::Once`] (nothing stands) or a
    /// scope `risk` does not offer.
    pub fn grant(&mut self, key: &str, risk: Risk, scope: Scope, now: Now) -> bool {
        if !risk.scopes().contains(&scope) {
            return false;
        }
        let Some(grant) = Grant::new(scope, now) else {
            return false;
        };
        self.held.retain(|(k, _)| k != key);
        self.held.push((SharedString::from(key.to_string()), grant));
        true
    }

    /// Ends `key`'s grant; false when it held none.
    pub fn revoke(&mut self, key: &str) -> bool {
        let before = self.held.len();
        self.held.retain(|(k, _)| k != key);
        self.held.len() != before
    }

    /// Ends every grant; how many there were.
    pub fn revoke_all(&mut self) -> usize {
        std::mem::take(&mut self.held).len()
    }

    /// The live grants at `now`, oldest first.
    pub fn live(&self, now: Now) -> Vec<(SharedString, Grant)> {
        self.held
            .iter()
            .filter(|(_, g)| g.live(now))
            .cloned()
            .collect()
    }

    /// Forgets the grants that ended by `now`; true when one did.
    pub fn prune(&mut self, now: Now) -> bool {
        let before = self.held.len();
        self.held.retain(|(_, g)| g.live(now));
        self.held.len() != before
    }

    /// The soonest a live grant's words change from `now`.
    pub fn next_change(&self, now: Now) -> Option<Duration> {
        self.held
            .iter()
            .filter_map(|(_, g)| g.next_change(now))
            .min()
    }
}

/// The plan with its risk, Confirm (and a standing yes where the risk offers one) and Keep, for `state`'s step: the
/// card waits while a write is in flight. Keys as [`Risk::answer`] says, while the focus is in the card. `on_confirm`
/// gets the scope the person chose; Keep drops the plan.
pub fn confirm_card<P: 'static>(
    id: impl Into<SharedString>,
    state: &Entity<Confirm<P>>,
    plan: &Plan,
    risk: Risk,
    app: &App,
    on_confirm: impl Fn(Scope, &mut Window, &mut App) + 'static,
) -> Node {
    let sending = matches!(state.read(app).step(), Step::Sending(_));
    let keep_state = state.clone();
    risk_card(id, plan, risk, sending, on_confirm, move |_, cx| {
        keep_state.update(cx, |s, cx| {
            if s.keep() {
                cx.notify();
            }
        });
    })
}

/// [`confirm_card`] with its step given: `sending` disables the answers.
pub fn risk_card(
    id: impl Into<SharedString>,
    plan: &Plan,
    risk: Risk,
    sending: bool,
    on_confirm: impl Fn(Scope, &mut Window, &mut App) + 'static,
    on_keep: impl Fn(&mut Window, &mut App) + 'static,
) -> Node {
    let id: SharedString = id.into();
    let on_confirm = Rc::new(on_confirm);
    let on_keep = Rc::new(on_keep);
    let said = plan.said();
    let confirm_words: SharedString = if sending {
        "Sending\u{2026}".into()
    } else {
        plan.confirm.clone()
    };
    let send = {
        let on_confirm = on_confirm.clone();
        button(
            ElementId::Name(format!("{id}-send").into()),
            plan.confirm.to_string(),
            confirm_words,
        )
        .disabled(sending)
        .on_click(move |ev: &ClickEvent, window, cx| {
            if ev.is_keyboard() && !risk.keyboard_press_confirms() {
                return;
            }
            on_confirm(Scope::Once, window, cx);
        })
    };
    let mut buttons = div().flex().flex_row().gap(px(8.0)).child(send);
    for scope in risk.scopes().iter().copied().filter(|s| *s != Scope::Once) {
        let on_confirm = on_confirm.clone();
        let words = scope.words();
        buttons = buttons.child(
            button(
                ElementId::Name(format!("{id}-grant").into()),
                format!("{words}: {}", plan.title),
                words,
            )
            .outline()
            .disabled(sending)
            .on_click(move |_, window, cx| on_confirm(scope, window, cx)),
        );
    }
    let keep_button = {
        let on_keep = on_keep.clone();
        button(
            ElementId::Name(format!("{id}-keep").into()),
            format!("Keep: {}", plan.title),
            "Keep",
        )
        .disabled(sending)
        .on_click(move |_, window, cx| on_keep(window, cx))
    };
    buttons = buttons.child(keep_button);

    let (edge, tone) = match risk {
        Risk::High => (theme::ROSE_800, Tone::Bad),
        Risk::Medium | Risk::Low => (theme::CONFIRM_EDGE, Tone::Warn),
    };
    labeled(
        ElementId::Name(id.clone()),
        Role::Region,
        plan.title.to_string(),
    )
    .description(format!("{} {said} {}", risk.says(), risk.keys()))
    .value(format!(
        "{}, {} risk",
        if sending { "sending" } else { "asking" },
        risk.word()
    ))
    .on_key_down(move |ev: &KeyDownEvent, window, cx| {
        if sending {
            return;
        }
        match risk.answer(&ev.keystroke.key, ev.keystroke.modifiers) {
            Some(Answer::Confirm) => {
                cx.stop_propagation();
                on_confirm(Scope::Once, window, cx);
            }
            Some(Answer::Keep) => {
                cx.stop_propagation();
                on_keep(window, cx);
            }
            // A plain Return or Space is the focused button's own press (a High card's Confirm refuses it).
            None => {}
        }
    })
    .flex()
    .flex_col()
    .gap(px(8.0))
    .my(px(8.0))
    .px(px(12.0))
    .py(px(8.0))
    .rounded(px(theme::RADIUS))
    .border_1()
    .border_color(rgb(edge))
    .bg(rgb(theme::CONFIRM_GROUND))
    .child(
        div()
            .text_size(px(theme::SIZE_TINY))
            .text_color(ink(tone))
            .child(risk.says()),
    )
    .child(
        div()
            .text_size(px(theme::SIZE_SMALL))
            .text_color(ink(Tone::Warn))
            .child(said),
    )
    .child(buttons)
    .child(
        div()
            .text_size(px(theme::SIZE_TINY))
            .text_color(ink(Tone::Muted))
            .child(risk.keys()),
    )
}

/// The folded grant: one line, its words at `now` and Revoke (`Role::Status`, the words its value).
pub fn folded_grant(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    grant: &Grant,
    now: Now,
    revoke: impl Fn(&mut Window, &mut App) + 'static,
) -> Node {
    let id: SharedString = id.into();
    let title: SharedString = title.into();
    let words = grant.words(now);
    let line = format!("{title}: {words}");
    labeled(ElementId::Name(id.clone()), Role::Status, "Standing yes")
        .value(words)
        .description(line.clone())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .py(px(2.0))
        .text_size(px(theme::SIZE_SMALL))
        .text_color(ink(Tone::Soft))
        .child(line)
        .child(
            button(
                ElementId::Name(format!("{id}-revoke").into()),
                format!("Revoke: {title}"),
                "Revoke",
            )
            .outline()
            .on_click(move |_, window, cx| revoke(window, cx)),
        )
}

#[cfg(test)]
#[path = "risk_tests.rs"]
mod tests;
