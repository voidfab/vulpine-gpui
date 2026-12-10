//! A scene drawn once into a texture and read back: what a gate or a receipt holds against a baseline, the scene's own
//! picture with no window (the engine's, the looks' `passes::offscreen` before). A window never does this: its frames
//! go to the layer and nothing is copied (the surface3d gate counts that). [`render`] is the one readback, on a device
//! of its own ([`super::Gpu::headless`]) or a window's (it holds the device's submit lock).
//!
//! [`Offscreen`] keeps one target across many frames of a scene on a scripted clock (the signal filaments' gate draws
//! hundreds of frames for their GPU times and reads one picture back at the end).

use super::{wgpu, Frame, Gpu, OutputColor, Scene3d, Wake};

mod readback;
pub use readback::{ReadFrame, Readback};

/// One drawn frame: its pixels as RGBA bytes, row after row with no padding, and the scene's answer.
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub wake: Wake,
}

impl Picture {
    /// The pixel at (x, y) as RGBA.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[at],
            self.rgba[at + 1],
            self.rgba[at + 2],
            self.rgba[at + 3],
        ]
    }
}

/// wgpu's row pitch for a copy into a buffer.
fn padded_row(width: u32, color: OutputColor) -> u32 {
    let row = width * color.bytes_per_pixel();
    row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

/// Draws `scene` once at `size` pixels and `scale`, at `now` on its clock, into a [`super::FORMAT`] texture cleared to
/// transparent, and reads it back (BGRA as written, handed back as RGBA).
pub fn render(
    gpu: &Gpu,
    scene: &mut dyn Scene3d,
    size: (u32, u32),
    scale: f32,
    now: f64,
) -> Result<Picture, String> {
    let (bytes, wake) = render_raw(gpu, scene, size, scale, now, OutputColor::Srgb)?;
    let rgba = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    Ok(Picture {
        width: size.0.max(1),
        height: size.1.max(1),
        rgba,
        wake,
    })
}

/// Stored half-float attachment samples, decoded without clipping, color conversion, unpremultiplication or
/// quantization. RGB is encoded extended sRGB, alpha is linear coverage. This is *source* evidence, not proof
/// that a display/compositor showed P3: pair it with an ICC-profile-aware capture of the composed window.
#[derive(Clone, Debug)]
pub struct FloatPicture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<[f32; 4]>,
    pub wake: Wake,
}

pub fn render_float(
    gpu: &Gpu,
    scene: &mut dyn Scene3d,
    size: (u32, u32),
    scale: f32,
    now: f64,
) -> Result<FloatPicture, String> {
    let (bytes, wake) = render_raw(gpu, scene, size, scale, now, OutputColor::ExtendedSrgb)?;
    let rgba = bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|p| std::array::from_fn(|i| half(u16::from_le_bytes([p[i * 2], p[i * 2 + 1]]))))
        .collect();
    Ok(FloatPicture {
        width: size.0.max(1),
        height: size.1.max(1),
        rgba,
        wake,
    })
}

// IEEE 754 binary16, including signed subnormals, infinities and NaNs (readback must not hide defects).
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let fraction = f32::from(bits & 0x3ff);
    match (bits >> 10) & 0x1f {
        0 => sign * fraction * 2f32.powi(-24),
        31 if fraction == 0.0 => sign * f32::INFINITY,
        31 => f32::NAN,
        exponent => sign * (1.0 + fraction / 1024.0) * 2f32.powi(i32::from(exponent) - 15),
    }
}

fn render_raw(
    gpu: &Gpu,
    scene: &mut dyn Scene3d,
    size: (u32, u32),
    scale: f32,
    now: f64,
    color: OutputColor,
) -> Result<(Vec<u8>, Wake), String> {
    let (width, height) = (size.0.max(1), size.1.max(1));
    let row_bytes = width * color.bytes_per_pixel();
    let device = &gpu.device;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: color.format(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let pitch = padded_row(width, color);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("offscreen readback"),
        size: u64::from(pitch) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    // The target starts transparent, as a drawable a scene clears itself. The clear is submitted before the scene
    // draws: a scene that submits an encoder of its own inside its draw (three-rs does) lands after it, not under it.
    let mut clear = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("offscreen clear"),
    });
    {
        let _ = clear.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("offscreen clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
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
    }
    {
        let _submit = gpu.submitting();
        gpu.queue.submit([clear.finish()]);
    }
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("offscreen"),
    });
    let wake = {
        let mut frame = Frame {
            gpu,
            encoder: &mut encoder,
            target: &view,
            format: color.format(),
            size: (width, height),
            scale,
            now,
        };
        scene.draw(&mut frame)
    };
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    {
        let _submit = gpu.submitting();
        gpu.queue.submit([encoder.finish()]);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = tx.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("offscreen: poll: {e}"))?;
    rx.recv()
        .map_err(|e| format!("offscreen: the map never answered: {e}"))?
        .map_err(|e| format!("offscreen: map: {e}"))?;
    let mut bytes = Vec::with_capacity((row_bytes * height) as usize);
    {
        let mapped = buffer
            .get_mapped_range(..)
            .map_err(|e| format!("offscreen: mapped range: {e}"))?;
        for row in mapped.chunks(pitch as usize).take(height as usize) {
            bytes.extend_from_slice(&row[..row_bytes as usize]);
        }
    }
    buffer.unmap();
    Ok((bytes, wake))
}

/// An off-screen target the size of a view's drawable, in the default format ([`super::FORMAT`]) unless opted in.
pub struct Offscreen {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    color: OutputColor,
}

impl Offscreen {
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Offscreen {
        Self::with_color(gpu, size, OutputColor::Srgb)
    }

    /// Explicit attachment contract. Build the scene with `color.format()` too; the legacy constructor/readback
    /// remains byte sRGB. Float evidence uses [`render_float`] rather than an 8-bit PNG.
    pub fn with_color(gpu: &Gpu, size: (u32, u32), color: OutputColor) -> Offscreen {
        let size = (size.0.max(1), size.1.max(1));
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: color.format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Offscreen {
            texture,
            view,
            size,
            color,
        }
    }

    /// The target's view (the render-scale gate draws its own frames into it).
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Draws one frame of `scene` at `now` (seconds), submits it and waits for the GPU; returns the scene's answer.
    pub fn draw(&self, gpu: &Gpu, scene: &mut dyn Scene3d, now: f64, scale: f32) -> Wake {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("offscreen"),
            });
        let wake = {
            let mut frame = Frame {
                gpu,
                encoder: &mut encoder,
                target: &self.view,
                format: self.color.format(),
                size: self.size,
                scale,
                now,
            };
            scene.draw(&mut frame)
        };
        gpu.queue.submit([encoder.finish()]);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        wake
    }

    /// [`Offscreen::draw`] under `profiler` (its passes timed and named); waits for the GPU and answers the scene's
    /// answer and the frame's passes (`None` when the read-back has not come yet).
    #[cfg(feature = "profile")]
    pub fn draw_profiled(
        &self,
        gpu: &Gpu,
        scene: &mut dyn Scene3d,
        now: f64,
        scale: f32,
        profiler: &super::profile::Profiler,
    ) -> (Wake, Option<super::profile::FrameProfile>) {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("offscreen"),
            });
        let wake = profiler.scoped(|| {
            let mut frame = Frame {
                gpu,
                encoder: &mut encoder,
                target: &self.view,
                format: self.color.format(),
                size: self.size,
                scale,
                now,
            };
            scene.draw(&mut frame)
        });
        let frame = gpu.queue.submit([encoder.finish()]);
        profiler.resolve_after(gpu, frame);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        (wake, profiler.finished(&gpu.queue))
    }

    /// The picture as RGBA rows, top first (a readback: for a capture only, never on a view).
    pub fn read_rgba(&self, gpu: &Gpu) -> Vec<u8> {
        assert_eq!(
            self.color,
            OutputColor::Srgb,
            "use render_float for unclipped float evidence"
        );
        let (w, h) = self.size;
        let row = padded_row(w, self.color);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("offscreen read"),
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("offscreen read"),
            });
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let Ok(data) = buffer.slice(..).get_mapped_range() else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let start = (y * row) as usize;
            for px in data[start..start + (w * 4) as usize].as_chunks::<4>().0 {
                // BGRA to RGBA
                out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_padded_to_wgpus_copy_alignment() {
        assert_eq!(padded_row(64, OutputColor::Srgb), 256);
        assert_eq!(padded_row(65, OutputColor::Srgb), 512);
        assert_eq!(padded_row(1, OutputColor::Srgb), 256);
        assert_eq!(padded_row(32, OutputColor::ExtendedSrgb), 256);
        assert_eq!(padded_row(33, OutputColor::ExtendedSrgb), 512);
    }

    /// A scene that draws on an encoder of its own and submits it inside its draw, as three-rs does.
    struct OwnSubmit;

    impl Scene3d for OwnSubmit {
        fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
            let mut own = f
                .gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("own") });
            {
                let _ = own.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("own clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: f.target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::RED),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            }
            let _submit = f.gpu.submitting();
            f.gpu.queue.submit([own.finish()]);
            Wake::Idle
        }
    }

    #[test]
    fn a_scene_that_submits_its_own_encoder_is_read_back_not_cleared_away() {
        // The target's clear went in the same encoder as the copy, submitted after the scene's own, so a three-rs
        // scene (the three-rs tile, FOXFIRE) read back transparent
        let gpu = Gpu::headless().expect("a Metal device");
        let picture = render(&gpu, &mut OwnSubmit, (8, 8), 1.0, 0.0).expect("rendered");
        assert_eq!(
            &picture.rgba[..4],
            &[255, 0, 0, 255],
            "the scene's own red, read back"
        );
    }

    #[test]
    fn half_readback_keeps_extended_values_and_defects() {
        assert_eq!(half(0xbc00), -1.0);
        assert_eq!(half(0x4000), 2.0);
        assert_eq!(half(0x0001), 2f32.powi(-24));
        assert_eq!(half(0x8000).to_bits(), (-0.0f32).to_bits());
        assert!(half(0x7c00).is_infinite());
        assert!(half(0x7e00).is_nan());
    }
}
