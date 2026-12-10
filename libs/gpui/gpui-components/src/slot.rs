//! A slot card (an admin-panel component): one replaceable part of a system, what fills it now and what
//! could. The name as an eyebrow, the bound value big in mono, a state chip, a few facts, an optional meter (a measured
//! cost against its budget) and the candidates under it, each a row the caller supplies (a
//! [`crate::control::control_row`] fits).
//!
//! Library-shaped: words, numbers and tones in, GPUI elements out; no vulpine type, no read, no write. The caller says
//! what the slot means; a press inside a candidate row is the caller's.
//!
//! - [`SlotCard`]: the card's words, its state and its meter;
//! - [`Meter`]: a measured value against a budget, drawn as a thin bar (amber past the budget);
//! - [`slot_card`]: `Role::Region` named by the slot, its value "<bound>, <state>", the chip a `Role::Status` named
//!   "State", the meter a `Role::Meter`, the candidates a `Role::List` named "Candidates".
//!
//! Nothing here animates: a card rests at 0 frames.

use gpui::{
    div, px, relative, AnyElement, ElementId, FontWeight, IntoElement, ParentElement, Role,
    SharedString, Styled,
};

use crate::a11y::{labeled, Node};
use crate::theme::{self, chip_ground, ink, rgb, Tone};

/// A measured value against its budget (a probe's ms against the leg's p90).
#[derive(Clone, Debug, PartialEq)]
pub struct Meter {
    /// What it measures ("probe").
    pub label: SharedString,
    pub value: f32,
    pub budget: f32,
    /// The unit after both numbers ("ms").
    pub unit: SharedString,
}

impl Meter {
    /// How full the bar is, 0 to 1 (a value past the budget fills it).
    pub fn fill(&self) -> f32 {
        if self.budget <= 0.0 || !self.value.is_finite() {
            return 1.0;
        }
        (self.value / self.budget).clamp(0.0, 1.0)
    }

    /// Past its budget: the bar turns amber.
    pub fn over(&self) -> bool {
        self.value > self.budget
    }

    /// "probe 412 ms of 850 ms".
    pub fn words(&self) -> String {
        format!(
            "{} {} {} of {} {}",
            self.label, self.value, self.unit, self.budget, self.unit
        )
    }
}

/// One slot card's words.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotCard {
    /// The slot ("tts").
    pub name: SharedString,
    /// What fills it now ("qwen3-worker").
    pub bound: SharedString,
    /// The state's word ("degraded") and its tone.
    pub state: SharedString,
    pub tone: Tone,
    /// One line each, under the bound value ("built-in · qualified in 4 ms").
    pub facts: Vec<SharedString>,
    pub meter: Option<Meter>,
    /// Said when there are no candidate rows.
    pub no_candidates: SharedString,
}

/// The state chip: a pill in the state's tone, `Role::Status` named "State".
pub fn state_chip(id: impl Into<ElementId>, words: &SharedString, tone: Tone) -> Node {
    labeled(id, Role::Status, "State")
        .value(words.clone())
        .flex_none()
        .px(px(8.0))
        .py(px(1.0))
        .rounded(px(999.0))
        .bg(chip_ground(tone))
        .text_size(px(theme::SIZE_TINY))
        .text_color(ink(tone))
        .child(words.clone())
}

fn meter(id: &SharedString, meter: &Meter) -> Node {
    let tone = if meter.over() {
        Tone::Warn
    } else {
        Tone::Accent
    };
    labeled(
        ElementId::Name(format!("{id}-meter").into()),
        Role::Meter,
        meter.label.to_string(),
    )
    .value(meter.words())
    .flex()
    .flex_col()
    .gap(px(3.0))
    .child(
        div()
            .text_size(px(theme::SIZE_TINY))
            .text_color(ink(Tone::Muted))
            .child(meter.words()),
    )
    .child(
        div()
            .h(px(4.0))
            .w_full()
            .rounded(px(2.0))
            .bg(rgb(theme::SLATE_800))
            .child(
                div()
                    .h_full()
                    .w(relative(meter.fill()))
                    .rounded(px(2.0))
                    .bg(ink(tone)),
            ),
    )
}

/// The card. `candidates` are the caller's rows (one per implementation it could switch to), in order.
pub fn slot_card(
    id: impl Into<SharedString>,
    card: &SlotCard,
    candidates: Vec<AnyElement>,
) -> Node {
    let id: SharedString = id.into();
    let mut head = div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(theme::SIZE_TINY))
                        .text_color(ink(Tone::Muted))
                        .child(card.name.to_uppercase()),
                )
                .child(state_chip(
                    ElementId::Name(format!("{id}-state").into()),
                    &card.state,
                    card.tone,
                )),
        )
        .child(
            div()
                .font_family(theme::MONO)
                .text_size(px(theme::SIZE_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink(Tone::Strong))
                .child(card.bound.clone()),
        );
    for fact in &card.facts {
        head = head.child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink(Tone::Soft))
                .child(fact.clone()),
        );
    }
    if let Some(m) = &card.meter {
        head = head.child(meter(&id, m));
    }
    let list = labeled(
        ElementId::Name(format!("{id}-candidates").into()),
        Role::List,
        "Candidates",
    )
    .flex()
    .flex_col()
    .gap(px(6.0));
    let list = if candidates.is_empty() {
        list.child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink(Tone::Muted))
                .child(card.no_candidates.clone()),
        )
    } else {
        list.children(candidates)
    };
    let edge = if matches!(card.tone, Tone::Warn | Tone::Bad) {
        ink(card.tone)
    } else {
        rgb(theme::SLATE_800)
    };
    labeled(
        ElementId::Name(id.clone()),
        Role::Region,
        card.name.to_string(),
    )
    .value(format!("{}, {}", card.bound, card.state))
    .flex()
    .flex_col()
    .gap(px(12.0))
    .p(px(16.0))
    .rounded(px(theme::RADIUS))
    .border_1()
    .border_color(edge)
    .bg(rgb(theme::SLATE_900))
    .child(head)
    .child(list.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    fn card(tone: Tone) -> SlotCard {
        SlotCard {
            name: "tts".into(),
            bound: "qwen3-worker".into(),
            state: "degraded".into(),
            tone,
            facts: vec!["built-in · failed in 4 ms".into()],
            meter: Some(Meter {
                label: "probe".into(),
                value: 4.0,
                budget: 850.0,
                unit: "ms".into(),
            }),
            no_candidates: "Nothing else fills it.".into(),
        }
    }

    #[test]
    fn the_card_is_a_region_named_by_its_slot_that_says_what_fills_it() {
        let node = read_back(slot_card("hp-tts", &card(Tone::Warn), Vec::new())).expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (Role::Region, Some("tts"), Some("qwen3-worker, degraded"))
        );
        let chip = read_back(state_chip("c", &"live".into(), Tone::Ok)).expect("a node");
        assert_eq!(
            (chip.role(), chip.label(), chip.value()),
            (Role::Status, Some("State"), Some("live"))
        );
    }

    #[test]
    fn a_meter_fills_toward_its_budget_and_warns_past_it() {
        let mut m = card(Tone::Ok).meter.unwrap();
        assert!((m.fill() - 4.0 / 850.0).abs() < 1e-6);
        assert!(!m.over());
        assert_eq!(m.words(), "probe 4 ms of 850 ms");
        m.value = 1200.0;
        assert!(m.over());
        assert_eq!(m.fill(), 1.0);
        m.budget = 0.0;
        assert_eq!(m.fill(), 1.0, "no budget: full, never a division by zero");
    }
}
