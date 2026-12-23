//! A write's confirm step (the plan, confirm and receipt of an Admin mutation): a press asks with the plan in words,
//! Keep drops it and sends nothing, Confirm sends it, one write at a time per card, and the answer settles the card
//! with a receipt in words. Library-shaped: the payload a plan carries is the caller's type `P`, and nothing here knows
//! what is sent or where.
//!
//! - [`Confirm`]: the card's state (an `Entity` the caller keeps, `Window::use_keyed_state` in a view);
//! - [`confirm_card`]: the plan, then Confirm / Keep (`Role::Region` named by the plan's title);
//! - [`receipt_view`]: the answer (`Role::Status`, its value "done" or "not done");
//! - [`write_card`]: both, as the state says: the card while asked or sending, else the last receipt;
//! - [`send`]: Confirm's work on the background executor, then the receipt.
//!
//! The card and the receipt fade in and a card that Keep drops fades out ([`crate::presence`]).
//!
//! [`risk`] is the same card at a risk the caller reads from its action descriptor (Return, Cmd+Return or neither, and
//! a standing yes that folds to one revocable line).
//!
//! [`hold`] is High's held press: a ring that fills while the press is held and drains when it is let go.
//!
//! [`ActionRow`] is the row such a card belongs to: the buttons that start work, the line that says how it went
//! ([`ActionLine`], [`ActionState`]) and the slot the card shows in.

use gpui::{
    div, px, AnyElement, App, AsyncWindowContext, ElementId, Entity, IntoElement, ParentElement,
    Role, SharedString, Styled, Window,
};

use gpui_component::Disableable;

pub mod hold;
pub mod risk;

#[cfg(feature = "presence")]
mod seal;
#[cfg(feature = "presence")]
pub use seal::SealState;

mod action_row;
pub use action_row::{ActionLine, ActionRow, ActionState};

use crate::a11y::{labeled, Node};
use crate::card::{framed, CardTone};
use crate::elements::button;
use crate::presence::Present;
use crate::theme::{self, ink, Tone};

/// The words every plan ends with: a press alone changes nothing.
pub const NOTHING_SENT_YET: &str = "Nothing is sent until you confirm.";

/// What a write will do, said before it is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Stable per control: a card may draw only its own plans (see [`write_card`]'s `owns`).
    pub id: SharedString,
    /// The card's heading and accessible name ("Advance bake-4").
    pub title: SharedString,
    /// What will change, in words.
    pub words: SharedString,
    /// The Confirm button's words ("Confirm advance").
    pub confirm: SharedString,
}

impl Plan {
    /// The plan's words with [`NOTHING_SENT_YET`] closing them, once.
    pub fn said(&self) -> String {
        let words = self.words.trim();
        if words.ends_with(NOTHING_SENT_YET) {
            words.to_string()
        } else {
            format!("{words} {NOTHING_SENT_YET}")
        }
    }
}

/// Whether the write was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Done,
    NotDone,
}

/// The answer as the card says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub outcome: Resolution,
    pub words: SharedString,
    /// The plan it answers (set when it settles).
    pub plan: SharedString,
}

impl Receipt {
    /// A receipt for a write that was done.
    pub fn done(words: impl Into<SharedString>) -> Self {
        Self {
            outcome: Resolution::Done,
            words: words.into(),
            plan: SharedString::default(),
        }
    }

    /// A receipt for a write that was refused or never sent: why, in words.
    pub fn not_done(why: impl Into<SharedString>) -> Self {
        Self {
            outcome: Resolution::NotDone,
            words: why.into(),
            plan: SharedString::default(),
        }
    }
}

/// Where the card is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step<P> {
    /// Nothing asked.
    Idle,
    /// A plan waits on Confirm or Keep.
    Asking(Plan, P),
    /// The plan was confirmed and is in flight.
    Sending(Plan),
}

/// One card's confirm step: the step and the last receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirm<P> {
    step: Step<P>,
    receipt: Option<Receipt>,
    /// The plan Keep just dropped: its card fades out ([`write_card`]) instead of vanishing.
    leaving: Option<Plan>,
}

impl<P> Default for Confirm<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<P> Confirm<P> {
    /// Nothing asked, no receipt.
    pub const fn new() -> Self {
        Self {
            step: Step::Idle,
            receipt: None,
            leaving: None,
        }
    }

    pub fn step(&self) -> &Step<P> {
        &self.step
    }

    pub fn receipt(&self) -> Option<&Receipt> {
        self.receipt.as_ref()
    }

    /// The dropped card's fade has ended: forget it. False when none was leaving.
    pub fn rest(&mut self) -> bool {
        self.leaving.take().is_some()
    }

    /// Whether a control may ask now (not while a write is in flight).
    pub fn open(&self) -> bool {
        !matches!(self.step, Step::Sending(_))
    }

    /// Shows `plan`; nothing is sent. Refused (false) while a write is in flight.
    pub fn ask(&mut self, plan: Plan, payload: P) -> bool {
        if !self.open() {
            return false;
        }
        self.step = Step::Asking(plan, payload);
        self.receipt = None;
        self.leaving = None;
        true
    }

    /// Drops the plan; nothing is sent. False when nothing was asked.
    pub fn keep(&mut self) -> bool {
        if let Step::Asking(plan, _) = &self.step {
            self.leaving = Some(plan.clone());
            self.step = Step::Idle;
            true
        } else {
            false
        }
    }

    /// The plan and payload to send, the card now sending; None when nothing was asked.
    pub fn confirm(&mut self) -> Option<(Plan, P)> {
        match std::mem::replace(&mut self.step, Step::Idle) {
            Step::Asking(plan, payload) => {
                self.step = Step::Sending(plan.clone());
                Some((plan, payload))
            }
            other => {
                self.step = other;
                None
            }
        }
    }

    /// The answer: the card idles with `receipt`. False (nothing changes) when nothing was in flight.
    pub fn settle(&mut self, mut receipt: Receipt) -> bool {
        let Step::Sending(plan) = &self.step else {
            return false;
        };
        receipt.plan = plan.id.clone();
        self.step = Step::Idle;
        self.receipt = Some(receipt);
        true
    }
}

/// The card a Keep dropped, drawn while it fades out: as the asking card it was (not "Sending…").
fn leaving_card(id: &str, plan: &Plan) -> Node {
    confirm_card(id.to_string(), plan, false, |_, _| {}, |_, _| {})
}

/// The plan in words, then Confirm and Keep (both wait while `sending`). The caller wires the two presses.
pub fn confirm_card(
    id: impl Into<SharedString>,
    plan: &Plan,
    sending: bool,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    on_keep: impl Fn(&mut Window, &mut App) + 'static,
) -> Node {
    let id: SharedString = id.into();
    let said = plan.said();
    let confirm_words: SharedString = if sending {
        "Sending\u{2026}".into()
    } else {
        plan.confirm.clone()
    };
    let send = button(
        ElementId::Name(format!("{id}-send").into()),
        plan.confirm.to_string(),
        confirm_words,
    )
    .disabled(sending)
    .on_click(move |_, window, cx| on_confirm(window, cx));
    let keep = button(
        ElementId::Name(format!("{id}-keep").into()),
        format!("Keep: {}", plan.title),
        "Keep",
    )
    .disabled(sending)
    .on_click(move |_, window, cx| on_keep(window, cx));
    framed(
        labeled(
            ElementId::Name(id.clone()),
            Role::Region,
            plan.title.to_string(),
        ),
        CardTone::Confirm,
    )
    .description(said.clone())
    .value(if sending { "sending" } else { "asking" })
    .flex()
    .flex_col()
    .gap(px(8.0))
    .my(px(8.0))
    .px(px(12.0))
    .py(px(8.0))
    .child(
        div()
            .text_size(px(theme::SIZE_SMALL))
            .text_color(ink(Tone::Warn))
            .child(said),
    )
    .child(div().flex().flex_row().gap(px(8.0)).child(send).child(keep))
}

/// The answer, as a status: its words, "done" or "not done" as its value.
pub fn receipt_view(id: impl Into<SharedString>, receipt: &Receipt) -> Node {
    let id: SharedString = id.into();
    let (value, tone) = match receipt.outcome {
        Resolution::Done => ("done", Tone::Soft),
        Resolution::NotDone => ("not done", Tone::Warn),
    };
    labeled(ElementId::Name(id), Role::Status, "Last change")
        .value(value)
        .description(receipt.words.clone())
        .py(px(4.0))
        .text_size(px(theme::SIZE_SMALL))
        .text_color(ink(tone))
        .child(receipt.words.clone())
}

/// The card as `state` says: the plan while asked or sending (when `owns` its id), else the last receipt of a plan
/// it owns, else nothing. Confirm runs `on_confirm` (which calls [`send`]); Keep drops the plan.
pub fn write_card<P: Clone + 'static>(
    id: &str,
    state: &Entity<Confirm<P>>,
    app: &App,
    owns: impl Fn(&str) -> bool,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    // The card and the receipt fade in; a card Keep dropped fades out (drawn, its buttons waiting) until it ends.
    let current = state.read(app);
    match current.step() {
        Step::Asking(plan, _) | Step::Sending(plan) if owns(&plan.id) => {
            let sending = matches!(current.step(), Step::Sending(_));
            let keep = state.clone();
            let card = confirm_card(
                format!("{id}-confirm"),
                plan,
                sending,
                on_confirm,
                move |_, cx| {
                    keep.update(cx, |s, cx| {
                        if s.keep() {
                            cx.notify();
                        }
                    });
                },
            );
            Some(Present::new(format!("{id}-confirm"), true, card).into_any_element())
        }
        Step::Idle => match (current.receipt(), &current.leaving) {
            (Some(r), _) if owns(&r.plan) => Some(
                Present::new(
                    format!("{id}-receipt"),
                    true,
                    receipt_view(format!("{id}-receipt"), r),
                )
                .into_any_element(),
            ),
            (None, Some(plan)) if owns(&plan.id) => {
                let card = leaving_card(&format!("{id}-confirm"), plan);
                let gone = state.clone();
                Some(
                    Present::new(format!("{id}-confirm"), false, card)
                        .on_rest(move |_, cx| {
                            gone.update(cx, |s, cx| {
                                if s.rest() {
                                    cx.notify();
                                }
                            });
                        })
                        .into_any_element(),
                )
            }
            _ => None,
        },
        _ => None,
    }
}

/// Confirm: takes the asked plan (nothing when none), runs `work` with its payload on the background executor, and
/// settles the card with the receipt `then` makes of the answer (on the window's thread, so it may update views).
pub fn send<P, V>(
    state: &Entity<Confirm<P>>,
    window: &mut Window,
    app: &mut App,
    work: impl FnOnce(P) -> Result<V, String> + Send + 'static,
    then: impl FnOnce(&Plan, Result<V, String>, &mut AsyncWindowContext) -> Receipt + 'static,
) where
    P: Send + 'static,
    V: Send + 'static,
{
    let taken = state.update(app, |s, cx| {
        let taken = s.confirm();
        cx.notify();
        taken
    });
    let Some((plan, payload)) = taken else {
        return;
    };
    let task = app
        .background_executor()
        .spawn(async move { work(payload) });
    let state = state.clone();
    window
        .spawn(app, async move |cx| {
            let answer = task.await;
            let receipt = then(&plan, answer, cx);
            state.update(cx, |s, cx| {
                s.settle(receipt);
                cx.notify();
            });
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    fn plan(id: &str) -> Plan {
        Plan {
            id: id.to_string().into(),
            title: "Advance bake-4".into(),
            words: "Advance pipeline bake-4 to its next step.".into(),
            confirm: "Confirm advance".into(),
        }
    }

    #[test]
    fn a_press_asks_keep_sends_nothing_confirm_sends_and_the_answer_settles() {
        let mut c: Confirm<u32> = Confirm::new();
        assert!(c.confirm().is_none(), "nothing asked: nothing to send");
        assert!(c.ask(plan("a"), 7));
        assert!(c.keep());
        assert_eq!(c.step(), &Step::Idle);
        assert!(c.confirm().is_none(), "Keep sent nothing");
        assert!(c.ask(plan("a"), 7));
        assert_eq!(c.confirm(), Some((plan("a"), 7)));
        assert!(!c.open());
        assert!(c.settle(Receipt::done("Advanced.")));
        assert_eq!(c.step(), &Step::Idle);
        assert_eq!(c.receipt().map(|r| r.plan.as_ref()), Some("a"));
    }

    #[test]
    fn keep_leaves_the_plan_to_fade_out_and_the_next_ask_forgets_it() {
        let mut c: Confirm<u32> = Confirm::new();
        assert!(c.leaving.is_none());
        c.ask(plan("a"), 1);
        assert!(c.leaving.is_none(), "asking does not leave");
        assert!(c.keep());
        assert_eq!(c.leaving.as_ref().map(|p| p.id.as_ref()), Some("a"));
        assert!(!c.keep(), "nothing left to keep");
        c.ask(plan("b"), 2);
        assert!(c.leaving.is_none(), "a new ask forgets the plan that left");
        c.confirm();
        c.settle(Receipt::done("ok"));
        assert!(c.leaving.is_none(), "a settled write leaves no card");
    }

    #[test]
    fn a_leaving_card_reads_as_the_asking_card_and_rest_forgets_it() {
        let node = read_back(leaving_card("c", &plan("a"))).expect("a node");
        assert_eq!(node.value(), Some("asking"));
        let mut c: Confirm<u32> = Confirm::new();
        c.ask(plan("a"), 1);
        c.keep();
        assert!(c.rest(), "a leaving plan is forgotten");
        assert!(c.leaving.is_none());
        assert!(!c.rest(), "nothing left to forget");
    }

    #[test]
    fn one_write_at_a_time_and_the_receipt_names_its_plan() {
        let mut c: Confirm<u32> = Confirm::new();
        c.ask(plan("a"), 1);
        c.confirm();
        assert!(!c.ask(plan("b"), 2), "an ask while sending is refused");
        assert!(!c.keep(), "Keep cannot stop a write in flight");
        assert!(c.settle(Receipt::not_done("door_unreachable")));
        let r = c.receipt().expect("a receipt");
        assert_eq!((r.outcome, r.plan.as_ref()), (Resolution::NotDone, "a"));
        assert!(!c.settle(Receipt::done("again")), "nothing in flight");
        assert!(c.ask(plan("b"), 2) && c.receipt().is_none());
    }

    #[test]
    fn the_plan_says_nothing_is_sent_yet_once() {
        let p = plan("a");
        assert_eq!(
            p.said(),
            "Advance pipeline bake-4 to its next step. Nothing is sent until you confirm."
        );
        let mut q = plan("a");
        q.words = p.said().into();
        assert_eq!(q.said(), p.said());
    }

    #[test]
    fn the_card_is_a_region_named_by_the_plan_and_the_receipt_a_status() {
        let card =
            read_back(confirm_card("c", &plan("a"), false, |_, _| {}, |_, _| {})).expect("a node");
        assert_eq!(
            (card.role(), card.label()),
            (Role::Region, Some("Advance bake-4"))
        );
        assert_eq!(card.value(), Some("asking"));
        assert!(card
            .description()
            .is_some_and(|d| d.ends_with(NOTHING_SENT_YET)));
        let mut done = Receipt::not_done("refused: locked");
        done.plan = "a".into();
        let status = read_back(receipt_view("r", &done)).expect("a node");
        assert_eq!(
            (status.role(), status.value()),
            (Role::Status, Some("not done"))
        );
        assert_eq!(status.description(), Some("refused: locked"));
    }
}
