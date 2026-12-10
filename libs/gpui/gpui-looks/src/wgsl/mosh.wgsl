// The datamosh hand-over (crate::mosh's rules; passes::mosh draws it). Two entry points: fs_me (one fragment per block:
// block matching of the incoming frame against the outgoing one, held still) and fs_decode (the held accumulator
// dragged along each block's motion, a healed block the clean incoming frame; two targets: the accumulator's next frame
// and the drawable). fs_me is ported from vfx-js's datamosh FRAG_ME (MIT, Copyright (c) 2020-present The VFX-JS
// developers; the notice is LICENSE-vfx-js beside this crate); the heal latch, the drift and fs_decode are this crate's
// own; the hash is lowbias32 (public domain), as crate::mosh::block_hash runs it.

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

// a: width, height (px), block (px), search (steps)
// b: step (px), the share healed now (Mosh::heal_at), the poor-match threshold, progress
// c: 1 once every block heals (progress >= HEAL_ALL), the length bias, the drift's step (px, whole), unused
struct U {
    a: vec4f,
    b: vec4f,
    c: vec4f,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var cur: texture_2d<f32>;
// fs_me: the outgoing frame; fs_decode: the accumulator (the outgoing frame on the first frame).
@group(0) @binding(2) var other: texture_2d<f32>;
// fs_me: last frame's motion (its w the heal latch); fs_decode: this frame's.
@group(0) @binding(3) var motion: texture_2d<f32>;

// crate::mosh::FloatImage::at: a pixel, clamped to the edges.
fn load_cur(p: vec2i) -> vec4f {
    let size = vec2i(u.a.xy);
    return textureLoad(cur, clamp(p, vec2i(0), size - 1), 0);
}

fn load_other(p: vec2i) -> vec4f {
    let size = vec2i(u.a.xy);
    return textureLoad(other, clamp(p, vec2i(0), size - 1), 0);
}

// crate::mosh::block_hash.
fn block_hash(b: vec2u) -> f32 {
    var x = (b.x * 0x9e3779b1u) ^ (b.y * 0x85ebca77u);
    x = x ^ (x >> 16u);
    x = x * 0x7feb352du;
    x = x ^ (x >> 15u);
    x = x * 0x846ca68bu;
    x = x ^ (x >> 16u);
    return f32(x >> 8u) / 16777216.0;
}

// crate::mosh::drift_direction over crate::mosh::DRIFT_DIRECTIONS.
fn drift_direction(b: vec2u) -> vec2i {
    var dirs = array<vec2i, 8>(
        vec2i(1, 0),
        vec2i(1, 1),
        vec2i(0, 1),
        vec2i(-1, 1),
        vec2i(-1, 0),
        vec2i(-1, -1),
        vec2i(0, -1),
        vec2i(1, -1),
    );
    let h = block_hash(vec2u(b.x / 4u + 1013u, b.y / 4u + 7919u));
    return dirs[min(u32(h * 8.0), 7u)];
}

// crate::mosh::Twin::estimate: rg the motion (px), b the mean difference per channel, a the heal latch (1: this block
// has healed, on this frame or an earlier one; crate::mosh::Twin::decode).
@fragment
fn fs_me(i: FullOut) -> @location(0) vec4f {
    let block = vec2i(i.pos.xy);
    let bs = u.a.z;
    let base = vec2f(block) * bs;
    var taps: array<vec2i, 9>;
    var cs: array<vec3f, 9>;
    for (var ti = 0; ti < 3; ti++) {
        for (var tj = 0; tj < 3; tj++) {
            let k = ti * 3 + tj;
            let off = vec2f(f32(1 + 2 * ti), f32(1 + 2 * tj)) / 6.0 * bs;
            taps[k] = vec2i(base + off);
            cs[k] = load_cur(taps[k]).rgb;
        }
    }
    let s = i32(u.a.w);
    let step = i32(u.b.x);
    var best = 3.0e38;
    var best_raw = 0.0;
    var mv = vec2i(0);
    for (var cy = -s; cy <= s; cy++) {
        for (var cx = -s; cx <= s; cx++) {
            let d = vec2i(cx, cy) * step;
            var raw = 0.0;
            for (var k = 0; k < 9; k++) {
                raw += dot(abs(cs[k] - load_other(taps[k] + d).rgb), vec3f(1.0));
            }
            let biased = raw + length(vec2f(d)) * u.c.y;
            if (biased < best) {
                best = biased;
                best_raw = raw;
                mv = d;
            }
        }
    }
    let err = best_raw / 27.0;
    let was = textureLoad(motion, block, 0).w > 0.5;
    let healed = was || u.c.x > 0.5 || block_hash(vec2u(block)) < u.b.y || (u.b.w >= 0.5 && err > u.b.z);
    return vec4f(vec2f(mv), err, select(0.0, 1.0, healed));
}

struct Out {
    @location(0) next: vec4f,
    @location(1) shown: vec4f,
};

// crate::mosh::Twin::decode, one pixel.
@fragment
fn fs_decode(i: FullOut) -> Out {
    let p = vec2i(i.pos.xy);
    let b = p / i32(u.a.z);
    let m = textureLoad(motion, b, 0);
    var v: vec4f;
    if (m.w > 0.5) {
        v = load_cur(p);
    } else {
        let drift = drift_direction(vec2u(b)) * i32(u.c.z);
        v = load_other(p + vec2i(m.xy) + drift);
    }
    var o: Out;
    o.next = v;
    o.shown = v;
    return o;
}
