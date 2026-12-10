// A baked lens flare on the GPU (passes::flare::pass draws it). Two baked sprites (linear light, half floats)
// cross-faded, the light's own glare (a hot core, a halo, the iris's streaks) where its source is, an optional dark
// ground, through one tone curve. Drawn One/One: a flare is light added to what the target holds.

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

struct U {
    // xy: the sprite square's center, target pixels; z: half its side; w: the newest sprite's share (0: the older one)
    rect: vec4f,
    // xy: the source, target pixels; z: the glare's strength (0: none); w: the ghosts' exposure
    source: vec4f,
    // rgb: the light's color; a: how many streaks the iris throws
    tint: vec4f,
    // xy: the target's size, pixels; z: pixels a point; w: 1 when the ground is drawn
    size: vec4f,
    // rgb: the ground at the top and at the bottom; top.a: the ghosts' saturation (1: as baked); bottom.a: the ghosts'
    // black point (the exposed level taken off, so the wide veil a lens also throws is cut)
    top: vec4f,
    bottom: vec4f,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var older: texture_2d<f32>;
@group(0) @binding(2) var newer: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

// The light itself `d` points from its source: a hot core, a halo that falls as a lens's veil does, and `n` streaks.
fn glare(d: vec2f, n: f32) -> f32 {
    let r = length(d);
    let core = 7.0 * exp(-r * r / 60.0);
    let halo = 0.7 / (1.0 + pow(r / 18.0, 2.4));
    let veil = 0.006 * exp(-r / 160.0);
    // at the source itself the angle is anyone's: a nudge keeps atan2 off (0, 0), where it has no answer
    let a = atan2(d.y, d.x + 1e-4);
    // two sets of streaks: the iris's long ones, and a short fainter set between them
    let long_ones = pow(abs(cos(a * n * 0.5)), 700.0) * exp(-r / 130.0);
    let short_ones = pow(abs(sin(a * n * 0.5)), 900.0) * exp(-r / 55.0) * 0.5;
    let streaks = (long_ones + short_ones) * 0.6 / (1.0 + r * 0.03);
    return core + halo + veil + streaks;
}

@fragment
fn fs_flare(i: FullOut) -> @location(0) vec4f {
    let px = i.pos.xy;
    let uv = (px - u.rect.xy) / (2.0 * max(u.rect.z, 1.0)) + vec2f(0.5);
    let a = textureSampleLevel(older, samp, uv, 0.0).rgb;
    let b = textureSampleLevel(newer, samp, uv, 0.0).rgb;
    let inside = step(0.0, uv.x) * step(uv.x, 1.0) * step(0.0, uv.y) * step(uv.y, 1.0);
    var light = max(mix(a, b, u.rect.w) * u.source.w - vec3f(u.bottom.a), vec3f(0.0)) * inside;
    // a coating's hue is faint in the bake: the grade widens it round the ghost's own brightness
    let gray = dot(light, vec3f(0.2126, 0.7152, 0.0722));
    light = max(mix(vec3f(gray), light, u.top.a), vec3f(0.0));
    if (u.source.z > 0.0) {
        light += vec3f(glare((px - u.source.xy) / max(u.size.z, 0.01), max(u.tint.a, 1.0)) * u.source.z);
    }
    light *= u.tint.rgb;
    // the tone curve the stills use (1 - e^-x), then the display's gamma
    var shown = pow(vec3f(1.0) - exp(-max(light, vec3f(0.0))), vec3f(1.0 / 2.2));
    var alpha = max(shown.r, max(shown.g, shown.b));
    if (u.size.w > 0.5) {
        let y = clamp(px.y / max(u.size.y, 1.0), 0.0, 1.0);
        let c = (px - 0.5 * u.size.xy) / max(u.size.x, 1.0);
        let vignette = 1.0 - 0.55 * smoothstep(0.25, 0.75, length(c));
        shown += mix(u.top.rgb, u.bottom.rgb, y) * vignette;
        alpha = 1.0;
    }
    return vec4f(min(shown, vec3f(1.0)), alpha);
}
