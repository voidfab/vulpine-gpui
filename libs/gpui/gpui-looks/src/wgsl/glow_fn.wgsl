// vulpine_gpui_looks::glow: the hue-preserving resolve of an additive sum. Ported from gpui-maps 0.8.0's arc glow
// composite (src/render/arc_glow.wgsl:31-43, Copyright (c) 2026 SWAT Mobility Pte. Ltd., MIT OR Apache-2.0, taken under
// MIT). The CPU twin is `crate::glow`.
//
// Strands summed One/One into a float target hold premultiplied light in rgb and coverage in a. The sum is scaled by
// t(m) / m, m its brightest channel and t(x) = 1 - exp(-k x): a lone faint strand comes out as k times itself (as it
// would blended "over"), a bundle brightens with its density and keeps its own hue however dense. A share d of the
// per-channel curve t(sum) is mixed in, so dense cores drift pale only where every channel is fed (white needs all
// three, which the strands' colours decide, not their density). Coverage takes t too, and rgb <= a keeps the result
// valid premultiplied "over". Binds nothing: any shader may put it before its own source.

fn glow_hue(sum: vec3f, k: f32, d: f32) -> vec3f {
    let s = max(sum, vec3f(0.0));
    let m = max(max(s.r, s.g), s.b);
    var hue = vec3f(0.0);
    if (m > 1e-6) {
        hue = s * ((1.0 - exp(-k * m)) / m);
    }
    let per_channel = vec3f(1.0) - exp(-k * s);
    return mix(hue, per_channel, clamp(d, 0.0, 1.0));
}

fn glow_resolve(e: vec4f, k: f32, d: f32) -> vec4f {
    let rgb = glow_hue(e.rgb, k, d);
    let a = 1.0 - exp(-k * max(e.a, 0.0));
    return vec4f(min(rgb, vec3f(a)), a);
}
