//! Bloom into EDR: a linear-light scene's bright parts spread into a soft glow that is allowed past SDR white, so a
//! glow fed through [`super::edr_pass`] spills past UI white on an XDR panel with its hue kept.
//!
//! - **How.** The scene draws into a half-float texture ([`SOURCE_FORMAT`]). A brightpass with a soft knee
//!   ([`prefilter`]) takes the light over a threshold into the first level of a mip chain at half size (13 bilinear
//!   taps with a luminance-weighted average of their five boxes, so a lone hot pixel does not flicker); each later
//!   level is the 13-tap downsample of the one before; then from the smallest up, a 3x3 tent upsample is added into
//!   the next larger level; the composite adds the chain's top, normalized by its level count, to the scene.
//! - **Units.** Linear light, 1.0 the SDR white a UI draws. The glow is never clamped in [`BloomMode::Edr`], so a core at
//!   4x white keeps a halo past white; [`BloomMode::Clamped`] cuts every channel at 1.0 (the 8-bit look);
//!   [`BloomMode::Split`] puts the clamped glow over the EDR one in one frame.
//! - **A flat field stays flat.** Every filter's weights sum to one and the upsample sum is divided by its level
//!   count, so a flat field of `c` comes out as `c + intensity * prefilter(c)` exactly ([`flat`], the GPU test's
//!   twin).
//! - **At rest it draws nothing**: the passes run only when the wrapped scene draws, and answer its wake.
//! - **Timed.** The passes are profiled as `bloom prefilter`, `bloom down`, `bloom up` and `bloom composite`.
//!
//! Technique references only (re-derived here, nothing copied): the soft-knee brightpass and the downsample /
//! upsample chain as SynapseEngine's BloomPrefilter (AGPL) and Horde3D's postHDR (EPL) describe them; the 13-tap
//! downsample with the box-weighted average and the tent upsample from Jimenez, "Next Generation Post Processing in
//! Call of Duty: Advanced Warfare" (SIGGRAPH 2014).

use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};

/// What the wrapped scene draws into, and every level of the chain: linear light in half floats.
pub const SOURCE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The most levels the chain holds (the first at half size).
pub const MAX_LEVELS: u32 = 7;

/// The smallest side a level may have, px.
const MIN_SIDE: u32 = 2;

/// How the glow is laid over the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BloomMode {
    /// The scene alone.
    Off,
    /// Scene plus glow, every channel cut at SDR white.
    Clamped,
    /// Scene plus glow, past white where it is brighter.
    Edr,
    /// The top half clamped, the bottom half past white.
    #[default]
    Split,
}

impl BloomMode {
    pub const ALL: [BloomMode; 4] = [
        BloomMode::Split,
        BloomMode::Edr,
        BloomMode::Clamped,
        BloomMode::Off,
    ];

    /// The glow as a verb's word.
    pub fn id(self) -> &'static str {
        match self {
            BloomMode::Off => "off",
            BloomMode::Clamped => "clamped",
            BloomMode::Edr => "edr",
            BloomMode::Split => "split",
        }
    }

    /// The glow in words (a control's label).
    pub fn word(self) -> &'static str {
        match self {
            BloomMode::Off => "No glow",
            BloomMode::Clamped => "Glow cut at white",
            BloomMode::Edr => "Glow past white",
            BloomMode::Split => "Cut over past white",
        }
    }

    pub fn parse(word: &str) -> Option<BloomMode> {
        BloomMode::ALL.into_iter().find(|g| g.id() == word)
    }

    fn code(self) -> f32 {
        match self {
            BloomMode::Off => 0.0,
            BloomMode::Clamped => 1.0,
            BloomMode::Edr => 2.0,
            BloomMode::Split => 3.0,
        }
    }

    /// How the pixel at `y` of a drawable `height` pixels tall is laid: `None` no glow, `Some(true)` clamped.
    pub fn clamped_at(self, y: f32, height: f32) -> Option<bool> {
        match self {
            BloomMode::Off => None,
            BloomMode::Clamped => Some(true),
            BloomMode::Edr => Some(false),
            BloomMode::Split => Some(y < 0.5 * height),
        }
    }
}

/// The brightpass: light over `threshold` (multiples of SDR white) passes, eased in over a knee `softness * threshold`
/// wide on each side, so the glow has no hard edge where a surface crosses the threshold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knee {
    pub threshold: f32,
    pub softness: f32,
}

impl Default for Knee {
    /// UI white is where the glow starts: everything a UI draws stays unbloomed, light past it glows.
    fn default() -> Knee {
        Knee {
            threshold: 0.9,
            softness: 0.5,
        }
    }
}

/// What the glow does, shared between the window and the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub glow: BloomMode,
    pub knee: Knee,
    /// How much of the glow is added to the scene.
    pub intensity: f32,
    /// The chain's levels (the more, the wider the glow), at most [`MAX_LEVELS`].
    pub levels: u32,
    /// The upsample's tent radius, in texels of the level it reads.
    pub radius: f32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            glow: BloomMode::default(),
            knee: Knee::default(),
            intensity: 0.8,
            levels: 6,
            radius: 1.0,
        }
    }
}

/// The brightpass on one linear pixel (the shader's `knee_curve`): the pixel scaled by how far its largest channel
/// is past the threshold, so the hue holds.
pub fn prefilter(rgb: [f32; 3], knee: Knee) -> [f32; 3] {
    let top = rgb[0].max(rgb[1]).max(rgb[2]);
    let width = knee.threshold * knee.softness;
    let soft = (top - knee.threshold + width).clamp(0.0, 2.0 * width);
    let soft = soft * soft / (4.0 * width + 1e-5);
    let weight = (soft.max(top - knee.threshold) / top.max(1e-5)).max(0.0);
    rgb.map(|c| c * weight)
}

/// A flat field of `rgb` through the bloom under `settings` (no glow at [`BloomMode::Off`]; `clamped` the cut): the
/// GPU's answer for a scene of one color.
pub fn flat(rgb: [f32; 3], settings: Settings, clamped: bool) -> [f32; 3] {
    let glow = prefilter(rgb, settings.knee);
    let out: [f32; 3] = std::array::from_fn(|c| rgb[c] + settings.intensity * glow[c]);
    if clamped {
        out.map(|c| c.min(1.0))
    } else {
        out
    }
}

/// The levels a drawable of `size` holds: none under 2x[`MIN_SIDE`] px, at most `wanted` and [`MAX_LEVELS`].
pub fn levels_for(size: (u32, u32), wanted: u32) -> u32 {
    let mut side = size.0.min(size.1) / 2;
    let mut n = 0;
    while side >= MIN_SIDE && n < wanted.min(MAX_LEVELS) {
        n += 1;
        side /= 2;
    }
    n
}

/// The bloom's handle, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug, Default)]
pub struct BloomControl(Arc<Mutex<Settings>>);

impl BloomControl {
    pub fn new(settings: Settings) -> BloomControl {
        BloomControl(Arc::new(Mutex::new(settings)))
    }

    pub fn settings(&self) -> Settings {
        *self.0.lock().expect("bloom settings lock poisoned")
    }

    /// Sets the glow; `true` when it changed, so the window asks the view for a frame.
    pub fn set_glow(&self, glow: BloomMode) -> bool {
        let mut held = self.0.lock().expect("bloom settings lock poisoned");
        let changed = held.glow != glow;
        held.glow = glow;
        changed
    }

    /// Replaces every setting; `true` when any changed.
    pub fn set(&self, settings: Settings) -> bool {
        let mut held = self.0.lock().expect("bloom settings lock poisoned");
        let changed = *held != settings;
        *held = settings;
        changed
    }
}

const SHADER: &str = crate::wgsl::BLOOM;

struct Pipes {
    prefilter: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
}

fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    fs: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::COLOR,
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

fn pipes(gpu: &Gpu, format: wgpu::TextureFormat) -> Pipes {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("bloom"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let add = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent::REPLACE,
    };
    let composite = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("fs_composite"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_composite"),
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
    Pipes {
        prefilter: pipeline(device, &module, "fs_prefilter", SOURCE_FORMAT, None),
        down: pipeline(device, &module, "fs_down", SOURCE_FORMAT, None),
        up: pipeline(device, &module, "fs_up", SOURCE_FORMAT, Some(add)),
        composite,
        uniforms: device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bloom uniforms"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
        sampler: device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bloom"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        }),
    }
}

fn texture(device: &wgpu::Device, label: &str, size: (u32, u32)) -> wgpu::TextureView {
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
            format: SOURCE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// The scene's texture, the chain and every pass's bind group, for one drawable size and level count.
struct Targets {
    size: (u32, u32),
    scene: wgpu::TextureView,
    levels: Vec<wgpu::TextureView>,
    prefilter: wgpu::BindGroup,
    /// `down[i]` reads level `i` into level `i + 1`.
    down: Vec<wgpu::BindGroup>,
    /// `up[i]` reads level `i + 1` onto level `i`.
    up: Vec<wgpu::BindGroup>,
    composite: wgpu::BindGroup,
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    pipes: &Pipes,
    src: &wgpu::TextureView,
    glow: Option<&wgpu::TextureView>,
) -> wgpu::BindGroup {
    // The downsample reads no uniform, so its derived layout has no binding 0.
    let uniform = !std::ptr::eq(pipeline, &pipes.down);
    let mut entries = vec![
        wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::TextureView(src),
        },
        wgpu::BindGroupEntry {
            binding: 2,
            resource: wgpu::BindingResource::Sampler(&pipes.sampler),
        },
    ];
    if uniform {
        entries.push(wgpu::BindGroupEntry {
            binding: 0,
            resource: pipes.uniforms.as_entire_binding(),
        });
    }
    if let Some(glow) = glow {
        entries.push(wgpu::BindGroupEntry {
            binding: 3,
            resource: wgpu::BindingResource::TextureView(glow),
        });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bloom"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

impl Targets {
    fn new(device: &wgpu::Device, pipes: &Pipes, size: (u32, u32), count: u32) -> Targets {
        let scene = texture(device, "bloom scene", size);
        let levels: Vec<wgpu::TextureView> = (1..=count.max(1))
            .map(|i| texture(device, "bloom level", (size.0 >> i, size.1 >> i)))
            .collect();
        let prefilter = bind(device, &pipes.prefilter, pipes, &scene, None);
        let down = levels
            .windows(2)
            .map(|w| bind(device, &pipes.down, pipes, &w[0], None))
            .collect();
        let up = levels
            .windows(2)
            .map(|w| bind(device, &pipes.up, pipes, &w[1], None))
            .collect();
        let composite = bind(device, &pipes.composite, pipes, &scene, Some(&levels[0]));
        Targets {
            size,
            scene,
            levels,
            prefilter,
            down,
            up,
            composite,
        }
    }
}

fn full_pass(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    pipeline: &wgpu::RenderPipeline,
    bind: &wgpu::BindGroup,
) {
    let mut pass = encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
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
}

/// A linear-light scene with its bright parts bloomed, as its [`BloomControl`] says. Its output is linear light
/// (put it inside an [`super::edr_pass::EdrPass`] to fit it to the screen).
pub struct Bloom<S> {
    inner: S,
    control: BloomControl,
    format: wgpu::TextureFormat,
    pipes: Pipes,
    targets: Option<Targets>,
}

impl<S: Scene3d> Bloom<S> {
    /// Wraps `inner` (built on `gpu` for [`SOURCE_FORMAT`], drawing linear light); the bloom draws into `format`.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: BloomControl,
    ) -> Bloom<S> {
        Bloom {
            inner,
            control,
            format,
            pipes: pipes(gpu, format),
            targets: None,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &BloomControl {
        &self.control
    }
}

impl<S: Scene3d> Scene3d for Bloom<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let settings = self.control.settings();
        let count = levels_for(f.size, settings.levels).max(1);
        let device = f.gpu.device.clone();
        if self
            .targets
            .as_ref()
            .is_none_or(|t| t.size != f.size || t.levels.len() as u32 != count)
        {
            self.targets = Some(Targets::new(&device, &self.pipes, f.size, count));
        }
        let t = self.targets.as_ref().expect("made above");
        let wake = profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &t.scene,
                format: SOURCE_FORMAT,
                size: f.size,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        let block = [
            settings.knee.threshold,
            settings.knee.threshold * settings.knee.softness,
            settings.intensity,
            count as f32,
            settings.glow.code(),
            0.5 * f.size.1 as f32,
            settings.radius,
            0.0,
        ];
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.pipes.uniforms, 0, &bytes);
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        if settings.glow != BloomMode::Off {
            let p = &self.pipes;
            full_pass(
                f.encoder,
                "bloom prefilter",
                &t.levels[0],
                clear,
                &p.prefilter,
                &t.prefilter,
            );
            for (i, bind) in t.down.iter().enumerate() {
                full_pass(
                    f.encoder,
                    "bloom down",
                    &t.levels[i + 1],
                    clear,
                    &p.down,
                    bind,
                );
            }
            for (i, bind) in t.up.iter().enumerate().rev() {
                full_pass(
                    f.encoder,
                    "bloom up",
                    &t.levels[i],
                    wgpu::LoadOp::Load,
                    &p.up,
                    bind,
                );
            }
        }
        full_pass(
            f.encoder,
            "bloom composite",
            f.target,
            clear,
            &self.pipes.composite,
            &t.composite,
        );
        wake
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, SOURCE_FORMAT) {
            return false;
        }
        self.format = format;
        self.pipes = pipes(gpu, format);
        self.targets = None;
        true
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        self.inner.deadline()
    }
}

#[cfg(test)]
#[path = "bloom_tests.rs"]
mod tests;
