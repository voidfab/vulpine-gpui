//! The cross-queue handoff without and with its event, headless. Two wgpu devices on one MTLDevice are two queues (a
//! writer, standing for a model runtime or a decoder with its own queue, and the reader, standing for the process
//! device). The writer's texture is imported into the reader with no copy ([`import`]). The reader submits its read of
//! the texture FIRST, then the writer writes a new frame:
//!
//! * No event: nothing orders the reader after the writer, so its frame finishes on its own and samples the old
//!   frame (blue), however fast the writer is;
//! * The event: the reader's frame is held on the GPU (its wait times out while the writer has not signalled;
//!   the calling thread never blocked) and, once the writer's submit signals, samples the new frame (red).
//!
//! The first also shows the import is not cleared: the reader sees the writer's old frame, not zeros.
//!
//! The event's hold lives on the GPU, so it is bounded by Metal's watchdog: under heavy load (a push's native gate at
//! load 20-55) the host can stall this thread for seconds between the reader's submit and the writer's, the watchdog
//! discards the held frame unrun and the readback stays zeros. The reader's frame raises its own event as its last
//! command, so a discard is told apart from a wrong frame; a discard after a hold under the watchdog fails, one past it
//! voids the try and the test tries again on a fresh pair.

use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLDevice, MTLSharedEvent};

use super::handoff::{import, strict, Handoff};
use vulpine_gpui_surface::{wgpu, Gpu};

type Metal = wgpu::hal::api::Metal;

const SIDE: u32 = 4;
/// A copy's rows are 256-byte aligned.
const ROW: u32 = 256;
/// How long the event's test holds the reader before the writer signals.
const HELD: Duration = Duration::from_millis(300);

const BLUE: [u8; 4] = [0, 0, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];

fn desc() -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("handoff frame"),
        size: wgpu::Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    }
}

/// A command buffer that clears `texture` to `color` on `gpu`.
fn clear(gpu: &Gpu, texture: &wgpu::Texture, color: wgpu::Color) -> wgpu::CommandBuffer {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("handoff write"),
        });
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("handoff write"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(color),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    encoder.finish()
}

/// A command buffer that copies `texture` into `buffer` on `gpu` (the reader's sample of the frame).
fn read(gpu: &Gpu, texture: &wgpu::Texture, buffer: &wgpu::Buffer) -> wgpu::CommandBuffer {
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("handoff read"),
        });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ROW),
                rows_per_image: Some(SIDE),
            },
        },
        texture.size(),
    );
    encoder.finish()
}

/// The first pixel the reader copied.
fn first_pixel(gpu: &Gpu, buffer: &wgpu::Buffer) -> [u8; 4] {
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("mapped"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the map");
    let px = {
        let bytes = slice.get_mapped_range().expect("the mapped bytes");
        [bytes[0], bytes[1], bytes[2], bytes[3]]
    };
    buffer.unmap();
    px
}

struct Pair {
    writer: Gpu,
    reader: Gpu,
    /// The writer's texture and the same MTLTexture as the reader's.
    written: wgpu::Texture,
    imported: wgpu::Texture,
    buffer: wgpu::Buffer,
}

/// Two queues on one MTLDevice, the writer's texture blue (finished), imported into the reader.
fn pair(strict_reader: bool) -> Pair {
    let writer = Gpu::headless().expect("a Metal device");
    let reader = Gpu::headless().expect("a Metal device");
    assert_eq!(
        writer.device_id.registry_id, reader.device_id.registry_id,
        "two queues on one MTLDevice"
    );
    if strict_reader {
        assert!(strict(&reader), "the reader's queue made strict");
    }
    let written = writer.device.create_texture(&desc());
    writer
        .queue
        .submit([clear(&writer, &written, wgpu::Color::BLUE)]);
    writer
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the old frame");
    let imported = import(&written, &desc(), &writer, &reader).expect("imported, no copy");
    let buffer = reader.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("handoff readback"),
        size: u64::from(ROW * SIDE),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    Pair {
        writer,
        reader,
        written,
        imported,
        buffer,
    }
}

#[test]
fn without_the_event_the_reader_samples_the_old_frame() {
    let p = pair(false);
    let at = p
        .reader
        .queue
        .submit([read(&p.reader, &p.imported, &p.buffer)]);
    let done = p.reader.device.poll(wgpu::PollType::Wait {
        submission_index: Some(at),
        timeout: Some(HELD),
    });
    assert!(done.is_ok(), "nothing holds the reader's frame: {done:?}");
    p.writer
        .queue
        .submit([clear(&p.writer, &p.written, wgpu::Color::RED)]);
    p.writer
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the new frame");
    assert_eq!(
        first_pixel(&p.reader, &p.buffer),
        BLUE,
        "with no event the reader sampled the old frame (and the import was not cleared)"
    );
    assert_eq!((p.reader.errors(), p.writer.errors()), (0, 0));
}

/// Metal's GPU watchdog discards a command buffer held on the GPU past it, unrun, and wgpu still reports the submission
/// done (between 3 and 6 s on an M2 Max; the reader's readback stays zeros). A hold shorter than this is never
/// discarded, so a discard after one is the handoff's fault.
const UNDER_THE_WATCHDOG: Duration = Duration::from_secs(2);
/// Tries before a host that keeps stalling the test past the watchdog fails it.
const ATTEMPTS: usize = 3;

/// An event the reader's own frame raises as its last command: a frame the watchdog discarded never raises it.
struct Ran(Retained<ProtocolObject<dyn MTLSharedEvent>>);

impl Ran {
    /// Staged on `gpu`'s queue, so its next submit raises it to 1 once that submit's last command buffer has run.
    fn staged(gpu: &Gpu) -> Ran {
        // SAFETY: the hal device is read for its MTLDevice and the hal queue stages an event, as in `Handoff`.
        let event = unsafe { gpu.device.as_hal::<Metal>() }
            .expect("a Metal device")
            .raw_device()
            .newSharedEvent()
            .expect("an MTLSharedEvent");
        let _quiet = gpu.submitting();
        // SAFETY: as above.
        unsafe { gpu.queue.as_hal::<Metal>() }
            .expect("a Metal queue")
            .add_signal_event(event.clone(), 1);
        Ran(event)
    }

    /// Whether the frame ran; given a moment, as the signal and the completion are not one instant.
    fn ran(&self) -> bool {
        let since = Instant::now();
        while self.0.signaledValue() < 1 {
            if since.elapsed() > Duration::from_millis(500) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }
}

enum Attempt {
    Checked,
    /// The watchdog discarded the reader's frame after the host held the test for this long: nothing was checked.
    Discarded(Duration),
}

/// One run with the event on a fresh pair. Every assertion holds unless the host stalled the test past the watchdog,
/// when the run is void (the reader's frame never ran, so it says nothing about the event).
fn reader_after_writer() -> Attempt {
    let p = pair(true);
    let handoff = Handoff::new(&p.writer).expect("an MTLSharedEvent");
    // encoded before the hold, so the hold spans only a timed wait and the writer's submit
    let frame = clear(&p.writer, &p.written, wgpu::Color::RED);
    let sample = read(&p.reader, &p.imported, &p.buffer);
    let ran = Ran::staged(&p.reader);
    // the reader submits first, held on the GPU until the writer's first signal; this thread does not wait
    let at = handoff
        .wait_and_submit(&p.reader, 1, [sample])
        .expect("staged and submitted");
    let since = Instant::now();
    let held = p.reader.device.poll(wgpu::PollType::Wait {
        submission_index: Some(at.clone()),
        timeout: Some(HELD),
    });
    let signaled_while_held = handoff.signaled();
    let value = handoff
        .submit_and_signal(&p.writer, [frame])
        .expect("signalled");
    p.writer
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the new frame");
    // the longest the reader can have been held: until the writer's frame finished, as this thread saw it
    let hold = since.elapsed();
    p.reader
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(at),
            timeout: Some(Duration::from_secs(30)),
        })
        .expect("released by the writer's signal");
    if !ran.ran() {
        assert!(
            hold > UNDER_THE_WATCHDOG,
            "the reader's frame was discarded after a hold of only {hold:?}, under the watchdog: the handoff broke it"
        );
        return Attempt::Discarded(hold);
    }
    assert!(
        matches!(held, Err(wgpu::PollError::Timeout)),
        "the reader's frame is held until the writer signals: {held:?}"
    );
    assert_eq!(signaled_while_held, 0);
    assert_eq!(value, 1);
    assert_eq!(
        first_pixel(&p.reader, &p.buffer),
        RED,
        "the reader sampled the writer's frame"
    );
    assert!(handoff.signaled() >= 1);
    assert_eq!((p.reader.errors(), p.writer.errors()), (0, 0));
    Attempt::Checked
}

#[test]
fn with_the_event_the_reader_samples_the_writers_frame() {
    let mut discarded = Vec::new();
    for _ in 0..ATTEMPTS {
        match reader_after_writer() {
            Attempt::Checked => return,
            Attempt::Discarded(hold) => {
                eprintln!("held {hold:?}, past Metal's GPU watchdog: the reader's frame was discarded unrun; again");
                discarded.push(hold);
            }
        }
    }
    panic!(
        "the host stalled the test past Metal's GPU watchdog on all {ATTEMPTS} tries (holds {discarded:?}): \
         an overloaded host, nothing checked about the event"
    );
}
