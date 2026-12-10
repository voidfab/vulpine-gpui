//! The transcript keeps what the reader is reading when older turns arrive above it, and when the look or the text size
//! changes. The idea is [mycode](https://github.com/MCapricorns/mycode)'s (Apache-2.0; its `scroll_hold.rs` and
//! `theme_scroll_y`), re-derived here from its description: no line of it is copied.
//!
//! GPUI lays the whole frame out before any element is prepainted, and a scrolling element reads its handle's offset
//! in its own prepaint, before its children's. So the correction is made by the content itself: a [`ContentProbe`]
//! wraps everything inside the scrolling element, and in its prepaint (the content's new height known, the offset
//! already clamped for this frame) it moves the handle's offset down by what grew above and prepaints its child at
//! that offset. The same frame that shows the older turns shows the reader's line where it was: no frame is drawn
//! with the transcript shoved, and nothing is asked for at rest (the probe acts only inside a frame that was already
//! being drawn).
//!
//! The pure rules ([`prepend_scroll_y`], [`theme_scroll_y`], [`at_tail`]) work in distances scrolled down from the
//! top (`y >= 0`); GPUI's offsets are the same distances negated.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    point, px, AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, ScrollHandle, Window,
};

/// Growth under half a point is layout noise, never a prepend.
pub const GROWTH_EPSILON: f32 = 0.5;

/// Where the reader was when older content was put above: how far down they had scrolled and how tall the content
/// was then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrependHold {
    pub offset_y: f32,
    pub height: f32,
}

/// Where the reader was when the look or the scale changed: pinned to the tail, or this far down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppearanceHold {
    pub pinned: bool,
    pub offset_y: f32,
}

/// The distance down that keeps the same content in view after the content above it grew from `prev_height` to
/// `height`; `None` when it grew by no more than [`GROWTH_EPSILON`] (nothing to correct).
pub fn prepend_scroll_y(prev_y: f32, prev_height: f32, height: f32) -> Option<f32> {
    let growth = height - prev_height;
    (growth > GROWTH_EPSILON).then_some(prev_y + growth)
}

/// Where a reader lands after the look or the scale changed: the new tail when they were pinned to it, else the same
/// distance down, within the new range `0..=max_after`.
pub fn theme_scroll_y(pinned: bool, prev: f32, max_after: f32) -> f32 {
    let max_after = max_after.max(0.0);
    if pinned {
        max_after
    } else {
        prev.clamp(0.0, max_after)
    }
}

/// Whether a reader `y` down a range of `max` is at the tail.
pub fn at_tail(y: f32, max: f32) -> bool {
    max - y <= GROWTH_EPSILON
}

/// A scrolling transcript's anchor: its handle, the content's height as last laid out, and a prepend waiting for the
/// next layout. Kept by the view that owns the handle (cloning shares it).
#[derive(Clone)]
pub struct ScrollAnchor {
    handle: ScrollHandle,
    height: Rc<Cell<Option<f32>>>,
    pending: Rc<Cell<Option<PrependHold>>>,
    /// A look or scale change waiting for the next layout.
    appearance: Rc<Cell<Option<AppearanceHold>>>,
    /// The tail was asked for since the last layout: a prepend in the same tick holds nothing (the new turn wins).
    tail: Rc<Cell<bool>>,
}

impl ScrollAnchor {
    pub fn new(handle: ScrollHandle) -> Self {
        ScrollAnchor {
            handle,
            height: Rc::new(Cell::new(None)),
            pending: Rc::new(Cell::new(None)),
            appearance: Rc::new(Cell::new(None)),
            tail: Rc::new(Cell::new(false)),
        }
    }

    pub fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    /// How far down the reader is now.
    pub fn offset_y(&self) -> f32 {
        -f32::from(self.handle.offset().y)
    }

    /// The content's height when it was last laid out (`None` before the first frame).
    pub fn height(&self) -> Option<f32> {
        self.height.get()
    }

    /// Content is about to go in above what is shown: the next layout keeps the reader's line where it is. Before the
    /// first frame there is nothing to keep, and nothing is held; nor when the tail was asked for since the last
    /// layout (a new turn in the same tick: the reader goes to it). Returns the hold.
    pub fn hold_prepend(&self) -> Option<PrependHold> {
        if self.tail.get() {
            return None;
        }
        let hold = self.height.get().map(|height| PrependHold {
            offset_y: self.offset_y(),
            height,
        });
        // A second prepend before the layout keeps the first's place: the reader has not moved since.
        if self.pending.get().is_none() {
            self.pending.set(hold);
        }
        hold
    }

    /// The look or the scale is about to change: the next layout puts the reader where [`theme_scroll_y`] says, the
    /// new tail for a reader pinned to it, else the same distance down within the new range (the same distance, not
    /// the same line: other text may sit under the eye after a size change).
    pub fn hold_appearance(&self) -> AppearanceHold {
        let max = f32::from(self.handle.max_offset().y);
        let y = self.offset_y();
        let hold = AppearanceHold {
            pinned: at_tail(y, max),
            offset_y: y,
        };
        if self.appearance.get().is_none() {
            self.appearance.set(Some(hold));
        }
        hold
    }

    /// The reader follows the tail again (a new turn): any held prepend or look change is let go.
    pub fn follow_tail(&self) {
        self.pending.set(None);
        self.appearance.set(None);
        self.tail.set(true);
        self.handle.scroll_to_bottom();
    }

    /// Wraps the transcript's content, inside the scrolling element.
    pub fn probe(&self, content: impl IntoElement) -> ContentProbe {
        ContentProbe {
            child: content.into_any_element(),
            anchor: self.clone(),
        }
    }
}

/// The transcript's content, measured as it is prepainted (see the module's doc).
pub struct ContentProbe {
    child: AnyElement,
    anchor: ScrollAnchor,
}

impl Element for ContentProbe {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let height = f32::from(bounds.size.height);
        let anchor = &self.anchor;
        anchor.height.set(Some(height));
        anchor.tail.set(false);
        // The scrolling element clamped this frame's offset to this frame's range before its children: the handle's
        // range is already the new one.
        let max = f32::from(anchor.handle.max_offset().y).max(0.0);
        let wanted = anchor
            .pending
            .take()
            .and_then(|hold| prepend_scroll_y(hold.offset_y, hold.height, height))
            .or_else(|| {
                anchor
                    .appearance
                    .take()
                    .map(|hold| theme_scroll_y(hold.pinned, hold.offset_y, max))
            });
        let now = anchor.offset_y();
        let shift = wanted.and_then(|wanted| {
            let to = wanted.clamp(0.0, max);
            ((to - now).abs() > f32::EPSILON).then_some((to, to - now))
        });
        match shift {
            Some((to, by)) => {
                let x = anchor.handle.offset().x;
                anchor.handle.set_offset(point(x, px(-to)));
                window.with_element_offset(point(px(0.0), px(-by)), |window| {
                    let _ = self.child.prepaint(window, cx);
                });
            }
            None => {
                let _ = self.child.prepaint(window, cx);
            }
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prepend_moves_the_reader_down_by_what_grew_above() {
        assert_eq!(prepend_scroll_y(120.0, 900.0, 1500.0), Some(720.0));
        assert_eq!(
            prepend_scroll_y(0.0, 900.0, 900.4),
            None,
            "under half a point is noise"
        );
        assert_eq!(
            prepend_scroll_y(40.0, 900.0, 800.0),
            None,
            "a shrink is not a prepend"
        );
    }

    #[test]
    fn theme_scroll_y_keeps_the_place_or_the_tail() {
        // Pinned to the tail: the new tail, however the range moved.
        assert_eq!(theme_scroll_y(true, 300.0, 520.0), 520.0);
        assert_eq!(theme_scroll_y(true, 300.0, 180.0), 180.0);
        // Not pinned: the same distance down, within the new range.
        assert_eq!(theme_scroll_y(false, 300.0, 520.0), 300.0);
        assert_eq!(theme_scroll_y(false, 300.0, 180.0), 180.0);
        assert_eq!(theme_scroll_y(false, -4.0, 180.0), 0.0);
        // A range that vanished (the content now fits): the top.
        assert_eq!(theme_scroll_y(true, 300.0, -10.0), 0.0);
        assert_eq!(theme_scroll_y(false, 300.0, 0.0), 0.0);
    }

    #[test]
    fn the_tail_is_within_half_a_point() {
        assert!(at_tail(499.6, 500.0));
        assert!(!at_tail(480.0, 500.0));
        assert!(at_tail(0.0, 0.0), "a transcript that fits is at its tail");
    }
}
