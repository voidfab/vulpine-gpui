//! A 2D viewport over a world drawn in a box: pan, and a zoom that keeps the world point under the
//! cursor where it is, clamped to [`ZOOM_MIN`]..[`ZOOM_MAX`]; the wheel pans, Cmd+wheel (or Ctrl+wheel) and a pinch
//! zoom ([`Viewport::wheel`], [`Viewport::pinch`]). [`ring_layout`] places cards in rings round a hub, as many to a
//! ring as fit its circumference. After rama-rs's worktree map (MIT OR Apache-2.0, taken under MIT; Copyright (c)
//! 2026 gen-rs contributors; `LICENSE-rama-rs`): `zoom_by` and the ring fill (crates/app/src/map.rs:176-188,
//! map_view.rs:35-76, 335-348).
//!
//! Pure: points and boxes in, points out; a view wires its own `on_scroll_wheel` and `on_pinch` to these and draws its
//! cards at [`Viewport::to_screen`]. The world's origin sits at the box's center, moved by the pan. Nothing asks for a
//! frame: a view redraws when a wheel or a pinch moved it (0 frames at rest).

/// The closest the zoom goes out and the closest in.
pub const ZOOM_MIN: f32 = 0.25;
pub const ZOOM_MAX: f32 = 2.0;
/// The gap between two rings beyond a card's height, and between two cards on a ring beyond a card's width.
pub const RING_GAP: f32 = 70.0;
pub const CARD_GAP: f32 = 30.0;
/// How much wider than tall a ring is drawn (cards are wider than tall).
pub const RING_STRETCH: f32 = 1.25;
/// How far each ring turns past the one inside it, radians.
pub const RING_TURN: f32 = 0.3;

/// The box a viewport draws into, in window points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl ViewBox {
    /// The box's center.
    pub fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// Where the world is: its origin `pan` points from the box's center, drawn at `zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub pan: (f32, f32),
    pub zoom: f32,
}

impl Default for Viewport {
    fn default() -> Viewport {
        Viewport {
            pan: (0.0, 0.0),
            zoom: 1.0,
        }
    }
}

impl Viewport {
    /// A world point's place in the window.
    pub fn to_screen(&self, world: (f32, f32), frame: ViewBox) -> (f32, f32) {
        let (cx, cy) = frame.centre();
        (
            cx + self.pan.0 + world.0 * self.zoom,
            cy + self.pan.1 + world.1 * self.zoom,
        )
    }

    /// The world point at a window point.
    pub fn to_world(&self, screen: (f32, f32), frame: ViewBox) -> (f32, f32) {
        let (cx, cy) = frame.centre();
        (
            (screen.0 - cx - self.pan.0) / self.zoom,
            (screen.1 - cy - self.pan.1) / self.zoom,
        )
    }

    /// The world moved by (`dx`, `dy`) points.
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() && dy.is_finite() {
            self.pan = (self.pan.0 + dx, self.pan.1 + dy);
        }
    }

    /// Zooms by `factor` (clamped into the range) about `around` (window points; `None`: the box's center), the world
    /// point there staying there. A factor that is not a positive number changes nothing.
    pub fn zoom_by(&mut self, factor: f32, around: Option<(f32, f32)>, frame: ViewBox) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let z = (self.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        let (cx, cy) = frame.centre();
        let p = around.unwrap_or((cx, cy));
        // The cursor from the box's center, and the world point under it, which stays under it at the new zoom.
        let (px, py) = (p.0 - cx, p.1 - cy);
        let (wx, wy) = ((px - self.pan.0) / self.zoom, (py - self.pan.1) / self.zoom);
        self.pan = (px - wx * z, py - wy * z);
        self.zoom = z;
    }

    /// A wheel of `delta` points (x, y): it pans, or with `zoom_key` (Cmd or Ctrl) zooms by `1 + dy / 300` (at most
    /// halving or doubling) at the pointer `at`.
    pub fn wheel(&mut self, delta: (f32, f32), zoom_key: bool, at: (f32, f32), frame: ViewBox) {
        if zoom_key {
            self.zoom_by((1.0 + delta.1 / 300.0).clamp(0.5, 2.0), Some(at), frame);
        } else {
            self.pan_by(delta.0, delta.1);
        }
    }

    /// A pinch of `delta` (0.1 is 10% in) about `at`.
    pub fn pinch(&mut self, delta: f32, at: (f32, f32), frame: ViewBox) {
        self.zoom_by(1.0 + delta, Some(at), frame);
    }
}

/// How many `card`s (w, h) fit round a ring of radius `radius`, at least one.
pub fn ring_fit(radius: f32, card: (f32, f32)) -> usize {
    let fit = (std::f32::consts::TAU * radius / (card.0 + CARD_GAP)).floor();
    if fit.is_finite() && fit >= 1.0 {
        fit as usize
    } else {
        1
    }
}

/// `n` cards (w, h) placed round a hub at the origin: rings from radius `first` outward, each as full as it fits
/// ([`ring_fit`]), its first card straight up, each ring turned [`RING_TURN`] past the last; card centers in world
/// points.
pub fn ring_layout(n: usize, card: (f32, f32), first: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(n);
    let mut ring = 0usize;
    while out.len() < n {
        let r = first + ring as f32 * (card.1 + RING_GAP);
        let on_ring = ring_fit(r, card).min(n - out.len());
        for k in 0..on_ring {
            let a = -std::f32::consts::FRAC_PI_2
                + std::f32::consts::TAU * k as f32 / on_ring as f32
                + ring as f32 * RING_TURN;
            out.push((r * a.cos() * RING_STRETCH, r * a.sin()));
        }
        ring += 1;
    }
    out
}

#[cfg(test)]
#[path = "viewport_tests.rs"]
mod tests;
