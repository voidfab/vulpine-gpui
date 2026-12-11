//! Where the panel's pieces sit on screen, for a host that publishes them to assistive technology
//! itself.
//!
//! GPUI's own accessibility tree reaches a platform only where the platform window wires an adapter; a host without one
//! (a phone whose window builds no tree) publishes what it draws by hand, and needs each readable or pressable piece's
//! name, role, words and frame. The panel is the host's child view: a retained frame reuses it without running its
//! prepaint, so the host cannot probe inside it. Instead the panel records its own pieces while it prepaints and hands
//! the list to the host's [`crate::ConvoPanel::on_placed`] whenever the list changes (a new turn, a scroll, a new look).
//!
//! What is placed: the header (its title, the phase as its words), each entry (what the user said, the reply with its
//! words, the tools a turn ran, a question asked back, each card, a divider, a notice), a finished reply's Play, the
//! input row (its field with the draft, or the read-only reason) and Send. The pieces in the transcript carry
//! `scrolls`: they move with the transcript's scroll, and [`crate::ConvoPanel::reveal`] scrolls one into view (a screen
//! reader moving onto a row out of sight). The recording costs nothing until a host asks for it.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    canvas, div, AnyElement, App, Bounds, IntoElement, ParentElement, Pixels, Role, ScrollHandle,
    SharedString, Styled, Window,
};

/// One piece of the panel where it was last drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelPiece {
    /// Stable for the piece's life (`you-3`, `reply-3`, `composer`, `composer-send`).
    pub id: SharedString,
    /// What it is (the same role its GPUI node carries).
    pub role: Role,
    /// What it is called (stable; "You said", "Reply", "Message", "Send").
    pub name: SharedString,
    /// What it shows now (the words said, the reply's words, the draft).
    pub value: SharedString,
    /// In the window's points.
    pub bounds: Bounds<Pixels>,
    /// It sits in the scrolling transcript (and may be out of the transcript's sight).
    pub scrolls: bool,
}

impl PanelPiece {
    /// Whether a person presses it (a button or a field), not only reads it.
    pub fn pressable(&self) -> bool {
        matches!(
            self.role,
            Role::Button | Role::TextInput | Role::MultilineTextInput
        )
    }
}

/// What the host's hook is given: the pieces in reading order.
pub(crate) type PlacedFn = Rc<dyn Fn(&[PanelPiece], &mut Window, &mut App)>;

/// The panel's record: the pieces seen while the panel prepaints, the list last handed out, and the transcript's
/// visible bounds then.
#[derive(Default)]
pub(crate) struct Placement {
    seen: Vec<PanelPiece>,
    last: Vec<PanelPiece>,
    viewport: Option<Bounds<Pixels>>,
}

/// Shared by the panel and the probes it draws.
pub(crate) type Shared = Rc<RefCell<Placement>>;

/// A piece waiting for its frame.
pub(crate) struct Piece {
    pub id: SharedString,
    pub role: Role,
    pub name: SharedString,
    pub value: SharedString,
    pub scrolls: bool,
}

/// An invisible child filling its parent (which must be positioned): records `piece` at the parent's frame. Draws
/// nothing and takes no touch.
pub(crate) fn probe(sink: &Shared, piece: Piece) -> AnyElement {
    let sink = sink.clone();
    canvas(
        move |bounds, _, _| {
            sink.borrow_mut().seen.push(PanelPiece {
                id: piece.id.clone(),
                role: piece.role,
                name: piece.name.clone(),
                value: piece.value.clone(),
                bounds,
                scrolls: piece.scrolls,
            });
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// `element` with `probe` over it, laid out as `element` alone would be in a flex column: the wrapper stretches as
/// the element did, and the probe is out of the flow.
pub(crate) fn over(element: impl IntoElement, probe: Option<AnyElement>) -> AnyElement {
    match probe {
        Some(probe) => div()
            .relative()
            .flex()
            .flex_col()
            .child(element)
            .child(probe)
            .into_any_element(),
        None => element.into_any_element(),
    }
}

/// The panel's last child: the frame's pieces become the list, and the host hears of it when it changed.
pub(crate) fn flush(sink: &Shared, scroll: &ScrollHandle, hook: PlacedFn) -> AnyElement {
    let sink = sink.clone();
    let scroll = scroll.clone();
    canvas(
        move |_, window, cx| {
            let changed = {
                let mut placement = sink.borrow_mut();
                let seen = std::mem::take(&mut placement.seen);
                let viewport = Some(scroll.bounds()).filter(|b| !b.is_empty());
                if seen == placement.last && viewport == placement.viewport {
                    None
                } else {
                    placement.last = seen;
                    placement.viewport = viewport;
                    Some(placement.last.clone())
                }
            };
            if let Some(list) = changed {
                hook(&list, window, cx);
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_0()
    .into_any_element()
}

impl Placement {
    pub(crate) fn last(&self) -> &[PanelPiece] {
        &self.last
    }

    pub(crate) fn viewport(&self) -> Option<Bounds<Pixels>> {
        self.viewport
    }
}

/// How far the transcript must scroll (points, positive down the content) to bring `piece` into `viewport`: none when
/// it is in sight. A piece taller than the viewport is brought to the viewport's top.
pub fn reveal_by(piece: Bounds<Pixels>, viewport: Bounds<Pixels>) -> Option<f32> {
    let (top, bottom) = (f32::from(piece.top()), f32::from(piece.bottom()));
    let (v_top, v_bottom) = (f32::from(viewport.top()), f32::from(viewport.bottom()));
    if top < v_top {
        Some(top - v_top)
    } else if bottom > v_bottom {
        Some((bottom - v_bottom).min(top - v_top))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size};

    use super::*;

    fn rect(top: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.0), px(top)), size(px(100.0), px(height)))
    }

    #[test]
    fn a_piece_in_sight_needs_no_scroll_and_one_out_of_sight_comes_to_the_near_edge() {
        let viewport = rect(100.0, 400.0);
        assert_eq!(reveal_by(rect(150.0, 50.0), viewport), None);
        assert_eq!(reveal_by(rect(40.0, 50.0), viewport), Some(-60.0));
        assert_eq!(reveal_by(rect(520.0, 50.0), viewport), Some(70.0));
        // Taller than the viewport: its top at the viewport's top.
        assert_eq!(reveal_by(rect(600.0, 900.0), viewport), Some(500.0));
    }
}
