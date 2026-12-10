//! A frame's GPU time from timestamp queries: the timer a scene's quality ladder reads and the receipts time a frame's
//! passes with. Moved down from the kit's `surface3d::quality` into the engine, so a renderer (the glTF/VRM and Live2D
//! loaders) times its frames on the engine alone; the ladder and the low-power rule stay the kit's.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::Arc;

use super::{wgpu, Gpu};

/// A frame's GPU time from timestamp queries: up to [`PASSES`] spans, each a start and an end written by the frame's
/// passes (one pass's own, or one pass's start and a later pass's end in the same command buffer), summed; a frame
/// whose spans did not all write is not counted. Resolved into a small buffer read back a frame or two later (48 bytes
/// a frame; never a picture): straight into the buffer that is mapped where the device maps what the GPU writes
/// ([`GpuTimer::direct`]), else into a resolve buffer copied to it. Needs the device's `TIMESTAMP_QUERY`
/// ([`super::DeviceWish`]); [`GpuTimer::new`] answers `None` without it.
pub struct GpuTimer {
    set: wgpu::QuerySet,
    /// The resolve buffer the stamps are copied out of (`None`: they resolve into each slot's mapped buffer).
    resolve: Option<wgpu::Buffer>,
    slots: Vec<Slot>,
    period_ns: f32,
    /// Frames read back whose stamps did not make a time, by the first pass that wrote none (start 0, or an end
    /// before its start).
    pub unreadable: [u64; PASSES],
}

/// The passes a frame may time.
pub const PASSES: usize = 3;
const STAMP_BYTES: usize = PASSES * 2 * 8;
/// wgpu's `QUERY_RESOLVE_BUFFER_ALIGNMENT`: each slot resolves at its own multiple of it.
const RESOLVE_STRIDE: usize = 256;

struct Slot {
    read: wgpu::Buffer,
    /// 0 free, 5 written (stamps in a submitted frame), 1 encoded (resolved, not yet mapped), 2 mapping, 3 mapped,
    /// 4 failed.
    state: Arc<AtomicU8>,
    rung: usize,
    passes: usize,
}

/// The query indices of one frame's measurement: a start and an end for each of its passes.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    slot: usize,
    passes: usize,
}

impl Stamp {
    /// Pass `pass`'s start (0-based, under [`PASSES`]); a frame times as many passes as it names.
    pub fn begin(self, pass: usize) -> u32 {
        (self.slot * PASSES * 2 + pass.min(self.passes - 1) * 2) as u32
    }

    pub fn end(self, pass: usize) -> u32 {
        self.begin(pass) + 1
    }
}

const SLOTS: usize = 3;
const FREE: u8 = 0;
const ENCODED: u8 = 1;
const MAPPING: u8 = 2;
const MAPPED: u8 = 3;
const FAILED: u8 = 4;
const WRITTEN: u8 = 5;

impl GpuTimer {
    pub fn new(gpu: &Gpu) -> Option<GpuTimer> {
        GpuTimer::open(gpu, gpu.caps.has(wgpu::Features::MAPPABLE_PRIMARY_BUFFERS))
    }

    /// The timer with a staging copy whatever the device maps (measures both ways).
    #[doc(hidden)]
    pub fn staged(gpu: &Gpu) -> Option<GpuTimer> {
        GpuTimer::open(gpu, false)
    }

    fn open(gpu: &Gpu, direct: bool) -> Option<GpuTimer> {
        if !gpu.caps.has(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let device = &gpu.device;
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("gpu timer"),
            ty: wgpu::QueryType::Timestamp,
            count: (SLOTS * PASSES * 2) as u32,
        });
        let resolve = (!direct).then(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu timer resolve"),
                size: (SLOTS * RESOLVE_STRIDE) as u64,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
        });
        // where the device maps what the GPU writes, the stamps resolve into the buffer that is read
        let read = if direct {
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::QUERY_RESOLVE
        } else {
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST
        };
        let slots = (0..SLOTS)
            .map(|_| Slot {
                read: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("gpu timer read"),
                    size: STAMP_BYTES as u64,
                    usage: read,
                    mapped_at_creation: false,
                }),
                state: Arc::new(AtomicU8::new(FREE)),
                rung: 0,
                passes: 1,
            })
            .collect();
        Some(GpuTimer {
            set,
            resolve,
            slots,
            period_ns: gpu.queue.get_timestamp_period(),
            unreadable: [0; PASSES],
        })
    }

    pub fn query_set(&self) -> &wgpu::QuerySet {
        &self.set
    }

    /// The stamps resolve straight into the buffer that is mapped (no copy into a staging buffer): the device has
    /// `MAPPABLE_PRIMARY_BUFFERS` (an integrated GPU, [`super::Caps`]).
    pub fn direct(&self) -> bool {
        self.resolve.is_none()
    }

    /// At a frame's start, with the frame's encoder before any pass: asks for the measurements resolved in earlier
    /// frames (submitted since), returns the ones read back, as (rung, GPU ms), and resolves the last frames' stamps
    /// into this frame's encoder. A frame's stamps are resolved by the NEXT command buffer: resolved in their own, a
    /// render pass's end-of-pass stamp is often not written yet on Apple's GPUs (measured: 230 of 241 frames).
    pub fn collect(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Vec<(usize, f32)> {
        for slot in &self.slots {
            if slot.state.load(Relaxed) == ENCODED {
                slot.state.store(MAPPING, Relaxed);
                let state = slot.state.clone();
                slot.read
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |r| {
                        state.store(if r.is_ok() { MAPPED } else { FAILED }, Relaxed);
                    });
            }
        }
        let _ = device.poll(wgpu::PollType::Poll);
        let mut out = Vec::new();
        for slot in &self.slots {
            match slot.state.load(Relaxed) {
                MAPPED => {
                    let ticks = match slot.read.slice(..).get_mapped_range() {
                        Ok(data) => pass_ticks(&data, slot.passes),
                        Err(_) => Err(0),
                    };
                    slot.read.unmap();
                    slot.state.store(FREE, Relaxed);
                    match ticks {
                        Ok(ticks) => {
                            let ms = ticks as f64 * f64::from(self.period_ns) / 1e6;
                            out.push((slot.rung, ms as f32));
                        }
                        Err(pass) => self.unreadable[pass.min(PASSES - 1)] += 1,
                    }
                }
                FAILED => slot.state.store(FREE, Relaxed),
                _ => {}
            }
        }
        for at in 0..self.slots.len() {
            if self.slots[at].state.load(Relaxed) == WRITTEN {
                self.resolve_slot(encoder, at);
            }
        }
        out
    }

    fn resolve_slot(&self, encoder: &mut wgpu::CommandEncoder, at: usize) {
        let offset = (at * RESOLVE_STRIDE) as u64;
        let slot = &self.slots[at];
        let first = (at * PASSES * 2) as u32;
        let count = (slot.passes * 2) as u32;
        match &self.resolve {
            Some(resolve) => {
                encoder.resolve_query_set(&self.set, first..first + count, resolve, offset);
                encoder.copy_buffer_to_buffer(resolve, offset, &slot.read, 0, u64::from(count) * 8);
            }
            None => encoder.resolve_query_set(&self.set, first..first + count, &slot.read, 0),
        }
        slot.state.store(ENCODED, Relaxed);
    }

    /// A free slot for this frame's measurement of `passes` passes (none while every slot waits on the GPU: the
    /// frame goes unmeasured).
    pub fn begin(&self, passes: usize) -> Option<Stamp> {
        self.slots
            .iter()
            .position(|s| s.state.load(Relaxed) == FREE)
            .map(|slot| Stamp {
                slot,
                passes: passes.clamp(1, PASSES),
            })
    }

    /// After the frame's last pass: its stamps are written (resolved by the next frame's [`GpuTimer::collect`], each
    /// slot at its own 256-byte offset, wgpu's alignment for a resolve).
    pub fn finish(&mut self, stamp: Stamp, rung: usize) {
        let slot = &mut self.slots[stamp.slot];
        slot.rung = rung;
        slot.passes = stamp.passes;
        slot.state.store(WRITTEN, Relaxed);
    }
}

/// The sum of `passes` passes' (end - start) ticks from a read-back slot; the first pass that wrote no time (a start
/// of 0, an end before its start, or no bytes) is the error.
pub fn pass_ticks(data: &[u8], passes: usize) -> Result<u64, usize> {
    let word = |at: usize| -> Option<u64> {
        let mut b = [0u8; 8];
        b.copy_from_slice(data.get(at..at + 8)?);
        Some(u64::from_ne_bytes(b))
    };
    let mut total = 0u64;
    for pass in 0..passes {
        match (word(pass * 16), word(pass * 16 + 8)) {
            (Some(start), Some(end)) if start != 0 && end >= start => total += end - start,
            _ => return Err(pass),
        }
    }
    Ok(total)
}
