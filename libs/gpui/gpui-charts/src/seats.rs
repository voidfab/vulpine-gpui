//! Seats: where each keyed element was last drawn, recorded in paint, so a flight or a glide can start exactly over the
//! element's last place and land exactly on its next one. After fibo's `Seats` (the sidebar's squares and lines
//! recorded by a canvas at prepaint; MIT, see `vulpine_gpui_motion::flight`), keyed by any string a host chooses. A
//! seat draws nothing; it costs one map write a frame for each element that wears one.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{canvas, Bounds, IntoElement, Pixels, Styled};

/// A box in window points, as `vulpine_gpui_motion::flight::Rect` reads it.
pub fn rect_of(bounds: Bounds<Pixels>) -> vulpine_gpui_motion::flight::Rect {
    vulpine_gpui_motion::flight::Rect::new(
        f64::from(f32::from(bounds.origin.x)),
        f64::from(f32::from(bounds.origin.y)),
        f64::from(f32::from(bounds.size.width)),
        f64::from(f32::from(bounds.size.height)),
    )
}

/// The registry: a key's last drawn box, and the frame it was drawn in. Clones share one map.
#[derive(Clone, Default)]
pub struct Seats {
    drawn: Rc<RefCell<HashMap<String, (vulpine_gpui_motion::flight::Rect, u64)>>>,
    frame: Rc<Cell<u64>>,
}

impl Seats {
    pub fn new() -> Seats {
        Seats::default()
    }

    /// Where `key` was last drawn.
    pub fn get(&self, key: &str) -> Option<vulpine_gpui_motion::flight::Rect> {
        self.drawn.borrow().get(key).map(|(r, _)| *r)
    }

    /// Where `key` was drawn in a frame after `frame` (a place measured since a move), if it was.
    pub fn get_since(&self, key: &str, frame: u64) -> Option<vulpine_gpui_motion::flight::Rect> {
        self.drawn
            .borrow()
            .get(key)
            .filter(|(_, at)| *at > frame)
            .map(|(r, _)| *r)
    }

    /// The frame the host draws now; [`Seats::tick`] starts the next (once per draw, before the seats).
    pub fn frame(&self) -> u64 {
        self.frame.get()
    }

    pub fn tick(&self) {
        self.frame.set(self.frame.get() + 1);
    }

    /// Every seat, as a copy (taken before a reorder, so the glides start from the boxes drawn before it).
    pub fn snapshot(&self) -> HashMap<String, vulpine_gpui_motion::flight::Rect> {
        self.drawn
            .borrow()
            .iter()
            .map(|(k, (r, _))| (k.clone(), *r))
            .collect()
    }

    /// Records `key`'s box in this frame (a host that measures by itself; a test).
    pub fn set(&self, key: impl Into<String>, rect: vulpine_gpui_motion::flight::Rect) {
        self.drawn
            .borrow_mut()
            .insert(key.into(), (rect, self.frame.get()));
    }

    /// Forgets `key` (an element no longer drawn).
    pub fn forget(&self, key: &str) {
        self.drawn.borrow_mut().remove(key);
    }

    /// An element over its parent's whole box that draws nothing and records the box under `key`. `less` is an offset
    /// the parent is drawn at this frame (a glide's, an entrance's rise), taken off so the seat is the parent's place in
    /// the layout, not where it is drawn while it moves.
    pub fn seat(&self, key: impl Into<String>, less: (f64, f64)) -> impl IntoElement {
        let (drawn, frame) = (self.drawn.clone(), self.frame.clone());
        let key = key.into();
        canvas(
            move |bounds, _, _| {
                let mut r = rect_of(bounds);
                r.x -= less.0;
                r.y -= less.1;
                drawn.borrow_mut().insert(key, (r, frame.get()));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}
