//! The model's work as a lattice, drawn at half resolution: a design concept made the kit's, for any
//! window that observes a session.
//!
//! - **What it draws.** Nodes on a jittered grid, each tied to its right, lower and (one in two) diagonal neighbor.
//!   While the provider is waited on, a slow amber sweep crosses the lattice; a tool call rings out from the hub node
//!   (one set of rings per call); the reply's tokens run fast and white along the edges, as many as its rate; pulses
//!   run along the edges while the model works. When the reply is done the lattice dims over [`REST_FADE_S`] and
//!   rests: a dim, still lattice, 0 frames.
//! - **Fed from what the window already observes.** The window reduces its observed frames to a [`Reading`] (what
//!   the newest turn is doing, its tool calls so far, how much reply text has arrived) and hands each one to
//!   [`LatticeView::observe`]. The [`Observations`] keeps when each changed and answers what to draw ([`Drive`]) and
//!   whether to draw again; it is pure, so the tests drive it with numbers.
//! - **At half resolution.** The showcase measured the lattice at 5.3 to 6.3 ms of GPU a frame at 1680 x 1300 px.
//!   Here it is drawn into a texture of [`RESOLUTION`] the drawable's size (a quarter of the pixels) and scaled up by
//!   one linear blit ([`Renderer::encode`]); `resolution: 1.0` draws it straight into the drawable, for the receipt's
//!   comparison. The procedure is integer-hashed (PCG), so a capture is the same on every Metal GPU within the native
//!   gate's tolerance.
//! - **At rest it draws nothing.** The scene answers [`Wake::Idle`] once the fade is done, and a stale turn (no new
//!   frame for [`STALE_S`] while it seems to work: a dropped link, a turn whose end never came) rests too, so a lost
//!   frame never keeps the GPU busy. [`Movement::Still`] (Reduce Motion) draws one still frame per change;
//!   [`Movement::Canary`] never rests, for an idle test that must catch it. [`LatticeView::set_paused`] keeps a hidden
//!   window's lattice from drawing.
//! - **Off screen too.** [`render_offscreen`] draws one [`Drive`] into a texture and reads it back as RGBA bytes, with
//!   no window: the native gate's states (`tests/lattice_gate.rs`) use it, and the bench (`examples/lattice_bench.rs`,
//!   the driver's GPU time a frame, full against half resolution) draws with the same [`Renderer`].
//! - **Counted.** [`snapshot`] reads the process's lattices from any thread (opened, open, frames drawn, moving), for
//!   a window's on-demand journal; nothing counts on a clock.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{ElementId, Window};

use vulpine_gpui_components::a11y::{Name, Node};
use vulpine_gpui_components::view3d::View3d;
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, FrameWaker, Gpu, Options, Scene3d, Stats, Wake};

/// The share of the drawable's width and height the lattice is drawn at (a quarter of the pixels).
pub const RESOLUTION: f32 = 0.5;
/// Floats in the uniform block (nine vec4s).
pub const UNIFORM_FLOATS: usize = 36;
// The lattice's rules (the work, the readings, the drive, the observations over time, the colors) live in
// vulpine-gpui-looks' `lattice`, so a host without the 3D view (a phone, through `lattice::dots`) draws the same
// lattice; they are re-exported here.
use vulpine_gpui_looks::lattice::JITTER;
pub use vulpine_gpui_looks::lattice::{
    states, Animating, Drive, LatticeColors, Observations, Reading, Work, CELL_PT, FULL_RATE,
    REST_FADE_S, STALE_S, TOKEN_TAIL_S, TOOL_RING_S,
};

// How a lattice moves: `Live` pulses while the model works, fades to rest, then draws nothing; `Still` (Reduce Motion)
// draws one still frame per change (lit while the model works, dim at rest); `Canary` never rests, the idle test's
// canary, which must be caught. It is the kit's script-picture type; callers name it at its home,
// `vulpine_gpui_components::view3d::prims::Movement`.
use vulpine_gpui_components::view3d::prims::Movement;

/// The observations read as the 3D view's scene reads them: what to draw at `now` and whether it wakes again.
pub trait Waking {
    fn look(&self, now: f64, motion: Movement) -> (Drive, Wake);
}

impl Waking for Observations {
    fn look(&self, now: f64, motion: Movement) -> (Drive, Wake) {
        let pace = match motion {
            Movement::Live => Animating::Live,
            Movement::Still => Animating::Still,
            Movement::Canary => Animating::Canary,
        };
        let (drive, moving) = self.drive(now, pace);
        (drive, if moving { Wake::Frame } else { Wake::Idle })
    }
}

/// The uniform block for a lattice drawn into `size` pixels at `scale` pixels per point.
pub fn uniform_floats(
    look: &Drive,
    palette: &LatticeColors,
    size: (u32, u32),
    scale: f32,
) -> [f32; UNIFORM_FLOATS] {
    let mut u = [0.0f32; UNIFORM_FLOATS];
    let head = [
        [size.0 as f32, size.1 as f32, scale, look.time],
        [look.activity, look.tool, look.tokens, look.glow],
        [look.wait, CELL_PT, JITTER, 0.0],
        palette.ground,
        palette.edge,
        palette.pulse,
        palette.tool,
        palette.token,
        palette.wait,
    ];
    for (i, v) in head.iter().flatten().enumerate() {
        u[i] = *v;
    }
    u
}

/// The size a drawable of `size` pixels is drawn at, at `resolution` (at least one pixel each way).
pub fn low_size(size: (u32, u32), resolution: f32) -> (u32, u32) {
    let r = resolution.clamp(0.1, 1.0);
    (
        ((size.0 as f32 * r).round() as u32).max(1),
        ((size.1 as f32 * r).round() as u32).max(1),
    )
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

/// The process's lattices, from any thread.
#[derive(Debug)]
struct Counts {
    opened: AtomicU64,
    open: AtomicU64,
    draws: AtomicU64,
    moving: AtomicU64,
}

static COUNTS: Counts = Counts {
    opened: AtomicU64::new(0),
    open: AtomicU64::new(0),
    draws: AtomicU64::new(0),
    moving: AtomicU64::new(0),
};

/// A reading of the process's lattices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Snapshot {
    /// Lattice views opened since the process started.
    pub opened: u64,
    /// Lattice views open now.
    pub open: u64,
    /// Frames the lattices drew (each one presented unless the layer had no drawable).
    pub draws: u64,
    /// Lattices whose last answer was a frame (0: every lattice rests).
    pub moving: u64,
}

/// The process's lattices now.
pub fn snapshot() -> Snapshot {
    Snapshot {
        opened: COUNTS.opened.load(Relaxed),
        open: COUNTS.open.load(Relaxed),
        draws: COUNTS.draws.load(Relaxed),
        moving: COUNTS.moving.load(Relaxed),
    }
}

/// Counts a view open for its life.
struct OpenGuard;

impl OpenGuard {
    fn new() -> OpenGuard {
        COUNTS.opened.fetch_add(1, Relaxed);
        COUNTS.open.fetch_add(1, Relaxed);
        OpenGuard
    }
}

impl Drop for OpenGuard {
    fn drop(&mut self) {
        COUNTS.open.fetch_sub(1, Relaxed);
    }
}

/// The shader as compiled: vulpine-gpui-motion's integer hash (`pcg`) before [`SHADER`].
fn shader() -> String {
    format!("{}\n{SHADER}", vulpine_gpui_motion::wgsl::NOISE)
}

const SHADER: &str = r#"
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
    a: vec4f,      // picture px (w, h), px per point, the pulses' clock (s)
    b: vec4f,      // activity, the tool's rings' age (s; < 0 none), tokens, glow
    c: vec4f,      // the provider wait, a cell (pt), the node jitter, unused
    ground: vec4f,
    edge: vec4f,
    pulse: vec4f,
    tool: vec4f,
    token: vec4f,
    wait: vec4f,
};
@group(0) @binding(0) var<uniform> u: U;

// PCG: integer hashes, the same on every GPU; `pcg` and `hash_unit` (0..1 from a hash's top 24 bits) are
// vulpine-gpui-motion's (noise.wgsl, before this text).

// one hash per cell: its node's jitter (bits 0-14 and 16-30) and whether it has a diagonal (bit 15)
fn cell_hash(c: vec2i) -> u32 {
    return pcg(bitcast<u32>(c.x) ^ pcg(bitcast<u32>(c.y) + 2654435769u));
}

fn node_at(c: vec2i, h: u32) -> vec2f {
    let j = vec2f(f32(h & 32767u), f32((h >> 16u) & 32767u)) / 32767.0 - 0.5;
    return vec2f(c) + 0.5 + j * u.c.z;
}

// (distance, position along) from p to the segment a-b
fn seg(p: vec2f, a: vec2f, b: vec2f) -> vec2f {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / dot(ab, ab), 0.0, 1.0);
    return vec2f(length(p - a - ab * t), t);
}

// a beat's hash: the edge's hash mixed with the beat's number
fn beat_unit(e: u32, beat: f32, salt: u32) -> f32 {
    return hash_unit(pcg(e ^ (bitcast<u32>(i32(floor(beat))) * 2246822519u + salt)));
}

@fragment
fn fs_lattice(i: FullOut) -> @location(0) vec4f {
    let res = u.a.xy;
    let cell = max(u.c.y * u.a.z, 1.0);
    let p = i.pos.xy / cell;
    let px = 1.0 / cell;
    let c0 = vec2i(floor(p));
    let time = u.a.w;
    let activity = u.b.x;
    let tokens = u.b.z;
    let glow = u.b.w;
    // the 4 x 4 nodes around this cell, each hashed once (the 3 x 3 cells below own every edge that can reach p)
    var hs: array<u32, 16>;
    var ns: array<vec2f, 16>;
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let c = c0 + vec2i(x - 1, y - 1);
            let h = cell_hash(c);
            hs[y * 4 + x] = h;
            ns[y * 4 + x] = node_at(c, h);
        }
    }
    var edge = 0.0;
    var dots = 0.0;
    var pulse = vec3f(0.0);
    let reach = 2.5 * px;
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            let at = y * 4 + x;
            let a = ns[at];
            let h = hs[at];
            dots = max(dots, 1.0 - smoothstep(0.07, 0.07 + 1.5 * px, length(p - a)));
            for (var k = 0u; k < 3u; k++) {
                if (k == 2u && (h & 32768u) == 0u) {
                    continue;
                }
                var to = at + 5;
                if (k == 0u) { to = at + 1; }
                if (k == 1u) { to = at + 4; }
                let s = seg(p, a, ns[to]);
                // nothing of an edge shows past its glow
                if (s.x >= reach) {
                    continue;
                }
                edge = max(edge, 1.0 - smoothstep(0.0, 1.2 * px, s.x));
                let near = 1.0 - smoothstep(0.0, reach, s.x);
                let e = pcg(h ^ (k * 668265263u + 374761393u));
                // the model at work: one pulse per edge per beat, kept by the activity (none at 0)
                let beat = time * 0.6 + hash_unit(e);
                let on = step(beat_unit(e, beat, 1u), activity) * step(1e-4, activity);
                let behind = fract(beat) - s.y;
                let trail = select(0.0, exp(-behind * 8.0), behind >= 0.0);
                let tint = f32(e & 255u) / 255.0;
                pulse += mix(u.pulse.rgb, u.tool.rgb, 0.25 * tint) * on * trail * near * 1.4;
                // the reply's tokens: fast and white, as many as the stream's rate
                let tb = time * 2.4 + f32((e >> 8u) & 65535u) / 65535.0;
                let ton = step(beat_unit(e, tb, 2u), tokens * 0.6) * step(1e-4, tokens);
                let th = fract(tb) - s.y;
                pulse += u.token.rgb * ton * select(0.0, exp(-th * 20.0), th >= 0.0) * near;
            }
        }
    }
    let span = res / cell;
    // a tool call: rings from the hub node (a third of the way in, mid-height)
    if (u.b.y >= 0.0) {
        let hc = vec2i(i32(span.x / 3.0), i32(span.y / 2.0));
        let hub = node_at(hc, cell_hash(hc));
        let r = length(p - hub);
        for (var n = 0; n < 3; n++) {
            let ring = u.b.y * 3.2 - f32(n) * 0.8;
            if (ring > 0.0) {
                let fade = exp(-ring * 0.35) * (1.0 - u.b.y / 2.4);
                pulse += u.tool.rgb * (1.0 - smoothstep(0.0, 2.0 * px, abs(r - ring))) * fade;
            }
        }
        pulse += u.tool.rgb * (1.0 - smoothstep(0.1, 0.1 + 2.0 * px, r)) * 1.2;
    }
    // the provider waited on: a slow amber sweep across the lattice, brightest on its edges
    if (u.c.x > 0.0) {
        let x = fract(time * 0.35) * (span.x + 6.0) - 3.0;
        let d = p.x - x;
        let band = exp(-d * d * 0.6) * u.c.x;
        pulse += u.wait.rgb * band * (0.12 + 0.9 * edge + 0.6 * dots);
    }
    let lit = 0.18 + 0.82 * glow;
    var col = u.ground.rgb;
    col += u.edge.rgb * edge * (0.55 + 0.75 * lit);
    col += mix(u.edge.rgb, u.pulse.rgb, lit) * dots;
    col += pulse;
    return vec4f(min(col, vec3f(1.0)), 1.0);
}

@group(0) @binding(0) var low: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;

@fragment
fn fs_up(i: FullOut) -> @location(0) vec4f {
    return textureSample(low, smp, i.uv);
}
"#;

fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry: &str,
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

/// The low-resolution texture the lattice is drawn into, and the blit's bind group over it.
struct Low {
    size: (u32, u32),
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// The lattice's GPU half: its two pipelines (the lattice, the blit up), its uniforms and the low-resolution texture.
pub struct Renderer {
    lattice: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    low: Option<Low>,
}

impl Renderer {
    /// The pipelines for targets of `format`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Renderer {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lattice"),
            source: wgpu::ShaderSource::Wgsl(shader().into()),
        });
        let lattice = pipeline(device, &module, "fs_lattice", format);
        let up = pipeline(device, &module, "fs_up", format);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lattice uniforms"),
            size: (UNIFORM_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lattice"),
            layout: &lattice.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lattice up"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Renderer {
            lattice,
            up,
            uniforms,
            bind,
            sampler,
            format,
            low: None,
        }
    }

    fn low(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &Low {
        if self.low.as_ref().is_none_or(|l| l.size != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("lattice low"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("lattice up"),
                layout: &self.up.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.low = Some(Low { size, view, bind });
        }
        self.low.as_ref().expect("made above")
    }

    /// Encodes one frame of `look` into `target` (`size` pixels at `scale` pixels per point): at `resolution` below
    /// 1 the lattice is drawn into a texture that much smaller and blitted up; at 1 straight into the target.
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        scale: f32,
        look: &Drive,
        palette: &LatticeColors,
        resolution: f32,
    ) {
        let full = resolution >= 1.0;
        let drawn = if full {
            size
        } else {
            low_size(size, resolution)
        };
        let px_per_pt = scale * drawn.0 as f32 / size.0.max(1) as f32;
        let u = uniform_floats(look, palette, drawn, px_per_pt);
        queue.write_buffer(&self.uniforms, 0, &bytes(&u));
        let ground = wgpu::Color {
            r: f64::from(palette.ground[0]),
            g: f64::from(palette.ground[1]),
            b: f64::from(palette.ground[2]),
            a: 1.0,
        };
        let pass = |encoder: &mut wgpu::CommandEncoder,
                    view: &wgpu::TextureView,
                    pipeline: &wgpu::RenderPipeline,
                    bind: &wgpu::BindGroup| {
            let mut pass = encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                // The half-resolution blit up is its own pass in the profile
                label: Some(if full || !std::ptr::eq(view, target) {
                    "lattice"
                } else {
                    "lattice up"
                }),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(ground),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        };
        if full {
            pass(encoder, target, &self.lattice, &self.bind);
            return;
        }
        let (lattice, bind, up) = (self.lattice.clone(), self.bind.clone(), self.up.clone());
        let low = self.low(device, drawn);
        let (low_view, low_bind) = (low.view.clone(), low.bind.clone());
        pass(encoder, &low_view, &lattice, &bind);
        pass(encoder, target, &up, &low_bind);
    }
}

/// What a lattice view is built with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub palette: LatticeColors,
    pub motion: Movement,
    /// The share of the drawable's size drawn ([`RESOLUTION`] unless named; 1.0 draws it whole).
    pub resolution: f32,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            palette: LatticeColors::signal(),
            motion: Movement::Live,
            resolution: RESOLUTION,
        }
    }
}

/// The timeline and its clock, shared by the window (main thread) and the scene (the view's producer).
struct Shared {
    timeline: Mutex<Observations>,
    epoch: Instant,
    /// A hidden window: the scene draws nothing more until shown.
    paused: AtomicBool,
}

impl Shared {
    fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }
}

/// The scene: the renderer and the shared timeline, drawn on the view's producer thread.
struct Scene {
    renderer: Renderer,
    shared: Arc<Shared>,
    setup: Setup,
    moving: bool,
}

impl Scene {
    fn set_moving(&mut self, moving: bool) {
        if self.moving != moving {
            self.moving = moving;
            if moving {
                COUNTS.moving.fetch_add(1, Relaxed);
            } else {
                COUNTS.moving.fetch_sub(1, Relaxed);
            }
        }
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        self.set_moving(false);
    }
}

impl Scene3d for Scene {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let now = self.shared.now();
        let (look, wake) = match self.shared.timeline.lock() {
            Ok(timeline) => timeline.look(now, self.setup.motion),
            Err(_) => (Drive::REST, Wake::Idle),
        };
        let wake = if self.shared.paused.load(Relaxed) && self.setup.motion != Movement::Canary {
            Wake::Idle
        } else {
            wake
        };
        self.renderer.encode(
            &f.gpu.device,
            &f.gpu.queue,
            f.encoder,
            f.target,
            f.size,
            f.scale,
            &look,
            &self.setup.palette,
            self.setup.resolution,
        );
        COUNTS.draws.fetch_add(1, Relaxed);
        self.set_moving(wake != Wake::Idle);
        wake
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        self.renderer = Renderer::new(&gpu.device, format);
        true
    }
}

/// The lattice's scene on a fresh timeline, as [`LatticeView::open`] builds it, for the kit's device-loss test
/// (`device_loss_tests.rs`).
#[cfg(test)]
pub(crate) fn test_scene(gpu: &Gpu, format: wgpu::TextureFormat, setup: Setup) -> impl Scene3d {
    Scene {
        renderer: Renderer::new(&gpu.device, format),
        shared: Arc::new(Shared {
            timeline: Mutex::new(Observations::default()),
            epoch: Instant::now(),
            paused: AtomicBool::new(false),
        }),
        setup,
        moving: false,
    }
}

/// A lattice in a window: its surface3d view (a producer thread and a layer on the window's composition), the
/// shared timeline and its place in [`snapshot`]'s count. Drop it, or [`LatticeView::remove`] it while its window
/// stays.
pub struct LatticeView {
    surface: View3d,
    shared: Arc<Shared>,
    waker: FrameWaker,
    _open: OpenGuard,
}

impl LatticeView {
    /// Opens a lattice view in `window` on the shared `gpu` (main thread, outside a frame: a window opens it in a
    /// deferred call). It draws the still lattice once its element places it, then rests.
    pub fn open(window: &mut Window, gpu: Arc<Gpu>, setup: Setup) -> Result<LatticeView, String> {
        let shared = Arc::new(Shared {
            timeline: Mutex::new(Observations::default()),
            epoch: Instant::now(),
            paused: AtomicBool::new(false),
        });
        let scene_shared = shared.clone();
        let options = Options {
            name: "lattice".into(),
            ..Options::default()
        };
        let surface = View3d::open_with(window, gpu, options, move |gpu, format| {
            let mut scene = Scene {
                renderer: Renderer::new(&gpu.device, format),
                shared: scene_shared,
                setup,
                moving: false,
            };
            // it draws once its element places it: until it rests it counts as moving
            scene.set_moving(true);
            scene
        })
        .map_err(|e| e.to_string())?;
        let waker = surface.waker();
        Ok(LatticeView {
            surface,
            shared,
            waker,
            _open: OpenGuard::new(),
        })
    }

    /// One observation from the window (any thread): when it changes what is drawn, the view draws (and goes on
    /// drawing until it rests).
    pub fn observe(&self, reading: Reading) {
        let now = self.shared.now();
        let changed = self
            .shared
            .timeline
            .lock()
            .is_ok_and(|mut t| t.observe(reading, now));
        if changed && !self.shared.paused.load(Relaxed) {
            self.waker.wake();
        }
    }

    /// The reading the view draws now.
    pub fn reading(&self) -> Reading {
        self.shared
            .timeline
            .lock()
            .map(|t| t.reading())
            .unwrap_or_default()
    }

    /// A hidden window's lattice draws nothing more (paused) until shown again, when it draws what is current.
    pub fn set_paused(&self, paused: bool) {
        let was = self.shared.paused.swap(paused, Relaxed);
        if was && !paused {
            self.waker.wake();
        }
    }

    /// The picture's element: a labeled image node the view follows. Size it like any element; its words go beside
    /// it.
    pub fn element(&self, id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
        self.surface.element(id, name)
    }

    pub fn stats(&self) -> Stats {
        self.surface.stats()
    }

    /// Stops the view and takes its surface out of the window's composition (main thread).
    pub fn remove(self, window: &mut Window) {
        let LatticeView { surface, .. } = self;
        surface.remove(window);
    }
}

/// A wgpu device of its own on the Metal adapter, with no window (the gate's captures and the bench).
pub fn offscreen_gpu() -> Result<(wgpu::Device, wgpu::Queue), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| format!("no Metal adapter: {e}"))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("lattice offscreen"),
        ..Default::default()
    }))
    .map_err(|e| format!("no device: {e}"))?;
    Ok((device, queue))
}

/// Draws `look` into a `size` pixel RGBA texture at `scale` pixels per point and `resolution`, and reads it back:
/// `size.0 * size.1 * 4` bytes, row by row from the top.
#[allow(clippy::too_many_arguments)]
pub fn render_offscreen(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut Renderer,
    size: (u32, u32),
    scale: f32,
    look: &Drive,
    palette: &LatticeColors,
    resolution: f32,
) -> Result<Vec<u8>, String> {
    let (w, h) = size;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("lattice capture"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let row = w * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("lattice readback"),
        size: u64::from(padded) * u64::from(h),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("lattice capture"),
    });
    renderer.encode(
        device,
        queue,
        &mut encoder,
        &view,
        size,
        scale,
        look,
        palette,
        resolution,
    );
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("poll: {e}"))?;
    let mut out = vec![0u8; (row * h) as usize];
    {
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .map_err(|e| format!("readback: {e:?}"))?;
        for y in 0..h as usize {
            let at = y * padded as usize;
            out[y * row as usize..(y + 1) * row as usize]
                .copy_from_slice(&mapped[at..at + row as usize]);
        }
    }
    readback.unmap();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(work: Work, tools: u32, reply_bytes: u64, turn: u64) -> Reading {
        Reading {
            work,
            tools,
            reply_bytes,
            turn,
        }
    }

    /// The rules live in vulpine-gpui-looks' `lattice` (their tests with them); the scene reads them as wakes.
    #[test]
    fn the_scene_reads_the_rules_as_wakes() {
        let mut t = Observations::default();
        assert_eq!(
            t.look(5.0, Movement::Live).1,
            Wake::Idle,
            "nothing observed: at rest"
        );
        assert_eq!(t.look(5.0, Movement::Canary).1, Wake::Frame);
        t.observe(r(Work::Wait, 0, 0, 1), 10.0);
        assert_eq!(t.look(11.0, Movement::Live).1, Wake::Frame);
        let (look, wake) = t.look(11.0, Movement::Still);
        assert_eq!((wake, look.glow), (Wake::Idle, 1.0));
        t.observe(r(Work::Rest, 0, 0, 1), 12.0);
        assert_eq!(t.look(12.0 + REST_FADE_S, Movement::Live).1, Wake::Idle);
    }

    #[test]
    fn the_uniforms_carry_the_look_and_the_palette() {
        let look = Drive {
            time: 2.0,
            activity: 0.5,
            tool: 0.3,
            tokens: 0.25,
            glow: 1.0,
            wait: 1.0,
        };
        let p = LatticeColors::signal();
        let u = uniform_floats(&look, &p, (440, 48), 1.0);
        assert_eq!(&u[..4], &[440.0, 48.0, 1.0, 2.0]);
        assert_eq!(&u[4..8], &[0.5, 0.3, 0.25, 1.0]);
        assert_eq!((u[8], u[9]), (1.0, CELL_PT));
        assert_eq!(&u[12..16], &p.ground);
        assert_eq!(&u[32..36], &p.wait);
        assert_eq!(LatticeColors::rgb(0xff8000), [1.0, 128.0 / 255.0, 0.0, 1.0]);
    }

    #[test]
    fn half_resolution_is_a_quarter_of_the_pixels() {
        assert_eq!(low_size((1680, 1300), RESOLUTION), (840, 650));
        assert_eq!(low_size((880, 96), RESOLUTION), (440, 48));
        assert_eq!(low_size((1, 1), RESOLUTION), (1, 1), "never empty");
        assert_eq!(low_size((880, 96), 1.0), (880, 96));
    }

    #[test]
    fn the_shader_parses() {
        let module = naga_check(&shader());
        assert!(module.is_ok(), "{module:?}");
    }

    /// The WGSL through wgpu's own front end (naga), without a device.
    fn naga_check(source: &str) -> Result<(), String> {
        let module =
            wgpu::naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
    }
}
