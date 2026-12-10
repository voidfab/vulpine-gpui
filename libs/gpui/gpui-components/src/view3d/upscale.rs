//! Render scale through AMD's FSR1 (after @pmndrs/upscaler): a scene draws a smaller
//! picture, EASU (edge-adaptive spatial upsampling) brings it up to the drawable's size in an `rgba16float` picture,
//! and RCAS (robust contrast-adaptive sharpening) writes the drawable. No motion vectors, no history: one frame in, one
//! frame out, on the view's own device and encoder.
//!
//! - **The shaders** ([`EASU_WGSL`], [`RCAS_WGSL`]) are WGSL ports of `src/shaders/easu.ts` and `src/shaders/rcas.ts`
//!   in @pmndrs/upscaler (MIT, Dennis Smolek), themselves derived from AMD's FidelityFX Super Resolution 1
//!   (`ffx_fsr1.h`, MIT, Advanced Micro Devices); both notices are in `LICENSE.upscaler.txt` beside this file. RCAS
//!   here is the spatial path's: the kit's drawable holds display bytes in 0..1 (no sRGB encode), the range FSR1's
//!   limiter assumes, so no tonemap conditioning is needed; its divisions are guarded where a black or white cross ring
//!   would divide 0 by 0.
//! - **The size** ([`render_size`]): the drawable's side divided by the scale and floored, never multiplied by its
//!   reciprocal (upscaler's `resolution.ts`: `39 * (1 / 1.3)` floors to 29 where `39 / 1.3` floors to 30).
//! - **The settle rule** ([`Settle`], dormison's `SpatialScaler`): a new shape (another scale, or a resize while a
//!   scale is drawn) is drawn only once it has been asked for [`SETTLE_FRAMES`] frames in a row; until then the last
//!   shape's picture is drawn and RCAS resamples it onto the drawable. A view on its full rung (1.0) has nothing to
//!   settle and follows every resize at once, as before; while a shape settles the view draws (at most
//!   [`SETTLE_FRAMES`] frames), then rests as its scene does.
//! - **Where it is used**: the script visuals' shader ladder ([`super::shadertoy::RUNGS`]: two-thirds and half through
//!   FSR1 before quarter), and any scene wrapped in [`Scaled`] with a [`RenderScale`] handle (the receipt's three-rs
//!   tile).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use vulpine_gpui_looks::passes::shaders::TimedShaders;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// Frames in a row a new shape must be asked for before it is drawn (dormison's `settleFrames`).
pub const SETTLE_FRAMES: u32 = 12;
/// The largest scale FSR1 is drawn for (AMD's own bound: past 2x per axis EASU has too few texels to shape an edge).
pub const MAX_FSR_SCALE: f32 = 2.0;
/// RCAS's sharpness, 0..1 (1 sharpest): 0.9 is AMD's default of 0.2 stops (`exp2(-2 * (1 - s))`).
pub const SHARPNESS: f32 = 0.9;
/// EASU's output, RCAS's input.
pub const INTERMEDIATE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The picture drawn for a drawable of `display` pixels at `scale` (per axis): the side divided and floored, at least
/// one pixel; a scale at or under 1.0 draws the drawable's own size.
pub fn render_size(display: (u32, u32), scale: f32) -> (u32, u32) {
    if scale.is_nan() || scale <= 1.0 {
        return display;
    }
    let side = |d: u32| ((f64::from(d) / f64::from(scale)).floor() as u32).max(1);
    (side(display.0), side(display.1))
}

/// What a frame draws: straight into the drawable, or a smaller picture upscaled to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderSize {
    Native,
    Scaled {
        render: (u32, u32),
        display: (u32, u32),
    },
}

impl RenderSize {
    /// The shape `scale` asks for on a drawable of `display` pixels.
    pub fn wanted(display: (u32, u32), scale: f32) -> RenderSize {
        let render = render_size(display, scale);
        if render == display {
            RenderSize::Native
        } else {
            RenderSize::Scaled { render, display }
        }
    }
}

/// Dormison's settle rule: [`Settle::offer`] answers the value to use this frame; a new one is taken on the
/// [`SETTLE_FRAMES`]th frame in a row that asks for it (the first value at once).
#[derive(Clone, Debug, Default)]
pub struct Settle<T> {
    held: Option<T>,
    pending: Option<T>,
    frames: u32,
    /// Values taken after the first.
    pub changes: u64,
}

impl<T: Copy + PartialEq> Settle<T> {
    pub fn new() -> Settle<T> {
        Settle {
            held: None,
            pending: None,
            frames: 0,
            changes: 0,
        }
    }

    /// This frame asks for `wanted`; the answer is what it draws.
    pub fn offer(&mut self, wanted: T) -> T {
        let Some(held) = self.held else {
            self.held = Some(wanted);
            return wanted;
        };
        if held == wanted {
            self.pending = None;
            self.frames = 0;
            return held;
        }
        if self.pending == Some(wanted) {
            self.frames += 1;
        } else {
            self.pending = Some(wanted);
            self.frames = 1;
        }
        if self.frames < SETTLE_FRAMES {
            return held;
        }
        self.held = Some(wanted);
        self.pending = None;
        self.frames = 0;
        self.changes += 1;
        wanted
    }

    /// A value is waiting to be taken.
    pub fn settling(&self) -> bool {
        self.pending.is_some()
    }

    pub fn held(&self) -> Option<T> {
        self.held
    }
}

/// The counters a gate or a receipt reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Frames drawn straight into the drawable.
    pub native: u64,
    /// Frames drawn smaller and upscaled.
    pub upscaled: u64,
    /// Smaller pictures (and their EASU outputs) made: once per settled shape.
    pub built: u64,
}

/// The two passes' shared constants (one uniform, 32 bytes).
const CONSTANTS: &str = r#"
struct Fsr {
    // the drawn picture's size, px (EASU's input)
    render: vec2f,
    // EASU's output, px: the drawable's size the picture was built for
    mid: vec2f,
    // the drawable's size now, px (RCAS's output; differs from mid only while a resize settles; `target` is a
    // reserved word in WGSL)
    out_size: vec2f,
    // RCAS: 0..1, 1 sharpest
    sharpness: f32,
    // EASU reads its input bottom row first (a shader's buffer-pass image)
    flip: u32,
};
@group(0) @binding(0) var<uniform> c: Fsr;
"#;

/// EASU, ported from @pmndrs/upscaler's `easu.ts` (`FsrEasuF` of `ffx_fsr1.h`): a 12-tap Lanczos-like kernel turned
/// along the local luma edge and clamped to the four nearest texels; alpha rides the kernel as a fourth channel.
pub const EASU_WGSL: &str = r#"
@group(0) @binding(1) var input_color: texture_2d<f32>;
@group(0) @binding(2) var output_color: texture_storage_2d<rgba16float, write>;

fn easu_load(p: vec2i) -> vec4f {
    var q = clamp(p, vec2i(0), vec2i(c.render) - 1);
    if (c.flip != 0u) {
        q.y = i32(c.render.y) - 1 - q.y;
    }
    return textureLoad(input_color, q, 0);
}

// FSR's green-weighted luma
fn easu_luma(v: vec4f) -> f32 {
    return 0.5 * v.r + v.g + 0.5 * v.b;
}

// the gradient at one of the four nearest texels ('c' the centre of a plus: a above, b left, d right, e below)
fn easu_set(dir: ptr<function, vec2f>, len: ptr<function, f32>, w: f32,
            la: f32, lb: f32, lc: f32, ld: f32, le: f32) {
    let dc = ld - lc;
    let cb = lc - lb;
    var len_x = max(abs(dc), abs(cb));
    len_x = 1.0 / max(len_x, 1.0e-5);
    let dir_x = ld - lb;
    (*dir).x += dir_x * w;
    len_x = clamp(abs(dir_x) * len_x, 0.0, 1.0);
    len_x *= len_x;
    *len += len_x * w;
    let ec = le - lc;
    let ca = lc - la;
    var len_y = max(abs(ec), abs(ca));
    len_y = 1.0 / max(len_y, 1.0e-5);
    let dir_y = le - la;
    (*dir).y += dir_y * w;
    len_y = clamp(abs(dir_y) * len_y, 0.0, 1.0);
    len_y *= len_y;
    *len += len_y * w;
}

// one tap: the offset turned into the edge's frame, stretched, then the polynomial Lanczos2 approximation
fn easu_tap(ac: ptr<function, vec4f>, aw: ptr<function, f32>,
            off: vec2f, dir: vec2f, len: vec2f, lob: f32, clp: f32, col: vec4f) {
    var v = vec2f(off.x * dir.x + off.y * dir.y, off.x * (-dir.y) + off.y * dir.x);
    v *= len;
    let d2 = min(dot(v, v), clp);
    var wb = (2.0 / 5.0) * d2 - 1.0;
    var wa = lob * d2 - 1.0;
    wb *= wb;
    wa *= wa;
    wb = (25.0 / 16.0) * wb - (25.0 / 16.0 - 1.0);
    let w = wb * wa;
    *ac += col * w;
    *aw += w;
}

@compute @workgroup_size(8, 8)
fn easu(@builtin(global_invocation_id) gid: vec3u) {
    if (any(vec2f(gid.xy) >= c.mid)) {
        return;
    }
    var pp = (vec2f(gid.xy) + 0.5) * c.render / c.mid - 0.5;
    let fp = floor(pp);
    pp -= fp;
    let ip = vec2i(fp);
    //    b c
    //  e f g h
    //  i j k l
    //    n o
    let cb = easu_load(ip + vec2i(0, -1));
    let cc = easu_load(ip + vec2i(1, -1));
    let ce = easu_load(ip + vec2i(-1, 0));
    let cf = easu_load(ip + vec2i(0, 0));
    let cg = easu_load(ip + vec2i(1, 0));
    let ch = easu_load(ip + vec2i(2, 0));
    let ci = easu_load(ip + vec2i(-1, 1));
    let cj = easu_load(ip + vec2i(0, 1));
    let ck = easu_load(ip + vec2i(1, 1));
    let cl = easu_load(ip + vec2i(2, 1));
    let cn = easu_load(ip + vec2i(0, 2));
    let co = easu_load(ip + vec2i(1, 2));
    let lb = easu_luma(cb); let lc = easu_luma(cc);
    let le = easu_luma(ce); let lf = easu_luma(cf);
    let lg = easu_luma(cg); let lh = easu_luma(ch);
    let li = easu_luma(ci); let lj = easu_luma(cj);
    let lk = easu_luma(ck); let ll = easu_luma(cl);
    let ln = easu_luma(cn); let lo = easu_luma(co);
    var dir = vec2f(0.0);
    var len = 0.0;
    easu_set(&dir, &len, (1.0 - pp.x) * (1.0 - pp.y), lb, le, lf, lg, lj);
    easu_set(&dir, &len, pp.x * (1.0 - pp.y), lc, lf, lg, lh, lk);
    easu_set(&dir, &len, (1.0 - pp.x) * pp.y, lf, li, lj, lk, ln);
    easu_set(&dir, &len, pp.x * pp.y, lg, lj, lk, ll, lo);
    // a flat region falls back to axis-aligned with no edge strength
    let dir2 = dir * dir;
    var dir_r = dir2.x + dir2.y;
    let zro = dir_r < (1.0 / 32768.0);
    dir_r = inverseSqrt(max(dir_r, 1.0e-12));
    dir_r = select(dir_r, 1.0, zro);
    dir.x = select(dir.x, 1.0, zro);
    dir *= dir_r;
    len = len * 0.5;
    len *= len;
    let stretch = (dir.x * dir.x + dir.y * dir.y) / max(abs(dir.x), abs(dir.y));
    let len2 = vec2f(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    let lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
    let clp = 1.0 / lob;
    let min4 = min(min(cf, cg), min(cj, ck));
    let max4 = max(max(cf, cg), max(cj, ck));
    var ac = vec4f(0.0);
    var aw = 0.0;
    easu_tap(&ac, &aw, vec2f(0.0, -1.0) - pp, dir, len2, lob, clp, cb);
    easu_tap(&ac, &aw, vec2f(1.0, -1.0) - pp, dir, len2, lob, clp, cc);
    easu_tap(&ac, &aw, vec2f(-1.0, 0.0) - pp, dir, len2, lob, clp, ce);
    easu_tap(&ac, &aw, vec2f(0.0, 0.0) - pp, dir, len2, lob, clp, cf);
    easu_tap(&ac, &aw, vec2f(1.0, 0.0) - pp, dir, len2, lob, clp, cg);
    easu_tap(&ac, &aw, vec2f(2.0, 0.0) - pp, dir, len2, lob, clp, ch);
    easu_tap(&ac, &aw, vec2f(-1.0, 1.0) - pp, dir, len2, lob, clp, ci);
    easu_tap(&ac, &aw, vec2f(0.0, 1.0) - pp, dir, len2, lob, clp, cj);
    easu_tap(&ac, &aw, vec2f(1.0, 1.0) - pp, dir, len2, lob, clp, ck);
    easu_tap(&ac, &aw, vec2f(2.0, 1.0) - pp, dir, len2, lob, clp, cl);
    easu_tap(&ac, &aw, vec2f(0.0, 2.0) - pp, dir, len2, lob, clp, cn);
    easu_tap(&ac, &aw, vec2f(1.0, 2.0) - pp, dir, len2, lob, clp, co);
    let pix = min(max4, max(min4, ac / aw));
    textureStore(output_color, gid.xy, pix);
}
"#;

/// RCAS, ported from @pmndrs/upscaler's `rcas.ts` (its FSR 3.1.5 luma and lower limiter, the spatial path with no
/// conditioning): a cross of five taps, a negative lobe bounded so no tap leaves the ring's contrast, the centre's
/// alpha passed through. Drawn as a full-screen triangle into the drawable (a storage write to a BGRA drawable needs
/// a feature the layer's texture does not have).
pub const RCAS_WGSL: &str = r#"
@group(0) @binding(1) var mid_color: texture_2d<f32>;

const RCAS_LIMIT: f32 = 0.25 - (1.0 / 16.0);

struct VsOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> VsOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: VsOut;
    out.pos = vec4f(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    return out;
}

fn rcas_load(p: vec2i) -> vec4f {
    return textureLoad(mid_color, clamp(p, vec2i(0), vec2i(c.mid) - 1), 0);
}

@fragment
fn rcas(v: VsOut) -> @location(0) vec4f {
    // the drawable's pixel on the picture EASU wrote (the same pixel unless a resize is settling)
    let sp = vec2i(floor(v.pos.xy * c.mid / c.out_size));
    let b = rcas_load(sp + vec2i(0, -1)).rgb;
    let d = rcas_load(sp + vec2i(-1, 0)).rgb;
    let centre = rcas_load(sp);
    let e = centre.rgb;
    let f = rcas_load(sp + vec2i(1, 0)).rgb;
    let h = rcas_load(sp + vec2i(0, 1)).rgb;
    let bl = 0.5 * b.r + b.g + 0.5 * b.b;
    let dl = 0.5 * d.r + d.g + 0.5 * d.b;
    let el = 0.5 * e.r + e.g + 0.5 * e.b;
    let fl = 0.5 * f.r + f.g + 0.5 * f.b;
    let hl = 0.5 * h.r + h.g + 0.5 * h.b;
    let mn4 = min(min(b, d), min(f, h));
    let mx4 = max(max(b, d), max(f, h));
    let lower = clamp(el / max(min(min(bl, dl), min(fl, hl)), 1.0e-5), 0.0, 1.0);
    let hit_min = mn4 / max(4.0 * mx4, vec3f(1.0e-5)) * lower;
    let hit_max = (vec3f(1.0) - mx4) / min(4.0 * mn4 - 4.0, vec3f(-1.0e-5));
    let lobe_rgb = max(-hit_min, hit_max);
    let peak = exp2(-2.0 * (1.0 - c.sharpness));
    let lobe = max(-RCAS_LIMIT, min(max(lobe_rgb.r, max(lobe_rgb.g, lobe_rgb.b)), 0.0)) * peak;
    let rcp_l = 1.0 / (4.0 * lobe + 1.0);
    let pix = (lobe * b + lobe * d + lobe * h + lobe * f + e) * rcp_l;
    return vec4f(select(clamp(pix, vec3f(0.0), vec3f(1.0)), pix, OUTPUT_EXTENDED), centre.a);
}
"#;

/// The smaller picture and EASU's output for one settled shape.
struct Built {
    render: (u32, u32),
    display: (u32, u32),
    low: wgpu::TextureView,
    easu: wgpu::BindGroup,
    rcas: wgpu::BindGroup,
    mid: wgpu::TextureView,
}

/// Where EASU reads from: the upscaler's own smaller picture, or a picture the scene drew elsewhere.
pub enum Source<'a> {
    Low,
    Picture {
        view: &'a wgpu::TextureView,
        size: (u32, u32),
        /// Bottom row first (a shader's buffer-pass image).
        flip: bool,
    },
}

/// The timestamp indices a frame's upscale writes: EASU's start and RCAS's end in `set`.
#[derive(Clone, Copy)]
pub struct Timestamps<'a> {
    pub set: &'a wgpu::QuerySet,
    pub begin: u32,
    pub end: u32,
}

/// FSR1 for one view: its two pipelines, its constants, the settled shape's pictures.
pub struct Upscaler {
    format: wgpu::TextureFormat,
    easu: wgpu::ComputePipeline,
    rcas: wgpu::RenderPipeline,
    easu_layout: wgpu::BindGroupLayout,
    rcas_layout: wgpu::BindGroupLayout,
    constants: wgpu::Buffer,
    settle: Settle<RenderSize>,
    built: Option<Built>,
    /// RCAS's sharpness (default [`SHARPNESS`]).
    pub sharpness: f32,
    pub counts: Counts,
}

fn texture_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn uniform_entry(visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn picture(
    device: &wgpu::Device,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
    label: &str,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

impl Upscaler {
    /// The pipelines on `gpu` for a drawable of `format` (the scene draws its smaller picture in that format too).
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Upscaler {
        let device = &gpu.device;
        let easu_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fsr easu"),
            entries: &[
                uniform_entry(wgpu::ShaderStages::COMPUTE),
                texture_entry(1, wgpu::ShaderStages::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: INTERMEDIATE,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let rcas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fsr rcas"),
            entries: &[
                uniform_entry(wgpu::ShaderStages::FRAGMENT),
                texture_entry(1, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let easu_module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fsr easu"),
            source: wgpu::ShaderSource::Wgsl(format!("{CONSTANTS}{EASU_WGSL}").into()),
        });
        let rcas_module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fsr rcas"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "const OUTPUT_EXTENDED: bool = {};\n{CONSTANTS}{RCAS_WGSL}",
                    format == vulpine_gpui_surface::OutputColor::ExtendedSrgb.format()
                )
                .into(),
            ),
        });
        let easu = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("fsr easu"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fsr easu"),
                    bind_group_layouts: &[Some(&easu_layout)],
                    immediate_size: 0,
                }),
            ),
            module: &easu_module,
            entry_point: Some("easu"),
            compilation_options: Default::default(),
            cache: None,
        });
        let rcas = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fsr rcas"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fsr rcas"),
                    bind_group_layouts: &[Some(&rcas_layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &rcas_module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &rcas_module,
                entry_point: Some("rcas"),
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
        });
        let constants = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fsr constants"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Upscaler {
            format,
            easu,
            rcas,
            easu_layout,
            rcas_layout,
            constants,
            settle: Settle::new(),
            built: None,
            sharpness: SHARPNESS,
            counts: Counts::default(),
        }
    }

    /// This frame's shape for a drawable of `display` pixels at `scale`, after the settle rule.
    pub fn settle(&mut self, display: (u32, u32), scale: f32) -> RenderSize {
        self.settle.offer(RenderSize::wanted(display, scale))
    }

    /// A new shape is waiting to be drawn: the view should draw again (at most [`SETTLE_FRAMES`] frames).
    pub fn settling(&self) -> bool {
        self.settle.settling()
    }

    /// The smaller picture for `render` on a drawable of `display` pixels (made when the shape is new).
    pub fn low(&mut self, gpu: &Gpu, render: (u32, u32), display: (u32, u32)) -> wgpu::TextureView {
        let same = |b: &&Built| b.render == render && b.display == display;
        if let Some(built) = self.built.as_ref().filter(same) {
            return built.low.clone();
        }
        let device = &gpu.device;
        let low = picture(
            device,
            render,
            self.format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            "fsr low",
        );
        let mid = picture(
            device,
            display,
            INTERMEDIATE,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            "fsr easu out",
        );
        let easu = self.easu_bind(device, &low, &mid);
        let rcas = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fsr rcas"),
            layout: &self.rcas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.constants.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&mid),
                },
            ],
        });
        self.counts.built += 1;
        self.built = Some(Built {
            render,
            display,
            low: low.clone(),
            easu,
            rcas,
            mid,
        });
        low
    }

    fn easu_bind(
        &self,
        device: &wgpu::Device,
        input: &wgpu::TextureView,
        mid: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fsr easu"),
            layout: &self.easu_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.constants.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(input),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mid),
                },
            ],
        })
    }

    /// EASU from `source` into the settled shape's output, then RCAS into `target` (`target_size` pixels: the
    /// drawable now). Call after [`Upscaler::low`] made the shape's pictures; with none made it encodes nothing.
    pub fn encode(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        source: Source<'_>,
        target: &wgpu::TextureView,
        target_size: (u32, u32),
        stamps: Option<Timestamps<'_>>,
    ) {
        let Some(built) = &self.built else {
            return;
        };
        let (render, flip, other) = match source {
            Source::Low => (built.render, false, None),
            Source::Picture { view, size, flip } => (
                size,
                flip,
                Some(self.easu_bind(&gpu.device, view, &built.mid)),
            ),
        };
        let words: [u32; 8] = [
            (render.0 as f32).to_bits(),
            (render.1 as f32).to_bits(),
            (built.display.0 as f32).to_bits(),
            (built.display.1 as f32).to_bits(),
            (target_size.0.max(1) as f32).to_bits(),
            (target_size.1.max(1) as f32).to_bits(),
            self.sharpness.clamp(0.0, 1.0).to_bits(),
            u32::from(flip),
        ];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
        gpu.queue.write_buffer(&self.constants, 0, &bytes);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("fsr easu"),
                timestamp_writes: stamps.map(|s| wgpu::ComputePassTimestampWrites {
                    query_set: s.set,
                    beginning_of_pass_write_index: Some(s.begin),
                    end_of_pass_write_index: None,
                }),
            });
            pass.set_pipeline(&self.easu);
            pass.set_bind_group(0, other.as_ref().unwrap_or(&built.easu), &[]);
            pass.dispatch_workgroups(built.display.0.div_ceil(8), built.display.1.div_ceil(8), 1);
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fsr rcas"),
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
            timestamp_writes: stamps.map(|s| wgpu::RenderPassTimestampWrites {
                query_set: s.set,
                beginning_of_pass_write_index: None,
                end_of_pass_write_index: Some(s.end),
            }),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.rcas);
        pass.set_bind_group(0, &built.rcas, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.counts.upscaled += 1;
    }

    /// One frame of a scene at `scale`: straight into the drawable when the settled shape is native, else into the
    /// smaller picture (a [`Frame`] of its size, its scale factor lowered with it) and upscaled. While a new shape
    /// settles the answer is [`Wake::Frame`], so a resting scene still reaches it; then the scene's own.
    pub fn frame(
        &mut self,
        f: &mut Frame<'_>,
        scale: f32,
        draw: impl FnOnce(&mut Frame<'_>) -> Wake,
    ) -> Wake {
        let wake = match self.settle(f.size, scale) {
            RenderSize::Native => {
                self.counts.native += 1;
                draw(f)
            }
            RenderSize::Scaled { render, display } => {
                let low = self.low(f.gpu, render, display);
                let wake = {
                    let mut inner = Frame {
                        gpu: f.gpu,
                        encoder: &mut *f.encoder,
                        target: &low,
                        format: self.format,
                        size: render,
                        scale: f.scale * render.0 as f32 / display.0.max(1) as f32,
                        now: f.now,
                    };
                    draw(&mut inner)
                };
                self.encode(f.gpu, f.encoder, Source::Low, f.target, f.size, None);
                wake
            }
        };
        if self.settling() {
            Wake::Frame
        } else {
            wake
        }
    }
}

/// A render scale another thread sets (the window's control, a gate's legs): 1.0 until set.
#[derive(Clone, Debug, Default)]
pub struct RenderScale(Arc<AtomicU32>);

impl RenderScale {
    pub fn new(scale: f32) -> RenderScale {
        let handle = RenderScale::default();
        handle.set(scale);
        handle
    }

    pub fn set(&self, scale: f32) {
        self.0.store(scale.to_bits(), Relaxed);
    }

    pub fn get(&self) -> f32 {
        match f32::from_bits(self.0.load(Relaxed)) {
            s if s >= 1.0 && s.is_finite() => s,
            _ => 1.0,
        }
    }
}

/// Any scene drawn at a [`RenderScale`] through FSR1: 1.0 is the scene as it was, nothing in between.
pub struct Scaled<S> {
    pub scene: S,
    up: Upscaler,
    scale: RenderScale,
    format: wgpu::TextureFormat,
    /// Frames drawn (a gate counts the rest rule on it).
    pub frames: Arc<AtomicU64>,
}

impl<S: Scene3d> Scaled<S> {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, scene: S, scale: RenderScale) -> Scaled<S> {
        Scaled {
            scene,
            up: Upscaler::new(gpu, format),
            scale,
            format,
            frames: Arc::default(),
        }
    }

    pub fn counts(&self) -> Counts {
        self.up.counts
    }
}

impl<S: Scene3d> Scene3d for Scaled<S> {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        self.frames.fetch_add(1, Relaxed);
        let scale = self.scale.get();
        let scene = &mut self.scene;
        self.up.frame(frame, scale, |inner| scene.draw(inner))
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        self.up = Upscaler::new(gpu, format);
        self.format = format;
        self.scene.rebuild(gpu, format)
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        self.scene.deadline()
    }

    fn missed_deadline(&mut self, frame: u64, waited: std::time::Duration) {
        self.scene.missed_deadline(frame, waited);
    }
}
