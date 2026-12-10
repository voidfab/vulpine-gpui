//! The labeled-node rule (the first test): a kit node is an element only with an id, a role and a name.
//!
//! The labeled case is still built as its own crate against the kit (trybuild's `pass`). The two cases that must not
//! compile were trybuild `compile_fail` cases whose `.stderr` pinned rustc's whole message, and that message points
//! into gpui-fast's source: gpui-fast comes from vulpine's fork by git, its path is the host's cargo checkout
//! (`<cargo home>/git/checkouts/gpui-fast-<hash>/<rev>/...`), which trybuild does not normalise (it normalises registry
//! paths only), so the blessed `$CARGO/gpui-fast-$VERSION/...` lines failed on every host (no gate ran this target).
//! The rule itself is asked of the type system here instead: whether each node's type state implements `IntoElement`,
//! read at compile time by method resolution (a probe whose `&self` method exists only when the bound holds, else a
//! fallback one autoref further out), with nothing path-dependent.

use std::marker::PhantomData;

use vulpine_gpui_components::a11y::{HasName, HasRole, NoName, NoRole, Node};
use vulpine_gpui_components::gpui::IntoElement;

/// A type to ask about.
struct Probe<T>(PhantomData<T>);

/// Chosen when `T: IntoElement` (the receiver `&Probe<T>` matches without an autoref).
trait IsElement {
    fn is_element(&self) -> bool {
        true
    }
}
impl<T: IntoElement> IsElement for Probe<T> {}

/// Chosen otherwise (one autoref further: `&&Probe<T>`).
trait NotElement {
    fn is_element(&self) -> bool {
        false
    }
}
impl<T> NotElement for &Probe<T> {}

/// Whether a type is an element, as the compiler resolves it.
macro_rules! is_element {
    ($t:ty) => {
        (&Probe::<$t>(PhantomData)).is_element()
    };
}

#[test]
fn a_card_row_is_an_element_only_with_an_id_a_role_and_a_name() {
    let cases = trybuild::TestCases::new();
    cases.pass("tests/ui/card_row_labeled.rs");
    // A role and a name: an element.
    assert!(is_element!(Node<HasRole, HasName>));
    // A card row with a name but no role is not an element: it cannot go into a card.
    assert!(!is_element!(Node<NoRole, HasName>));
    // A card row with a role but no name is not an element either: a role with no name reads as a bare "list item".
    assert!(!is_element!(Node<HasRole, NoName>));
    assert!(!is_element!(Node<NoRole, NoName>));
}
