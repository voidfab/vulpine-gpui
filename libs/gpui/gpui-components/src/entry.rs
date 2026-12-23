//! A text-entry control row (an admin-panel component): a [`crate::control`] row whose value is typed, not
//! stepped. The title and detail on the left with a message slot under them (what the typed text will do, or why it
//! cannot), the one-line [`crate::field`] the caller holds, the severity chip and the button. Enter presses the button,
//! Escape cancels; a key with Command or Control held is the window's.
//!
//! Library-shaped: words and tones in, no vulpine type, no read, no write. The caller reads its field's text when the
//! row is submitted, and says what it means (it asks first, through [`crate::confirm`]).
//!
//! - [`EntryKey`] and [`entry_key`]: what one key press does to the row (pure, so a test presses keys without a window);
//! - [`Message`]: the slot's words and tone (a hint muted, a refusal in the bad tone);
//! - [`Entry`]: the row's words and whether it is offered;
//! - [`entry_row`]: `Role::Group` named by the title (its detail, message and gray reason the description), the field
//!   the caller built, the chip a `Role::Status` named "Severity", the button named by its action, the message a
//!   `Role::Status` named "Message".
//!
//! The row itself is static. [`InkRail`] is an optional, caller-clocked ornament for public text.

use gpui::{
    div, px, App, ElementId, InteractiveElement, KeyDownEvent, ParentElement, Role, SharedString,
    Styled, Window,
};
use gpui_component::Disableable;

use crate::a11y::{labeled, Name, Node};
use crate::control::{severity_chip, Severity};
use crate::elements::button;
use crate::theme::{self, ink, rgb, Tone};

#[path = "entry_ink.rs"]
mod ink_rail;
pub use ink_rail::{InkRail, InkState};

/// What one key press does to an entry row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKey {
    /// Enter: the button's press.
    Submit,
    /// Escape: the typed text is dropped.
    Cancel,
}

/// The row's reading of a key (`key` is the key's name, `shortcut` whether Command or Control is held); `None` leaves
/// it to the field (typing) or the window (a shortcut).
pub fn entry_key(key: &str, shortcut: bool) -> Option<EntryKey> {
    if shortcut {
        return None;
    }
    match key {
        "enter" => Some(EntryKey::Submit),
        "escape" => Some(EntryKey::Cancel),
        _ => None,
    }
}

/// The message slot under the detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub words: SharedString,
    /// Muted for a hint, warn or bad for what will be refused.
    pub tone: Tone,
}

/// One entry row's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The row's name ("TTS voice").
    pub title: SharedString,
    /// What a press does, in one line.
    pub detail: SharedString,
    pub severity: Severity,
    /// The chip's words ("R1").
    pub chip: SharedString,
    /// The button's words ("Set…").
    pub action: SharedString,
    /// What the typed text will do, or why it cannot; None leaves the slot empty.
    pub message: Option<Message>,
    /// Why it cannot be submitted here, or None when it can.
    pub grayed: Option<SharedString>,
}

impl Entry {
    /// Whether Enter and the button take a press.
    pub fn offered(&self) -> bool {
        self.grayed.is_none()
    }

    /// The row's description for a screen reader: the detail, then the message, then why it is grayed.
    pub fn described(&self) -> String {
        let mut out = self.detail.to_string();
        for extra in [
            self.message.as_ref().map(|m| &m.words),
            self.grayed.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            out.push(' ');
            out.push_str(extra);
        }
        out
    }
}

/// The row. `field` is the caller's [`crate::field::text_field`] (it holds the text); `on_submit` runs on the button
/// or Enter while the row is offered, `on_cancel` on Escape. A grayed row draws its button disabled, its reason under
/// the message.
pub fn entry_row(
    id: impl Into<SharedString>,
    entry: &Entry,
    field: Node,
    on_submit: impl Fn(&mut Window, &mut App) + 'static,
    on_cancel: impl Fn(&mut Window, &mut App) + 'static,
) -> Node {
    let id: SharedString = id.into();
    let offered = entry.offered();
    let on_submit = std::rc::Rc::new(on_submit);
    let pressed = on_submit.clone();
    let press = button(
        ElementId::Name(format!("{id}-press").into()),
        entry.action.to_string(),
        entry.action.clone(),
    )
    .disabled(!offered)
    .on_click(move |_, window, cx| {
        if offered {
            pressed(window, cx);
        }
    });
    let mut words = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .text_color(ink(Tone::Plain))
                .child(entry.title.clone()),
        )
        .child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink(Tone::Muted))
                .child(entry.detail.clone()),
        );
    if let Some(message) = &entry.message {
        words = words.child(
            labeled(
                ElementId::Name(format!("{id}-message").into()),
                Role::Status,
                "Message",
            )
            .value(message.words.to_string())
            .text_size(px(theme::SIZE_TINY))
            .text_color(ink(message.tone))
            .child(message.words.clone()),
        );
    }
    if let Some(why) = &entry.grayed {
        words = words.child(
            div()
                .text_size(px(theme::SIZE_TINY))
                .text_color(ink(Tone::Soft))
                .child(why.clone()),
        );
    }
    labeled(
        ElementId::Name(id.clone()),
        Role::Group,
        Name::from(entry.title.to_string()),
    )
    .description(entry.described())
    .value(if offered { "offered" } else { "unavailable" })
    .on_key_down(move |event: &KeyDownEvent, window, cx| {
        let held = &event.keystroke.modifiers;
        match entry_key(&event.keystroke.key, held.platform || held.control) {
            Some(EntryKey::Submit) if offered => on_submit(window, cx),
            Some(EntryKey::Cancel) => on_cancel(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    })
    .flex()
    .flex_row()
    .flex_wrap()
    .items_center()
    .gap(px(theme::GAP / 2.0))
    .px(px(10.0))
    .py(px(8.0))
    .rounded(px(theme::RADIUS - 2.0))
    .bg(rgb(theme::SLATE_850))
    .opacity(if offered { 1.0 } else { 0.6 })
    .child(words)
    .child(field)
    .child(severity_chip(
        ElementId::Name(format!("{id}-severity").into()),
        &entry.chip,
        entry.severity,
    ))
    .child(press)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    fn entry(message: Option<(&str, Tone)>, grayed: Option<&str>) -> Entry {
        Entry {
            title: "TTS voice".into(),
            detail: "operator -> the typed name; next session.".into(),
            severity: Severity::Notice,
            chip: "R1".into(),
            action: "Set\u{2026}".into(),
            message: message.map(|(w, tone)| Message {
                words: w.to_string().into(),
                tone,
            }),
            grayed: grayed.map(|w| w.to_string().into()),
        }
    }

    fn field() -> Node {
        labeled("f", Role::TextInput, "Voice name")
    }

    #[test]
    fn enter_submits_escape_cancels_and_shortcuts_are_the_windows() {
        assert_eq!(entry_key("enter", false), Some(EntryKey::Submit));
        assert_eq!(entry_key("escape", false), Some(EntryKey::Cancel));
        assert_eq!(
            entry_key("enter", true),
            None,
            "Command-Enter is the window's"
        );
        assert_eq!(entry_key("a", false), None, "typing is the field's");
        assert_eq!(entry_key("backspace", false), None);
    }

    #[test]
    fn the_row_is_a_group_whose_description_carries_the_message_and_the_gray() {
        let plain = entry(None, None);
        assert!(plain.offered());
        let row = read_back(entry_row("e", &plain, field(), |_, _| {}, |_, _| {})).expect("a node");
        assert_eq!(
            (row.role(), row.label(), row.value()),
            (Role::Group, Some("TTS voice"), Some("offered"))
        );
        let refused = entry(
            Some(("Is at most 64 characters.", Tone::Bad)),
            Some("Waits for the gateway."),
        );
        assert!(!refused.offered());
        assert_eq!(
            refused.described(),
            "operator -> the typed name; next session. Is at most 64 characters. Waits for the gateway."
        );
        let row =
            read_back(entry_row("e", &refused, field(), |_, _| {}, |_, _| {})).expect("a node");
        assert_eq!(row.value(), Some("unavailable"));
        assert!(row
            .description()
            .is_some_and(|d| d.contains("at most 64") && d.ends_with("Waits for the gateway.")));
    }
}
