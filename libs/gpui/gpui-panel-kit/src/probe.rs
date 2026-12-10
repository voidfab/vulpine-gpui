//! Where a panel's parts land, for a host's gate (feature `probe`): a part names itself with [`probe`], an absolutely
//! placed canvas in the part's container (which must be `relative`) that records the container's bounds each frame and
//! takes no layout space. A host's gate reads [`seen`] after a draw ("the page's first view holds two cards", "the
//! heartbeat is a third of the window"). Without the feature [`probe`] is nothing, so a panel's probes cost a shipped
//! build nothing.

use gpui::AnyElement;
#[cfg(feature = "probe")]
use gpui::{canvas, Bounds, IntoElement, Pixels, Styled};

#[cfg(feature = "probe")]
thread_local! {
    static SEEN: std::cell::RefCell<Vec<(String, Bounds<Pixels>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A part's probe: put it in the part's container with `.relative().children(probe(name))`.
#[cfg(feature = "probe")]
pub fn probe(name: impl Into<String>) -> Option<AnyElement> {
    let name = name.into();
    Some(
        canvas(
            move |bounds, _, _| {
                SEEN.with(|s| {
                    let mut s = s.borrow_mut();
                    s.retain(|(n, _)| *n != name);
                    s.push((name.clone(), bounds));
                })
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}

/// A part's probe: nothing without the `probe` feature.
#[cfg(not(feature = "probe"))]
pub fn probe(_name: impl Into<String>) -> Option<AnyElement> {
    None
}

/// One part a draw placed: its name and where it landed, in window px.
#[cfg(feature = "probe")]
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub name: String,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// Every part a draw placed since [`clear`], in the order they were last drawn.
#[cfg(feature = "probe")]
pub fn seen() -> Vec<Seen> {
    SEEN.with(|s| {
        s.borrow()
            .iter()
            .map(|(name, b)| Seen {
                name: name.clone(),
                left: f32::from(b.origin.x),
                top: f32::from(b.origin.y),
                width: f32::from(b.size.width),
                height: f32::from(b.size.height),
            })
            .collect()
    })
}

/// Forgets every part (before a new window draws).
#[cfg(feature = "probe")]
pub fn clear() {
    SEEN.with(|s| s.borrow_mut().clear());
}
