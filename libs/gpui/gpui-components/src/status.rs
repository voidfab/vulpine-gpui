//! One way to say a state. The Admin had four chip components and two panel-local helpers, each with its own tones; the
//! rubric gives each meaning one encoding:
//!
//! - a thing's state (up, live, degraded, down): [`led`], a dot and a word, `Ok` / `Warn` / `Bad`, `Muted` for off;
//! - a count that needs the operator, a risk, a property: [`chip`], a small pill in the tone. A `Muted` (or `Plain`)
//!   chip is quiet: no fill, a line edge, for a property such as "editable" or "applies live".
//!
//! Words and a [`Tone`] in, labeled nodes out (`Role::Status`, named by the caller, the words as the value). [`pill`]
//! is the same pill unlabeled, for a caller that labels the element around it. Library-shaped: no app types.

use gpui::{div, px, Div, ElementId, ParentElement, Role, SharedString, Styled};

use crate::a11y::{labeled, Name, Node};
use crate::theme::{self, chip_ground, ink, rgb, Tone};

/// Whether a chip in `tone` is quiet (no fill): a property, not a state.
pub const fn quiet(tone: Tone) -> bool {
    matches!(tone, Tone::Muted | Tone::Plain | Tone::Soft)
}

/// The pill, unlabeled: words in the tone's ink on its ground (quiet tones: no ground, a line edge). While the window
/// publishes a metal look ([`crate::metal::set_pills`]), a loud pill wears a liquid-metal rim that flows only while the
/// pointer is near or for a moment after its words or tone change.
pub fn pill(words: impl Into<SharedString>, tone: Tone) -> Div {
    let words: SharedString = words.into();
    #[cfg(target_os = "macos")]
    let metal = crate::metal::pills()
        .filter(|_| !quiet(tone))
        .map(|look| (look, content_key(&words, tone)));
    let pill = div()
        .flex_none()
        .px(px(theme::space::S - 2.0))
        .py(px(1.0))
        .rounded(px(999.0))
        .text_size(px(theme::SIZE_TINY))
        .text_color(ink(tone))
        .whitespace_nowrap()
        .child(words);
    let pill = if quiet(tone) {
        pill.border_1().border_color(rgb(theme::role::LINE))
    } else {
        pill.bg(chip_ground(tone))
    };
    #[cfg(target_os = "macos")]
    if let Some((look, key)) = metal {
        return pill.relative().child(
            crate::metal::rim(look, 999.0, crate::metal::PILL_RIM, key)
                .absolute()
                .inset_0(),
        );
    }
    pill
}

/// A key of what a pill says, so its metal settles when the words or the tone change in place.
#[cfg(target_os = "macos")]
fn content_key(words: &str, tone: Tone) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    words.hash(&mut h);
    format!("{tone:?}").hash(&mut h);
    h.finish()
}

/// A chip: `Role::Status` named `name` (stable, "Severity", "Waiting"), its words the value.
pub fn chip(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    words: impl Into<SharedString>,
    tone: Tone,
) -> Node {
    let words: SharedString = words.into();
    labeled(id, Role::Status, name)
        .value(words.clone())
        .flex_none()
        .child(pill(words, tone))
}

/// The LED's dot, unlabeled: 8 points in the tone's ink (`Muted` for off).
pub fn dot(tone: Tone) -> Div {
    div()
        .flex_none()
        .w(px(theme::space::S))
        .h(px(theme::space::S))
        .rounded(px(theme::space::XS))
        .bg(ink(tone))
}

/// A state: a dot and a word, `Role::Status` named `name`, the word as the value.
pub fn led(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    words: impl Into<SharedString>,
    tone: Tone,
) -> Node {
    let words: SharedString = words.into();
    labeled(id, Role::Status, name)
        .value(words.clone())
        .flex()
        .flex_row()
        .flex_none()
        .items_center()
        .gap(px(theme::space::XS + 2.0))
        .text_size(px(theme::SIZE_SMALL))
        .text_color(ink(Tone::Plain))
        .child(dot(tone))
        .child(div().whitespace_nowrap().child(words))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    #[test]
    fn a_chip_and_a_led_are_named_statuses_saying_their_words() {
        let node = read_back(chip("c", "Waiting", "3", Tone::Warn)).expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (Role::Status, Some("Waiting"), Some("3"))
        );
        let node = read_back(led("l", "Gateway", "up", Tone::Ok)).expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (Role::Status, Some("Gateway"), Some("up"))
        );
    }

    #[test]
    fn only_the_property_tones_are_quiet() {
        assert!(quiet(Tone::Muted) && quiet(Tone::Plain));
        for loud in [Tone::Ok, Tone::Warn, Tone::Bad, Tone::Info, Tone::Accent] {
            assert!(!quiet(loud), "{loud:?}");
        }
    }
}
