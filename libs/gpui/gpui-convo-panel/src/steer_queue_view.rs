//! The queue's chips over the composer and the turn's clock line, drawn with the panel's [`Tokens`]
//! ([`crate::steer_queue`] is their data).
//!
//! - [`queue_chips`]: a `Role::List` named "Queued messages", one `Role::ListItem` a message ("steer: skip the
//!   tests"), each with a Remove button that hands the chip's index to the host. Nothing when the queue is empty.
//! - [`clock_line`]: the clock's words in the small mono face, `Role::Status`.
//!
//! Nothing here moves or asks for a frame; the host redraws on a new queue, and on [`TurnClock::next_redraw`] while a
//! turn runs.
//!
//! [`TurnClock::next_redraw`]: crate::steer_queue::TurnClock::next_redraw

use std::rc::Rc;

use gpui::{
    px, AnyElement, App, ElementId, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::a11y::labeled;
use crate::look::Tokens;
use crate::steer_queue::{QueueChip, SteerQueue};
use crate::view::small;

/// The list's accessible name.
pub const QUEUE_NAME: &str = "Queued messages";

/// A chip's accessible name: its kind and words.
pub fn chip_name(chip: &QueueChip) -> String {
    format!("{}: {}", chip.kind.word(), chip.words)
}

/// The queue's chips in a wrapping row, each removable (`on_remove` gets the chip's index); `None` when nothing waits.
pub fn queue_chips(
    queue: &SteerQueue,
    look: &Tokens,
    on_remove: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    if queue.is_empty() {
        return None;
    }
    let k = &look.colors;
    let on_remove = Rc::new(on_remove);
    let chips = queue.chips().into_iter().map(|chip| {
        let index = chip.index;
        let remove = on_remove.clone();
        let name = chip_name(&chip);
        labeled(
            ElementId::Name(format!("queued-{index}").into()),
            Role::ListItem,
            name.clone(),
        )
        .aria_description(SharedString::from(chip.full.clone()))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .pl(px(8.0))
        .pr(px(4.0))
        .py(px(3.0))
        .rounded(px(10.0))
        .bg(k.card)
        .border_1()
        .border_color(k.border)
        .child(small(chip.kind.word(), k.job_running, look))
        .child(small(chip.words.clone(), k.assistant_text, look))
        .child(
            labeled(
                ElementId::Name(format!("queued-{index}-remove").into()),
                Role::Button,
                format!("Remove {name}"),
            )
            .px(px(5.0))
            .rounded(px(8.0))
            .text_size(px(look.fonts.size_small))
            .text_color(k.user_echo)
            .cursor_pointer()
            .on_click(move |_, window, cx| remove(index, window, cx))
            .child("\u{00d7}"),
        )
    });
    Some(
        labeled("queued-messages", Role::List, QUEUE_NAME)
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(6.0))
            .px(px(14.0))
            .pt(px(6.0))
            .children(chips)
            .into_any_element(),
    )
}

/// The turn clock's words ("working 12s", "worked 1m4s") as a status line.
pub fn clock_line(words: impl Into<SharedString>, look: &Tokens) -> AnyElement {
    let words: SharedString = words.into();
    labeled("turn-clock", Role::Status, words.clone())
        .px(px(14.0))
        .child(small(words, look.colors.user_echo, look))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steer_queue::Queued;

    #[test]
    fn a_chip_is_named_by_its_kind_and_words() {
        let chip = QueueChip {
            kind: Queued::FollowUp,
            index: 2,
            words: "then summarize".into(),
            full: "then summarize".into(),
        };
        assert_eq!(chip_name(&chip), "follow-up: then summarize");
    }

    #[test]
    fn an_empty_queue_draws_nothing() {
        let look = Tokens::slate();
        assert!(queue_chips(&SteerQueue::default(), &look, |_, _, _| {}).is_none());
    }
}
