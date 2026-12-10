//! The skin field: one smooth deformation over the unit sphere, broad lobes plus a finer ripple, so every line that
//! samples it bends together like a surface instead of wobbling on its own. After voice-ring's `skinField`
//! (Libraries.dev, packages/voice-ring/src/engine/core.ts; MIT, Copyright (c) 2026 Jakub Antalik; the notice is
//! `LICENSE-voice-ring` beside this crate).
//!
//! The field's average over the sphere is taken out exactly, so a bulge changes a figure's shape and never its size:
//! a plane wave `sin(q·r + p)` averages `sin(p)·sinc|q|` over the unit sphere, so the correction is closed form and
//! free. `radius` sets the size of the bulges (above 1 fewer, broader ones; below 1 more, tighter ones) and never how
//! far they push. Pure: no clock of its own, no allocation; `vulpine-gpui-orb-styles`' Aura carries the same field in WGSL
//! (its sinc cut at 1e-4 instead of 1e-6, below every argument the field reaches).

/// The two lobes' wave vectors and the ripple's two, each `[x, y, z]` (the field reads `k·r` with these).
pub const LOBE_1: [f32; 3] = [2.1, 1.3, 0.0];
pub const LOBE_2: [f32; 3] = [0.0, -1.9, 1.7];
pub const FINE_1: [f32; 3] = [4.3, 0.0, -3.1];
pub const FINE_2: [f32; 3] = [2.9, 3.7, 0.0];

fn sinc(a: f32) -> f32 {
    if a < 1e-6 {
        1.0
    } else {
        a.sin() / a
    }
}

fn norm(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The field's four phases at clock `t` (upstream's `p1`..`p4`): each wave drifts at its own rate, so the skin
/// never repeats in step.
pub fn phases(t: f32) -> [f32; 4] {
    [0.9 * t, -0.7 * t + 1.3, 2.1 * t, -1.6 * t]
}

/// The field's exact mean over the unit sphere for these strengths, clock and bulge size: what [`field`] subtracts.
pub fn sphere_mean(a_lobe: f32, a_fine: f32, t: f32, radius: f32) -> f32 {
    let k = 1.0 / radius.max(0.05);
    let [p1, p2, p3, p4] = phases(t);
    let diff = [
        FINE_1[0] - FINE_2[0],
        FINE_1[1] - FINE_2[1],
        FINE_1[2] - FINE_2[2],
    ];
    let sum = [
        FINE_1[0] + FINE_2[0],
        FINE_1[1] + FINE_2[1],
        FINE_1[2] + FINE_2[2],
    ];
    a_lobe * (0.55 * p1.sin() * sinc(norm(LOBE_1) * k) + 0.45 * p2.sin() * sinc(norm(LOBE_2) * k))
        + a_fine
            * 0.5
            * ((p3 - p4).cos() * sinc(norm(diff) * k) - (p3 + p4).cos() * sinc(norm(sum) * k))
}

/// The skin at clock `t`: `a_lobe` the broad lobes' strength, `a_fine` the ripple's, `radius` the bulges' size. The
/// answer takes a point on (or near) the unit sphere and gives the radial push there, its sphere mean exactly 0.
pub fn field(a_lobe: f32, a_fine: f32, t: f32, radius: f32) -> impl Fn([f32; 3]) -> f32 + Copy {
    let k = 1.0 / radius.max(0.05);
    let [p1, p2, p3, p4] = phases(t);
    let mean = sphere_mean(a_lobe, a_fine, t, radius);
    move |p: [f32; 3]| {
        let q = [p[0] * k, p[1] * k, p[2] * k];
        a_lobe * (0.55 * (dot(LOBE_1, q) + p1).sin() + 0.45 * (dot(LOBE_2, q) + p2).sin())
            + a_fine * (dot(FINE_1, q) + p3).sin() * (dot(FINE_2, q) + p4).sin()
            - mean
    }
}

#[cfg(test)]
#[path = "skin_tests.rs"]
mod tests;
