// passes::glow: the accumulate target resolved onto the drawable, one full-screen triangle. Assembled after
// glow_fn.wgsl (`crate::wgsl::GLOW`). Mode 0 clips each channel at 1 (what an 8-bit target holds after the same One/One
// sum: today's look); mode 1 is the hue-preserving resolve.

struct FullOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(p.x, 1.0 - p.y);
    return o;
}

struct GlowU {
    // x: the resolve (0 clip, 1 glow), y: the exposure k, z: the desaturation share d, w: unused.
    p: vec4f,
};
@group(0) @binding(0) var<uniform> u: GlowU;
@group(0) @binding(1) var accum: texture_2d<f32>;

@fragment
fn fs_resolve(i: FullOut) -> @location(0) vec4f {
    let e = textureLoad(accum, vec2<i32>(i.pos.xy), 0);
    if (u.p.x < 0.5) {
        return clamp(e, vec4f(0.0), vec4f(1.0));
    }
    return glow_resolve(e, u.p.y, u.p.z);
}
