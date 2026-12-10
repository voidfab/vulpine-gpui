//! The keyboard focus ring: the mark a control wears while the keyboard holds the focus, so a person who tabs through a
//! window sees where they are. The native gate's walk found the settings sheet's 150 controls focusable and ringless:
//! `a11y::labeled` makes a control a tab stop and says nothing of how it looks focused.
//!
//! The ring is an inset 2 px band in the color the window asks for, drawn inside the control's own box: no layout
//! moves when it comes and goes, a scroll container's edge never clips it, a neighbor never wears it. It follows
//! GPUI's `focus_visible`, so a mouse press leaves no ring and a key does. It is opt-in per window (a window that
//! gives no color draws none), so a window's stills do not change until that window asks.

use gpui::{point, px, BoxShadow, InteractiveElement, Rgba, Styled};

/// An element that can wear the ring.
pub trait Ringed: InteractiveElement + Sized {
    /// The ring in `color` while the keyboard holds this element's focus; the element as it was for `None`.
    fn ringed(self, color: Option<Rgba>) -> Self {
        match color {
            Some(color) => self.focus_visible(move |style| {
                style.shadow(vec![BoxShadow {
                    color: color.into(),
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(2.0),
                    inset: true,
                }])
            }),
            None => self,
        }
    }
}

impl<T: InteractiveElement> Ringed for T {}
