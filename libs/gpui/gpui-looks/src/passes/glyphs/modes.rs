//! The glyph pass's modes past the ramp: shape fit, braille and edges.
//!
//! - **Shape** ([`super::GlyphMethod::Shape`]): one compute dispatch, one 64-lane workgroup per cell, reads the cell's
//!   8 x 8 samples of the scene, splits them into a light and a dark side, keeps the eight glyphs whose 8 x 8 masks
//!   ([`super::table::mask8`]) differ least from the light side (popcount of the XOR), and of those draws the one whose
//!   two fitted levels (the mean under its ink, the mean under its gaps) leave the least squared error. A flat cell
//!   (its samples within [`FLAT`] of each other) takes the ramp's step instead, so a flat area looks as the ramp draws
//!   it. The cell's result is kept in a buffer; a cell whose 64 samples are bit for bit the last frame's keeps it and
//!   does no work (the exact temporal skip). One render pass then draws each cell's glyph from the table's dots. The
//!   scheme is [ascii-fx](https://github.com/Amir-Abushanab/ascii-fx)'s (packages/gpu/src/shaders.ts:99-420,
//!   ALGORITHM.md §5-10, MIT), re-derived here on our own glyphs and levels: no code, font profile or constant beyond
//!   its K = 8 and its flat threshold is taken.
//! - **Braille** ([`super::GlyphMethod::Braille`]): fragment only. A cell is 2 x 4 round dots; each reads the scene
//!   under it and lights over a 2 x 4 ordered-dither threshold ([`super::table::BAYER`]); an unlit dot of a covered
//!   cell is drawn dim at its darker neighbors' level (the gap fill: no black holes inside a shape).
//!   [glyphcast](https://github.com/MrProLopstar/glyphcast)'s braille cells (renderer.ts:117-157, MPL-2.0), re-derived.
//! - **Edges** ([`super::GlyphMethod::Edges`]): fragment only. The ramp, except a cell on a strong edge (a Sobel gradient
//!   over the neighboring cells' levels) draws `-`, `\`, `|` or `/` along it ([`super::table::edge_glyph`]).
//!   glyphcast's renderer.ts:165-173, re-derived.
//!
//! Every mode draws in the look's ink on its ground, with the ramp's glow and scanline, so a change of mode changes the
//! glyphs and nothing else. The styles (half block, octant, flow) are [`super::styles`]'s; they share this module's
//! uniform block and glyph table.

use std::sync::atomic::Ordering::Relaxed;

use super::{styles, table, GlyphMethod, GlyphStyle};
use crate::passes::profile::Profiled;
use crate::passes::{wgpu, Gpu};

/// A cell whose levels span less than this is flat: it takes the ramp's step (ascii-fx's flat threshold, 15 of 255).
pub const FLAT: f32 = 15.0 / 255.0;
/// A cell whose lightest sample is under this draws nothing.
pub const EMPTY: f32 = 0.02;
/// The Sobel magnitude (in levels) over which a cell is on an edge, and the least level an edge cell has.
pub const EDGE: f32 = 0.8;
pub const EDGE_LEVEL: f32 = 0.12;

/// Words in the modes' uniform block (four vec4s, then the style: one vec4 and the palette's eight).
pub const UNIFORM_WORDS: usize = 16 + styles::STYLE_WORDS;

/// The cells a drawable of `size` pixels holds at `cell_px`: (columns, rows), a partial cell counted.
pub fn grid(size: (u32, u32), cell_px: f32) -> (u32, u32) {
    let (w, h) = (cell_px.max(1.0), cell_px.max(1.0) * 1.2);
    (
        ((size.0 as f32 / w).ceil() as u32).max(1),
        ((size.1 as f32 / h).ceil() as u32).max(1),
    )
}

/// The modes' uniform block for `look` on a drawable of `size` pixels at `scale`: the resolution, the cell, the grid,
/// the ink's mode and whether this frame may reuse last frame's cells (`fresh`: no), the ink, its ground (w: the
/// backdrop), then the style words ([`styles::style_words`]: the palette, auto-levels, `flow_t`).
pub fn uniform_words(
    look: &GlyphStyle,
    size: (u32, u32),
    scale: f32,
    fresh: bool,
    flow_t: f32,
) -> [u32; UNIFORM_WORDS] {
    let (ink, ground, mode) = look.ink.colors();
    let cell = look.cell_px(scale);
    let (cols, rows) = grid(size, cell);
    let mut w = [0u32; UNIFORM_WORDS];
    let f = |v: f32| v.to_bits();
    w[0] = f(size.0 as f32);
    w[1] = f(size.1 as f32);
    w[2] = f(cell);
    w[3] = f(cell * 1.2);
    w[4] = cols;
    w[5] = rows;
    w[6] = f(mode);
    w[7] = u32::from(fresh);
    w[8..12].copy_from_slice(&[f(ink[0]), f(ink[1]), f(ink[2]), f(1.0)]);
    let backdrop = if look.backdrop { 1.0 } else { 0.0 };
    w[12..16].copy_from_slice(&[f(ground[0]), f(ground[1]), f(ground[2]), f(backdrop)]);
    w[16..].copy_from_slice(&styles::style_words(look, flow_t));
    w
}

pub(super) const COMMON: &str = r#"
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
    res: vec2f,
    cell: vec2f,
    grid: vec2u,
    mode: f32,
    fresh: u32,
    ink: vec4f,
    ground: vec4f,
    // x the palette's kind (0 a list, 1 the cube), y its colors, z auto-levels, w seconds into the flow
    style: vec4f,
    palette: array<vec4f, 8>,
};

const RAMP_GROUND: vec3f = vec3f(0.012, 0.016, 0.035);
const RAMP_DEEP: vec3f = vec3f(0.03, 0.06, 0.32);
const RAMP_BLUE: vec3f = vec3f(0.10, 0.24, 1.0);
const RAMP_GREEN: vec3f = vec3f(0.22, 1.0, 0.53);
const RAMP_WHITE: vec3f = vec3f(0.92, 0.97, 1.0);

// The signal ramp: ground, deep blue, signal blue, acid green, white (the ramp mode's, unchanged).
fn signal(v: f32) -> vec3f {
    let x = clamp(v, 0.0, 1.0);
    if (x < 0.25) { return mix(RAMP_GROUND, RAMP_DEEP, x / 0.25); }
    if (x < 0.55) { return mix(RAMP_DEEP, RAMP_BLUE, (x - 0.25) / 0.3); }
    if (x < 0.85) { return mix(RAMP_BLUE, RAMP_GREEN, (x - 0.55) / 0.3); }
    return mix(RAMP_GREEN, RAMP_WHITE, (x - 0.85) / 0.15);
}

// A sample's level: its coverage times a floor plus its light (the ramp's rule, per sample).
fn level_of(c: vec4f) -> f32 {
    let light = dot(c.rgb, vec3f(0.299, 0.587, 0.114));
    return clamp(c.a * (0.25 + light * 1.1), 0.0, 1.0);
}

// What a pixel shows: `on` of the glyph's dot, the cell's level (the glow), the level the signal ink reads, the scene's
// own color (unpremultiplied) for the source ink; as the ramp draws it.
fn compose(p: vec2f, on: f32, level: f32, lit: f32, color: vec3f, mode: f32) -> vec4f {
    var ink = u.ink.rgb;
    if (mode > 0.5 && mode < 1.5) {
        ink = signal(0.45 + 0.55 * lit);
    } else if (mode > 1.5) {
        ink = min(color * 1.2, vec3f(1.0));
    }
    let scan = 0.9 + 0.1 * step(0.5, fract(p.y / 2.0));
    if (u.ground.w > 0.5) {
        return vec4f((u.ground.rgb + ink * on + ink * level * 0.12) * scan, 1.0);
    }
    let a = clamp(on + level * 0.12, 0.0, 1.0) * scan;
    return vec4f(ink * a, a);
}
"#;

/// The shape matcher: one workgroup of 64 per cell, writing the cell's glyph, level, lit level and color.
fn shape_compute() -> String {
    format!(
        r#"{COMMON}
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var<storage, read> table: array<vec4u>;
@group(0) @binding(4) var<storage, read_write> cells: array<vec4u>;
@group(0) @binding(5) var<storage, read_write> prev: array<u32>;
@group(0) @binding(6) var<storage, read_write> matched: atomic<u32>;

const N: u32 = {count}u;
const FLAT: f32 = {flat:?};
const EMPTY: f32 = {empty:?};

var<workgroup> w_level: array<f32, 64>;
var<workgroup> w_color: array<vec4f, 64>;
var<workgroup> w_lo: atomic<u32>;
var<workgroup> w_hi: atomic<u32>;
var<workgroup> w_min: atomic<u32>;
var<workgroup> w_max: atomic<u32>;
var<workgroup> w_same: atomic<u32>;
var<workgroup> w_skip: u32;
var<workgroup> w_score: array<u32, 64>;
var<workgroup> w_cand: array<u32, 8>;
var<workgroup> w_err: array<f32, 8>;

@compute @workgroup_size(64)
fn cs_shape(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_index) k: u32) {{
    let ci = wg.y * u.grid.x + wg.x;
    if (k == 0u) {{
        atomicStore(&w_lo, 0u);
        atomicStore(&w_hi, 0u);
        atomicStore(&w_min, 0xffffffffu);
        atomicStore(&w_max, 0u);
        atomicStore(&w_same, 0u);
    }}
    workgroupBarrier();
    // sample k: column k % 8, row k / 8 of the cell's 8 x 8 grid, at the center of its square
    let at = (vec2f(wg.xy) + (vec2f(f32(k % 8u), f32(k / 8u)) + 0.5) / 8.0) * u.cell / u.res;
    let c = textureSampleLevel(src, smp, at, 0.0);
    let packed = pack4x8unorm(c);
    let si = ci * 64u + k;
    if (prev[si] == packed) {{
        atomicAdd(&w_same, 1u);
    }}
    prev[si] = packed;
    let v = level_of(c);
    w_level[k] = v;
    w_color[k] = c;
    // (level, sample) keys: ties go to the lowest sample
    let key = u32(v * 65535.0 + 0.5);
    atomicMin(&w_min, (key << 6u) | k);
    atomicMax(&w_max, (key << 6u) | (63u - k));
    workgroupBarrier();
    if (k == 0u) {{
        // the exact temporal skip: all 64 samples as last frame's, and the cells kept since
        w_skip = select(0u, 1u, atomicLoad(&w_same) == 64u && u.fresh == 0u);
    }}
    if (workgroupUniformLoad(&w_skip) == 1u) {{
        return;
    }}
    let lo = f32(atomicLoad(&w_min) >> 6u) / 65535.0;
    let hi = f32(atomicLoad(&w_max) >> 6u) / 65535.0;
    // the light side (where ink goes): nearer the cell's lightest sample than its darkest (a tie is dark)
    if ((v - lo) * (v - lo) > (hi - v) * (hi - v)) {{
        if (k < 32u) {{
            atomicOr(&w_lo, 1u << k);
        }} else {{
            atomicOr(&w_hi, 1u << (k - 32u));
        }}
    }}
    workgroupBarrier();
    // the prefilter: each glyph's distance from the light side, in samples
    if (k < N) {{
        let g = table[k];
        w_score[k] = countOneBits(atomicLoad(&w_lo) ^ g.y) + countOneBits(atomicLoad(&w_hi) ^ g.z);
    }}
    workgroupBarrier();
    if (k == 0u) {{
        // the first eight glyphs in (distance, index) order: a later glyph goes after the equal ones
        var n = 0u;
        for (var g = 0u; g < N; g++) {{
            let s = w_score[g];
            if (n == 8u && s >= w_score[w_cand[7]]) {{
                continue;
            }}
            var pos = min(n, 7u);
            while (pos > 0u && w_score[w_cand[pos - 1u]] > s) {{
                w_cand[pos] = w_cand[pos - 1u];
                pos--;
            }}
            w_cand[pos] = g;
            n = min(n + 1u, 8u);
        }}
    }}
    workgroupBarrier();
    if (k < 8u) {{
        // the rerank: the candidate's two levels fitted (the mean under its ink, under its gaps), its squared error
        let g = table[w_cand[k]];
        var ink_sum = 0.0;
        var ink_n = 0.0;
        var gap_sum = 0.0;
        var gap_n = 0.0;
        for (var s = 0u; s < 64u; s++) {{
            let word = select(g.z, g.y, s < 32u);
            if (((word >> (s % 32u)) & 1u) == 1u) {{
                ink_sum += w_level[s];
                ink_n += 1.0;
            }} else {{
                gap_sum += w_level[s];
                gap_n += 1.0;
            }}
        }}
        let all = (ink_sum + gap_sum) / 64.0;
        let fg = select(all, ink_sum / max(ink_n, 1.0), ink_n > 0.0);
        let bg = select(all, gap_sum / max(gap_n, 1.0), gap_n > 0.0);
        var err = 0.0;
        for (var s = 0u; s < 64u; s++) {{
            let word = select(g.z, g.y, s < 32u);
            let fit = select(bg, fg, ((word >> (s % 32u)) & 1u) == 1u);
            let d = w_level[s] - fit;
            err += d * d;
        }}
        // ink on the darker side would draw the shadow lit
        if (fg < bg) {{
            err += 64.0;
        }}
        w_err[k] = err;
    }}
    workgroupBarrier();
    if (k == 0u) {{
        var sum = 0.0;
        for (var s = 0u; s < 64u; s++) {{
            sum += w_level[s];
        }}
        let mean = sum / 64.0;
        var glyph = 0u;
        if (hi < EMPTY) {{
            glyph = 0u;
        }} else if (hi - lo < FLAT) {{
            glyph = min(u32(mean * 9.99), 9u);
        }} else {{
            var best = 0u;
            for (var c = 1u; c < 8u; c++) {{
                if (w_err[c] < w_err[best]) {{
                    best = c;
                }}
            }}
            glyph = w_cand[best];
        }}
        // the color and level under the glyph's ink (the whole cell's for a blank)
        let g = table[glyph];
        var rgba = vec4f(0.0);
        var lit = 0.0;
        var lit_n = 0.0;
        for (var s = 0u; s < 64u; s++) {{
            let word = select(g.z, g.y, s < 32u);
            if (((word >> (s % 32u)) & 1u) == 1u || g.w == 0u) {{
                rgba += w_color[s];
                lit += w_level[s];
                lit_n += 1.0;
            }}
        }}
        let color = clamp(rgba.rgb / max(rgba.a, 0.01), vec3f(0.0), vec3f(1.0));
        cells[ci] = vec4u(glyph, bitcast<u32>(mean), bitcast<u32>(lit / max(lit_n, 1.0)), pack4x8unorm(vec4f(color, 1.0)));
        atomicAdd(&matched, 1u);
    }}
}}
"#,
        count = table::COUNT,
        flat = FLAT,
        empty = EMPTY,
    )
}

/// The shape mode's composite: each cell's glyph from the table's dots.
fn shape_composite() -> String {
    format!(
        r#"{COMMON}
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(3) var<storage, read> table: array<vec4u>;
@group(0) @binding(4) var<storage, read> cells: array<vec4u>;

@fragment
fn fs_shape(i: FullOut) -> @location(0) vec4f {{
    let p = i.pos.xy;
    let cell = floor(p / u.cell);
    let at = min(u32(cell.y), u.grid.y - 1u) * u.grid.x + min(u32(cell.x), u.grid.x - 1u);
    let c = cells[at];
    let local = (p - cell * u.cell) / u.cell;
    let gx = min(u32(local.x * 5.0), 4u);
    let gy = min(u32(local.y * 6.0), 5u);
    let on = f32((table[c.x].x >> (gy * 5u + gx)) & 1u);
    return compose(p, on, bitcast<f32>(c.y), bitcast<f32>(c.z), unpack4x8unorm(c.w).rgb, u.mode);
}}
"#
    )
}

/// The braille and edge modes: one fragment shader each, reading the scene.
fn fragment_modes() -> String {
    let b = table::BAYER;
    let edge = |ch: char| table::index_of(ch).expect("an edge glyph");
    format!(
        r#"{COMMON}
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var<storage, read> table: array<vec4u>;

var<private> BAYER: array<f32, 8> = array<f32, 8>({b0:?}, {b1:?}, {b2:?}, {b3:?}, {b4:?}, {b5:?}, {b6:?}, {b7:?});
var<private> EDGES: array<u32, 4> = array<u32, 4>({e0}u, {e1}u, {e2}u, {e3}u);
const PI: f32 = 3.14159265;

fn at_cell(cell: vec2f, inside: vec2f) -> vec4f {{
    return textureSampleLevel(src, smp, (cell + inside) * u.cell / u.res, 0.0);
}}

fn unpremul(c: vec4f) -> vec3f {{
    return clamp(c.rgb / max(c.a, 0.01), vec3f(0.0), vec3f(1.0));
}}

@fragment
fn fs_braille(i: FullOut) -> @location(0) vec4f {{
    let p = i.pos.xy;
    let cell = floor(p / u.cell);
    let local = (p - cell * u.cell) / u.cell;
    let spot = min(floor(local * vec2f(2.0, 4.0)), vec2f(1.0, 3.0));
    let c = at_cell(cell, (spot + 0.5) / vec2f(2.0, 4.0));
    let v = level_of(c);
    let own = level_of(at_cell(cell, vec2f(0.5)));
    var on = select(0.0, 1.0, v > BAYER[u32(spot.y) * 2u + u32(spot.x)] * 0.75);
    if (on < 0.5 && own > 0.02) {{
        // the gap fill: the neighbors darker than the cell, averaged, else half the cell's level, at half strength
        let sides = vec4f(
            level_at(cell + vec2f(-1.0, 0.0)),
            level_at(cell + vec2f(1.0, 0.0)),
            level_at(cell + vec2f(0.0, -1.0)),
            level_at(cell + vec2f(0.0, 1.0)),
        );
        let darker = step(sides, vec4f(own - 0.04));
        let n = dot(darker, vec4f(1.0));
        on = select(own * 0.5, dot(sides, darker) / max(n, 1.0), n > 0.0) * 0.5;
    }}
    // a round dot in its 2 x 4 spot, a pixel of soft edge
    let pitch = u.cell / vec2f(2.0, 4.0);
    let inside = (fract(local * vec2f(2.0, 4.0)) - 0.5) * pitch;
    let radius = min(pitch.x, pitch.y) * 0.42;
    let shape = clamp(radius - length(inside) + 0.5, 0.0, 1.0);
    return compose(p, on * shape, own, max(v, own), unpremul(c), u.mode);
}}

fn level_at(cell: vec2f) -> f32 {{
    return level_of(at_cell(cell, vec2f(0.5)));
}}

@fragment
fn fs_edges(i: FullOut) -> @location(0) vec4f {{
    let p = i.pos.xy;
    let cell = floor(p / u.cell);
    // the ramp's four taps
    var c = vec4f(0.0);
    c += at_cell(cell, vec2f(0.25, 0.25));
    c += at_cell(cell, vec2f(0.75, 0.25));
    c += at_cell(cell, vec2f(0.25, 0.75));
    c += at_cell(cell, vec2f(0.75, 0.75));
    c *= 0.25;
    let level = level_of(c);
    var g = min(u32(level * 9.99), 9u);
    // Sobel over the neighboring cells' levels
    let tl = level_at(cell + vec2f(-1.0, -1.0));
    let t = level_at(cell + vec2f(0.0, -1.0));
    let tr = level_at(cell + vec2f(1.0, -1.0));
    let l = level_at(cell + vec2f(-1.0, 0.0));
    let r = level_at(cell + vec2f(1.0, 0.0));
    let bl = level_at(cell + vec2f(-1.0, 1.0));
    let b = level_at(cell + vec2f(0.0, 1.0));
    let br = level_at(cell + vec2f(1.0, 1.0));
    let gx = (tr + 2.0 * r + br) - (tl + 2.0 * l + bl);
    let gy = (bl + 2.0 * b + br) - (tl + 2.0 * t + tr);
    if (length(vec2f(gx, gy)) > {edge:?} && level > {edge_level:?}) {{
        // the edge runs across the gradient; y is down
        let angle = atan2(gx, -gy);
        let a = angle - floor(angle / PI) * PI;
        g = EDGES[u32(round(a / (PI / 4.0))) % 4u];
    }}
    let local = (p - cell * u.cell) / u.cell;
    let gx5 = min(u32(local.x * 5.0), 4u);
    let gy6 = min(u32(local.y * 6.0), 5u);
    let on = f32((table[g].x >> (gy6 * 5u + gx5)) & 1u);
    return compose(p, on, level, level, unpremul(c), u.mode);
}}
"#,
        b0 = b[0],
        b1 = b[1],
        b2 = b[2],
        b3 = b[3],
        b4 = b[4],
        b5 = b[5],
        b6 = b[6],
        b7 = b[7],
        e0 = edge('-'),
        e1 = edge('\\'),
        e2 = edge('|'),
        e3 = edge('/'),
        edge = EDGE,
        edge_level = EDGE_LEVEL,
    )
}

/// The WGSL of each module the modes build: (label, source), for the parse test and the pipelines.
pub fn sources() -> [(&'static str, String); 3] {
    [
        ("glyph shape match", shape_compute()),
        ("glyph shape composite", shape_composite()),
        ("glyph braille edges", fragment_modes()),
    ]
}

/// One cell's result as the shape matcher keeps it: its glyph, its level, the level under its ink, its color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellFit {
    pub glyph: u32,
    pub level: f32,
    pub lit: f32,
    pub color: [u8; 4],
}

impl CellFit {
    pub fn from_words(w: [u32; 4]) -> CellFit {
        CellFit {
            glyph: w[0],
            level: f32::from_bits(w[1]),
            lit: f32::from_bits(w[2]),
            color: w[3].to_le_bytes(),
        }
    }
}

/// The shape mode's per-size buffers.
struct ShapeCells {
    grid: (u32, u32),
    cells: wgpu::Buffer,
    prev: wgpu::Buffer,
    /// The source view the match bind group reads (rebound when it changes).
    source: wgpu::TextureView,
    match_bind: wgpu::BindGroup,
    draw_bind: wgpu::BindGroup,
}

struct Shape {
    matcher: wgpu::ComputePipeline,
    composite: wgpu::RenderPipeline,
    matched: wgpu::Buffer,
    cells: Option<ShapeCells>,
}

struct Fragments {
    braille: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    /// The source the bind groups read, braille's and edges'.
    bind: Option<(wgpu::TextureView, wgpu::BindGroup, wgpu::BindGroup)>,
}

/// The modes' GPU side, each mode's pipelines built the first frame it draws.
pub struct Modes {
    format: wgpu::TextureFormat,
    uniforms: wgpu::Buffer,
    table: wgpu::Buffer,
    shape: Option<Shape>,
    fragments: Option<Fragments>,
    /// The half block, octant and flow styles.
    styles: Option<styles::Styles>,
}

pub(super) fn module(
    device: &wgpu::Device,
    label: &'static str,
    wgsl: String,
) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    })
}

pub(super) fn render_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry: &'static str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn storage(device: &wgpu::Device, label: &'static str, bytes: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.max(16),
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// What one frame of a mode needs from the pass: the source view and sampler, the look, the drawable.
pub struct Draw<'a> {
    pub device: &'a wgpu::Device,
    pub gpu: &'a Gpu,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub target: &'a wgpu::TextureView,
    pub source: &'a wgpu::TextureView,
    pub sampler: &'a wgpu::Sampler,
    pub look: GlyphStyle,
    pub size: (u32, u32),
    pub scale: f32,
    pub stamps: Option<&'a super::PassStamps>,
    /// Seconds into the flow ([`styles::FLOW_S`] once it has landed).
    pub flow_t: f32,
}

impl Modes {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Modes {
        let device = &gpu.device;
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glyph mode uniforms"),
            size: (UNIFORM_WORDS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let words = table::words();
        let table = storage(device, "glyph table", (words.len() * 4) as u64);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        gpu.queue.write_buffer(&table, 0, &bytes);
        Modes {
            format,
            uniforms,
            table,
            shape: None,
            fragments: None,
            styles: None,
        }
    }

    /// The cells the shape matcher worked out (not skipped) since the last call, read back on `gpu` (a test's and a
    /// receipt's; a window never reads it). `None` before the shape mode drew.
    pub fn take_matched(&self, gpu: &Gpu) -> Option<u32> {
        let shape = self.shape.as_ref()?;
        let words = read_words(gpu, &shape.matched, 1)?;
        gpu.queue.write_buffer(&shape.matched, 0, &[0u8; 4]);
        words.first().copied()
    }

    /// The shape mode's kept cells, read back (a test's).
    pub fn cells(&self, gpu: &Gpu) -> Option<Vec<CellFit>> {
        let cells = self.shape.as_ref()?.cells.as_ref()?;
        let n = (cells.grid.0 * cells.grid.1) as usize;
        let words = read_words(gpu, &cells.cells, n * 4)?;
        Some(
            words
                .as_chunks::<4>()
                .0
                .iter()
                .map(|w| CellFit::from_words([w[0], w[1], w[2], w[3]]))
                .collect(),
        )
    }

    /// Lets the per-size buffers and bind groups go (the look is off, or the ramp draws); the pipelines stay.
    pub fn release(&mut self) {
        if let Some(shape) = &mut self.shape {
            shape.cells = None;
        }
        if let Some(fragments) = &mut self.fragments {
            fragments.bind = None;
        }
        if let Some(styles) = &mut self.styles {
            styles.release();
        }
    }

    /// Draws one frame of `d.look` (a mode past the ramp) from `d.source` into `d.target`; the other modes' per-size
    /// buffers are let go.
    pub fn draw(&mut self, d: Draw<'_>) {
        if d.look.mode != GlyphMethod::Shape
            && let Some(shape) = &mut self.shape
        {
            shape.cells = None;
        }
        if !matches!(d.look.mode, GlyphMethod::Braille | GlyphMethod::Edges)
            && let Some(fragments) = &mut self.fragments
        {
            fragments.bind = None;
        }
        if !matches!(
            d.look.mode,
            GlyphMethod::HalfBlock | GlyphMethod::Octant | GlyphMethod::Flow
        ) && let Some(styles) = &mut self.styles
        {
            styles.release();
        }
        match d.look.mode {
            GlyphMethod::Ramp => {}
            GlyphMethod::Shape => self.draw_shape(d),
            GlyphMethod::Braille | GlyphMethod::Edges => self.draw_fragment(d),
            GlyphMethod::HalfBlock | GlyphMethod::Octant | GlyphMethod::Flow => {
                self.write_uniforms(&d, false);
                let format = self.format;
                self.styles
                    .get_or_insert_with(|| styles::Styles::new(d.device, format))
                    .draw(d, &self.uniforms, &self.table);
            }
        }
    }

    fn write_uniforms(&self, d: &Draw<'_>, fresh: bool) {
        let words = uniform_words(&d.look, d.size, d.scale, fresh, d.flow_t);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
        d.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
    }

    fn draw_shape(&mut self, d: Draw<'_>) {
        let device = d.device;
        let format = self.format;
        let shape = self.shape.get_or_insert_with(|| {
            let [(ml, mw), (cl, cw), _] = sources();
            let matcher_module = module(device, ml, mw);
            let matcher = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(ml),
                layout: None,
                module: &matcher_module,
                entry_point: Some("cs_shape"),
                compilation_options: Default::default(),
                cache: None,
            });
            let composite = render_pipeline(device, &module(device, cl, cw), "fs_shape", format);
            Shape {
                matcher,
                composite,
                matched: storage(device, "glyph cells matched", 4),
                cells: None,
            }
        });
        let grid = grid(d.size, d.look.cell_px(d.scale));
        let fresh = shape.cells.as_ref().is_none_or(|c| c.grid != grid);
        let rebind = fresh || shape.cells.as_ref().is_some_and(|c| c.source != *d.source);
        if rebind {
            let n = u64::from(grid.0) * u64::from(grid.1);
            let (cells, prev) = match shape.cells.take() {
                Some(c) if !fresh => (c.cells, c.prev),
                _ => (
                    storage(device, "glyph cells", n * 16),
                    storage(device, "glyph cell samples", n * 64 * 4),
                ),
            };
            let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            let match_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glyph shape match"),
                layout: &shape.matcher.get_bind_group_layout(0),
                entries: &[
                    entry(0, self.uniforms.as_entire_binding()),
                    entry(1, wgpu::BindingResource::TextureView(d.source)),
                    entry(2, wgpu::BindingResource::Sampler(d.sampler)),
                    entry(3, self.table.as_entire_binding()),
                    entry(4, cells.as_entire_binding()),
                    entry(5, prev.as_entire_binding()),
                    entry(6, shape.matched.as_entire_binding()),
                ],
            });
            let draw_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glyph shape composite"),
                layout: &shape.composite.get_bind_group_layout(0),
                entries: &[
                    entry(0, self.uniforms.as_entire_binding()),
                    entry(3, self.table.as_entire_binding()),
                    entry(4, cells.as_entire_binding()),
                ],
            });
            shape.cells = Some(ShapeCells {
                grid,
                cells,
                prev,
                source: d.source.clone(),
                match_bind,
                draw_bind,
            });
        }
        let cells = shape.cells.as_ref().expect("made above");
        let words = uniform_words(&d.look, d.size, d.scale, fresh, d.flow_t);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
        d.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        {
            let mut pass = d
                .encoder
                .profiled_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("glyph shape match"),
                    timestamp_writes: d.stamps.map(|t| wgpu::ComputePassTimestampWrites {
                        query_set: &t.set,
                        beginning_of_pass_write_index: Some(t.begin),
                        end_of_pass_write_index: None,
                    }),
                });
            pass.set_pipeline(&shape.matcher);
            pass.set_bind_group(0, &cells.match_bind, &[]);
            pass.dispatch_workgroups(grid.0, grid.1, 1);
        }
        let mut pass = target_pass(d.encoder, d.target, "glyph shape", d.stamps, false);
        pass.set_pipeline(&shape.composite);
        pass.set_bind_group(0, &cells.draw_bind, &[]);
        pass.draw(0..3, 0..1);
    }

    fn draw_fragment(&mut self, d: Draw<'_>) {
        self.write_uniforms(&d, false);
        let device = d.device;
        let format = self.format;
        let fragments = self.fragments.get_or_insert_with(|| {
            let [_, _, (label, wgsl)] = sources();
            let m = module(device, label, wgsl);
            Fragments {
                braille: render_pipeline(device, &m, "fs_braille", format),
                edges: render_pipeline(device, &m, "fs_edges", format),
                bind: None,
            }
        });
        // braille reads no glyph table: each pipeline has its own layout and bind group
        if fragments.bind.as_ref().is_none_or(|(v, ..)| v != d.source) {
            let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            let entries = [
                entry(0, self.uniforms.as_entire_binding()),
                entry(1, wgpu::BindingResource::TextureView(d.source)),
                entry(2, wgpu::BindingResource::Sampler(d.sampler)),
                entry(3, self.table.as_entire_binding()),
            ];
            let bind = |pipeline: &wgpu::RenderPipeline, entries: &[wgpu::BindGroupEntry<'_>]| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("glyph braille edges"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries,
                })
            };
            let braille = bind(&fragments.braille, &entries[..3]);
            let edges = bind(&fragments.edges, &entries);
            fragments.bind = Some((d.source.clone(), braille, edges));
        }
        let (_, braille, edges) = fragments.bind.as_ref().expect("made above");
        let (pipeline, bind) = if d.look.mode == GlyphMethod::Braille {
            (&fragments.braille, braille)
        } else {
            (&fragments.edges, edges)
        };
        let mut pass = target_pass(d.encoder, d.target, "glyph braille edges", d.stamps, true);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The pass that draws the cells into the drawable (cleared); `whole`: it stamps both ends (it is the frame's only
/// glyph pass), else only its end (the shape match stamped the start).
pub(super) fn target_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    label: &'static str,
    stamps: Option<&super::PassStamps>,
    whole: bool,
) -> wgpu::RenderPass<'e> {
    encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: stamps.map(|t| wgpu::RenderPassTimestampWrites {
            query_set: &t.set,
            beginning_of_pass_write_index: whole.then_some(t.begin),
            end_of_pass_write_index: Some(t.end),
        }),
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// `count` words of `buffer` (a storage buffer with COPY_SRC), copied out and read back, waiting for the GPU.
fn read_words(gpu: &Gpu, buffer: &wgpu::Buffer, count: usize) -> Option<Vec<u32>> {
    let device = &gpu.device;
    let bytes = (count * 4) as u64;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glyph readback"),
        size: bytes.max(4),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("glyph readback"),
    });
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, bytes);
    gpu.queue.submit([encoder.finish()]);
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = done.clone();
    staging
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |r| flag.store(r.is_ok(), Relaxed));
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    if !done.load(Relaxed) {
        return None;
    }
    let words = {
        let data = staging.slice(..).get_mapped_range().ok()?;
        data.as_chunks::<4>()
            .0
            .iter()
            .take(count)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    };
    staging.unmap();
    Some(words)
}
