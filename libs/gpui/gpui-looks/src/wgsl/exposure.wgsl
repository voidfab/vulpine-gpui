// Auto exposure: vulpine_gpui_looks::passes::exposure's shaders. `cs_histogram` counts one level of the luminance
// pyramid (passes::spd) into bins of log2 luminance, each cell weighted toward the picture's centre (after kajiya's
// luminance_histogram_calculate.hlsl, Copyright (c) 2019 Embark Studios, MIT OR Apache-2.0 taken under MIT; notices
// libs/gpui/gpui-looks/LICENSE-kajiya); `fs_expose` scales the picture by the chosen exposure, rolling highlights off
// above a knee while it brightens. The CPU twins are vulpine_gpui_looks::exposure::histogram and ::expose.

const MIN_LOG2: f32 = -12.0;
const MAX_LOG2: f32 = 4.0;
const BINS: u32 = 128u;

// the counted level: its offset in pyr, width, height; whether the centre is weighted
struct Hist {
    at: vec4<u32>,
}

@group(0) @binding(0) var<uniform> hist: Hist;
@group(0) @binding(1) var<storage, read> pyr: array<f32>;
@group(0) @binding(2) var<storage, read_write> bins: array<atomic<u32>>;

@compute @workgroup_size(8, 8, 1)
fn cs_histogram(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = hist.at.y;
    let h = hist.at.z;
    if id.x >= w || id.y >= h {
        return;
    }
    let v = pyr[hist.at.x + id.y * w + id.x];
    // a cell that is not finite is not counted (u32() of a NaN is undefined); read from the bits, as spd's finite()
    if (bitcast<u32>(v) & 0x7f800000u) == 0x7f800000u {
        return;
    }
    let t = clamp((v - MIN_LOG2) / (MAX_LOG2 - MIN_LOG2), 0.0, 1.0);
    let k = min(u32(t * f32(BINS)), BINS - 1u);
    var weight = 256u;
    if hist.at.w != 0u {
        let u = (f32(id.x) + 0.5) / f32(w) - 0.5;
        let s = (f32(id.y) + 0.5) / f32(h) - 0.5;
        weight = u32(exp(-8.0 * (u * u + s * s)) * 256.0);
    }
    atomicAdd(&bins[k], weight);
}

// 2^ev, the knee, whether the picture is linear light
struct Expo {
    gain: f32,
    knee: f32,
    linear: u32,
    _pad: u32,
}

@group(0) @binding(3) var seed: texture_2d<f32>;
@group(0) @binding(4) var<uniform> expo: Expo;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn decode(c: f32) -> f32 {
    let a = abs(c);
    var l = a / 12.92;
    if a > 0.04045 {
        l = pow((a + 0.055) / 1.055, 2.4);
    }
    return select(l, -l, c < 0.0);
}

fn encode(l: f32) -> f32 {
    let a = abs(l);
    var c = a * 12.92;
    if a > 0.0031308 {
        c = 1.055 * pow(a, 1.0 / 2.4) - 0.055;
    }
    return select(c, -c, l < 0.0);
}

// past the knee, rolled off toward 1 with slope 1 at the knee; exposure::shoulder
fn shoulder(y: f32, knee_in: f32) -> f32 {
    let knee = clamp(knee_in, 0.0, 0.99);
    if y <= knee {
        return y;
    }
    let w = 1.0 - knee;
    return knee + w * (1.0 - exp(-(y - knee) / w));
}

@fragment
fn fs_expose(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let px = textureLoad(seed, vec2<i32>(pos.xy), 0);
    var lin = px.rgb;
    if expo.linear == 0u {
        lin = vec3<f32>(decode(lin.r), decode(lin.g), decode(lin.b));
    }
    let l = 0.2126 * lin.r + 0.7152 * lin.g + 0.0722 * lin.b;
    let g = expo.gain;
    let y = l * g;
    var s = g;
    if l > 1e-8 && g > 1.0 && y > expo.knee {
        s = max(shoulder(y, expo.knee), l) / l;
    }
    var out = lin * s;
    if expo.linear == 0u {
        out = vec3<f32>(encode(out.r), encode(out.g), encode(out.b));
    }
    return vec4<f32>(out, px.a);
}
