// Diorama's printed-sticker post (passes::diorama_pass; the rules are crate::diorama's), ported from diorama's
// templates/post.js (GLSL 3, three.js), whose license follows:
//
// MIT License
//
// Copyright (c) 2026 Nehal Kanak
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
//
// Changes in the port: WGSL; the source reads display-encoded, premultiplied pixels (so no 1/2.2 on the way in, no
// 0.4545 on the edges, and colors are unpremultiplied before they mix); coverage may also come from a key color for a
// scene that clears to an opaque ground; the post may run on pixel blocks larger than one device pixel; the paper is
// the palette's first color. The coverage disc may be wider (misc.y), and a die-cut rim (crate::diorama::cut, misc.z)
// may replace the source's: an ink cut line, then ink cells dissolving to paper. The cut's thresholds and the ink come
// through the uniform (crate::diorama's constants, never literals here); the cut line hugs the silhouette from the
// block's eight neighbours, so a thin part keeps its fill and a narrow gap never fills with fur. The sticker may move
// as paper does (a lift, a sway about its foot, a squash: crate::diorama::Pose), carry a paper grain, and sit on a
// clear ground with a soft shadow under it. On a clear ground the paper border and the shadow are read from a distance
// field (fs_seed, then fs_jfa's jump flood: the nearest covered pixel to each pixel), so the border's edge is round
// about a round silhouette and antialiased on device pixels, the same width in points at any scale, and the shadow
// fades over a set blur from the sticker's edge.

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
    head: vec4f,                // width, height, dither strength, palette size
    key: vec4f,                 // the key color (sRGB-encoded), 1 when coverage reads it
    misc: vec4f,                // post pixel (device px), disc reach, die-cut (1 on), paper border (device px)
    cut: vec4f,                 // crate::diorama: CUT_INSIDE, CUT_SOLID, CUT_FLOOR, INK_STRENGTH
    ink: vec4f,                 // crate::diorama::INK
    sheet: vec4f,               // clear ground (1 on), paper grain, shadow strength, device px a point
    pose: vec4f,                // lift (device px, up), sway (radians), squash, shadow blur (device px)
    pivot: vec4f,               // the sway's pivot (device px), the shadow's offset (device px)
    pal: array<vec4f, 64>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
// The distance field (fs_jfa's last output) the post reads, and the one a flood step reads.
@group(0) @binding(2) var seeds: texture_2d<u32>;
@group(0) @binding(3) var seeds_in: texture_2d<u32>;

// A field texel with no covered pixel near it.
const NONE: u32 = 65535u;

fn tap(q: vec2i) -> vec4f {
    let size = vec2i(u.head.xy) - vec2i(1);
    return textureLoad(src, clamp(q, vec2i(0), size), 0);
}

// The subject's coverage at q: its alpha, and when keyed, how far it is from the key.
fn cov_at(q: vec2i) -> f32 {
    let s = tap(q);
    var a = s.a;
    if (u.key.w > 0.5) {
        a *= smoothstep(0.02, 0.09, length(s.rgb - u.key.rgb));
    }
    return a;
}

// The color at q, unpremultiplied.
fn rgb_at(q: vec2i) -> vec3f {
    let s = tap(q);
    return s.rgb / max(s.a, 0.00001);
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.299, 0.587, 0.114));
}

fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453);
}

// Value noise (smooth between lattice points).
fn vnoise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2f(1.0, 0.0));
    let c = hash(i + vec2f(0.0, 1.0));
    let d = hash(i + vec2f(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

// The paper's fibres at a point of the sheet (points): long soft streaks over a finer tooth, 0..1.
fn fibre(p: vec2f) -> f32 {
    let streak = vnoise(p * vec2f(0.09, 0.6));
    let tooth = vnoise(p * 0.8 + vec2f(17.0, 3.0));
    return clamp(streak * 0.65 + tooth * 0.35, 0.0, 1.0);
}

// Where the sheet's point under the screen's p is: the pose undone about the pivot (the sticker lifted, swayed and
// squashed; with lifted 0, its resting place, for the shadow).
fn sheet_at(p: vec2f, lifted: f32) -> vec2f {
    let pivot = u.pivot.xy;
    var d = p - pivot + vec2f(0.0, u.pose.x * lifted);
    let a = -u.pose.y;
    d = vec2f(d.x * cos(a) - d.y * sin(a), d.x * sin(a) + d.y * cos(a));
    let squash = u.pose.z;
    d = d / vec2f(1.0 + squash, max(1.0 - squash, 0.2));
    return pivot + d;
}

// The distance (device px) from the sheet's point p to the subject's silhouette (its covered pixels' edges), from the
// field's nearest seeds about p (3 x 3 texels, so it runs on smoothly between texels); far when none is near.
fn edge_dist(p: vec2f) -> f32 {
    let size = vec2i(u.head.xy) - vec2i(1);
    let base = vec2i(floor(p));
    var best = 1e6;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let q = clamp(base + vec2i(dx, dy), vec2i(0), size);
            let s = textureLoad(seeds, q, 0).xy;
            if (s.x != NONE) {
                best = min(best, length(vec2f(s) + 0.5 - p));
            }
        }
    }
    return max(best - 0.5, 0.0);
}

// The shadow's alpha at screen point p: the sticker where it rests (lifted 0), moved by the shadow's offset, full under
// it and fading over the blur past its edge (the paper border's, or the silhouette's without the die-cut).
fn shadow_at(p: vec2f, die_cut: bool) -> f32 {
    let strength = u.sheet.z;
    if (strength <= 0.0) {
        return 0.0;
    }
    let s = sheet_at(p - u.pivot.zw, 0.0);
    let edge = select(0.0, u.misc.w, die_cut);
    let blur = max(u.pose.w, 1.0);
    let fade = 1.0 - smoothstep(edge - blur * 0.35, edge + blur, edge_dist(s));
    let lift = max(u.pose.x, 0.0) / max(u.misc.x, 1.0);
    return clamp(fade * strength / (1.0 + lift * 0.08), 0.0, 1.0);
}

// The field's seeds: each covered pixel names itself, the rest none.
@fragment
fn fs_seed(i: FullOut) -> @location(0) vec4<u32> {
    let q = vec2i(floor(i.pos.xy));
    if (cov_at(q) >= u.cut.x) {
        return vec4<u32>(u32(q.x), u32(q.y), 0u, 0u);
    }
    return vec4<u32>(NONE, NONE, 0u, 0u);
}

// One jump-flood step: the nearest seed of the nine a stride apart (the stride: flood.x, device px).
@group(0) @binding(4) var<uniform> flood: vec4<u32>;

@fragment
fn fs_jfa(i: FullOut) -> @location(0) vec4<u32> {
    let p = vec2i(floor(i.pos.xy));
    let size = vec2i(textureDimensions(seeds_in));
    let s = i32(flood.x);
    var best = vec2<u32>(NONE, NONE);
    var best_d = 1e30;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let q = p + vec2i(dx, dy) * s;
            if (q.x < 0 || q.y < 0 || q.x >= size.x || q.y >= size.y) {
                continue;
            }
            let seed = textureLoad(seeds_in, q, 0).xy;
            if (seed.x == NONE) {
                continue;
            }
            let d = vec2f(vec2i(seed) - p);
            let dd = dot(d, d);
            if (dd < best_d) {
                best_d = dd;
                best = seed;
            }
        }
    }
    return vec4<u32>(best, 0u, 0u);
}

// The coverage disc's average at q: 12 golden-angle taps (radii of 1 to 3.3 post pixels, times reach), and the
// colour they gather.
struct Disc {
    cov: f32,
    rgb: vec3f,
};
fn disc_at(q: vec2i, pxs: f32, reach: f32) -> Disc {
    var weights = 0.0;
    var cov = 0.0;
    var acc = vec3f(0.0);
    for (var k = 0; k < 12; k++) {
        let ang = f32(k) * 2.399963 + 0.4;
        let rad = (1.0 + f32(k % 3) * 1.15) * reach;
        let t = q + vec2i(round(vec2f(cos(ang), sin(ang)) * rad * pxs));
        let a = cov_at(t);
        let w = 1.0 - rad / (5.4 * reach);
        cov += a * w;
        acc += rgb_at(t) * a * w;
        weights += w;
    }
    var d: Disc;
    d.cov = cov / weights;
    d.rgb = acc / max(cov, 0.00001);
    return d;
}

@fragment
fn fs_diorama(i: FullOut) -> @location(0) vec4f {
    let pxs = max(u.misc.x, 1.0);
    let reach = max(u.misc.y, 1.0);
    let block = floor(i.pos.xy / pxs);
    let centre_px = block * pxs + pxs * 0.5;
    let c0 = vec2i(round(sheet_at(centre_px, 1.0)));
    let paper = u.pal[0].rgb;
    let ink_rgb = u.ink.rgb;
    let clear = u.sheet.x > 0.5;

    // A small disc of coverage for the cut-out rim (only bites at the silhouette).
    let d0 = disc_at(c0, pxs, reach);
    let disc = d0.cov;
    let centre_cov = cov_at(c0);
    var cov = max(disc, centre_cov);
    var c = mix(d0.rgb, rgb_at(c0), smoothstep(0.62, 0.92, centre_cov));

    // Onto paper, then the gentle grade.
    c = mix(paper, c, smoothstep(0.26, 0.72, cov));
    let l = luma(c);
    c = mix(vec3f(l), c, 1.07);
    c = clamp((c - 0.5) * 1.028 + 0.5, vec3f(0.0), vec3f(1.0));

    // The crisp ink contour at the silhouette.
    let o = i32(pxs);
    let l0 = luma(tap(c0).rgb);
    let l1 = luma(tap(c0 + vec2i(o, 0)).rgb);
    let l2 = luma(tap(c0 - vec2i(o, 0)).rgb);
    let l3 = luma(tap(c0 + vec2i(0, o)).rgb);
    let l4 = luma(tap(c0 - vec2i(0, o)).rgb);
    let edge = max(max(abs(l0 - l1), abs(l0 - l2)), max(abs(l0 - l3), abs(l0 - l4)));
    let ink = smoothstep(0.13, 0.34, edge) * smoothstep(0.20, 0.55, cov) * (1.0 - smoothstep(0.86, 0.985, cov));
    c = mix(c, ink_rgb, ink * u.cut.w);

    // The die-cut (crate::diorama::cut): a block whose eight neighbours straddle the silhouette is the cut line (ink,
    // either side of it, whatever the part's thickness); inside it the subject; outside it rim cells stay ink by
    // Bayer 4 rank, fewer as the disc's coverage falls; the rest is paper.
    let die_cut = u.misc.z > 0.5;
    var cut_paper = false;
    let outside = centre_cov < u.cut.x;
    if (die_cut) {
        let inside = !outside;
        var straddles = false;
        for (var k = 0; k < 8; k++) {
            let ang = f32(k) * 0.7853982;
            let n = c0 + vec2i(round(vec2f(cos(ang), sin(ang)) * pxs));
            if ((cov_at(n) >= u.cut.x) != inside) {
                straddles = true;
            }
        }
        if (straddles) {
            c = ink_rgb;
        } else if (outside) {
            let keep = clamp((disc - u.cut.z) / (u.cut.y - u.cut.z), 0.0, 1.0);
            if (bayer_unit(vec2i(block), 2u) < keep) {
                c = ink_rgb;
            } else {
                cut_paper = true;
            }
        }
    }

    // 8x8 ordered dither, hardest where tones are changing, then the nearest palette color. The diorama's own bayer8
    // (bayer4(0.5 * a) * 0.25 + bayer4(a)) counts the middle digit twice, so it is the rank plus that digit / 16
    // (0..1.17, mean 0.586), kept as drawn: diorama_tests pins it to the old formula.
    let bc = bitcast<vec2u>(vec2i(block));
    let d = bayer_unit(vec2i(block), 3u) + f32(bayer(bc.x >> 1u, bc.y >> 1u, 1u)) / 16.0 - 0.5;
    let sparkle = hash(block) - 0.5;
    let gate = smoothstep(0.004, 0.055, edge);
    c += (d * (0.0012 + 0.019 * gate) + sparkle * 0.0012) * u.head.z;

    var best = u.pal[0].rgb;
    var best_d = 1e9;
    let n = u32(u.head.w + 0.5);
    for (var k = 0u; k < n; k++) {
        let p = u.pal[k].rgb;
        let diff = (c - p) * vec3f(1.0, 1.12, 0.93);
        let dd = dot(diff, diff);
        if (dd < best_d) {
            best_d = dd;
            best = p;
        }
    }
    c = best;

    // The outer silhouette fragments with an ordered matrix, like a die-cut sticker.
    var sheet = true;
    // How much of this device pixel the paper border covers (on a clear ground it ends a set distance past the
    // silhouette, antialiased).
    var border = 1.0;
    if (die_cut) {
        if (cut_paper) {
            c = paper;
            if (clear) {
                border = clamp(u.misc.w - edge_dist(sheet_at(i.pos.xy, 1.0)) + 0.5, 0.0, 1.0);
                sheet = border > 0.0;
            }
        }
    } else {
        let rim = 1.0 - smoothstep(0.78, 0.995, cov);
        let threshold = bayer_unit(vec2i(block), 2u) * 0.92 + 0.018;
        if (rim > 0.002 && cov < threshold) {
            c = paper;
            sheet = cov >= 0.02;
        }
        if (cov < 0.02) {
            c = paper;
            sheet = false;
        }
    }

    // The paper's grain, in points of the sheet (it moves with the sticker).
    let grain = u.sheet.y;
    if (grain > 0.0) {
        let f = fibre(vec2f(c0) / max(u.sheet.w, 0.5));
        c *= 1.0 - grain * (f - 0.35);
    }

    c = clamp(c, vec3f(0.0), vec3f(1.0));
    if (!clear || (sheet && border >= 1.0)) {
        return vec4f(c, 1.0);
    }
    // Off the sticker (or at its border's edge) on a clear ground: the paper over its soft shadow where it rests (the
    // shadow stays on the ground as the sticker lifts), premultiplied.
    let a = select(0.0, border, sheet);
    let shade = shadow_at(i.pos.xy, die_cut);
    return vec4f(c * a, a + shade * (1.0 - a));
}
