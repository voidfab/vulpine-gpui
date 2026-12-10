//! Gain-map HDR images: an 8-bit SDR picture plus an 8-bit gain map rebuild the HDR picture on a screen with headroom,
//! and show the SDR one unchanged on a screen without it.
//!
//! - **The rule** (the Adobe gain-map / ISO 21496-1 shape, re-derived; gainmap-js's decoder as the technique
//!   reference): per pixel and channel, `hdr = (sdr + offset_sdr) * 2^(log_gain * weight) - offset_hdr`, where
//!   `log_gain = mix(min_log2, max_log2, stored^(1/gamma))` and `weight` rises from 0 at the screen's
//!   `capacity_min` headroom to 1 at `capacity_max` (both log2) ([`GainParams::weight`], [`GainParams::decode`]).
//! - **The sample** ([`sunrise`], [`GainMapped::encode`]): a sunrise sky made in code (CC0 by construction: no file,
//!   nothing to license), its sun at 12x SDR white. The SDR base is that sky rolled into white by
//!   [`vulpine_gpui_looks::edr::fit`]'s BT.2390 roll-off and sRGB-encoded in 8 bits; the gain map holds the per-pixel log ratio in
//!   8 bits. Any other gain-mapped picture (a file's base, its gain map and its metadata) decodes the same way.
//! - **The scene** ([`GainMapScene`]): both images as textures, decoded per pixel in WGSL into linear light for
//!   [`vulpine_gpui_looks::passes::edr_pass::EdrPass`]; the weight follows the live headroom the pass is fitted to ([`EdrControl`]).
//!   [`HdrView::Split`] draws the SDR base on the left and the rebuilt HDR on the right. It draws once and rests.

use vulpine_gpui_looks::edr::{encode_srgb, fit, RollOff};
use vulpine_gpui_looks::passes::edr_pass::EdrControl;
use vulpine_gpui_looks::passes::shaders::TimedShaders;
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, OutputColor, Scene3d, Wake};

/// The decode's metadata (log2 values; one set for the three channels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GainParams {
    pub min_log2: f32,
    pub max_log2: f32,
    pub gamma: f32,
    pub offset_sdr: f32,
    pub offset_hdr: f32,
    /// The headroom (log2) at and under which the SDR base shows unchanged.
    pub capacity_min: f32,
    /// The headroom (log2) at and over which the full HDR picture shows.
    pub capacity_max: f32,
}

impl GainParams {
    /// How much of the gain a screen with `headroom` (multiples of SDR white) gets: 0 to 1.
    pub fn weight(&self, headroom: f32) -> f32 {
        let span = self.capacity_max - self.capacity_min;
        if span <= 0.0 {
            return if headroom.max(1.0).log2() >= self.capacity_max {
                1.0
            } else {
                0.0
            };
        }
        ((headroom.max(1.0).log2() - self.capacity_min) / span).clamp(0.0, 1.0)
    }

    /// One channel rebuilt: `sdr` linear, `stored` the gain map's value 0..1.
    pub fn decode(&self, sdr: f32, stored: f32, weight: f32) -> f32 {
        let n = stored.clamp(0.0, 1.0).powf(1.0 / self.gamma);
        let log_gain = self.min_log2 + (self.max_log2 - self.min_log2) * n;
        (sdr + self.offset_sdr) * (log_gain * weight).exp2() - self.offset_hdr
    }

    /// One channel's stored gain for `hdr` over `sdr` (both linear).
    pub fn encode(&self, sdr: f32, hdr: f32) -> f32 {
        let ratio = (hdr + self.offset_hdr) / (sdr + self.offset_sdr);
        let span = (self.max_log2 - self.min_log2).max(1e-6);
        ((ratio.log2() - self.min_log2) / span)
            .clamp(0.0, 1.0)
            .powf(self.gamma)
    }
}

/// sRGB's decode (the inverse of [`encode_srgb`]).
pub fn decode_srgb(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// A linear-light picture, row after row, top first.
#[derive(Clone, Debug, PartialEq)]
pub struct HdrImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<[f32; 3]>,
}

impl HdrImage {
    pub fn peak(&self) -> f32 {
        self.rgb
            .iter()
            .flat_map(|p| p.iter().copied())
            .fold(1.0, f32::max)
    }
}

/// The sun's core, multiples of SDR white.
pub const SUN: f32 = 12.0;

/// A sunrise over water made in code: a sky from deep blue to a warm horizon, a sun at [`SUN`]x white with a corona,
/// lit cloud bands, a dark shore and the sun's streak on the water. Deterministic; no randomness, no file.
pub fn sunrise(width: u32, height: u32) -> HdrImage {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let sun = (0.62 * w, 0.56 * h);
    let horizon = 0.66 * h;
    let mut rgb = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = ((fx - sun.0).powi(2) + (fy - sun.1).powi(2)).sqrt() / h;
            let corona = 2.6 * (-d / 0.07).exp() + 0.5 * (-d / 0.25).exp();
            let warm = [1.0, 0.62, 0.30];
            let px = if fy < horizon {
                let t = fy / horizon;
                let sky: [f32; 3] = std::array::from_fn(|c| {
                    let zenith = [0.015, 0.035, 0.12][c];
                    let low = [0.85, 0.36, 0.16][c];
                    zenith + (low - zenith) * t.powf(2.2)
                });
                // Cloud bands: thin streaks whose edges catch the sun.
                let band = ((fy / h * 38.0) + (fx / w * 6.0).sin() * 1.4).sin();
                let cloud = (band - 0.72).max(0.0) * 3.6 * (t * 1.4).min(1.0);
                let lit = cloud * (0.35 + 2.4 * (-d / 0.18).exp());
                let disk = if d < 0.032 { SUN - 1.0 } else { 0.0 };
                std::array::from_fn(|c| {
                    let core = [1.0, 0.86, 0.62][c];
                    sky[c] * (1.0 - cloud * 0.5) + warm[c] * (corona + lit) + core * disk
                })
            } else {
                // The water: dark, the sun's streak broken by ripples.
                let depth = (fy - horizon) / (h - horizon);
                let across = (fx - sun.0).abs() / w;
                let ripple = (fy * 0.9 + (fx * 0.07).sin() * 3.0).sin() * 0.5 + 0.5;
                let streak =
                    (-across / (0.025 + 0.06 * depth)).exp() * ripple * 3.2 * (1.0 - depth * 0.6);
                std::array::from_fn(|c| {
                    [0.012, 0.014, 0.022][c] + warm[c] * (streak + corona * 0.15)
                })
            };
            rgb.push(px);
        }
    }
    HdrImage { width, height, rgb }
}

/// An SDR base (8-bit sRGB) and its gain map (8-bit), RGBA rows, with the metadata that rebuilds the HDR picture.
#[derive(Clone, Debug, PartialEq)]
pub struct GainMapped {
    pub width: u32,
    pub height: u32,
    pub base: Vec<u8>,
    pub gain: Vec<u8>,
    pub meta: GainParams,
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl GainMapped {
    /// The SDR base made from `hdr` (BT.2390 rolled into white, sRGB in 8 bits) and the gain map that rebuilds it.
    pub fn encode(hdr: &HdrImage) -> GainMapped {
        let peak = hdr.peak();
        let off = 1.0 / 64.0;
        let base_px: Vec<[u8; 3]> = hdr
            .rgb
            .iter()
            .map(|p| fit(*p, RollOff::Bt2390, peak, 1.0).map(|c| to_u8(encode_srgb(c))))
            .collect();
        let ratios = hdr.rgb.iter().zip(&base_px).flat_map(|(h, b)| {
            (0..3)
                .map(move |c| ((h[c] + off) / (decode_srgb(f32::from(b[c]) / 255.0) + off)).log2())
        });
        let (lo, hi) = ratios.fold((f32::MAX, f32::MIN), |(lo, hi), r| (lo.min(r), hi.max(r)));
        let meta = GainParams {
            min_log2: lo.min(0.0),
            max_log2: hi.max(0.0),
            gamma: 1.0,
            offset_sdr: off,
            offset_hdr: off,
            capacity_min: 0.0,
            capacity_max: hi.max(0.0),
        };
        let mut base = Vec::with_capacity(base_px.len() * 4);
        let mut gain = Vec::with_capacity(base_px.len() * 4);
        for (h, b) in hdr.rgb.iter().zip(&base_px) {
            base.extend_from_slice(&[b[0], b[1], b[2], 255]);
            for c in 0..3 {
                let sdr = decode_srgb(f32::from(b[c]) / 255.0);
                gain.push(to_u8(meta.encode(sdr, h[c])));
            }
            gain.push(255);
        }
        GainMapped {
            width: hdr.width,
            height: hdr.height,
            base,
            gain,
            meta,
        }
    }

    /// The pixel at (x, y) rebuilt for `weight` on the CPU (the shader's twin).
    pub fn decode_at(&self, x: u32, y: u32, weight: f32) -> [f32; 3] {
        let at = ((y * self.width + x) * 4) as usize;
        std::array::from_fn(|c| {
            let sdr = decode_srgb(f32::from(self.base[at + c]) / 255.0);
            self.meta
                .decode(sdr, f32::from(self.gain[at + c]) / 255.0, weight)
        })
    }

    /// The brightest the rebuilt picture gets (at weight 1).
    pub fn peak(&self) -> f32 {
        ((1.0 + self.meta.offset_sdr) * self.meta.max_log2.exp2() - self.meta.offset_hdr).max(1.0)
    }
}

/// What the scene shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HdrView {
    /// The SDR base on the left, the rebuilt HDR picture on the right.
    #[default]
    Split,
    /// The SDR base alone (what a screen with no headroom shows).
    Sdr,
    /// The rebuilt picture alone.
    Hdr,
}

impl HdrView {
    pub const ALL: [HdrView; 3] = [HdrView::Split, HdrView::Sdr, HdrView::Hdr];

    pub fn id(self) -> &'static str {
        match self {
            HdrView::Split => "split",
            HdrView::Sdr => "sdr",
            HdrView::Hdr => "hdr",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            HdrView::Split => "SDR base | HDR rebuilt",
            HdrView::Sdr => "SDR base",
            HdrView::Hdr => "HDR rebuilt",
        }
    }

    pub fn parse(word: &str) -> Option<HdrView> {
        HdrView::ALL.into_iter().find(|m| m.id() == word)
    }

    fn code(self) -> f32 {
        match self {
            HdrView::Split => 0.0,
            HdrView::Sdr => 1.0,
            HdrView::Hdr => 2.0,
        }
    }
}

const SHADER: &str = r#"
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
    head: vec4f,   // width, height, mode (0 split, 1 sdr, 2 hdr), weight
    gmap: vec4f,   // min_log2, max_log2, gamma, offset_sdr
    more: vec4f,   // offset_hdr, image width, image height, unused
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var base: texture_2d<f32>;
@group(0) @binding(2) var gain: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

const GROUND: vec3f = vec3f(0.01, 0.011, 0.016);

@fragment
fn fs_gain(i: FullOut) -> @location(0) vec4f {
    let size = u.head.xy;
    let img = u.more.yz;
    // The picture fitted inside the drawable, centered.
    let s = min(size.x / img.x, size.y / img.y);
    let shown = img * s;
    let origin = (size - shown) * 0.5;
    let uv = (i.pos.xy - origin) / shown;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        return vec4f(GROUND, 1.0);
    }
    let mode = u32(u.head.z + 0.5);
    var weight = u.head.w;
    if (mode == 1u || (mode == 0u && i.pos.x < size.x * 0.5)) { weight = 0.0; }
    if (mode == 0u && abs(i.pos.x - size.x * 0.5) < 1.0) { return vec4f(vec3f(0.5), 1.0); }
    let sdr = textureSampleLevel(base, smp, uv, 0.0).rgb;
    let stored = textureSampleLevel(gain, smp, uv, 0.0).rgb;
    let n = pow(clamp(stored, vec3f(0.0), vec3f(1.0)), vec3f(1.0 / u.gmap.z));
    let log_gain = mix(vec3f(u.gmap.x), vec3f(u.gmap.y), n);
    let hdr = (sdr + vec3f(u.gmap.w)) * exp2(log_gain * weight) - vec3f(u.more.x);
    return vec4f(max(hdr, vec3f(0.0)), 1.0);
}
"#;

/// The decoded picture as a linear-light scene for [`vulpine_gpui_looks::passes::edr_pass::EdrPass`].
pub struct GainMapScene {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    image: GainMapped,
    control: EdrControl,
    output: OutputColor,
    mode: ModeControl,
}

/// The window's handle on the scene's mode (the caller wakes the view after a change).
#[derive(Clone, Debug, Default)]
pub struct ModeControl(std::sync::Arc<std::sync::atomic::AtomicU8>);

impl ModeControl {
    pub fn set(&self, mode: HdrView) -> bool {
        let code = mode.code() as u8;
        self.0.swap(code, std::sync::atomic::Ordering::Relaxed) != code
    }

    pub fn get(&self) -> HdrView {
        match self.0.load(std::sync::atomic::Ordering::Relaxed) {
            1 => HdrView::Sdr,
            2 => HdrView::Hdr,
            _ => HdrView::Split,
        }
    }
}

fn upload(
    gpu: &Gpu,
    label: &str,
    format: wgpu::TextureFormat,
    image: &GainMapped,
    rgba: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: image.width,
        height: image.height,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(image.width * 4),
            rows_per_image: Some(image.height),
        },
        size,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

impl GainMapScene {
    /// The scene for `image` drawing linear light into `format`; the weight follows `control`'s target on `output`
    /// (the surface the EDR pass draws), and `mode` is the window's handle.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        image: GainMapped,
        control: EdrControl,
        output: OutputColor,
        mode: ModeControl,
    ) -> GainMapScene {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gain map"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gain map"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_gain"),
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
            label: Some("gain map uniforms"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let base = upload(
            gpu,
            "gain map base",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            &image,
            &image.base,
        );
        let gain = upload(
            gpu,
            "gain map gain",
            wgpu::TextureFormat::Rgba8Unorm,
            &image,
            &image.gain,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gain map"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gain map"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&base),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&gain),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        GainMapScene {
            pipeline,
            uniforms,
            bind,
            image,
            control,
            output,
            mode,
        }
    }

    pub fn image(&self) -> &GainMapped {
        &self.image
    }

    /// The weight the next frame draws with (from the headroom the pass fits to).
    pub fn weight(&self) -> f32 {
        self.image.meta.weight(self.control.target(self.output))
    }
}

impl Scene3d for GainMapScene {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let meta = self.image.meta;
        let mode = self.mode.get();
        let block = [
            f.size.0 as f32,
            f.size.1 as f32,
            mode.code(),
            self.weight(),
            meta.min_log2,
            meta.max_log2,
            meta.gamma,
            meta.offset_sdr,
            meta.offset_hdr,
            self.image.width as f32,
            self.image.height as f32,
            0.0,
        ];
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("gain map"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
        Wake::Idle
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let image = self.image.clone();
        *self = GainMapScene::new(
            gpu,
            format,
            image,
            self.control.clone(),
            self.output,
            self.mode.clone(),
        );
        true
    }
}

#[cfg(test)]
#[path = "gainmap_tests.rs"]
mod tests;
