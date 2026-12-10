// The strand looks' header: the frame's numbers, the ear's signals and the brand's tokens.

struct U {
    res: vec2f,
    time: f32,
    // the entry, 0..1
    grow: f32,
    // the instances drawn and the segments a strand has
    count: f32,
    segs: f32,
    // the stroke scale: the drawable's height over 600
    px: f32,
    // the glow's pale share (1: the per-channel curve)
    glow_d: f32,
    // the rung's stroke width, length and light scales, and the tone's gain
    wscale: f32,
    lscale: f32,
    gain: f32,
    exposure: f32,
    // (seconds ago, strength) an onset, the newest first
    ons: array<vec4f, 4>,
    // (level, slow, loud, spring) a frame, the newest first
    hist: array<vec4f, 64>,
};
@group(0) @binding(0) var<uniform> u: U;

const TAU: f32 = 6.2831853;
const PI: f32 = 3.14159265;
const MOUTH: vec2f = vec2f(0.0, -0.62);
// the brand's tokens, linear light: lift, royal, cyan, ice, fox orange
const LIFT: vec3f = vec3f(0.0232, 0.1144, 0.6308);
const ROYAL: vec3f = vec3f(0.0033, 0.0497, 0.2961);
const CYAN: vec3f = vec3f(0.0212, 0.6172, 0.9734);
const ICE: vec3f = vec3f(0.6795, 0.8879, 0.9734);
const ORANGE: vec3f = vec3f(1.0, 0.1946, 0.0467);

// (level, slow, loud, spring) as heard delay seconds ago
fn heard(delay: f32) -> vec4f {
    let x = clamp(delay * 60.0, 0.0, 62.0);
    let i = u32(floor(x));
    return mix(u.hist[i], u.hist[i + 1u], fract(x));
}

// the unit frame to clip space: the head fills most of the height of a wide view, the width of a tall one
fn fit() -> f32 { return min(0.80, 0.80 * (u.res.x / u.res.y) / 1.02); }
fn to_clip(p: vec2f) -> vec2f {
    return vec2f(p.x * fit() * u.res.y / u.res.x, p.y * fit() + 0.03);
}
// the half-width of the stage in the unit frame
fn stage_half() -> f32 { return (u.res.x / u.res.y) / fit(); }
// the unit normal, in pixels, of the stroke from clip a to clip b
fn across(a: vec2f, b: vec2f) -> vec2f {
    let d = (b - a) * u.res;
    return normalize(vec2f(-d.y, d.x) + vec2f(1e-6, 0.0));
}
