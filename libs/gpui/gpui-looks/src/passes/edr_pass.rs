//! Brighter than UI white inside a surface3d view: any [`Scene3d`] that draws linear HDR light, fitted to the screen's
//! live EDR headroom by BT.2390's roll-off (or cut by a clip, to compare), and written in the surface's own encoding.
//! The rules are [`crate::edr`]'s, run in WGSL; the tests hold the GPU to those CPU twins.
//!
//! - **How.** The scene draws into a half-float texture of the drawable's size ([`SOURCE_FORMAT`]): linear light,
//!   premultiplied, 1.0 the SDR white a UI draws. One full-screen pass reads each pixel, fits it to the target peak
//!   ([`crate::edr::fit`]), and writes the drawable: linear on an [`OutputColor::EdrLinear`] surface (the layer wants
//!   EDR content, so values past 1 glow), sRGB-encoded on the SDR surfaces.
//! - **The target is live.** On an EDR surface it is the screen's current headroom ([`EdrControl::set_headroom`],
//!   read by the window on the main thread: `crate::edr::screen_headroom`); on an SDR surface it is 1.0, so a
//!   screen that cannot show EDR gets the same picture rolled into SDR white instead of a clipped one.
//! - **Side by side** ([`Fit::Split`]): the drawable's top half clipped, its bottom half rolled, so one frame
//!   compares the two.
//! - **At rest it draws nothing.** The pass answers what its scene answers; a new headroom or fit draws one frame.
//! - **Timed.** The pass is one profiled render pass named `edr` (the kit's `profile` feature times it).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, OutputColor, Scene3d, Wake};
use crate::edr::{Eetf, Headroom, RollOff, WHITE_NITS};

/// What the wrapped scene draws into: linear light in half floats.
pub const SOURCE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The uniform block's vec4s.
pub const UNIFORM_VEC4S: usize = 3;

/// How the drawable is fitted to its target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Fit {
    /// Every pixel one way.
    One(RollOff),
    /// The top half clipped, the bottom half rolled off: one frame compares them.
    #[default]
    Split,
}

impl Fit {
    pub const ALL: [Fit; 4] = [
        Fit::Split,
        Fit::One(RollOff::Clip),
        Fit::One(RollOff::Bt2390),
        Fit::One(RollOff::KeepWhite),
    ];

    /// The fit in words (a control's label).
    pub fn word(self) -> &'static str {
        match self {
            Fit::One(roll) => roll.word(),
            Fit::Split => "Clip over roll-off",
        }
    }

    /// The fit as a verb's word.
    pub fn id(self) -> &'static str {
        match self {
            Fit::One(RollOff::Clip) => "clip",
            Fit::One(RollOff::Bt2390) => "rolloff",
            Fit::One(RollOff::KeepWhite) => "keepwhite",
            Fit::Split => "split",
        }
    }

    pub fn parse(word: &str) -> Option<Fit> {
        Fit::ALL.into_iter().find(|f| f.id() == word)
    }

    /// The pass's code: 0 clip, 1 roll-off, 2 split, 3 keep white.
    fn code(self) -> f32 {
        match self {
            Fit::One(roll) => roll.code() as f32,
            Fit::Split => 2.0,
        }
    }

    /// How the pixel at `y` of a drawable `height` pixels tall is fitted.
    pub fn roll_at(self, y: f32, height: f32) -> RollOff {
        match self {
            Fit::One(roll) => roll,
            Fit::Split if y < 0.5 * height => RollOff::Clip,
            Fit::Split => RollOff::Bt2390,
        }
    }
}

#[derive(Debug)]
struct Shared {
    fit: Mutex<Fit>,
    headroom: Mutex<Headroom>,
    source_peak: Mutex<f32>,
    passes: AtomicU64,
}

/// One view's fit, the screen's headroom and the scene's peak, shared between the window (main thread) and the
/// scene (the producer thread).
#[derive(Clone, Debug)]
pub struct EdrControl(Arc<Shared>);

impl EdrControl {
    /// A control for a scene whose brightest value is `source_peak` (multiples of SDR white), on an SDR screen until
    /// the window says otherwise.
    pub fn new(fit: Fit, source_peak: f32) -> EdrControl {
        EdrControl(Arc::new(Shared {
            fit: Mutex::new(fit),
            headroom: Mutex::new(Headroom::SDR),
            source_peak: Mutex::new(source_peak.max(1.0)),
            passes: AtomicU64::new(0),
        }))
    }

    /// Sets the fit; `true` when it changed, so the window asks the view for a frame.
    pub fn set_fit(&self, fit: Fit) -> bool {
        let mut held = self.0.fit.lock().expect("edr fit lock poisoned");
        let changed = *held != fit;
        *held = fit;
        changed
    }

    pub fn fit(&self) -> Fit {
        *self.0.fit.lock().expect("edr fit lock poisoned")
    }

    /// Sets the screen's headroom; `true` when the target moved by more than a hundredth, so the window asks the view
    /// for a frame (macOS eases the headroom; a frame per small step is not worth drawing).
    pub fn set_headroom(&self, headroom: Headroom) -> bool {
        let mut held = self.0.headroom.lock().expect("edr headroom lock poisoned");
        let moved = (held.target() - headroom.target()).abs() > 0.01;
        *held = headroom;
        moved
    }

    pub fn headroom(&self) -> Headroom {
        *self.0.headroom.lock().expect("edr headroom lock poisoned")
    }

    pub fn set_source_peak(&self, peak: f32) {
        *self.0.source_peak.lock().expect("edr peak lock poisoned") = peak.max(1.0);
    }

    pub fn source_peak(&self) -> f32 {
        *self.0.source_peak.lock().expect("edr peak lock poisoned")
    }

    /// The peak a frame on `output` is fitted to: the live headroom on an EDR surface, SDR white on any other.
    pub fn target(&self, output: OutputColor) -> f32 {
        if output.wants_edr() {
            self.headroom().target()
        } else {
            1.0
        }
    }

    /// Frames drawn through the pass.
    pub fn passes(&self) -> u64 {
        self.0.passes.load(Relaxed)
    }
}

/// The surface a view should ask for: EDR on a screen that can show it, `sdr` (byte or wide sRGB) on any other.
pub fn output_for(headroom: Headroom, sdr: OutputColor) -> OutputColor {
    if headroom.can_edr() {
        OutputColor::EdrLinear
    } else {
        sdr
    }
}

/// The uniform block: the size, the fit and the split row; the EETF's knee, its normalized target and its PQ range;
/// the source's peak, the target, linear (0) or sRGB-encoded (1) output and whether the curve is the identity.
pub fn uniforms(
    fit: Fit,
    size: (u32, u32),
    source_peak: f32,
    target: f32,
    output: OutputColor,
) -> [[f32; 4]; UNIFORM_VEC4S] {
    let eetf = Eetf::new(source_peak, target);
    [
        [
            size.0 as f32,
            size.1 as f32,
            fit.code(),
            0.5 * size.1 as f32,
        ],
        [eetf.knee, eetf.max_lum, eetf.pq_black, eetf.pq_peak],
        [
            eetf.source_peak,
            eetf.target_peak,
            if output.is_linear() { 0.0 } else { 1.0 },
            if eetf.is_identity() { 1.0 } else { 0.0 },
        ],
    ]
}

const SHADER: &str = crate::wgsl::EDR;

struct Gpus {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
}

fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let source = SHADER.replace("__WHITE_NITS__", &format!("{WHITE_NITS:.1}"));
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("edr"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("edr"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_edr"),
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
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("edr uniforms"),
        size: (UNIFORM_VEC4S * 16) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    Gpus { pipeline, uniforms }
}

/// The texture the scene draws into, and its bind group.
struct Source {
    size: (u32, u32),
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// A linear-light scene fitted to its view's target, as its [`EdrControl`] says.
pub struct EdrPass<S> {
    inner: S,
    control: EdrControl,
    output: OutputColor,
    gpus: Gpus,
    source: Option<Source>,
}

impl<S: Scene3d> EdrPass<S> {
    /// Wraps `inner` (built on `gpu` for [`SOURCE_FORMAT`], drawing linear light); `output` is what the view's
    /// surface draws in (`OutputColor::matching` on the format the view's builder was handed), `control` the window's
    /// handle on the fit and the headroom.
    pub fn new(gpu: &Gpu, output: OutputColor, inner: S, control: EdrControl) -> EdrPass<S> {
        EdrPass {
            inner,
            control,
            output,
            gpus: resources(gpu, output.format()),
            source: None,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &EdrControl {
        &self.control
    }

    pub fn output(&self) -> OutputColor {
        self.output
    }

    fn source(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        if self.source.as_ref().is_none_or(|s| s.size != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("edr source"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SOURCE_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("edr"),
                layout: &self.gpus.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.gpus.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                ],
            });
            self.source = Some(Source { size, view, bind });
        }
        let s = self.source.as_ref().expect("made above");
        (s.view.clone(), s.bind.clone())
    }
}

impl<S: Scene3d> Scene3d for EdrPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let device = f.gpu.device.clone();
        let (view, bind) = self.source(&device, f.size);
        let wake = profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &view,
                format: SOURCE_FORMAT,
                size: f.size,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        let block = uniforms(
            self.control.fit(),
            f.size,
            self.control.source_peak(),
            self.control.target(self.output),
            self.output,
        );
        let bytes: Vec<u8> = block
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        f.gpu.queue.write_buffer(&self.gpus.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("edr"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.gpus.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.control.0.passes.fetch_add(1, Relaxed);
        wake
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, SOURCE_FORMAT) {
            return false;
        }
        self.output = self.output.matching(format);
        self.gpus = resources(gpu, format);
        self.source = None;
        true
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        self.inner.deadline()
    }
}

#[cfg(test)]
#[path = "edr_pass_tests.rs"]
mod tests;
