//! The pointer membrane: a ring bulges toward the cursor like a membrane while its far side stays put. After
//! voice-ring's `bendFrame` (Libraries.dev, packages/voice-ring/src/engine/bend.ts; MIT, Copyright (c) 2026 Jakub
//! Antalik; the notice is `LICENSE-voice-ring` beside this crate).
//!
//! A pure warp of points already placed: every point near the pointer is drawn toward it, up to [`PULL`] of the way at
//! full amount, falling off as a gaussian [`WIDTH`] of the ring's radius wide. [`reach`] says how much a pointer bends
//! the ring by how far outside it the pointer is. A ring, a wireframe or a dent shares this seam:
//! `membrane(point, pointer, radius, amount)` is the offset to add to `point`. Nothing draws it yet: the Aura orb look
//! does not bend toward the cursor, because the orb's uniform block carries no pointer. Reduce Motion: a host passes
//! `amount` 0 (no bend), so nothing moves under the cursor.

/// The furthest a point is drawn toward the pointer, as a share of the way, at full amount.
pub const PULL: f32 = 0.9;
/// The gaussian's width, as a share of the ring's radius (a little narrower than the ring).
pub const WIDTH: f32 = 0.7;

/// The offset that bends `point` toward `pointer` (both in the same units as `radius`, the ring's rest radius), at
/// `amount` 0 (none) .. 1 (full); add it to the point.
pub fn membrane(point: [f32; 2], pointer: [f32; 2], radius: f32, amount: f32) -> [f32; 2] {
    let (dx, dy) = (pointer[0] - point[0], pointer[1] - point[1]);
    let s2 = (radius * WIDTH).powi(2).max(f32::MIN_POSITIVE);
    let w = PULL * amount.clamp(0.0, 1.0) * (-(dx * dx + dy * dy) / s2).exp();
    [dx * w, dy * w]
}

/// How much a pointer `rim` outside the ring (negative inside) bends it, 0..1: nothing beyond 0.8 radii out, all of
/// it from 0.2 radii out and inside, linear between.
pub fn reach(rim: f32, radius: f32) -> f32 {
    let r = radius.max(f32::MIN_POSITIVE);
    ((0.8 * r - rim) / (0.6 * r)).clamp(0.0, 1.0)
}

#[cfg(test)]
#[path = "pointer_tests.rs"]
mod tests;
