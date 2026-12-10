//! A live spectrogram strip: audio samples in, a scrolling picture out. Each column is a Welch average (up
//! to [`WINDOWS`] overlapped Hann-windowed FFTs spread across the column's slice of the audio) in dBFS, where a
//! full-scale sine at a bin's centre reads 0 dB whatever the window; each level becomes a colour on a path through
//! OKLab re-parametrised by arc length, so equal level steps are equal perceived colour steps and lightness only rises
//! (loudness reads the same in greyscale).
//!
//! Written from the technique's description (the spectro-core crate is GPL: nothing of it was read as source or
//! copied); the FFT, the window and the palette are this file's. OKLab is Bjorn Ottosson's (MIT). It names no type of
//! this product: a feed of mono `f32` samples and the [`Scene3d`] trait.

use std::sync::{Arc, Mutex};

use vulpine_gpui_looks::passes::shaders::TimedShaders;
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// Windows one column averages at most.
pub const WINDOWS: usize = 24;
/// The FFT's length (a power of two).
pub const FFT: usize = 256;
/// The strip's sample rate, Hz.
pub const RATE: f32 = 16_000.0;
/// Columns a second.
pub const COLUMNS_PER_S: f32 = 30.0;
/// The picture's width in columns and height in rows (log-spaced from [`ROW_HZ`]'s low to its high end).
pub const COLUMNS: u32 = 256;
pub const ROWS: u32 = 96;
pub const ROW_HZ: (f32, f32) = (80.0, 7_600.0);
/// The levels the palette spans, dBFS (quiet end, loud end).
pub const LEVEL_DB: (f32, f32) = (-80.0, -10.0);

/// In-place radix-2 FFT.
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// The Welch analyser: a Hann window and its normalisation.
pub struct Welch {
    window: Vec<f32>,
    /// `(sum of the window / 2)^2`: dividing a bin's power by it makes a bin-centre full-scale sine read 1.0.
    norm: f32,
}

impl Default for Welch {
    fn default() -> Self {
        Self::new()
    }
}

impl Welch {
    pub fn new() -> Welch {
        let window: Vec<f32> = (0..FFT)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())
            .collect();
        let half = window.iter().sum::<f32>() / 2.0;
        Welch {
            window,
            norm: half * half,
        }
    }

    /// `slice`'s power per bin ([`FFT`]/2 + 1 of them), dBFS: the mean over up to [`WINDOWS`] windows starting evenly
    /// from the slice's start to the last position that fits. A slice shorter than one window is zero-padded.
    pub fn column_db(&self, slice: &[f32]) -> Vec<f32> {
        let starts = slice.len().saturating_sub(FFT);
        let count = WINDOWS.min(starts + 1).max(1);
        let mut power = vec![0.0f32; FFT / 2 + 1];
        let (mut re, mut im) = (vec![0.0f32; FFT], vec![0.0f32; FFT]);
        for w in 0..count {
            let at = if count == 1 {
                0
            } else {
                starts * w / (count - 1)
            };
            for i in 0..FFT {
                re[i] = slice.get(at + i).copied().unwrap_or(0.0) * self.window[i];
                im[i] = 0.0;
            }
            fft(&mut re, &mut im);
            for (k, p) in power.iter_mut().enumerate() {
                *p += re[k] * re[k] + im[k] * im[k];
            }
        }
        power
            .iter()
            .map(|p| 10.0 * (p / count as f32 / self.norm).max(1e-12).log10())
            .collect()
    }
}

/// A column's bins as [`ROWS`] log-spaced rows: the bins' value interpolated at the row's centre, or the max over the
/// bins it covers where it is wider than one bin (low rows are narrower than a bin: they read the same slope).
pub fn rows_of(db: &[f32]) -> Vec<f32> {
    let bin_hz = RATE / FFT as f32;
    let edge = |r: u32| ROW_HZ.0 * (ROW_HZ.1 / ROW_HZ.0).powf(r as f32 / ROWS as f32) / bin_hz;
    let last = db.len() - 1;
    (0..ROWS)
        .map(|r| {
            let (lo, hi) = (edge(r), edge(r + 1));
            let c = (lo + hi) * 0.5;
            let (i, k) = (c.floor() as usize, c.fract());
            let mid = db[i.min(last)] * (1.0 - k) + db[(i + 1).min(last)] * k;
            let wide = (hi.ceil() as usize).saturating_sub(lo.floor() as usize) > 1;
            if wide {
                db[lo.floor() as usize..(hi.ceil() as usize).min(db.len())]
                    .iter()
                    .copied()
                    .fold(mid, f32::max)
            } else {
                mid
            }
        })
        .collect()
}

/// OKLab to linear sRGB (Ottosson's matrices).
pub fn oklab_to_linear([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_93 * s3,
        -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_4 * s3,
        -0.004_196_086 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3,
    ]
}

fn encode(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let v = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (v * 255.0 + 0.5) as u8
}

/// The palette's path through OKLab at `t` in 0..1: lightness rises with `t`, hue sweeps from violet through teal to
/// green and a warm white, chroma swells in the middle.
pub fn path(t: f32) -> [f32; 3] {
    let l = 0.10 + 0.86 * t;
    let chroma = 0.075 * (std::f32::consts::PI * t).sin().max(0.0).powf(0.7) + 0.01 * (1.0 - t);
    let hue = (285.0 - 165.0 * t).to_radians();
    [l, chroma * hue.cos(), chroma * hue.sin()]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// 256 colours, equal steps along [`path`]'s arc length in OKLab.
pub struct OklabRamp {
    pub lut: Vec<[u8; 4]>,
    pub oklab: Vec<[f32; 3]>,
}

impl OklabRamp {
    pub fn new() -> OklabRamp {
        OklabRamp::along(path)
    }

    /// The palette of any path `t -> OKLab`, re-parametrised by arc length.
    pub fn along(f: impl Fn(f32) -> [f32; 3]) -> OklabRamp {
        const FINE: usize = 4096;
        let mut arc = Vec::with_capacity(FINE + 1);
        let mut total = 0.0;
        let mut prev = f(0.0);
        arc.push(0.0);
        for i in 1..=FINE {
            let p = f(i as f32 / FINE as f32);
            total += distance(prev, p);
            arc.push(total);
            prev = p;
        }
        let (mut lut, mut oklab) = (Vec::new(), Vec::new());
        let mut at = 0;
        for k in 0..256 {
            let want = total * k as f32 / 255.0;
            while at < FINE - 1 && arc[at + 1] < want {
                at += 1;
            }
            let span = (arc[at + 1] - arc[at]).max(1e-9);
            let t = (at as f32 + ((want - arc[at]) / span).clamp(0.0, 1.0)) / FINE as f32;
            let lab = f(t);
            let [r, g, b] = oklab_to_linear(lab);
            lut.push([encode(r), encode(g), encode(b), 255]);
            oklab.push(lab);
        }
        OklabRamp { lut, oklab }
    }

    /// The colour of a level, dBFS.
    pub fn color(&self, db: f32) -> [u8; 4] {
        let t = ((db - LEVEL_DB.0) / (LEVEL_DB.1 - LEVEL_DB.0)).clamp(0.0, 1.0);
        self.lut[(t * 255.0 + 0.5) as usize]
    }
}

impl Default for OklabRamp {
    fn default() -> Self {
        Self::new()
    }
}

/// The feed: whoever hears audio pushes mono samples at [`RATE`].
#[derive(Debug, Default)]
pub struct SpectroControl {
    pending: Mutex<Vec<f32>>,
}

impl SpectroControl {
    pub fn new() -> Arc<SpectroControl> {
        Arc::new(SpectroControl::default())
    }

    pub fn push(&self, samples: &[f32]) {
        if let Ok(mut p) = self.pending.lock() {
            p.extend_from_slice(samples);
            // A feed that outruns the draw keeps its newest two seconds.
            let keep = (RATE * 2.0) as usize;
            if p.len() > keep {
                let drop = p.len() - keep;
                p.drain(..drop);
            }
        }
    }

    fn take(&self) -> Vec<f32> {
        self.pending
            .lock()
            .map(|mut p| std::mem::take(&mut *p))
            .unwrap_or_default()
    }
}

const SHADER: &str = r#"
struct U { head: vec4f };   // width px, height px, newest column, columns
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var strip: texture_2d<f32>;
@group(0) @binding(2) var lin: sampler;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) fc: vec4f) -> @location(0) vec4f {
    let uv = vec2f(fc.x / u.head.x, 1.0 - fc.y / u.head.y);
    let cols = u.head.w;
    // The oldest column is at the left: the ring starts one past the newest.
    let col = (floor(uv.x * cols) + u.head.z + 1.0) % cols;
    return textureSampleLevel(strip, lin, vec2f((col + 0.5) / cols, uv.y), 0.0);
}
"#;

/// The strip as a scene.
pub struct Spectro {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    texture: wgpu::Texture,
    control: Arc<SpectroControl>,
    welch: Welch,
    palette: OklabRamp,
    carry: Vec<f32>,
    newest: u32,
    /// CPU seconds spent on the Welch columns in the last frame (the cost the GPU timestamps do not see).
    pub last_cpu_ms: f64,
}

impl Spectro {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, control: Arc<SpectroControl>) -> Spectro {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("spectro"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("spectro"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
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
            label: Some("spectro uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("spectro strip"),
            size: wgpu::Extent3d {
                width: COLUMNS,
                height: ROWS,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let palette = OklabRamp::new();
        let silent = palette.color(LEVEL_DB.0);
        let blank: Vec<u8> = (0..COLUMNS * ROWS).flat_map(|_| silent).collect();
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &blank,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(COLUMNS * 4),
                rows_per_image: Some(ROWS),
            },
            wgpu::Extent3d {
                width: COLUMNS,
                height: ROWS,
                depth_or_array_layers: 1,
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("spectro"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Spectro {
            pipeline,
            uniforms,
            bind,
            texture,
            control,
            welch: Welch::new(),
            palette,
            carry: Vec::new(),
            newest: COLUMNS - 1,
            last_cpu_ms: 0.0,
        }
    }

    /// Samples in one column's slice.
    pub fn interval() -> usize {
        (RATE / COLUMNS_PER_S) as usize + FFT
    }

    fn push_column(&mut self, gpu: &Gpu, slice: &[f32]) {
        let rows = rows_of(&self.welch.column_db(slice));
        self.newest = (self.newest + 1) % COLUMNS;
        let bytes: Vec<u8> = rows.iter().flat_map(|&db| self.palette.color(db)).collect();
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: self.newest,
                    y: 0,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(ROWS),
            },
            wgpu::Extent3d {
                width: 1,
                height: ROWS,
                depth_or_array_layers: 1,
            },
        );
    }
}

impl Scene3d for Spectro {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let started = std::time::Instant::now();
        let fresh = self.control.take();
        let had_feed = !fresh.is_empty();
        self.carry.extend(fresh);
        let hop = (RATE / COLUMNS_PER_S) as usize;
        let span = Self::interval();
        while self.carry.len() >= span {
            let slice: Vec<f32> = self.carry[..span].to_vec();
            self.push_column(f.gpu, &slice);
            self.carry.drain(..hop);
        }
        self.last_cpu_ms = started.elapsed().as_secs_f64() * 1e3;
        let block = [
            f.size.0 as f32,
            f.size.1 as f32,
            self.newest as f32,
            COLUMNS as f32,
        ];
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("spectro"),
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
        }
        if had_feed {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        *self = Spectro::new(gpu, format, self.control.clone());
        true
    }
}

#[cfg(test)]
#[path = "spectro_tests.rs"]
mod tests;
