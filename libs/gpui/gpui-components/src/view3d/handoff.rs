//! A texture written on one queue and read on another, on one MTLDevice, with no CPU wait between them and no copy. The
//! shape is cranpose-gpu-interop's QueueBridge (an `MTLSharedEvent` with a rising value, the writer's queue signalling
//! it and the reader's queue waiting on it), on wgpu-hal 30.0.1's own hooks (`add_signal_event`, `add_wait_event`,
//! `enable_strict_event_sync`), so no wgpu fork.
//!
//! Who uses it: anything that writes pictures on a queue that is not the process device's (rule 1: one device for the
//! views): a second wgpu device (a model runtime that insists on its own), GPUI's renderer, a video decoder's queue.
//! A producer that can encode into the process device's own queue needs none of this (rule 4: one queue, Metal's
//! hazard tracking orders it).
//!
//! What it does not do: the import is valid for one pair of devices. After either side's device is lost the
//! imported texture is dead; its owner keeps it in an [`vulpine_gpui_surface::EpochBound`] and imports again (rule 8).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::Message;
use objc2_metal::{MTLDevice, MTLSharedEvent, MTLTextureType};

use vulpine_gpui_surface::{wgpu, Gpu};

type Metal = wgpu::hal::api::Metal;

/// One writer-to-reader handoff: an `MTLSharedEvent` on the device and the last value handed out. Each frame the
/// writer signals a new value ([`Handoff::submit_and_signal`]) and the reader waits for it
/// ([`Handoff::wait_and_submit`]); neither thread blocks.
pub struct Handoff {
    event: Retained<ProtocolObject<dyn MTLSharedEvent>>,
    value: AtomicU64,
}

impl Handoff {
    /// A new event on `gpu`'s MTLDevice (none on a backend that is not Metal).
    pub fn new(gpu: &Gpu) -> Option<Handoff> {
        // SAFETY: the hal device is read for its MTLDevice; nothing wgpu tracks is touched.
        let event = unsafe { gpu.device.as_hal::<Metal>() }?
            .raw_device()
            .newSharedEvent()?;
        Some(Handoff {
            event,
            value: AtomicU64::new(0),
        })
    }

    /// The writer's side: `buffers` submitted on `gpu`'s queue, and the event raised to a new value once they have
    /// finished on the GPU. The value is returned for the reader. Staged and submitted under the device's submit
    /// lock: wgpu-hal stages events queue-wide, so another thread's submit would take this signal (rule 6).
    pub fn submit_and_signal(
        &self,
        gpu: &Gpu,
        buffers: impl IntoIterator<Item = wgpu::CommandBuffer>,
    ) -> Option<u64> {
        let value = self.value.fetch_add(1, Relaxed) + 1;
        let _quiet = gpu.submitting();
        {
            // SAFETY: staging an event on the hal queue; wgpu-core's own state is not touched.
            let queue = unsafe { gpu.queue.as_hal::<Metal>() }?;
            queue.add_signal_event(self.event.clone(), value);
        }
        gpu.queue.submit(buffers);
        Some(value)
    }

    /// The reader's side: `buffers` submitted on `gpu`'s queue and held on the GPU until the event reaches `value`.
    /// The calling thread does not wait. `gpu`'s queue must be strict ([`strict`]) before the buffers' encoders were
    /// made, or the hold is best effort (wgpu-hal's own warning: a wait on a separate command buffer does not gate
    /// command buffers that share no tracked resource with it).
    ///
    /// The hold is bounded by Metal's GPU watchdog: a reader held past it (between 3 and 6 s on an M2 Max) is discarded
    /// unrun, and wgpu still reports its submission done. Signal within a frame or two; a writer that may stall for
    /// seconds must not be waited on from the GPU.
    pub fn wait_and_submit(
        &self,
        gpu: &Gpu,
        value: u64,
        buffers: impl IntoIterator<Item = wgpu::CommandBuffer>,
    ) -> Option<wgpu::SubmissionIndex> {
        let _quiet = gpu.submitting();
        {
            // SAFETY: as in `submit_and_signal`.
            let queue = unsafe { gpu.queue.as_hal::<Metal>() }?;
            queue.add_wait_event(self.event.clone(), value);
        }
        Some(gpu.queue.submit(buffers))
    }

    /// The highest value the GPU has signalled so far.
    pub fn signaled(&self) -> u64 {
        self.event.signaledValue()
    }
}

/// Makes `gpu`'s queue gate every command buffer on the events it is told to wait for (wgpu-hal's
/// `enable_strict_event_sync`): one extra wait per command buffer and one internal command buffer per submit, for the
/// queue's whole life. Only a queue that reads another queue's work turns it on (rule 7). Call it before the
/// encoders whose submits must wait are made. False when the backend is not Metal or the event could not be made.
pub fn strict(gpu: &Gpu) -> bool {
    // SAFETY: the hal queue's own opt-in; wgpu-core's state is not touched.
    unsafe { gpu.queue.as_hal::<Metal>() }.is_some_and(|q| q.enable_strict_event_sync().is_ok())
}

/// `texture`, made on another device on the same MTLDevice, as a texture of `into`: the same MTLTexture (retained,
/// no copy), described by `desc`, which must be the descriptor it was made with (size, format, usage). wgpu starts
/// it in the `UNINITIALIZED` state and never clears it (wgpu-core 30 marks a texture from hal initialized), so the
/// first read sees the writer's pixels (cranpose's clear trap does not apply on this pin, checked by the test). None
/// when either side is not Metal or the devices differ.
pub fn import(
    texture: &wgpu::Texture,
    desc: &wgpu::TextureDescriptor<'_>,
    from: &Gpu,
    into: &Gpu,
) -> Option<wgpu::Texture> {
    if from.device_id.registry_id != into.device_id.registry_id {
        return None;
    }
    let raw = {
        // SAFETY: the hal texture is read for its MTLTexture, which is retained before the guard goes.
        let hal = unsafe { texture.as_hal::<Metal>() }?;
        hal.raw_handle().retain()
    };
    let raw_type = match (desc.dimension, desc.size.depth_or_array_layers) {
        (wgpu::TextureDimension::D2, 1) if desc.sample_count == 1 => MTLTextureType::Type2D,
        _ => return None,
    };
    // SAFETY: `raw` is a live MTLTexture on `into`'s MTLDevice (same registryID), described by `desc`; it is
    // retained by the hal texture, so dropping the writer's texture first leaves this one valid.
    let hal = unsafe {
        wgpu::hal::metal::Device::texture_from_raw(
            raw,
            desc.format,
            raw_type,
            1,
            desc.mip_level_count,
            wgpu::hal::CopyExtent {
                width: desc.size.width,
                height: desc.size.height,
                depth: 1,
            },
            None,
        )
    };
    // SAFETY: `hal` was made from a texture created with `desc`, on this MTLDevice.
    Some(unsafe {
        into.device
            .create_texture_from_hal::<Metal>(hal, desc, wgpu::TextureUses::UNINITIALIZED)
    })
}
