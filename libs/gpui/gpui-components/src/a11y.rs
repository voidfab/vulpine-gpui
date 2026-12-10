//! The labeled-node rule, as a type.
//!
//! GPUI publishes an accessibility node for an element that has an `.id(..)` and a `.role(..)`; `.aria_label(..)` names
//! it. An element that forgets either is missing from the tree or reads as a bare role, and nothing fails. Here a
//! [`Node`] is an element only once it has all three: [`node`] takes the id, [`Node::role`] and [`Node::name`] move it
//! to `Node<HasRole, HasName>`, and only that type is an [`IntoElement`]. A card row built without a role does not
//! compile (`tests/ui/card_row_without_role.rs`). The convention is gpuikit's (gpuikit's
//! `src/a11y.rs`): no id, no role is a type error; a name is required; announcing a control's role also
//! makes it a tab stop, so a screen reader is never told about a control the keyboard cannot reach.
//!
//! **Names are stable; live data goes in the description or the value.** AccessKit posts an AXTitleChanged for every
//! label change (accesskit_macos src/event.rs): we measured a counting label at 1,700 notifications a second and stable
//! names at 4-6. So a [`Name`] is what the node IS ("Card C001", "Log rows"); what it currently shows goes in
//! [`Node::description`] (no notification) or [`Node::value`] (AXValueChanged, for a reading a user asks for).

use std::marker::PhantomData;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, Div, ElementId, InteractiveElement, Interactivity, IntoElement, ParentElement,
    Role, SharedString, Stateful, StatefulInteractiveElement, StyleRefinement, Styled,
};

/// The type state of a [`Node`] that has no role yet.
pub struct NoRole;
/// The type state of a [`Node`] that has its role.
pub struct HasRole;
/// The type state of a [`Node`] that has no name yet.
pub struct NoName;
/// The type state of a [`Node`] that has its name.
pub struct HasName;

/// What a node is called: a stable name, never a live reading (see the module docs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name(SharedString);

impl Name {
    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }
}

impl From<&'static str> for Name {
    fn from(value: &'static str) -> Self {
        Name(SharedString::new_static(value))
    }
}

/// What a node whose data-borne name is blank is called.
pub const UNNAMED: &str = "Unnamed";

/// A name that came from data (a record's id, a user's label) may be empty: the record is blank, not the code wrong. A
/// node must still be named (a screen reader would have nothing to say), so a blank dynamic name reads [`UNNAMED`]. A
/// `&'static str` is the code's own word, so a blank one stays a bug and [`Node::name`] refuses it in a debug build
/// (the Admin's property tests drew blank records and met that refusal 4 times in 3,000 cases).
fn data_name(value: SharedString) -> Name {
    if value.trim().is_empty() {
        Name(SharedString::new_static(UNNAMED))
    } else {
        Name(value)
    }
}

impl From<String> for Name {
    fn from(value: String) -> Self {
        data_name(value.into())
    }
}

impl From<SharedString> for Name {
    fn from(value: SharedString) -> Self {
        data_name(value)
    }
}

/// The roles a keyboard must reach: announcing one makes the node focusable and a tab stop (gpuikit's
/// `role_requires_keyboard_focus`).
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

/// An element on its way to the accessibility tree: an id now, a role and a name before it is an element.
pub struct Node<R = HasRole, N = HasName> {
    inner: Stateful<Div>,
    _state: PhantomData<(R, N)>,
}

/// A node with this id and no role or name yet.
pub fn node(id: impl Into<ElementId>) -> Node<NoRole, NoName> {
    Node {
        inner: div().id(id),
        _state: PhantomData,
    }
}

/// A complete node in one call: the id, the role, the name.
pub fn labeled(id: impl Into<ElementId>, role: Role, name: impl Into<Name>) -> Node {
    node(id).role(role).name(name)
}

impl<N> Node<NoRole, N> {
    /// What the node is. A role a keyboard must reach also makes it focusable and a tab stop.
    pub fn role(self, role: Role) -> Node<HasRole, N> {
        let inner = self
            .inner
            .role(role)
            .when(role_requires_keyboard_focus(role), |el| {
                el.focusable().tab_stop(true)
            });
        Node {
            inner,
            _state: PhantomData,
        }
    }
}

impl<R> Node<R, NoName> {
    /// What the node is called (a stable name; see [`Name`]).
    pub fn name(self, name: impl Into<Name>) -> Node<R, HasName> {
        let name: Name = name.into();
        debug_assert!(!name.as_str().trim().is_empty(), "a node's name is empty");
        Node {
            inner: self.inner.aria_label(name.0),
            _state: PhantomData,
        }
    }
}

impl<R, N> Node<R, N> {
    /// What the node currently shows, read after its name; changing it posts no notification.
    pub fn description(self, text: impl Into<SharedString>) -> Self {
        Node {
            inner: self.inner.aria_description(text),
            _state: PhantomData,
        }
    }

    /// The node's reading (a gauge, a count a user asks for); changing it posts AXValueChanged.
    pub fn value(self, text: impl Into<SharedString>) -> Self {
        Node {
            inner: self.inner.aria_value(text),
            _state: PhantomData,
        }
    }
}

impl<R, N> Styled for Node<R, N> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl<R, N> ParentElement for Node<R, N> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements)
    }
}

/// Listeners (`on_click`, `on_mouse_down`, ...) only on a complete node: a control is labeled before it is wired.
impl InteractiveElement for Node<HasRole, HasName> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl StatefulInteractiveElement for Node<HasRole, HasName> {}

impl IntoElement for Node<HasRole, HasName> {
    type Element = Stateful<Div>;

    fn into_element(self) -> Self::Element {
        self.inner
    }
}

/// Reads a built element's node back the way GPUI's prepaint writes it (`Element::a11y_role` then
/// `Element::write_a11y_info`), with no window: gpuikit's test seam, since accessibility cannot be switched on in a
/// unit test. `None` when the element would publish no node.
pub fn read_back(element: impl IntoElement) -> Option<gpui::accesskit::Node> {
    use gpui::Element;
    let element = element.into_element();
    let role = element.a11y_role()?;
    let mut node = gpui::accesskit::Node::new(role);
    element.write_a11y_info(&mut node);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_labeled_node_publishes_its_role_and_name() {
        let n = read_back(labeled("region", Role::Region, "Video")).expect("a node");
        assert_eq!(n.role(), Role::Region);
        assert_eq!(n.label(), Some("Video"));
    }

    #[test]
    fn a_blank_name_from_data_reads_unnamed_and_a_blank_literal_is_still_refused() {
        for blank in ["", "  ", "\t\n"] {
            let n = read_back(labeled("row", Role::ListItem, blank.to_string())).expect("a node");
            assert_eq!(n.label(), Some(UNNAMED), "{blank:?} from a String");
            let n = read_back(labeled("row", Role::ListItem, SharedString::from(blank)))
                .expect("a node");
            assert_eq!(n.label(), Some(UNNAMED), "{blank:?} from a SharedString");
        }
        let n = read_back(labeled("row", Role::ListItem, "Fox".to_string())).expect("a node");
        assert_eq!(n.label(), Some("Fox"), "a name with words is kept as it is");
        if cfg!(debug_assertions) {
            let refused = std::panic::catch_unwind(|| labeled("row", Role::ListItem, ""));
            assert!(refused.is_err(), "a blank literal is the code's own bug");
        }
    }

    #[test]
    fn live_data_goes_in_the_description_or_the_value_not_the_name() {
        let n = read_back(
            labeled(("card", 7usize), Role::ListItem, "Card C007")
                .description("5 changed")
                .value("42"),
        )
        .expect("a node");
        assert_eq!(n.label(), Some("Card C007"));
        assert_eq!(n.description(), Some("5 changed"));
        assert_eq!(n.value(), Some("42"));
    }

    #[test]
    fn role_then_name_or_name_then_role_is_the_same_node() {
        let a = read_back(node("x").role(Role::List).name("Log rows")).unwrap();
        let b = read_back(node("x").name("Log rows").role(Role::List)).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn a_plain_div_without_a_role_publishes_nothing() {
        assert!(read_back(div().id("bare")).is_none());
    }

    #[test]
    fn only_controls_take_the_keyboard() {
        assert!(role_requires_keyboard_focus(Role::Button));
        assert!(role_requires_keyboard_focus(Role::Switch));
        assert!(!role_requires_keyboard_focus(Role::Region));
        assert!(!role_requires_keyboard_focus(Role::ListItem));
    }
}
