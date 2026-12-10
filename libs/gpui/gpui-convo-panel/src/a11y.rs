//! The labeled-node rule for the panel's elements: an id, a role and a stable name on every node.
//!
//! GPUI publishes an accessibility node for an element with an id and a role, named by its label. Names stay stable;
//! what a node currently shows goes in its description or value (a changing label posts a notification per change).
//! A role a keyboard must reach is also focusable and a tab stop, so assistive technology is never told about a
//! control the keyboard cannot reach (the same rule as the kit's labeled nodes).

use gpui::prelude::FluentBuilder;
use gpui::{
    div, Div, ElementId, InteractiveElement, Role, SharedString, Stateful,
    StatefulInteractiveElement,
};

/// The roles a keyboard must reach: announcing one makes the node focusable and a tab stop.
pub fn role_requires_keyboard_focus(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::DefaultButton
            | Role::CheckBox
            | Role::Switch
            | Role::RadioButton
            | Role::Link
            | Role::Tab
            | Role::Slider
            | Role::TextInput
            | Role::ComboBox
            | Role::MenuItem
    )
}

/// A node with its id, its role and its stable name.
pub fn labeled(
    id: impl Into<ElementId>,
    role: Role,
    name: impl Into<SharedString>,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    debug_assert!(!name.trim().is_empty(), "a node's name is empty");
    div()
        .id(id)
        .role(role)
        .when(role_requires_keyboard_focus(role), |el| {
            el.focusable().tab_stop(true)
        })
        .aria_label(name)
}

/// The first `max` bytes of `text`, cut back to a character boundary (a node's value stays bounded).
pub fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_keeps_whole_characters() {
        assert_eq!(clip("short", 2048), "short");
        assert_eq!(clip("añb", 2), "a");
        assert_eq!(clip("añb", 3), "añ");
    }

    #[test]
    fn controls_are_tab_stops_and_text_is_not() {
        assert!(role_requires_keyboard_focus(Role::Button));
        assert!(!role_requires_keyboard_focus(Role::Paragraph));
        assert!(!role_requires_keyboard_focus(Role::MultilineTextInput));
    }
}
