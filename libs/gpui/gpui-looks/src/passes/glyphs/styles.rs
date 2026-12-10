//! The glyph pass's round-5 styles (the ASCII and glyph-pass family, judged by eye in the visuals
//! showcase): two block styles that draw a cell as colored pixels snapped to a small palette, and a flow that streams
//! the scene down its own columns.
//!
//! - **Half block** ([`super::GlyphMethod::HalfBlock`]): a cell is two pixels, its upper half and its lower half (a
//!   terminal's `▀`, its ink the upper color and its ground the lower), each the scene's color under it (four taps)
//!   snapped to the look's [`BlockColors`] by the redmean distance. A colored pixel-art picture made of text cells.
//!   react-ascii-play's double-resolution cells and palette snap (camera_double_res.js:20-48, canvas.js:353-402,
//!   Apache-2.0), re-derived: no code is taken.
//! - **Octant** ([`super::GlyphMethod::Octant`]): a cell is 2 x 4 blocks (a terminal's octant characters). The cell's eight
//!   samples split at the middle of their lightest and darkest light into two groups; each block takes its group's
//!   mean color, snapped, so a cell shows at most two colors as a terminal cell does. A flat cell is one color.
//!   shepherd's octant mosaic, re-derived.
//! - **Flow** ([`super::GlyphMethod::Flow`]): the ramp, except for [`FLOW_S`] after the look changes each column
//!   streams the scene down 1 to 3 whole screens (an ease in and out) and a drop of random glyphs falls down it; then
//!   the column has made whole laps, the drops are gone and the frame is the still ramp's, and the pass rests. aniso's
//!   "matrix" column scroll (components/ascii-effect/fragment.glsl:38-41, MIT), re-derived with a landing.
//!   [`super::GlyphControl::hold_flow`] keeps it streaming in waves (a model thinking) until it is let go (the reply
//!   starts), then the running wave lands ([`flow_clock`]).
//! - **Auto-levels** ([`super::GlyphStyle::auto_levels`], the block styles): one compute dispatch finds the frame's darkest
//!   and lightest covered light; the snap then reads each color stretched over that range, so a dim frame still
//!   reaches the palette's light end (react-ascii-play's `normalizeGray`, per frame on the GPU).
//!
//! Library-shaped: the palettes are plain sRGB-encoded colors and the passes read only the kit's [`super::GlyphStyle`].

use super::modes::{self, Draw, COMMON};
use super::{BlockColors, GlyphMethod, GlyphStyle};
use crate::passes::profile::Profiled;
use crate::passes::wgpu;

/// How long a flow runs, seconds, before the columns land on the still ramp (aniso's "2 s, then resting").
pub const FLOW_S: f64 = 2.0;
/// The most colors a palette holds in the uniform block.
pub const PALETTE_MAX: usize = 8;
/// Words of the style block: one vec4 (the palette's kind and count, auto-levels, the flow's time), the palette.
pub const STYLE_WORDS: usize = 4 + PALETTE_MAX * 4;
/// A flow drop's trail, in cells.
pub const TRAIL: f32 = 7.0;

const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

/// The signal ramp's five stops (the glyph pass's `signal`: ground, deep blue, signal blue, acid green, white).
pub const SIGNAL5: [[f32; 3]; 5] = [
    [0.012, 0.016, 0.035],
    [0.03, 0.06, 0.32],
    [0.10, 0.24, 1.0],
    [0.22, 1.0, 0.53],
    [0.92, 0.97, 1.0],
];
/// Four greens of a reflective handheld screen, darkest first.
pub const HANDHELD4: [[f32; 3]; 4] = [hex(0x0f380f), hex(0x306230), hex(0x8bac0f), hex(0x9bbc0f)];
/// The four-color graphics card's high palette: black, cyan, magenta, white.
pub const CGA4: [[f32; 3]; 4] = [hex(0x000000), hex(0x55ffff), hex(0xff55ff), hex(0xffffff)];
/// The cube's ground (its colors are [`CUBE_LEVELS`] per channel).
pub const CUBE_GROUND: [[f32; 3]; 1] = [[0.0, 0.0, 0.0]];
/// A 256-color terminal's six levels a channel.
pub const CUBE_LEVELS: [f32; 6] = [
    0.0,
    95.0 / 255.0,
    135.0 / 255.0,
    175.0 / 255.0,
    215.0 / 255.0,
    1.0,
];

/// The flow's time `elapsed` seconds after its wave began, and whether a new wave begins now. A wave runs [`FLOW_S`]
/// and lands on the still ramp; while `held`, a wave that has landed begins again at once (a landed frame and a wave's
/// first frame are the same still ramp, so the loop shows no seam); let go, it stays landed.
pub(crate) fn flow_clock(elapsed: f64, held: bool) -> (f32, bool) {
    let elapsed = elapsed.max(0.0);
    if elapsed < FLOW_S {
        return (elapsed as f32, false);
    }
    if held {
        (0.0, true)
    } else {
        (FLOW_S as f32, false)
    }
}

/// The redmean distance (squared) between two sRGB-encoded colors in 0..1: red, green and blue weighted by how red
/// the pair is ((2 + r̄)·ΔR² + 4·ΔG² + (3 − r̄)·ΔB², the 0..255 formula's weights at this scale). The shader's rule.
pub fn redmean(a: [f32; 3], b: [f32; 3]) -> f32 {
    let r = (a[0] + b[0]) * 0.5;
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (2.0 + r) * d[0] * d[0] + 4.0 * d[1] * d[1] + (3.0 - r) * d[2] * d[2]
}

/// `c` snapped to `palette`: the nearest color by [`redmean`] (the first on a tie), or for the cube each channel's
/// nearest level. The shader's rule, for tests.
pub fn snap(c: [f32; 3], palette: BlockColors) -> [f32; 3] {
    if palette == BlockColors::Cube {
        return c.map(|v| {
            CUBE_LEVELS.into_iter().fold(0.0f32, |best, l| {
                if (v - l).abs() < (v - best).abs() {
                    l
                } else {
                    best
                }
            })
        });
    }
    let colors = palette.colors();
    let mut best = colors[0];
    for &p in &colors[1..] {
        if redmean(c, p) < redmean(c, best) {
            best = p;
        }
    }
    best
}

/// The style block for `look`, `flow_t` seconds into a flow: the palette's kind (0 a list, 1 the cube) and its count,
/// auto-levels, the flow's time, then the palette's colors (the rest zero).
pub fn style_words(look: &GlyphStyle, flow_t: f32) -> [u32; STYLE_WORDS] {
    let colors = look.palette.colors();
    let cube = if look.palette == BlockColors::Cube {
        1.0
    } else {
        0.0
    };
    let levels = if look.auto_levels { 1.0 } else { 0.0 };
    let mut w = [0u32; STYLE_WORDS];
    let head = [cube, colors.len().min(PALETTE_MAX) as f32, levels, flow_t];
    for (slot, v) in w.iter_mut().zip(head) {
        *slot = v.to_bits();
    }
    for (k, c) in colors.iter().take(PALETTE_MAX).enumerate() {
        let at = 4 + k * 4;
        w[at..at + 4].copy_from_slice(&[
            c[0].to_bits(),
            c[1].to_bits(),
            c[2].to_bits(),
            1f32.to_bits(),
        ]);
    }
    w
}

const SHARED: &str = r#"
const EMPTY: f32 = {empty:?};
const FLAT: f32 = {flat:?};

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.299, 0.587, 0.114));
}

// The scene at a drawable pixel (the source is smaller; the sampler blends).
fn tap(at: vec2f) -> vec4f {
    return textureSampleLevel(src, smp, at / u.res, 0.0);
}

// A premultiplied color over the palette's ground.
fn over(c: vec4f) -> vec3f {
    return c.rgb + (1.0 - c.a) * u.palette[0].rgb;
}
"#;

/// [`SHARED`] with the modes' empty and flat thresholds written in.
fn shared() -> String {
    SHARED
        .replace("{empty:?}", &format!("{:?}", modes::EMPTY))
        .replace("{flat:?}", &format!("{:?}", modes::FLAT))
}

/// The fragment styles: half block, octant, flow.
fn fragment_styles() -> String {
    let shared = shared();
    let cube = CUBE_LEVELS.map(|l| format!("{l:?}")).join(", ");
    format!(
        r#"{COMMON}
{shared}
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var<storage, read> table: array<vec4u>;
@group(0) @binding(5) var<storage, read> levels: array<u32, 2>;

const FLOW_S: f32 = {flow:?};
const TRAIL: f32 = {trail:?};
const PI: f32 = 3.14159265;
var<private> CUBE: array<f32, 6> = array<f32, 6>({cube});

// Auto-levels: the color stretched over the frame's covered light (no stretch when off or when the frame is flat).
fn stretched(rgb: vec3f) -> vec3f {{
    let lo = f32(levels[0]) / 65535.0;
    let hi = f32(levels[1]) / 65535.0;
    if (u.style.z < 0.5 || hi - lo < 0.02) {{
        return rgb;
    }}
    return clamp((rgb - lo) / (hi - lo), vec3f(0.0), vec3f(1.0));
}}

fn redmean(a: vec3f, b: vec3f) -> f32 {{
    let r = (a.r + b.r) * 0.5;
    let d = a - b;
    return (2.0 + r) * d.r * d.r + 4.0 * d.g * d.g + (3.0 - r) * d.b * d.b;
}}

fn snap(rgb: vec3f) -> vec3f {{
    if (u.style.x > 0.5) {{
        var out = vec3f(0.0);
        for (var ch = 0u; ch < 3u; ch++) {{
            var best = 0.0;
            for (var k = 1u; k < 6u; k++) {{
                if (abs(rgb[ch] - CUBE[k]) < abs(rgb[ch] - best)) {{
                    best = CUBE[k];
                }}
            }}
            out[ch] = best;
        }}
        return out;
    }}
    var best = u.palette[0].rgb;
    var err = redmean(rgb, best);
    for (var k = 1u; k < u32(u.style.y); k++) {{
        let e = redmean(rgb, u.palette[k].rgb);
        if (e < err) {{
            err = e;
            best = u.palette[k].rgb;
        }}
    }}
    return best;
}}

// One block: the scene's color under it snapped, or where nothing is drawn the ground (an opaque screen) or nothing.
fn block(c: vec4f) -> vec4f {{
    if (c.a < EMPTY) {{
        if (u.ground.w > 0.5) {{
            return vec4f(u.palette[0].rgb, 1.0);
        }}
        return vec4f(0.0);
    }}
    return vec4f(snap(stretched(over(c))), 1.0);
}}

@fragment
fn fs_half(i: FullOut) -> @location(0) vec4f {{
    let p = i.pos.xy;
    let cell = floor(p / u.cell);
    let local = (p - cell * u.cell) / u.cell;
    // the upper or the lower half, four taps inside it
    let half = select(0.25, 0.75, local.y >= 0.5);
    let at = (cell + vec2f(0.5, half)) * u.cell;
    let d = u.cell * vec2f(0.25, 0.125);
    let c = (tap(at + vec2f(-d.x, -d.y)) + tap(at + vec2f(d.x, -d.y)) + tap(at + vec2f(-d.x, d.y))
        + tap(at + vec2f(d.x, d.y))) * 0.25;
    return block(c);
}}

@fragment
fn fs_octant(i: FullOut) -> @location(0) vec4f {{
    let p = i.pos.xy;
    let cell = floor(p / u.cell);
    let local = (p - cell * u.cell) / u.cell;
    let spot = min(floor(local * vec2f(2.0, 4.0)), vec2f(1.0, 3.0));
    let me = u32(spot.y) * 2u + u32(spot.x);
    var c: array<vec4f, 8>;
    var v: array<f32, 8>;
    var lo = 2.0;
    var hi = -1.0;
    var total = vec4f(0.0);
    for (var k = 0u; k < 8u; k++) {{
        let s = vec2f(f32(k % 2u), f32(k / 2u));
        c[k] = tap((cell + (s + 0.5) / vec2f(2.0, 4.0)) * u.cell);
        v[k] = luma(over(c[k]));
        lo = min(lo, v[k]);
        hi = max(hi, v[k]);
        total += c[k];
    }}
    if (hi - lo < FLAT) {{
        return block(total / 8.0);
    }}
    // the block's group: the samples on its side of the middle light, their mean color
    let mid = (lo + hi) * 0.5;
    let light = v[me] > mid;
    var sum = vec4f(0.0);
    var n = 0.0;
    for (var k = 0u; k < 8u; k++) {{
        if ((v[k] > mid) == light) {{
            sum += c[k];
            n += 1.0;
        }}
    }}
    return block(sum / max(n, 1.0));
}}

fn hash(x: u32) -> u32 {{
    var h = x * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return (h >> 22u) ^ h;
}}

fn unit(x: u32) -> f32 {{
    return f32(hash(x) >> 8u) / 16777216.0;
}}

@fragment
fn fs_flow(i: FullOut) -> @location(0) vec4f {{
    let p = i.pos.xy;
    let cell = floor(p / u.cell);
    let x = clamp(u.style.w / FLOW_S, 0.0, 1.0);
    let col = u32(max(cell.x, 0.0));
    let rows = max(u.grid.y, 1u);
    // the column streams 1 to 3 whole screens down (eased), so it lands where it began
    var shift = 0u;
    if (x < 1.0) {{
        let laps = 1.0 + floor(unit(col) * 3.0);
        let e = x * x * (3.0 - 2.0 * x);
        shift = u32(floor(e * laps * f32(rows))) % rows;
    }}
    let origin = vec2f(cell.x, f32((u32(max(cell.y, 0.0)) + rows - shift) % rows));
    // the ramp's four taps, at the cell the column brings here
    var c = vec4f(0.0);
    c += tap((origin + vec2f(0.25, 0.25)) * u.cell);
    c += tap((origin + vec2f(0.75, 0.25)) * u.cell);
    c += tap((origin + vec2f(0.25, 0.75)) * u.cell);
    c += tap((origin + vec2f(0.75, 0.75)) * u.cell);
    c *= 0.25;
    var level = level_of(c);
    var g = min(u32(level * 9.99), 9u);
    var color = clamp(c.rgb / max(c.a, 0.01), vec3f(0.0), vec3f(1.0));
    if (x < 1.0) {{
        // a drop a column: a bright head, a trail of random glyphs fading behind it, gone as the flow lands
        let env = sin(PI * x);
        let span = f32(rows) + TRAIL;
        let speed = 0.35 + 0.5 * unit(col + 104729u);
        let head = fract(unit(col + 7919u) + u.style.w * speed) * span;
        let d = head - cell.y;
        if (d >= 0.0 && d < TRAIL) {{
            let rain = (1.0 - d / TRAIL) * env;
            if (rain > level) {{
                level = rain;
                let tick = u32(u.style.w * 15.0);
                g = select(3u + hash(col * 977u + u32(max(cell.y, 0.0)) * 131u + tick) % 7u, 9u, d < 1.0);
                color = RAMP_GREEN;
            }}
        }}
    }}
    let local = (p - cell * u.cell) / u.cell;
    let gx = min(u32(local.x * 5.0), 4u);
    let gy = min(u32(local.y * 6.0), 5u);
    let on = f32((table[g].x >> (gy * 5u + gx)) & 1u);
    return compose(p, on, level, level, color, u.mode);
}}
"#,
        flow = FLOW_S as f32,
        trail = TRAIL,
    )
}

/// Auto-levels: the frame's darkest and lightest covered light, over the octant grid's samples.
fn levels_compute() -> String {
    let shared = shared();
    format!(
        r#"{COMMON}
{shared}
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(5) var<storage, read_write> levels: array<atomic<u32>, 2>;

@compute @workgroup_size(8, 8)
fn cs_levels(@builtin(global_invocation_id) id: vec3u) {{
    let n = u.grid * vec2u(2u, 4u);
    if (id.x >= n.x || id.y >= n.y) {{
        return;
    }}
    let at = (vec2f(id.xy) + 0.5) * u.cell / vec2f(2.0, 4.0);
    if (at.x >= u.res.x || at.y >= u.res.y) {{
        return;
    }}
    let c = tap(at);
    if (c.a < EMPTY) {{
        return;
    }}
    let key = u32(clamp(luma(over(c)), 0.0, 1.0) * 65535.0 + 0.5);
    atomicMin(&levels[0], key);
    atomicMax(&levels[1], key);
}}
"#
    )
}

/// The WGSL of each module the styles build: (label, source), for the parse test and the pipelines.
pub fn sources() -> [(&'static str, String); 2] {
    [
        ("glyph styles", fragment_styles()),
        ("glyph levels", levels_compute()),
    ]
}

/// The styles' bind groups for one source view.
struct Binds {
    source: wgpu::TextureView,
    half: wgpu::BindGroup,
    octant: wgpu::BindGroup,
    flow: wgpu::BindGroup,
    levels: wgpu::BindGroup,
}

/// The styles' GPU side: their pipelines (built together the first frame one draws), the levels buffer, the binds.
pub struct Styles {
    half: wgpu::RenderPipeline,
    octant: wgpu::RenderPipeline,
    flow: wgpu::RenderPipeline,
    levels_pipeline: wgpu::ComputePipeline,
    levels: wgpu::Buffer,
    binds: Option<Binds>,
}

impl Styles {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Styles {
        let [(fl, fw), (ll, lw)] = sources();
        let fragments = modes::module(device, fl, fw);
        let levels_module = modes::module(device, ll, lw);
        Styles {
            half: modes::render_pipeline(device, &fragments, "fs_half", format),
            octant: modes::render_pipeline(device, &fragments, "fs_octant", format),
            flow: modes::render_pipeline(device, &fragments, "fs_flow", format),
            levels_pipeline: device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(ll),
                layout: None,
                module: &levels_module,
                entry_point: Some("cs_levels"),
                compilation_options: Default::default(),
                cache: None,
            }),
            levels: modes::storage(device, "glyph levels", 8),
            binds: None,
        }
    }

    /// Lets the bind groups go (the look is off, or another mode draws); the pipelines stay.
    pub fn release(&mut self) {
        self.binds = None;
    }

    fn binds(&mut self, d: &Draw<'_>, uniforms: &wgpu::Buffer, table: &wgpu::Buffer) -> &Binds {
        if self.binds.as_ref().is_none_or(|b| b.source != *d.source) {
            let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            let u = || entry(0, uniforms.as_entire_binding());
            let src = || entry(1, wgpu::BindingResource::TextureView(d.source));
            let smp = || entry(2, wgpu::BindingResource::Sampler(d.sampler));
            let levels = || entry(5, self.levels.as_entire_binding());
            let group = |layout: wgpu::BindGroupLayout, entries: &[wgpu::BindGroupEntry<'_>]| {
                d.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("glyph styles"),
                    layout: &layout,
                    entries,
                })
            };
            let blocks = [u(), src(), smp(), levels()];
            let binds = Binds {
                source: d.source.clone(),
                half: group(self.half.get_bind_group_layout(0), &blocks),
                octant: group(self.octant.get_bind_group_layout(0), &blocks),
                flow: group(
                    self.flow.get_bind_group_layout(0),
                    &[u(), src(), smp(), entry(3, table.as_entire_binding())],
                ),
                levels: group(self.levels_pipeline.get_bind_group_layout(0), &blocks),
            };
            self.binds = Some(binds);
        }
        self.binds.as_ref().expect("made above")
    }

    /// Draws one frame of `d.look` (half block, octant or flow; the modes' uniforms already written) into `d.target`.
    pub fn draw(&mut self, d: Draw<'_>, uniforms: &wgpu::Buffer, table: &wgpu::Buffer) {
        let levels = d.look.mode.paletted() && d.look.auto_levels;
        if levels {
            d.gpu.queue.write_buffer(
                &self.levels,
                0,
                &[u32::MAX.to_le_bytes(), 0u32.to_le_bytes()].concat(),
            );
        }
        let binds = self.binds(&d, uniforms, table);
        let (half, octant, flow, levels_bind) = (
            binds.half.clone(),
            binds.octant.clone(),
            binds.flow.clone(),
            binds.levels.clone(),
        );
        if levels {
            let grid = modes::grid(d.size, d.look.cell_px(d.scale));
            let mut pass = d
                .encoder
                .profiled_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("glyph levels"),
                    timestamp_writes: d.stamps.map(|t| wgpu::ComputePassTimestampWrites {
                        query_set: &t.set,
                        beginning_of_pass_write_index: Some(t.begin),
                        end_of_pass_write_index: None,
                    }),
                });
            pass.set_pipeline(&self.levels_pipeline);
            pass.set_bind_group(0, &levels_bind, &[]);
            pass.dispatch_workgroups((grid.0 * 2).div_ceil(8), (grid.1 * 4).div_ceil(8), 1);
        }
        let (pipeline, bind) = match d.look.mode {
            GlyphMethod::HalfBlock => (&self.half, half),
            GlyphMethod::Octant => (&self.octant, octant),
            _ => (&self.flow, flow),
        };
        let mut pass = modes::target_pass(d.encoder, d.target, "glyph styles", d.stamps, !levels);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
