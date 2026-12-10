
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

struct Snap {
    count: vec4f,
    lab: array<vec4f, 16>,
    out: array<vec4f, 16>,
};
@group(0) @binding(0) var<uniform> s: Snap;
@group(0) @binding(1) var canvas: texture_2d<f32>;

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
    let q = 0.08830246 * c.r + 0.28171885 * c.g + 0.6299787 * c.b;
    let l_ = sign(l) * pow(abs(l), 1.0 / 3.0);
    let m_ = sign(m) * pow(abs(m), 1.0 / 3.0);
    let q_ = sign(q) * pow(abs(q), 1.0 / 3.0);
    return vec3f(
        0.21045426 * l_ + 0.7936178 * m_ - 0.004072047 * q_,
        1.9779985 * l_ - 2.4285922 * m_ + 0.4505937 * q_,
        0.025904037 * l_ + 0.78277177 * m_ - 0.80867577 * q_,
    );
}

// Each texel over the ground (entry 0; the scene draws premultiplied), to the ramp's nearest color (Ramp::nearest).
// On a clear ground a texel under half coverage stays clear and the rest take their own color, opaque.
@fragment
fn fs_snap(i: FullOut) -> @location(0) vec4f {
    let t = textureLoad(canvas, vec2i(i.pos.xy), 0);
    let clear = s.count.y > 0.5;
    if (clear && t.a < 0.5) {
        return vec4f(0.0);
    }
    let c = oklab(select(t.rgb + (1.0 - t.a) * s.out[0].rgb, t.rgb / max(t.a, 1e-4), clear));
    var best = 0u;
    var d1 = 1e30;
    let n = u32(s.count.x + 0.5);
    for (var k = 0u; k < n; k++) {
        let e = s.lab[k].xyz - c;
        let d = dot(e, e);
        if (d < d1) {
            d1 = d;
            best = k;
        }
    }
    return vec4f(s.out[best].rgb, 1.0);
}

struct Present {
    head: vec4f,   // canvas w, h (texels), device pixels per texel, mode (0 nearest, 1 sharp, 2 linear)
    place: vec4f,  // the picture's top-left (device pixels), its width and height
    ground: vec4f, // premultiplied; alpha 0 is a clear ground
};
@group(0) @binding(0) var<uniform> u: Present;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;

// The texel (premultiplied) over the ground (premultiplied).
fn over(c: vec4f) -> vec4f {
    return c + (1.0 - c.a) * u.ground;
}

@fragment
fn fs_present(i: FullOut) -> @location(0) vec4f {
    let p = i.pos.xy - u.place.xy;
    if (p.x < 0.0 || p.y < 0.0 || p.x >= u.place.z || p.y >= u.place.w) {
        return u.ground;
    }
    let size = u.head.xy;
    let k = max(u.head.z, 1e-3);
    let t = p / k;
    let mode = u32(u.head.w + 0.5);
    if (mode == 0u) {
        let at = clamp(floor(t), vec2f(0.0), size - 1.0);
        return over(textureLoad(src, vec2i(at), 0));
    }
    var uv = t / size;
    if (mode == 1u) {
        // Sharp bilinear: flat inside a texel, a one-device-pixel blend at its edge.
        let region = vec2f(max(0.5 - 0.5 / k, 0.0));
        let d = fract(t) - 0.5;
        let f = (d - clamp(d, -region, region)) * k + 0.5;
        uv = (floor(t) + f) / size;
    }
    return over(textureSampleLevel(src, smp, uv, 0.0));
}
