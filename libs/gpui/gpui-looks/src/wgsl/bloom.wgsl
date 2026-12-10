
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
    knee: vec4f,   // threshold, knee width (threshold x softness), intensity, levels
    mode: vec4f,   // glow (0 off, 1 clamped, 2 past white, 3 split), split row, tent radius, unused
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var glow: texture_2d<f32>;

fn top(c: vec3f) -> f32 { return max(c.r, max(c.g, c.b)); }

// crate::passes::bloom::prefilter.
fn knee_curve(c: vec3f) -> vec3f {
    let b = top(c);
    let t = u.knee.x;
    let k = u.knee.y;
    var soft = clamp(b - t + k, 0.0, 2.0 * k);
    soft = soft * soft / (4.0 * k + 1e-5);
    return c * max(max(soft, b - t) / max(b, 1e-5), 0.0);
}

fn tap(uv: vec2f, d: vec2f, texel: vec2f) -> vec3f {
    return textureSampleLevel(src, smp, uv + d * texel, 0.0).rgb;
}

// The five boxes of the 13 taps, each weighted by 1 / (1 + its largest channel): a lone hot pixel cannot dominate.
fn box_weight(c: vec3f) -> f32 { return 1.0 / (1.0 + top(c)); }

@fragment
fn fs_prefilter(i: FullOut) -> @location(0) vec4f {
    let texel = 1.0 / vec2f(textureDimensions(src));
    let a = tap(i.uv, vec2f(-2.0, -2.0), texel);
    let b = tap(i.uv, vec2f(0.0, -2.0), texel);
    let c = tap(i.uv, vec2f(2.0, -2.0), texel);
    let d = tap(i.uv, vec2f(-2.0, 0.0), texel);
    let e = tap(i.uv, vec2f(0.0, 0.0), texel);
    let f = tap(i.uv, vec2f(2.0, 0.0), texel);
    let g = tap(i.uv, vec2f(-2.0, 2.0), texel);
    let h = tap(i.uv, vec2f(0.0, 2.0), texel);
    let k = tap(i.uv, vec2f(2.0, 2.0), texel);
    let j = tap(i.uv, vec2f(-1.0, -1.0), texel);
    let l = tap(i.uv, vec2f(1.0, -1.0), texel);
    let m = tap(i.uv, vec2f(-1.0, 1.0), texel);
    let n = tap(i.uv, vec2f(1.0, 1.0), texel);
    let inner = (j + l + m + n) * 0.25;
    let b0 = (a + b + d + e) * 0.25;
    let b1 = (b + c + e + f) * 0.25;
    let b2 = (d + e + g + h) * 0.25;
    let b3 = (e + f + h + k) * 0.25;
    let w_in = 0.5 * box_weight(inner);
    let w0 = 0.125 * box_weight(b0);
    let w1 = 0.125 * box_weight(b1);
    let w2 = 0.125 * box_weight(b2);
    let w3 = 0.125 * box_weight(b3);
    let sum = inner * w_in + b0 * w0 + b1 * w1 + b2 * w2 + b3 * w3;
    let avg = sum / (w_in + w0 + w1 + w2 + w3);
    return vec4f(knee_curve(avg), 1.0);
}

@fragment
fn fs_down(i: FullOut) -> @location(0) vec4f {
    let texel = 1.0 / vec2f(textureDimensions(src));
    let corners = tap(i.uv, vec2f(-2.0, -2.0), texel) + tap(i.uv, vec2f(2.0, -2.0), texel)
        + tap(i.uv, vec2f(-2.0, 2.0), texel) + tap(i.uv, vec2f(2.0, 2.0), texel);
    let edges = tap(i.uv, vec2f(0.0, -2.0), texel) + tap(i.uv, vec2f(-2.0, 0.0), texel)
        + tap(i.uv, vec2f(2.0, 0.0), texel) + tap(i.uv, vec2f(0.0, 2.0), texel);
    let inner = tap(i.uv, vec2f(-1.0, -1.0), texel) + tap(i.uv, vec2f(1.0, -1.0), texel)
        + tap(i.uv, vec2f(-1.0, 1.0), texel) + tap(i.uv, vec2f(1.0, 1.0), texel);
    let center = tap(i.uv, vec2f(0.0, 0.0), texel);
    return vec4f(center * 0.125 + corners * 0.03125 + edges * 0.0625 + inner * 0.125, 1.0);
}

// The smaller level read with a 3x3 tent, added (blend one + one) onto the larger one.
@fragment
fn fs_up(i: FullOut) -> @location(0) vec4f {
    let texel = u.mode.z / vec2f(textureDimensions(src));
    var s = tap(i.uv, vec2f(0.0, 0.0), texel) * 4.0;
    s += (tap(i.uv, vec2f(-1.0, 0.0), texel) + tap(i.uv, vec2f(1.0, 0.0), texel)
        + tap(i.uv, vec2f(0.0, -1.0), texel) + tap(i.uv, vec2f(0.0, 1.0), texel)) * 2.0;
    s += tap(i.uv, vec2f(-1.0, -1.0), texel) + tap(i.uv, vec2f(1.0, -1.0), texel)
        + tap(i.uv, vec2f(-1.0, 1.0), texel) + tap(i.uv, vec2f(1.0, 1.0), texel);
    return vec4f(s / 16.0, 0.0);
}

@fragment
fn fs_composite(i: FullOut) -> @location(0) vec4f {
    let s = textureLoad(src, vec2i(i.pos.xy), 0);
    let g = textureSampleLevel(glow, smp, i.uv, 0.0).rgb / max(u.knee.w, 1.0);
    let mode = u32(u.mode.x + 0.5);
    if (mode == 0u) { return s; }
    var rgb = s.rgb + u.knee.z * g;
    var clamped = mode == 1u;
    if (mode == 3u) { clamped = i.pos.y < u.mode.y; }
    if (clamped) { rgb = min(rgb, vec3f(1.0)); }
    let a = clamp(s.a + top(u.knee.z * g), 0.0, 1.0);
    return vec4f(rgb, a);
}
