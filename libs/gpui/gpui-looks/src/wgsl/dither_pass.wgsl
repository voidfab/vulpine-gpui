
struct FullOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

struct U {
    head: vec4f,      // width, height, cell px, pattern (0 blue noise, k for Bayer 2^k)
    counts: vec4f,    // palette size, text rectangles, crisp text
    lab: array<vec4f, 16>,
    out: array<vec4f, 16>,
    text: array<vec4f, 8>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var noise: texture_2d<f32>;

// sRGB's transfer curve, extended by symmetry (crate::color::decode).
fn decode(x: f32) -> f32 {
    let a = abs(x);
    var v = a / 12.92;
    if (a > 0.04045) { v = pow((a + 0.055) / 1.055, 2.4); }
    return select(-v, v, x >= 0.0);
}

// Linear sRGB to OKLab (Ottosson; crate::color::linear_srgb_to_oklab).
fn oklab(enc: vec3f) -> vec3f {
    let c = vec3f(decode(enc.r), decode(enc.g), decode(enc.b));
    let l = 0.41222146 * c.r + 0.53633255 * c.g + 0.051445995 * c.b;
    let m = 0.2119035 * c.r + 0.6806995 * c.g + 0.10739696 * c.b;
    let s = 0.08830246 * c.r + 0.28171885 * c.g + 0.6299787 * c.b;
    let l_ = sign(l) * pow(abs(l), 1.0 / 3.0);
    let m_ = sign(m) * pow(abs(m), 1.0 / 3.0);
    let s_ = sign(s) * pow(abs(s), 1.0 / 3.0);
    return vec3f(
        0.21045426 * l_ + 0.7936178 * m_ - 0.004072047 * s_,
        1.9779985 * l_ - 2.4285922 * m_ + 0.4505937 * s_,
        0.025904037 * l_ + 0.78277177 * m_ - 0.80867577 * s_,
    );
}

fn threshold(cell: vec2u) -> f32 {
    let k = u32(u.head.w + 0.5);
    if (k == 0u) {
        return textureLoad(noise, vec2i(cell % vec2u(64u)), 0).r;
    }
    return (f32(bayer(cell.x, cell.y, k)) + 0.5) / f32(1u << (2u * k));
}

// The nearest entry (x) and the second nearest (y) (crate::dither::nearest_two).
fn nearest_two(c: vec3f) -> vec2u {
    var first = 0u;
    var second = 0u;
    var d1 = 1e30;
    var d2 = 1e30;
    let n = u32(u.counts.x + 0.5);
    for (var i = 0u; i < n; i++) {
        let e = u.lab[i].xyz - c;
        let d = dot(e, e);
        if (d < d1) {
            second = first;
            d2 = d1;
            first = i;
            d1 = d;
        } else if (d < d2) {
            second = i;
            d2 = d;
        }
    }
    if (d2 > 1e29) { second = first; }
    return vec2u(first, second);
}

// crate::dither::pick.
fn pick(c: vec3f, t: f32) -> u32 {
    let two = nearest_two(c);
    if (two.x == two.y) { return two.x; }
    let p = u.lab[two.x].xyz;
    let d = u.lab[two.y].xyz - p;
    let len2 = dot(d, d);
    if (len2 <= 1.2e-7) { return two.x; }
    let s = clamp(dot(c - p, d) / len2, 0.0, 1.0);
    return select(two.x, two.y, s > t);
}

// The source over the palette's ground (entry 0): the scene draws premultiplied.
fn over_ground(s: vec4f) -> vec3f {
    return s.rgb + (1.0 - s.a) * u.out[0].rgb;
}

@fragment
fn fs_dither(i: FullOut) -> @location(0) vec4f {
    let p = i.pos.xy;
    if (u.counts.z > 0.5) {
        let rects = u32(u.counts.y + 0.5);
        // Padded by a cell and a pixel, so no dithered cell outside a run averages the run's letters into dots.
        let pad = max(u.head.z, 1.0) + 1.0;
        for (var r = 0u; r < rects; r++) {
            let b = u.text[r] + vec4f(-pad, -pad, 2.0 * pad, 2.0 * pad);
            if (p.x >= b.x && p.y >= b.y && p.x < b.x + b.z && p.y < b.y + b.w) {
                let s = textureLoad(src, vec2i(p), 0);
                return vec4f(u.out[nearest_two(oklab(over_ground(s))).x].rgb, 1.0);
            }
        }
    }
    let size = max(u.head.z, 1.0);
    let cell = floor(p / size);
    let center = (cell + 0.5) * size / u.head.xy;
    var s = textureSampleLevel(src, smp, center, 0.0);
    if (size >= 2.0) {
        let o = vec2f(size * 0.25) / u.head.xy;
        s = 0.25 * (textureSampleLevel(src, smp, center + vec2f(-o.x, -o.y), 0.0)
            + textureSampleLevel(src, smp, center + vec2f(o.x, -o.y), 0.0)
            + textureSampleLevel(src, smp, center + vec2f(-o.x, o.y), 0.0)
            + textureSampleLevel(src, smp, center + vec2f(o.x, o.y), 0.0));
    }
    let k = pick(oklab(over_ground(s)), threshold(vec2u(cell)));
    return vec4f(u.out[k].rgb, 1.0);
}
