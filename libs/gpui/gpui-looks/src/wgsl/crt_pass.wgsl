// The CRT and display-emulation pass (MIT). One source picture, drawn once at a panel's size, shown through up to eight
// screens side by side. A screen is a tube (plain, the classic flat CRT, or the beam) under an optional feed (broadcast
// sync drops, VHS tape). The CPU twin is `crate::crt`.
//
// The beam is Timothy Lottes's CRT filter (public domain, shadertoy XsjSzR) as WickedEngine carries it (MIT,
// WickedEngine/shaders/crt_screenCS.hlsl; the notice is LICENSE-wickedengine beside this crate): the line numbers
// below are that file's.
//
// - `fetch`   :53-59   the nearest emulated texel, black off the picture, in linear light (:43-44, `ToLinear`)
// - `dist`    :62-66   the distance to the texel's centre, in emulated texels
// - `gaus`    :69-72   `exp2(scale * pos * pos)`
// - `horz3/5` :75-108  three and five taps along a line, weighted by the beam's width (`hardPix`, :30)
// - `scan`    :111-115 a line's weight by the beam's height (`hardScan`, :25)
// - `tri`     :118-127 the nearest three lines
// - `mask`    :138-150 the slanted shadow mask (`maskDark`, `maskLight`, :38-39)
// - the end   :159-161 beam x mask, the gain, back to display values (:48-49, `ToSrgb`)
//
// What differs from that file: the emulated resolution is a line count (`tube.y`, square texels) instead of the
// target's size over six (:19); a texel is the mean of four taps inside it, where the source floors to the texel's
// corner and lets the bilinear tap average (:55); the mask's stripe is picked in whole device pixels (the source
// compares a fraction with 0.333 and 0.666, which is the same pick); the warp (:130-135) is left out, as the source
// leaves it out (:158).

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

struct Panel {
    tube: vec4f,   // kind (0 plain, 1 classic, 2 beam), emulated lines, hardScan, hardPix
    mask: vec4f,   // mask on, maskDark, maskLight, gain
    glass: vec4f,  // classic: scanlines, curvature, aberration (device px), vignette
    feed: vec4f,   // classic glow, VHS, sync drops, static noise
    lines: vec4f,  // the feed's scanline strength, its scanline count
};

struct U {
    head: vec4f,    // a panel's width and height, the grid's pitch across and down (device px)
    frame: vec4f,   // columns, panels, the gap between panels (px), device px per point
    ground: vec4f,
    burst: vec4f,   // the sync bar's top (0..1), its height, the tear's shift (picture widths), the envelope (0..1)
    roll: vec4f,    // the noise seed now, the resting seed
    panels: array<Panel, 8>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;

// The panel being drawn: its VHS amount and whether its feed wraps the picture sideways.
var<private> g_vhs: f32;
var<private> g_wrap: bool;

const TAU: f32 = 6.2831853;

fn to_linear1(c: f32) -> f32 {
    if (c <= 0.04045) { return c / 12.92; }
    return pow((c + 0.055) / 1.055, 2.4);
}
fn to_linear(c: vec3f) -> vec3f {
    return vec3f(to_linear1(c.r), to_linear1(c.g), to_linear1(c.b));
}
fn to_srgb1(c: f32) -> f32 {
    if (c < 0.0031308) { return c * 12.92; }
    return 1.055 * pow(c, 0.41666) - 0.055;
}
fn to_srgb(c: vec3f) -> vec3f {
    return vec3f(to_srgb1(c.r), to_srgb1(c.g), to_srgb1(c.b));
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.299, 0.587, 0.114));
}

fn hash2(p: vec2f, seed: f32) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233)) + seed * 37.719) * 43758.5453);
}

// The source over the ground, as display values (the scene draws premultiplied).
fn src_rgb(uv_in: vec2f) -> vec3f {
    var uv = uv_in;
    if (g_wrap) { uv.x = fract(uv.x); }
    let s = textureSampleLevel(src, smp, uv, 0.0);
    return s.rgb + (1.0 - s.a) * u.ground.rgb;
}

// Tape: luma as it is, chroma at a third of its bandwidth and late (smeared to the right).
fn src_tape(uv: vec2f) -> vec3f {
    let c = src_rgb(uv);
    if (g_vhs <= 0.0) { return c; }
    let dx = vec2f(u.frame.w / u.head.x, 0.0);
    let a = src_rgb(uv - 2.0 * dx);
    let b = src_rgb(uv - 5.0 * dx);
    let y = luma(c);
    let chroma = ((c - y) + (a - luma(a)) + (b - luma(b))) / 3.0;
    // Tape lifts the blacks and takes a little color out.
    let taped = 0.03 + 0.97 * (y + 0.85 * chroma);
    return mix(c, taped, g_vhs);
}

// :53-59. The emulated texel at `pos` moved by `off` texels, in linear light; black off the picture.
fn fetch(pos: vec2f, off: vec2f, res: vec2f) -> vec3f {
    var q = (floor(pos * res + off) + 0.5) / res;
    // A feed's tear wraps the picture sideways, as a set that lost sync does.
    if (g_wrap) { q.x = fract(q.x); }
    if (max(abs(q.x - 0.5), abs(q.y - 0.5)) > 0.5) { return vec3f(0.0); }
    if (g_vhs > 0.0) { return to_linear(src_tape(q)); }
    let h = 0.25 / res;
    let s = 0.25 * (src_rgb(q + vec2f(-h.x, -h.y)) + src_rgb(q + vec2f(h.x, -h.y))
        + src_rgb(q + vec2f(-h.x, h.y)) + src_rgb(q + vec2f(h.x, h.y)));
    return to_linear(s);
}

// :62-66.
fn dist(pos: vec2f, res: vec2f) -> vec2f {
    let p = pos * res;
    return -((p - floor(p)) - 0.5);
}

// :69-72.
fn gaus(pos: f32, scale: f32) -> f32 {
    return exp2(scale * pos * pos);
}

// :75-88.
fn horz3(pos: vec2f, off: f32, res: vec2f, hard_pix: f32) -> vec3f {
    let b = fetch(pos, vec2f(-1.0, off), res);
    let c = fetch(pos, vec2f(0.0, off), res);
    let d = fetch(pos, vec2f(1.0, off), res);
    let dst = dist(pos, res).x;
    let wb = gaus(dst - 1.0, hard_pix);
    let wc = gaus(dst + 0.0, hard_pix);
    let wd = gaus(dst + 1.0, hard_pix);
    return (b * wb + c * wc + d * wd) / (wb + wc + wd);
}

// :91-108.
fn horz5(pos: vec2f, off: f32, res: vec2f, hard_pix: f32) -> vec3f {
    let a = fetch(pos, vec2f(-2.0, off), res);
    let b = fetch(pos, vec2f(-1.0, off), res);
    let c = fetch(pos, vec2f(0.0, off), res);
    let d = fetch(pos, vec2f(1.0, off), res);
    let e = fetch(pos, vec2f(2.0, off), res);
    let dst = dist(pos, res).x;
    let wa = gaus(dst - 2.0, hard_pix);
    let wb = gaus(dst - 1.0, hard_pix);
    let wc = gaus(dst + 0.0, hard_pix);
    let wd = gaus(dst + 1.0, hard_pix);
    let we = gaus(dst + 2.0, hard_pix);
    return (a * wa + b * wb + c * wc + d * wd + e * we) / (wa + wb + wc + wd + we);
}

// :111-115.
fn scan(pos: vec2f, off: f32, res: vec2f, hard_scan: f32) -> f32 {
    return gaus(dist(pos, res).y + off, hard_scan);
}

// :118-127.
fn tri(pos: vec2f, res: vec2f, hard_scan: f32, hard_pix: f32) -> vec3f {
    let a = horz3(pos, -1.0, res, hard_pix);
    let b = horz5(pos, 0.0, res, hard_pix);
    let c = horz3(pos, 1.0, res, hard_pix);
    let wa = scan(pos, -1.0, res, hard_scan);
    let wb = scan(pos, 0.0, res, hard_scan);
    let wc = scan(pos, 1.0, res, hard_scan);
    return a * wa + b * wb + c * wc;
}

// :138-150. Stripes two device pixels wide, red green blue, each row three pixels along from the row above.
fn shadow_mask(px: vec2u, dark: f32, light: f32) -> vec3f {
    let stripe = ((px.x + 3u * px.y) % 6u) / 2u;
    return vec3f(
        select(dark, light, stripe == 0u),
        select(dark, light, stripe == 1u),
        select(dark, light, stripe == 2u),
    );
}

fn beam(p: Panel, pos: vec2f, px: vec2f) -> vec3f {
    let lines = max(p.tube.y, 1.0);
    let res = vec2f(max(round(lines * u.head.x / u.head.y), 1.0), lines);
    var col = tri(pos, res, p.tube.z, p.tube.w);
    if (p.mask.x > 0.5) {
        col *= shadow_mask(vec2u(px), p.mask.y, p.mask.z);
    }
    // :160-161.
    return to_srgb(col * p.mask.w);
}

// The classic flat CRT, re-derived from `effect::Crt`'s description (curved glass, split channels, an aperture
// grille, scanlines, dark corners, highlight glow); the subtree look itself is drawn by the renderer fork.
fn classic(p: Panel, pos: vec2f, px: vec2f) -> vec3f {
    var c = pos * 2.0 - 1.0;
    c = c * (1.0 + p.glass.y * 0.22 * vec2f(c.y * c.y, c.x * c.x));
    let q = c * 0.5 + 0.5;
    if (max(abs(q.x - 0.5), abs(q.y - 0.5)) > 0.5) { return u.ground.rgb; }
    let split = vec2f(p.glass.z / u.head.x, 0.0);
    var col = vec3f(src_tape(q + split).r, src_tape(q).g, src_tape(q - split).b);
    // Scanlines two points apart, an aperture grille of three device pixels.
    let pitch = max(round(2.0 * u.frame.w), 2.0);
    // By whole rows: a cosine read at pixel centres two pixels apart would read zero everywhere.
    let row = 0.5 + 0.5 * cos(TAU * floor(px.y) / pitch);
    col *= 1.0 - p.glass.x * 0.6 * (1.0 - row);
    let stripe = u32(px.x) % 3u;
    let dim = 1.0 - 0.35 * p.glass.x;
    col *= vec3f(
        select(dim, 1.0, stripe == 0u),
        select(dim, 1.0, stripe == 1u),
        select(dim, 1.0, stripe == 2u),
    );
    col += p.feed.x * 0.35 * smoothstep(0.55, 1.0, luma(col)) * col;
    return col * (1.0 - p.glass.w * 0.5 * dot(c, c));
}

// Where the feed moves the picture: the tape's wobble and head-switch shear at the bottom (still), and the sync
// drop's tear below its bar (only while a burst plays).
fn feed_warp(p: Panel, pos: vec2f) -> vec2f {
    var q = pos;
    if (p.feed.y > 0.0) {
        q.x += p.feed.y * 0.0012 * sin(pos.y * 61.0);
        let low = clamp((pos.y - 0.955) / 0.045, 0.0, 1.0);
        let band = floor(pos.y * 240.0);
        q.x += p.feed.y * low * (0.012 + 0.05 * hash2(vec2f(band, 3.0), 1.0));
    }
    let env = u.burst.w * p.feed.z;
    if (env > 0.0 && pos.y >= u.burst.x) {
        q.x += u.burst.z * env * exp(-(pos.y - u.burst.x) * 7.0);
    }
    return q;
}

// What the feed adds over the tube's picture: scanlines, static, and the sync bar's noise while a burst plays.
fn feed_ink(p: Panel, col_in: vec3f, pos: vec2f) -> vec3f {
    var col = col_in;
    if (p.lines.x > 0.0) {
        col *= 1.0 - p.lines.x * step(0.5, fract(pos.y * p.lines.y));
    }
    let env = u.burst.w * p.feed.z;
    // The static holds still between bursts (the resting seed) and runs under one.
    let seed = select(u.roll.y, u.roll.x, env > 0.0);
    if (p.feed.w > 0.0) {
        col += (hash2(floor(pos * 1000.0), seed) - 0.5) * p.feed.w;
    }
    if (env > 0.0) {
        let into = (pos.y - u.burst.x) / max(u.burst.y, 1e-4);
        if (into >= 0.0 && into < 1.0) {
            let row = floor(pos.y * 480.0);
            let snow = hash2(vec2f(floor(pos.x * 320.0), row), u.roll.x);
            let streak = step(0.72, hash2(vec2f(row, 9.0), u.roll.x));
            let bar = mix(vec3f(snow * 0.55), vec3f(0.9), streak * p.feed.y);
            col = mix(col, bar, env * sin(into * 3.14159265) * 0.9);
        }
    }
    return clamp(col, vec3f(0.0), vec3f(1.0));
}

@fragment
fn fs_crt(i: FullOut) -> @location(0) vec4f {
    let p = i.pos.xy;
    let ground = vec4f(u.ground.rgb, 1.0);
    let at = floor(p / u.head.zw);
    let k = u32(at.y * u.frame.x + at.x);
    if (at.x >= u.frame.x || k >= u32(u.frame.y + 0.5)) { return ground; }
    let px = p - (at * u.head.zw + vec2f(floor(u.frame.z * 0.5)));
    if (px.x < 0.0 || px.y < 0.0 || px.x >= u.head.x || px.y >= u.head.y) { return ground; }
    let panel = u.panels[k];
    g_vhs = panel.feed.y;
    g_wrap = panel.feed.y > 0.0 || panel.feed.z > 0.0;
    let pos = feed_warp(panel, px / u.head.xy);
    let kind = u32(panel.tube.x + 0.5);
    var col: vec3f;
    if (kind == 2u) {
        col = beam(panel, pos, px);
    } else if (kind == 1u) {
        col = classic(panel, pos, px);
    } else if (g_wrap) {
        col = src_tape(pos);
    } else {
        // A plain screen with no feed is the source's own pixels.
        let s = textureLoad(src, vec2i(px), 0);
        col = s.rgb + (1.0 - s.a) * u.ground.rgb;
    }
    return vec4f(feed_ink(panel, col, px / u.head.xy), 1.0);
}
