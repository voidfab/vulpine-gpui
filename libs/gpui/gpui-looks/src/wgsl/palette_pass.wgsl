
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
    head: vec4f,                // panels, pattern (0 blue noise, k for Bayer 2^k)
    ground: vec4f,
    rect: array<vec4f, 8>,      // x, y, width, height (device pixels)
    lut: array<vec4f, 8>,       // side, depth offset, trilinear, pre-dither step
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var noise: texture_2d<f32>;
@group(0) @binding(3) var luts: texture_3d<f32>;

// side == 0: one 256-texel row per panel, indexed *after* the cube root.
@group(0) @binding(4) var ramps: texture_2d<f32>;

fn ramp_lookup(rgb: vec3f, row: i32, bands: f32) -> vec3f {
    let c = clamp(rgb, vec3f(0.0), vec3f(1.0));
    let lin = select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
    let lms = vec3f(dot(lin, vec3f(0.41222146, 0.53633255, 0.051445995)),
                    dot(lin, vec3f(0.2119035, 0.6806995, 0.10739696)),
                    dot(lin, vec3f(0.08830246, 0.28171885, 0.6299787)));
    let t = clamp(dot(pow(lms, vec3f(1.0 / 3.0)), vec3f(0.21045426, 0.7936178, -0.004072047)), 0.0, 1.0);
    if (bands >= 2.0) {
        return textureLoad(ramps, vec2i(i32(min(t * bands, bands - 1.0)), row), 0).rgb;
    }
    let x = t * 255.0;
    let a = min(i32(x), 254);
    return mix(textureLoad(ramps, vec2i(a, row), 0).rgb,
               textureLoad(ramps, vec2i(a+1, row), 0).rgb, x - f32(a));
}

fn threshold(p: vec2u) -> f32 {
    let k = u32(u.head.y + 0.5);
    if (k == 0u) {
        return textureLoad(noise, vec2i(p % vec2u(64u)), 0).r;
    }
    return (f32(bayer(p.x, p.y, k)) + 0.5) / f32(1u << (2u * k));
}

fn entry(i: vec3u, side: u32, z0: u32) -> vec3f {
    let c = min(i, vec3u(side - 1u));
    return textureLoad(luts, vec3i(i32(c.x), i32(c.y), i32(z0 + c.z)), 0).rgb;
}

// crate::lut::Lut::sample.
fn lookup(rgb: vec3f, l: vec4f) -> vec3f {
    if (l.x == 0.0) { return ramp_lookup(rgb, i32(l.y), l.z); }
    let side = u32(l.x + 0.5);
    let z0 = u32(l.y + 0.5);
    let x = clamp(rgb, vec3f(0.0), vec3f(1.0)) * f32(side - 1u);
    if (l.z < 0.5) {
        return entry(vec3u(floor(x + 0.5)), side, z0);
    }
    let i0 = min(vec3u(floor(x)), vec3u(side - 2u));
    let w = x - vec3f(i0);
    var out = vec3f(0.0);
    for (var corner = 0u; corner < 8u; corner++) {
        let d = vec3u(corner & 1u, (corner >> 1u) & 1u, (corner >> 2u) & 1u);
        let f = select(vec3f(1.0) - w, w, d == vec3u(1u));
        out += f.x * f.y * f.z * entry(i0 + d, side, z0);
    }
    return out;
}

@fragment
fn fs_palette(i: FullOut) -> @location(0) vec4f {
    let p = vec2u(i.pos.xy);
    let n = u32(u.head.x + 0.5);
    for (var k = 0u; k < n; k++) {
        let r = vec4u(u.rect[k] + 0.5);
        if (p.x >= r.x && p.y >= r.y && p.x < r.x + r.z && p.y < r.y + r.w) {
            let local = p - r.xy;
            let s = textureLoad(src, vec2i(local), 0);
            var c = s.rgb + (1.0 - s.a) * u.ground.rgb;
            let step = u.lut[k].w;
            if (step > 0.0) {
                c += vec3f((threshold(local) - 0.5) * step);
            }
            return vec4f(lookup(c, u.lut[k]), 1.0);
        }
    }
    return vec4f(u.ground.rgb, 1.0);
}
