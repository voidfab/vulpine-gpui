// The skin field (split out of aura.wgsl, so Meridian bends on the same text): one smooth deformation over the unit
// sphere, broad lobes plus a finer ripple, its sphere mean taken out in closed form, so every line that samples it
// bends together like a surface and a bulge never grows the figure. After voice-ring's skinField (Libraries.dev,
// packages/voice-ring/src/engine/core.ts; MIT, Copyright (c) 2026 Jakub Antalik; the notice is
// libs/gpui/gpui-orb-styles/LICENSE-voice-ring). vulpine_gpui_motion::skin carries the same text in Rust.
//
// au_skin(lobe, fine, t, radius) gives the skin at a clock (its strengths, wave scale, four phases and exact sphere
// mean); au_field(skin, at) the radial push at a point on (or near) the unit sphere.

// |k| of the skin's four plane waves (core.ts's K_LOBE_1, K_LOBE_2, K_FINE_DIFF, K_FINE_SUM).
const AU_K1: f32 = 2.4698178;
const AU_K2: f32 = 2.5495098;
const AU_KD: f32 = 5.0259327;
const AU_KS: f32 = 8.6683332;
fn au_sinc(a: f32) -> f32 {
    if a < 1e-4 {
        return 1.0;
    }
    return sin(a) / a;
}

// The skin at a clock: its strengths, its wave scale, its four phases and its exact sphere mean.
struct AuSkin {
    lobe: f32,
    fine: f32,
    k: f32,
    mean: f32,
    p: vec4f,
};

fn au_skin(lobe: f32, fine: f32, t: f32, radius: f32) -> AuSkin {
    let k = 1.0 / max(0.05, radius);
    let p = vec4f(0.9 * t, -0.7 * t + 1.3, 2.1 * t, -1.6 * t);
    let mean = lobe * (0.55 * sin(p.x) * au_sinc(AU_K1 * k) + 0.45 * sin(p.y) * au_sinc(AU_K2 * k))
        + fine * 0.5 * (cos(p.z - p.w) * au_sinc(AU_KD * k) - cos(p.z + p.w) * au_sinc(AU_KS * k));
    return AuSkin(lobe, fine, k, mean, p);
}

fn au_field(s: AuSkin, at: vec3f) -> f32 {
    let q = at * s.k;
    return s.lobe * (0.55 * sin(2.1 * q.x + 1.3 * q.y + s.p.x) + 0.45 * sin(1.7 * q.z - 1.9 * q.y + s.p.y))
        + s.fine * sin(4.3 * q.x - 3.1 * q.z + s.p.z) * sin(3.7 * q.y + 2.9 * q.x + s.p.w)
        - s.mean;
}
