// The dither family side by side (passes::dither_sheet; the rules are crate::dither_family's). One source drawn at a
// panel's size; every panel shows it through one technique into the same palette and cells.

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
    head: vec4f,                // panels, cell px, palette size
    grid: vec4f,                // panel width, height (px), Atkinson cells across, down
    rect: array<vec4f, 8>,      // x, y, width, height (device pixels)
    code: array<vec4f, 8>,      // the technique's code (crate::dither_family::Technique::code)
    lab: array<vec4f, 16>,
    out: array<vec4f, 16>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var noise: texture_2d<f32>;
// The Atkinson panel's picks, read by the sheet and written by the wavefront (the same buffer, one binding each).
@group(0) @binding(4) var<storage, read> picks: array<u32>;
@group(0) @binding(5) var<storage, read_write> picks_rw: array<u32>;
@group(0) @binding(6) var<storage, read_write> errs: array<vec4f>;

// crate::dither_family::halftone_ranks: the 8x8 tile of two dots on a 45° screen (a test holds the two equal).
var<private> HALFTONE: array<u32, 64> = array<u32, 64>(0u, 8u, 40u, 56u, 57u, 41u, 9u, 1u, 10u, 24u, 32u, 42u, 43u, 33u, 25u, 11u, 44u, 34u, 26u, 12u, 13u, 27u, 35u, 45u, 58u, 46u, 14u, 2u, 3u, 15u, 47u, 59u, 60u, 48u, 16u, 4u, 5u, 17u, 49u, 61u, 50u, 36u, 28u, 18u, 19u, 29u, 37u, 51u, 20u, 30u, 38u, 52u, 53u, 39u, 31u, 21u, 6u, 22u, 54u, 62u, 63u, 55u, 23u, 7u);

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

// crate::dither_family::Technique::threshold for the ordered codes (1..5).
fn threshold(code: u32, cell: vec2u) -> f32 {
    if (code == 4u) {
        return textureLoad(noise, vec2i(cell % vec2u(64u)), 0).r;
    }
    if (code == 5u) {
        let c = cell % vec2u(8u);
        return (f32(HALFTONE[c.y * 8u + c.x]) + 0.5) / 64.0;
    }
    return (f32(bayer(cell.x, cell.y, code)) + 0.5) / f32(1u << (2u * code));
}

// The nearest entry (x) and the second nearest (y) (crate::dither::nearest_two).
fn nearest_two(c: vec3f) -> vec2u {
    var first = 0u;
    var second = 0u;
    var d1 = 1e30;
    var d2 = 1e30;
    let n = u32(u.head.z + 0.5);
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

// A cell's color: four taps around its centre (one under 2 px), as the dither look reads it.
fn cell_color(cell: vec2u) -> vec3f {
    let size = max(u.head.y, 1.0);
    let panel = max(u.grid.xy, vec2f(1.0));
    let center = (vec2f(cell) + 0.5) * size / panel;
    var s = textureSampleLevel(src, smp, center, 0.0);
    if (size >= 2.0) {
        let o = vec2f(size * 0.25) / panel;
        s = 0.25 * (textureSampleLevel(src, smp, center + vec2f(-o.x, -o.y), 0.0)
            + textureSampleLevel(src, smp, center + vec2f(o.x, -o.y), 0.0)
            + textureSampleLevel(src, smp, center + vec2f(-o.x, o.y), 0.0)
            + textureSampleLevel(src, smp, center + vec2f(o.x, o.y), 0.0));
    }
    return over_ground(s);
}

@fragment
fn fs_sheet(i: FullOut) -> @location(0) vec4f {
    let p = vec2u(i.pos.xy);
    let n = u32(u.head.x + 0.5);
    for (var k = 0u; k < n; k++) {
        let r = vec4u(u.rect[k] + 0.5);
        if (p.x >= r.x && p.y >= r.y && p.x < r.x + r.z && p.y < r.y + r.w) {
            let local = p - r.xy;
            let code = u32(u.code[k].x + 0.5);
            if (code == 0u) {
                return vec4f(over_ground(textureLoad(src, vec2i(local), 0)), 1.0);
            }
            let cell = vec2u(floor(vec2f(local) / max(u.head.y, 1.0)));
            if (code == 6u) {
                let gw = u32(u.grid.z + 0.5);
                let gh = u32(u.grid.w + 0.5);
                let at = min(cell.y, gh - 1u) * gw + min(cell.x, gw - 1u);
                return vec4f(u.out[picks[at]].rgb, 1.0);
            }
            return vec4f(u.out[pick(oklab(cell_color(cell)), threshold(code, cell))].rgb, 1.0);
        }
    }
    return vec4f(u.out[0].rgb, 1.0);
}

// Atkinson's error diffusion over the panel's cells as a wavefront (crate::dither_family::atkinson): at step t each
// row y does its cell x = t - 2y, whose six sources (two left, three in the row above, one two rows up) finished at
// earlier steps; the cell gathers 1/8 of each source's error, takes its nearest entry and keeps its own error.
@compute @workgroup_size(256)
fn cs_atkinson(@builtin(local_invocation_index) lid: u32) {
    let gw = u32(u.grid.z + 0.5);
    let gh = u32(u.grid.w + 0.5);
    if (gw == 0u || gh == 0u) {
        return;
    }
    let steps = gw + 2u * (gh - 1u);
    for (var t = 0u; t < steps; t++) {
        for (var y = lid; y < gh; y += 256u) {
            let x = i32(t) - 2 * i32(y);
            if (x >= 0 && x < i32(gw)) {
                var carried = vec3f(0.0);
                let back = array<vec2i, 6>(
                    vec2i(-1, 0), vec2i(-2, 0), vec2i(1, -1), vec2i(0, -1), vec2i(-1, -1), vec2i(0, -2),
                );
                for (var j = 0u; j < 6u; j++) {
                    let s = vec2i(x, i32(y)) + back[j];
                    if (s.x >= 0 && s.y >= 0 && s.x < i32(gw)) {
                        carried += errs[u32(s.y) * gw + u32(s.x)].xyz * 0.125;
                    }
                }
                let want = oklab(cell_color(vec2u(u32(x), y))) + carried;
                let k = nearest_two(want).x;
                let at = y * gw + u32(x);
                picks_rw[at] = k;
                errs[at] = vec4f(want - u.lab[k].xyz, 0.0);
            }
        }
        storageBarrier();
        workgroupBarrier();
    }
}
