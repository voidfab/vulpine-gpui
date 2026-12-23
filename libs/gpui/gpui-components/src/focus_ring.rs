//! The keyboard focus ring: the mark a control wears while the keyboard holds the focus, so a person who tabs through a
//! window sees where they are. The native gate's walk found the settings sheet's 150 controls focusable and ringless:
//! `a11y::labeled` makes a control a tab stop and says nothing of how it looks focused.
//!
//! The ring is an inset 2 px band in the color the window asks for, drawn inside the control's own box: no layout
//! moves when it comes and goes, a scroll container's edge never clips it, a neighbor never wears it. It follows
//! GPUI's `focus_visible`, so a mouse press leaves no ring and a key does. It is opt-in per window (a window that
//! gives no color draws none), so a window's stills do not change until that window asks.

use gpui::{
    div, point, px, App, BoxShadow, Div, InteractiveElement, Rgba, Stateful, Styled, Window,
};

/// A root for a standalone control surface whose host has no Tab binding.
/// The initial focus is not a stop. Do not steal it from an existing editor,
/// and leave modified shortcuts and keys already handled by children alone.
pub fn tab_scope(id: &'static str, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let root = window.use_keyed_state((id, 0usize), cx, |window, cx| {
        let focus = cx.focus_handle();
        if window.focused(cx).is_none() {
            window.focus(&focus, cx);
        }
        focus
    });
    div()
        .id(id)
        .track_focus(root.read(cx))
        .on_key_down(|event, window, cx| {
            let key = &event.keystroke;
            let m = key.modifiers;
            if key.key == "tab" && !m.platform && !m.control && !m.alt {
                if m.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            }
        })
}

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
