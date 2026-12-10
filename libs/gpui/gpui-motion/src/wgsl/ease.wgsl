// vulpine-gpui-motion's easing in WGSL (moved from vulpine-gpui-orb-styles' prelude.wgsl): binds nothing;
// a host puts it before its own shader (`vulpine_gpui_motion::wgsl::EASE`). `vulpine_gpui_motion::easing::smoothstep`
// is its CPU twin.
//
// `sstep` is smoothstep as its formula: Metal leaves the builtin smoothstep with reversed edges undefined, and the
// orb styles lean on them (`smoothstep(1.0, 1.0 - softness, x)`).
fn sstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
