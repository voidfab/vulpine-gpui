use std::sync::mpsc::{self, Receiver, TryRecvError};

use super::{padded_row, Offscreen};
use crate::{wgpu, Frame, Gpu, OutputColor, Scene3d};

struct Slot {
    buffer: wgpu::Buffer,
    pending: Option<(u32, Receiver<Result<(), wgpu::BufferAsyncError>>)>,
}

/// A numbered SDR readback as tightly packed BGRA8 (top row first).
pub struct ReadFrame {
    pub number: u32,
    pub bgra: Vec<u8>,
}

/// An offscreen SDR target plus two persistent staging buffers. The caller owns
/// the pacing: if both buffers are busy, `submit` refuses without queuing work.
pub struct Readback<'a> {
    gpu: &'a Gpu,
    target: Offscreen,
    slots: [Slot; 2],
    row: u32,
    read: usize,
    write: usize,
}

impl<'a> Readback<'a> {
    pub fn new(gpu: &'a Gpu, size: (u32, u32)) -> Self {
        let target = Offscreen::new(gpu, size);
        let (width, height) = target.size;
        let row = padded_row(width, OutputColor::Srgb);
        let slots = std::array::from_fn(|_| Slot {
            buffer: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("offscreen streaming readback"),
                size: u64::from(row) * u64::from(height),
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            pending: None,
        });
        Self {
            gpu,
            target,
            slots,
            row,
            read: 0,
            write: 0,
        }
    }

    /// Draw and copy in the same submission, without waiting on the GPU.
    /// Returns false if the next slot has not been consumed yet.
    pub fn submit(&mut self, scene: &mut dyn Scene3d, number: u32, now: f64) -> bool {
        let slot = &mut self.slots[self.write];
        if slot.pending.is_some() {
            return false;
        }
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        scene.draw(&mut Frame {
            gpu: self.gpu,
            encoder: &mut encoder,
            target: &self.target.view,
            format: self.target.color.format(),
            size: self.target.size,
            scale: 1.0,
            now,
        });
        let (width, height) = self.target.size;
        encoder.copy_texture_to_buffer(
            self.target.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &slot.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.gpu.queue.submit([encoder.finish()]);
        let (send, receive) = mpsc::sync_channel(1);
        slot.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        slot.pending = Some((number, receive));
        self.write ^= 1;
        true
    }

    /// Nonblocking; yields frames in submission order even if both slots are ready.
    pub fn try_read(&mut self) -> Result<Option<ReadFrame>, String> {
        self.gpu
            .device
            .poll(wgpu::PollType::Poll)
            .map_err(|err| err.to_string())?;
        let slot = &mut self.slots[self.read];
        let Some((number, receive)) = slot.pending.as_ref() else {
            return Ok(None);
        };
        match receive.try_recv() {
            Ok(result) => result.map_err(|err| err.to_string())?,
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => return Err("readback callback disconnected".into()),
        }
        let number = *number;
        let (width, height) = self.target.size;
        let slice = slot.buffer.slice(..);
        let mapped = slice.get_mapped_range().map_err(|err| err.to_string())?;
        let row_bytes = width as usize * 4;
        let bgra = if row_bytes == self.row as usize {
            mapped.to_vec()
        } else {
            let mut bgra = Vec::with_capacity(row_bytes * height as usize);
            for row in mapped.chunks_exact(self.row as usize) {
                bgra.extend_from_slice(&row[..row_bytes]);
            }
            bgra
        };
        drop(mapped);
        slot.buffer.unmap();
        slot.pending = None;
        self.read ^= 1;
        Ok(Some(ReadFrame { number, bgra }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Wake;
    use std::time::{Duration, Instant};

    /// An opaque frame (the looks' test card drew this row moved the readback into the engine).
    fn opaque(f: &mut Frame<'_>) -> Wake {
        f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("readback test clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.2,
                        g: 0.4,
                        b: 0.6,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        Wake::Idle
    }

    #[test]
    #[ignore = "requires a headless Metal device"]
    fn two_slots_read_tightly_packed_in_submission_order() {
        let gpu = Gpu::headless().unwrap();
        let mut target = Readback::new(&gpu, (65, 3));
        let mut card = opaque;
        assert!(target.submit(&mut card, 7, 0.0));
        assert!(target.submit(&mut card, 8, 0.0));
        assert!(!target.submit(&mut card, 9, 0.0));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut next = || loop {
            if let Some(frame) = target.try_read().unwrap() {
                return frame;
            }
            assert!(Instant::now() < deadline, "Metal readback timed out");
            std::thread::sleep(Duration::from_millis(1));
        };
        let first = next();
        let second = next();
        assert_eq!((first.number, second.number), (7, 8));
        assert_eq!(first.bgra.len(), 65 * 3 * 4);
        assert_eq!(first.bgra, second.bgra);
        let (pixels, _) = first.bgra.as_chunks::<4>();
        assert!(pixels.iter().all(|pixel| pixel[3] == 255));
        assert!(target.submit(&mut |_: &mut Frame<'_>| Wake::Idle, 9, 0.0));
    }
}
