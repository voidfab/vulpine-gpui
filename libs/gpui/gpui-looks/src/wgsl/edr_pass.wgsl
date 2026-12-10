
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
    head: vec4f,   // width, height, fit (0 clip, 1 roll-off, 2 split, 3 keep white), split row
    eetf: vec4f,   // knee, max_lum, pq_black, pq_peak
    out: vec4f,    // source peak, target, encode (0 linear, 1 sRGB), identity
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;

const WHITE_NITS: f32 = __WHITE_NITS__;
const M1: f32 = 0.1593017578125;
const M2: f32 = 78.84375;
const C1: f32 = 0.8359375;
const C2: f32 = 18.8515625;
const C3: f32 = 18.6875;

// ST 2084 (crate::edr::pq_encode / pq_decode).
fn pq_encode(nits: f32) -> f32 {
    let y = pow(clamp(nits / 10000.0, 0.0, 1.0), M1);
    return pow((C1 + C2 * y) / (1.0 + C3 * y), M2);
}

fn pq_decode(signal: f32) -> f32 {
    let p = pow(clamp(signal, 0.0, 1.0), 1.0 / M2);
    let y = pow(max(p - C1, 0.0) / (C2 - C3 * p), 1.0 / M1);
    return y * 10000.0;
}

// BT.2390's EETF on one value (crate::edr::Eetf::map).
fn eetf(v: f32) -> f32 {
    if (u.out.w > 0.5 || v <= 0.0) { return max(v, 0.0); }
    let knee = u.eetf.x;
    let max_lum = u.eetf.y;
    let span = u.eetf.w - u.eetf.z;
    let e1 = clamp((pq_encode(v * WHITE_NITS) - u.eetf.z) / span, 0.0, 1.0);
    var e2 = e1;
    if (e1 >= knee) {
        let t = (e1 - knee) / (1.0 - knee);
        let t2 = t * t;
        let t3 = t2 * t;
        e2 = (2.0 * t3 - 3.0 * t2 + 1.0) * knee + (t3 - 2.0 * t2 + t) * (1.0 - knee) + (-2.0 * t3 + 3.0 * t2) * max_lum;
    }
    return min(pq_decode(e2 * span + u.eetf.z) / WHITE_NITS, u.out.y);
}

// crate::edr::keep_white.
fn keep_white(v: f32) -> f32 {
    if (v <= 1.0) { return max(v, 0.0); }
    let e = v - 1.0;
    let big_e = u.out.x - 1.0;
    let t = max(u.out.y - 1.0, 0.0);
    if (big_e <= t) { return min(v, max(u.out.y, 1.0)); }
    if (t <= 0.0) { return 1.0; }
    let knee = max(2.0 * t - big_e, 0.0);
    if (e <= knee) { return v; }
    let w = t - knee;
    let a = (big_e - knee) / w;
    let x = min((e - knee) / (big_e - knee), 1.0);
    return 1.0 + knee + w * a * x / (1.0 + (a - 1.0) * x);
}

// crate::edr::fit.
fn fit(rgb: vec3f, roll: u32) -> vec3f {
    if (roll == 0u) { return min(rgb, vec3f(u.out.y)); }
    let top = max(rgb.r, max(rgb.g, rgb.b));
    if (roll == 3u) {
        if (top <= 1.0) { return rgb; }
        return rgb * (keep_white(top) / top);
    }
    if (top <= 0.0) { return rgb; }
    return rgb * (eetf(top) / top);
}

// crate::edr::encode_srgb.
fn encode(x: f32) -> f32 {
    let a = abs(x);
    var v = a * 12.92;
    if (a > 0.0031308) { v = 1.055 * pow(a, 1.0 / 2.4) - 0.055; }
    return select(-v, v, x >= 0.0);
}

@fragment
fn fs_edr(i: FullOut) -> @location(0) vec4f {
    let s = textureLoad(src, vec2i(i.pos.xy), 0);
    var roll = u32(u.head.z + 0.5);
    if (roll == 2u) { roll = select(1u, 0u, i.pos.y < u.head.w); }
    var rgb = fit(s.rgb, roll);
    if (u.out.z > 0.5) { rgb = vec3f(encode(rgb.r), encode(rgb.g), encode(rgb.b)); }
    return vec4f(rgb, s.a);
}
