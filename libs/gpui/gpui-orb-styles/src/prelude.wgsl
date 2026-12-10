// vulpine-gpui-orb-styles' prelude (looks): what every style's fragment is assembled after. The helpers
// are orbkit's `ORB_GLSL_HELPERS` (orbs/core/orbkit-core.tsx, MIT, Copyright (c) 2026 zzzzshawn; the notice is
// libs/gpui/gpui-orb-styles/LICENSE-orbkit) ported from GLSL ES 1.0 to WGSL, plus the two this port needs:
//
// - `gmod`, `gmod2`, `gmod3`: GLSL's `mod` floors, WGSL's `%` truncates;
// - `sstep`: smoothstep as its formula, because Metal leaves smoothstep with reversed edges undefined and the
//   shaders lean on it (`smoothstep(1.0, 1.0 - softness, x)`); vulpine-gpui-motion's ease.wgsl, put after this text;
// - `hash` and its family on an integer hash, in place of orbkit's sin hash; vulpine-gpui-motion's noise.wgsl, put
//   after this text.
//
// The uniform block is the two signals and the clocks (orbkit's uRes, uTime, uAnim, uInput, uOutput), then the
// style's params and colours by their place in its schema. `P_<key>()` and `C_<key>()` are generated after this text
// from the schema (orbkit generated `uniform float uP_<key>;` the same way). A style defines
// `fn orb(fc: vec2f) -> vec4f`, where `fc` is GLSL's `gl_FragCoord.xy` (pixel centres, origin at the bottom left),
// and returns the premultiplied pixel (orbkit's canvas blends ONE, ONE_MINUS_SRC_ALPHA over a cleared buffer, so its
// `gl_FragColor` is the pixel).

struct OrbUniforms {
    res: vec2f,
    time: f32,
    anim: f32,
    input_level: f32,
    output_level: f32,
    // 1 when the face is a still (Reduce Motion), else 0: a style may draw its still face from it.
    still: f32,
    small: f32,
    p: array<vec4f, 10>,
    c: array<vec4f, 8>,
};

@group(0) @binding(0) var<uniform> u: OrbUniforms;
// A 128-texel value-noise field any style may sample (`field_at`); the classic disc reads it.
@group(0) @binding(1) var orb_field: texture_2d<f32>;
@group(0) @binding(2) var orb_field_sampler: sampler;

struct OrbVOut {
    @builtin(position) pos: vec4f,
};

// One triangle over the whole target.
@vertex
fn vs(@builtin(vertex_index) i: u32) -> OrbVOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: OrbVOut;
    out.pos = vec4f(p, 0.0, 1.0);
    return out;
}

@fragment
fn fs(v: OrbVOut) -> @location(0) vec4f {
    let fc = vec2f(v.pos.x, u.res.y - v.pos.y);
    // Every style is clipped to the orb's stage, the frame's inscribed circle (the Glyph's `.orb-face-stage` is round).
    // The native window lies over the page unclipped, so a glow, an atmosphere or a cloud's wisp past the circle showed
    // outside the avatar; this holds every style to it, antialiased over a pixel.
    let clip = clamp((1.0 - length(orb_uv(fc))) * 0.5 * min(u.res.x, u.res.y) + 0.5, 0.0, 1.0);
    let pixel = orb(fc) * clip;
    if u.small > 0.5 {
        // The canvas is premultiplied: pivot contrast around half of alpha, preserving transparent pixels.
        let contrasted = max(vec3f(0.0), (pixel.rgb - vec3f(0.5 * pixel.a)) * 1.2 + vec3f(0.5 * pixel.a));
        return vec4f(contrasted, pixel.a);
    }
    return pixel;
}

// The noise hash (`pcg`, `hash`, `hash1`, `hash3`, `hash22` and their words) and `sstep` are vulpine-gpui-motion's WGSL
// (`vulpine_gpui_motion::wgsl::{NOISE, EASE}`), which `OrbStyle::wgsl` puts after this text: one integer hash for every
// library's shaders. `noise` and `fbm` below are the orbs' value noise on it.
fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2f(1.0, 0.0)), f.x),
        mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), f.x),
        f.y
    );
}

fn fbm(p_in: vec2f) -> f32 {
    var p = p_in;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < 5; i++) {
        v += a * noise(p);
        p = p * 2.03 + vec2f(11.7, 7.3);
        a *= 0.5;
    }
    return v;
}

fn orb_uv(fc: vec2f) -> vec2f {
    return (2.0 * fc - u.res) / min(u.res.x, u.res.y);
}

// GLSL ES 1.0 has no tanh(); orbkit ships this one, clamped against exp() overflow.
fn tanh3(x_in: vec3f) -> vec3f {
    let x = clamp(x_in, vec3f(-10.0), vec3f(10.0));
    let e = exp(2.0 * x);
    return (e - 1.0) / (e + 1.0);
}

fn gmod(x: f32, y: f32) -> f32 {
    return x - y * floor(x / y);
}

fn gmod2(x: vec2f, y: vec2f) -> vec2f {
    return x - y * floor(x / y);
}

fn gmod3(x: vec3f, y: vec3f) -> vec3f {
    return x - y * floor(x / y);
}

fn field_at(uv: vec2f) -> f32 {
    return textureSampleLevel(orb_field, orb_field_sampler, uv, 0.0).r;
}
