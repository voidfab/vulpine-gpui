//! A solar clock, not an animation clock. A host can fly around it by changing
//! `longitude`, but the pass itself always rests. Adapted from Adolanium's Horizon
//! (MIT, 2026), Natural Earth public domain; see LICENSE-horizon.

use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::color;
use gpui::Rgba;
use std::f64::consts::TAU;
use wgpu::util::DeviceExt;

pub type SunDir = [f32; 3];
pub type Ramp5 = [Rgba; 5];
/// Left, top, right, bottom in dither cells, measured from the top left.
pub type CalmRect = [f32; 4];
pub const LAND: &[u8; 16384] = include_bytes!("earth.land");

/// Unit vector in Earth coordinates: +Y north, +Z Greenwich, +X east.
/// Geometric approximation with an equation-of-time correction, not ephemeris data.
pub fn sun_dir(unix_s: i64) -> SunDir {
    let days = unix_s.div_euclid(86_400);
    // Fold to one Gregorian cycle beginning on 1 Jan 2000.
    let mut ordinal = (days - 10_957).rem_euclid(146_097);
    for year in 0..400 {
        let length = if year % 4 == 0 && !matches!(year, 100 | 200 | 300) {
            366
        } else {
            365
        };
        if ordinal < length {
            break;
        }
        ordinal -= length;
    }
    let fraction = unix_s.rem_euclid(86_400) as f64 / 86_400.;
    let day = ordinal as f64 + 1. + fraction;
    let b = TAU * (day - 81.) / 364.;
    let minutes = 9.87 * (2. * b).sin() - 7.53 * b.cos() - 1.5 * b.sin();
    let lat = -23.44_f64.to_radians() * (TAU * (day + 10.) / 365.).cos();
    let lon = TAU * (0.5 - fraction - minutes / 1440.);
    [lat.cos() * lon.sin(), lat.sin(), lat.cos() * lon.cos()].map(|v| v as f32)
}

/// Four distinct lightnesses over the paper. Retinting does not rebuild the atlas.
pub fn inks(paper: Rgba, accent: Rgba) -> Ramp5 {
    let hue = color::rgba_to_oklab(accent).to_oklch().h;
    let stops = if color::rgba_to_oklab(paper).l < 0.5 {
        [(0.29, 0.085), (0.51, 0.15), (0.77, 0.15), (0.96, 0.038)]
    } else {
        [(0.88, 0.045), (0.57, 0.134), (0.40, 0.14), (0.22, 0.06)]
    };
    let [deep, mid, glow, hot] =
        stops.map(|(l, c)| color::clipped_srgb(color::oklch(l, c, hue, 1.)));
    [paper, deep, mid, glow, hot]
}

#[derive(Clone, Copy)]
pub struct Planet {
    pub land: &'static [u8; 16384],
    pub sun: SunDir,
    pub ink: Ramp5,
    pub calm: CalmRect,
}

// Little-bit-first coast mask and city glow become a two-channel map once
// per upload. The seam wraps; longitude shrinks with cos(latitude).
fn atlas(mask: &[u8; 16384]) -> Vec<u8> {
    let mut map = vec![0u8; 512 * 256 * 2];
    for (i, pair) in map.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        pair[0] = ((mask[i >> 3] >> (i & 7)) & 1) * 255;
    }
    for &[a, b, c, d, weight] in include_bytes!("earth.cities").as_chunks::<5>().0 {
        let lat = f32::from(i16::from_le_bytes([a, b])) / 100.;
        let lon = f32::from(i16::from_le_bytes([c, d])) / 100.;
        let x = (lon + 180.) * 512. / 360. - 0.5;
        let y = (90. - lat) * 256. / 180. - 0.5;
        let k = lat.to_radians().cos().max(0.3);
        let sigma = 0.75 + 0.45 * f32::from(weight);
        let span = (3. * sigma / k).ceil() as i32;
        for j in (y as i32 - span).max(0)..=(y as i32 + span).min(255) {
            for i in x as i32 - span..=x as i32 + span {
                let r2 = ((i as f32 - x) * k).powi(2) + (j as f32 - y).powi(2);
                let glow = (-0.5 * r2 / sigma.powi(2)).exp() * (0.55 + 0.15 * f32::from(weight));
                let p = &mut map[2 * (512 * j + i.rem_euclid(512)) as usize + 1];
                *p = p.saturating_add((255. * glow) as u8);
            }
        }
    }
    map
}

/// Optional premultiplied companion image in the sky. Draw into `satellite`
/// before the pass and set `diameter` to a fraction of the short side.
pub struct PlanetPass {
    pub satellite: wgpu::TextureView,
    pub diameter: f32,
    /// 0: partial occultation. 1: clear of the horizon on a wide canvas.
    pub rise: f32,
    pub longitude: f32,
    pub calm: CalmRect,
    pub sun: SunDir,
    pub ink: Ramp5,
    land: &'static [u8; 16384],
    side: u32,
    pipe: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl PlanetPass {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, planet: Planet, side: u32) -> Self {
        let device = &gpu.device;
        let label = Some("terminator");
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label,
            source: wgpu::ShaderSource::Wgsl(crate::wgsl::PLANET.into()),
        });
        let pipe = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_planet"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_planet"),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label,
            size: 9 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = |width, height, format, usage| wgpu::TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            dimension: wgpu::TextureDimension::D2,
            mip_level_count: 1,
            sample_count: 1,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | usage,
            view_formats: &[],
        };
        let map = device
            .create_texture_with_data(
                &gpu.queue,
                &texture(
                    512,
                    256,
                    wgpu::TextureFormat::Rg8Unorm,
                    wgpu::TextureUsages::COPY_DST,
                ),
                wgpu::util::TextureDataOrder::LayerMajor,
                &atlas(planet.land),
            )
            .create_view(&Default::default());
        let side = side.clamp(1, 2048);
        let satellite = device
            .create_texture(&texture(
                side,
                side,
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            ))
            .create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&map),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&satellite),
                },
            ],
        });
        Self {
            pipe,
            uniform,
            bind,
            satellite,
            diameter: 0.,
            rise: 1.,
            longitude: 0.,
            side,
            land: planet.land,
            calm: planet.calm,
            sun: planet.sun,
            ink: planet.ink,
        }
    }
}

impl Scene3d for PlanetPass {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let [x, y, z] = self.sun;
        let mut block = [[0f32; 4]; 9];
        block[0] = [
            f.size.0 as f32,
            f.size.1 as f32,
            f.scale.max(1.).round(),
            self.longitude,
        ];
        block[1] = [x, y, z, self.diameter];
        block[2] = self.calm;
        for (dst, c) in block[3..].iter_mut().zip(self.ink) {
            *dst = [c.r, c.g, c.b, 1.];
        }
        block[8][0] = self.rise.clamp(0., 1.);
        let mut bytes = [0u8; 144];
        for (dst, n) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(block.into_iter().flatten())
        {
            *dst = n.to_le_bytes();
        }
        f.gpu.queue.write_buffer(&self.uniform, 0, &bytes);
        let mut pass = super::post_pass(f.encoder, f.target, "terminator");
        pass.set_pipeline(&self.pipe);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
        Wake::Idle
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let planet = Planet {
            land: self.land,
            sun: self.sun,
            ink: self.ink,
            calm: self.calm,
        };
        let mut next = Self::new(gpu, format, planet, self.side);
        next.longitude = self.longitude;
        next.diameter = self.diameter;
        next.rise = self.rise;
        *self = next;
        true
    }
}
