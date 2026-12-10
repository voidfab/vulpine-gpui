//! The luminance mip pyramid in one dispatch: a picture's log2 luminance averaged down to 1 x 1, every level written to
//! one storage buffer, by one compute dispatch (`wgsl/spd.wgsl`). After webgpu-spd (Copyright (c) 2024 Lukas
//! Herzberger, MIT; src/index.ts:156-260, 542-590), the WebGPU port of the FidelityFX SDK's single pass downsampler
//! (Copyright (C) 2023 Advanced Micro Devices, Inc., MIT); notices `libs/gpui/gpui-looks/LICENSE-webgpu-spd`.
//!
//! - **How.** One workgroup of 256 per 64 x 64 tile reduces the tile to levels 1..6 in workgroup memory; the last
//!   workgroup to finish (a global atomic counter, reset by that workgroup for the next dispatch) reduces the tiles'
//!   means to the rest. A picture up to [`crate::exposure::MAX_SIDE`] a side (64 tiles of 64). Every value carries its
//!   real pixel count, so a partial tile at the edge and a NaN pixel weigh what they hold.
//! - **The layout** is [`crate::exposure::Layout`]; [`crate::exposure::pyramid`] is the CPU twin the tests hold the
//!   GPU to.
//! - **What it costs:** one dispatch of `ceil(w / 64) * ceil(h / 64)` workgroups, one read of each pixel, and a
//!   buffer of about a third of the picture's pixel count in floats. Timed as `spd` (vulpine-gpui-surface's profile mode).
//!
//! Library-shaped: a source texture in, a buffer out; nothing of the exposure's.

use super::profile::Profiled;
use super::{wgpu, Gpu};
use crate::exposure::Layout;

const SHADER: &str = crate::wgsl::SPD;
/// The uniform's bytes: the header (eight u32) and thirteen levels' (offset, width, height, 0).
const META_BYTES: usize = 8 * 4 + 13 * 16;

/// The kernel, built once per device.
pub struct Spd {
    pipeline: wgpu::ComputePipeline,
}

impl Spd {
    pub fn new(gpu: &Gpu) -> Spd {
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("spd"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
        let pipeline = gpu
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("spd"),
                layout: None,
                module: &module,
                entry_point: Some("downsample"),
                compilation_options: Default::default(),
                cache: None,
            });
        Spd { pipeline }
    }
}

/// The uniform's bytes for `layout`.
fn meta(layout: &Layout, linear: bool) -> [u8; META_BYTES] {
    let mut words = [0u32; META_BYTES / 4];
    words[0] = layout.size.0;
    words[1] = layout.size.1;
    words[2] = layout.groups.0;
    words[3] = layout.groups.1;
    words[4] = layout.levels;
    words[5] = u32::from(linear);
    for m in 1..=layout.levels {
        let (off, w, h) = layout.mip(m);
        let at = 8 + 4 * m as usize;
        words[at] = off;
        words[at + 1] = w;
        words[at + 2] = h;
    }
    let mut bytes = [0u8; META_BYTES];
    for (chunk, w) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *chunk = w.to_le_bytes();
    }
    bytes
}

/// One picture's pyramid: its layout, its buffers and their binding to the picture.
pub struct Pyramid {
    layout: Layout,
    levels: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl Pyramid {
    /// The pyramid of `src` (a picture of `size`, sampled as floats: linear light with `linear`, else encoded
    /// sRGB); none for a picture the pyramid cannot hold (empty, or a side over the most).
    pub fn new(
        gpu: &Gpu,
        spd: &Spd,
        src: &wgpu::TextureView,
        size: (u32, u32),
        linear: bool,
    ) -> Option<Pyramid> {
        let layout = Layout::new(size)?;
        let device = &gpu.device;
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("spd meta"),
            size: META_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&uniform, 0, &meta(&layout, linear));
        let storage = |label, bytes: u64, extra| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes.max(4),
                usage: wgpu::BufferUsages::STORAGE | extra,
                mapped_at_creation: false,
            })
        };
        let levels = storage(
            "spd levels",
            u64::from(layout.floats) * 4,
            wgpu::BufferUsages::COPY_SRC,
        );
        let mid = storage(
            "spd tiles",
            u64::from(layout.groups.0 * layout.groups.1) * 8,
            wgpu::BufferUsages::empty(),
        );
        // wgpu zeroes a new buffer: the counter starts at 0, and the last workgroup puts it back there
        let counter = storage("spd counter", 4, wgpu::BufferUsages::empty());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("spd"),
            layout: &spd.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: levels.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: mid.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: counter.as_entire_binding(),
                },
            ],
        });
        Some(Pyramid {
            layout,
            levels,
            bind,
        })
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The buffer every level is written to (`layout().mip(m)` says where).
    pub fn levels(&self) -> &wgpu::Buffer {
        &self.levels
    }

    /// The one dispatch, after whatever drew the picture in `encoder`.
    pub fn encode(&self, spd: &Spd, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.profiled_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("spd"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&spd.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.dispatch_workgroups(self.layout.groups.0, self.layout.groups.1, 1);
    }

    /// Every level read back (a test's, or evidence's: it waits for the GPU).
    pub fn read(&self, gpu: &Gpu) -> Result<Vec<f32>, String> {
        let bytes = u64::from(self.layout.floats) * 4;
        let out = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("spd read"),
            size: bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("spd read"),
            });
        encoder.copy_buffer_to_buffer(&self.levels, 0, &out, 0, bytes);
        {
            let _submit = gpu.submitting();
            gpu.queue.submit([encoder.finish()]);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        out.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("spd: poll: {e}"))?;
        rx.recv()
            .map_err(|e| format!("spd: the map never answered: {e}"))?
            .map_err(|e| format!("spd: map: {e}"))?;
        let values = {
            let mapped = out
                .get_mapped_range(..)
                .map_err(|e| format!("spd: mapped range: {e}"))?;
            mapped
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect()
        };
        out.unmap();
        Ok(values)
    }
}

#[cfg(test)]
#[path = "spd_tests.rs"]
mod tests;
