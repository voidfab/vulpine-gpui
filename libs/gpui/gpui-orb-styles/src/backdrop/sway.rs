//! The window-sway spring, ported from design-language (uthree/design-language 0.4.0, src/ambient/sim.rs; Apache-2.0,
//! the notice is `libs/gpui/gpui-orb-styles/LICENSE-design-language`).
//!
//! The scene hangs on a spring from where it belongs: moving or resizing the window leaves it behind for a moment and
//! it swings back, which each backdrop reads as parallax, nearer layers swinging further. A move is let out over a few
//! frames rather than all at once: during a drag macOS reports the window's place in uneven steps, and taking each step
//! whole made the scene jump with it. Changed from upstream: only the window's half is kept (the pointer's easing,
//! speed and ripples are left out, since a backdrop behind the orb takes no pointer), and the clock is the host's
//! seconds rather than an `Instant`.
//!
//! Distances are logical points, y down; rates are per second.

/// How stiffly the scene is pulled back after the window moves.
const SPRING: f32 = 18.0;
/// How quickly its swing dies away.
const DAMPING: f32 = 4.2;
/// How much of a move of the window the scene is left behind by.
const LAG: f32 = 0.6;
/// How quickly a move of the window is let out into the swing, per second.
const CATCH: f32 = 14.0;
/// The furthest the scene is let swing, in units of the frame's shorter side.
const LIMIT: f32 = 0.2;
/// The longest step simulated at once; a longer gap between frames is split.
const SUBSTEP: f32 = 1.0 / 120.0;
/// The longest gap between two steps taken as elapsed time (a window that slept does not swing for its nap).
const MAX_DT: f32 = 0.1;

/// The scene's swing behind the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sway {
    sway: [f32; 2],
    swing: [f32; 2],
    /// What the window's moves have yet to leave behind.
    pending: [f32; 2],
    origin: Option<[f32; 2]>,
    size: Option<[f32; 2]>,
}

impl Sway {
    /// One step of `dt` seconds with the window at `origin` (its place on the screen, logical points, y down) and
    /// the frame `size` (logical points).
    pub fn step(&mut self, dt: f32, origin: [f32; 2], size: [f32; 2]) {
        let dt = dt.clamp(0.0, MAX_DT);
        let unit = size[0].min(size[1]).max(1.0);
        // A moved window leaves the scene behind; a resized one leaves it off centre.
        if let Some(was) = self.origin.replace(origin) {
            self.pending = sub(self.pending, scale(sub(origin, was), LAG));
        }
        if let Some(was) = self.size.replace(size) {
            self.pending = sub(self.pending, scale(sub(size, was), 0.5 * LAG));
        }
        if dt > 0.0 {
            let steps = (dt / SUBSTEP).ceil().max(1.0);
            let h = dt / steps;
            let taken = 1.0 - (-CATCH * h).exp();
            for _ in 0..steps as usize {
                let step = scale(self.pending, taken);
                self.pending = sub(self.pending, step);
                self.sway = add(self.sway, step);
                let acceleration = sub(scale(self.sway, -SPRING), scale(self.swing, DAMPING));
                self.swing = add(self.swing, scale(acceleration, h));
                self.sway = add(self.sway, scale(self.swing, h));
            }
        }
        let stray = length(self.sway);
        if stray > LIMIT * unit {
            self.sway = scale(self.sway, LIMIT * unit / stray);
        }
        if length(self.sway) < 0.2 && length(self.swing) < 0.5 && length(self.pending) < 0.2 {
            self.sway = [0.0, 0.0];
            self.swing = [0.0, 0.0];
            self.pending = [0.0, 0.0];
        }
    }

    /// Whether the scene is still swinging (or has a move yet to let out).
    pub fn moving(&self) -> bool {
        self.sway != [0.0, 0.0] || self.swing != [0.0, 0.0] || self.pending != [0.0, 0.0]
    }

    /// The swing in the shaders' units (the frame's shorter side), for a frame of `size` logical points.
    pub fn offset(&self, size: [f32; 2]) -> [f32; 2] {
        scale(self.sway, 1.0 / size[0].min(size[1]).max(1.0))
    }

    /// Forgets the window's place, so the next step starts from where the window is (a window shown again, a new
    /// backdrop), and lets any swing go at once.
    pub fn reset(&mut self) {
        *self = Sway::default();
    }
}

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn scale(a: [f32; 2], factor: f32) -> [f32; 2] {
    [a[0] * factor, a[1] * factor]
}

fn length(a: [f32; 2]) -> f32 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}
