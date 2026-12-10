//! The hover bend's follower: a ring that bends toward the pointer like a membrane while no voice moves it. After
//! voice-ring's hover bend (Libraries.dev, packages/voice-ring/src/VoiceOrb.tsx's `bend` and engine/bend.ts; MIT,
//! Copyright (c) 2026 Jakub Antalik; the notice is `LICENSE-voice-ring`): the bend eases in as the pointer nears the
//! rim and out as it leaves (0.14 s), toward a pointer position that is eased too (0.05 s, and taken at once on a fresh
//! approach); only while the face waits or thinks; never under Reduce Motion.
//!
//! A host hands the face the pointer ([`crate::OrbFace::set_pointer`]) in the stage's own units (`orb_uv`'s: the
//! centre 0, the stage's inscribed circle 1, y up), or `None` when it is off the face. The face pins [`X`], [`Y`] and
//! [`AMOUNT`] into a style that declares them; the style draws `vulpine_gpui_motion::pointer::membrane`'s warp. The amount
//! comes home to exact 0, and a pointer held still settles, so a resting face asks for no frame.

use vulpine_gpui_motion::pointer::reach;

use crate::OrbStyle;

/// The params a style declares to be bent: the eased pointer and how much it bends the ring (0 none).
pub const X: &str = "pointer_x";
pub const Y: &str = "pointer_y";
pub const AMOUNT: &str = "pointer_amount";

/// The bend's strength when it is simply on (upstream's `HOVER_BEND`).
pub const STRENGTH: f32 = 0.55;
/// How fast the bend eases in and out, and the pointer is followed, seconds.
const EASE: f64 = 0.14;
const FOLLOW: f64 = 0.05;
/// Under this the bend is none (upstream draws no bend under 0.002).
const REST: f32 = 0.002;

/// The follower (see the module docs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hover {
    pointer: Option<[f32; 2]>,
    /// The clock it was last stepped at.
    clock: Option<f64>,
    bend: f32,
    at: [f32; 2],
    settled: bool,
}

impl Hover {
    /// Where the pointer is now, in the stage's units, or `None` off the face.
    pub fn point(&mut self, pointer: Option<[f32; 2]>) {
        self.pointer = pointer.filter(|p| p[0].is_finite() && p[1].is_finite());
    }

    /// Advances the bend by `dt` seconds for a ring of rest `radius` (stage units): `quiet` while no voice moves the
    /// face (waiting, thinking), `reduced` under Reduce Motion (no bend at once).
    pub fn step(&mut self, dt: f64, radius: f32, quiet: bool, reduced: bool) {
        let before = (self.bend, self.at);
        // a fresh approach (no bend yet) starts where the pointer is, not where the last one left
        let fresh = self.bend < 0.01;
        let near = match self.pointer {
            Some(p) if quiet && !reduced => reach(p[0].hypot(p[1]) - radius, radius),
            _ => 0.0,
        };
        let k = (1.0 - (-dt.max(0.0) / EASE).exp()) as f32;
        self.bend = if reduced {
            0.0
        } else {
            self.bend + (near - self.bend) * k
        };
        if (self.bend - near).abs() < 1e-4 || (near == 0.0 && self.bend < REST) {
            self.bend = near;
        }
        // a pointer that bends nothing (out of reach with no bend left, or under Reduce Motion) is not followed, so it
        // asks no frame; a fresh approach snaps to it anyway
        let bends = near > 0.0 || self.bend > 0.0;
        if let Some(p) = self.pointer.filter(|_| !reduced && bends) {
            let follow = if fresh {
                1.0
            } else {
                (1.0 - (-dt.max(0.0) / FOLLOW).exp()) as f32
            };
            for (a, b) in self.at.iter_mut().zip(p) {
                *a += (b - *a) * follow;
                if (*a - b).abs() < 1e-4 {
                    *a = b;
                }
            }
        }
        self.settled = (self.bend, self.at) == before;
    }

    /// Whether the last step changed nothing.
    pub fn at_rest(&self) -> bool {
        self.settled
    }

    /// The bend to draw: the eased pointer and its amount (0 under the rest threshold).
    pub fn pins(&self) -> [(&'static str, f32); 3] {
        let amount = if self.bend < REST {
            0.0
        } else {
            self.bend * STRENGTH
        };
        [(X, self.at[0]), (Y, self.at[1]), (AMOUNT, amount)]
    }
}

/// Steps `hover` to `now` (seconds) for `style` and pins its bend into `pins` when the style declares it; whether it is at rest.
pub(crate) fn pin(
    hover: &mut Hover,
    style: &OrbStyle,
    pins: &mut std::collections::BTreeMap<String, f32>,
    now: f64,
    quiet: bool,
    reduced: bool,
) -> bool {
    if !declared(style) {
        return true;
    }
    let dt = hover
        .clock
        .map_or(1.0 / 60.0, |t| (now - t).clamp(0.0, 0.05));
    hover.clock = Some(now);
    hover.step(dt, radius(style), quiet, reduced);
    for (key, value) in hover.pins() {
        match pins.get_mut(key) {
            Some(pin) => *pin = value,
            None => {
                pins.insert(key.to_string(), value);
            }
        }
    }
    hover.at_rest()
}

/// Whether `style` declares the bend.
pub fn declared(style: &OrbStyle) -> bool {
    style.param_index(AMOUNT).is_some()
}

/// The ring's rest radius a style bends about (its `radius` param, else the stage's 0.6).
pub fn radius(style: &OrbStyle) -> f32 {
    style
        .param_index("radius")
        .map_or(0.6, |i| style.params[i].default)
}

#[cfg(test)]
#[path = "hover_tests.rs"]
mod tests;
