//! Does one view's acquire or queue write race another view's configure? Graphite's wgpu-sync rule locks acquire and
//! queue writes as well as configure; surface3d's `Gpu.submit` holds only configure and submit+present. These two tests
//! are the "prove harm first" gate on that difference, on a headless device of their own and two CAMetalLayers in no
//! window (nothing on screen, nothing audible):
//!
//! * view A is driven by the test thread exactly as a producer drives its own: [`configure`] at a new size, then
//!   [`acquire`], a queue write, a clear, and submit+present under the lock; every turn is a resize;
//! * view B is a real [`Producer`] whose scene answers [`Wake::Frame`] every frame and writes a buffer and a texture
//!   with `queue.write_buffer` / `write_texture` (outside the lock, as the kit's scenes do) before it clears.
//!
//! The witness: the frames B drew while A was inside `configure` (B's acquire and writes, overlapping A's
//! wait-for-idle). The verdict: A's refused configures (the configure scope's errors, `configure`'s `false`) and B's
//! skipped frames.
//!
//! The canary (`a_submit_outside_the_lock_is_refused`): the same resize loop beside a thread that submits WITHOUT the
//! lock must see refused configures (wgpu-core's GpuWaitTimeout: the queue is not empty after the wait), so the
//! counter is not blind.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2_quartz_core::CAMetalLayer;

use super::{acquire, configure, Build, Producer, Target};
use crate::surface3d::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};

/// The resizes view A makes in the gate: 1,000 configures, each one a window in which B can acquire and write. In a
/// debug build on a MacBook Air M3 a turn costs about 8 ms, so the gate resizes for about 8 s while B draws flat out,
/// and B draws inside about half of A's configures (the receipt: 462 of 1,000). A live drag reconfigures at most once
/// per display frame, so that is as many reconfigures as 8-16 s of continuous dragging beside an animating view. The
/// receipt's long run ([`a_long_resize_run_is_never_refused`]) is 20,000.
const RESIZES: u64 = 1_000;

/// The receipt's long run (about 3 minutes in a debug build): run by hand, not in every suite.
const LONG_RESIZES: u64 = 20_000;

/// The canary's resizes: enough for an unlocked submitter to land inside one configure's wait.
const CANARY_RESIZES: u64 = 400;

/// A CAMetalLayer in no window, and a surface over it on `gpu`.
fn target(gpu: &Gpu) -> (Retained<CAMetalLayer>, Target) {
    let layer = CAMetalLayer::new();
    let ptr = Retained::as_ptr(&layer) as *mut std::ffi::c_void;
    // SAFETY: the layer is returned beside the surface and every caller drops the surface (and joins its producer)
    // before the layer.
    let surface = unsafe {
        gpu.instance
            .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(ptr))
    }
    .expect("a surface over a CAMetalLayer");
    let target = Target {
        surface,
        layer: ptr as usize,
        color: crate::surface3d::OutputColor::Srgb,
        alpha: wgpu::CompositeAlphaMode::Opaque,
        snapshot: None,
    };
    (layer, target)
}

fn clear(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("configure_race"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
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
}

/// View B's scene: a buffer and a texture written every frame, outside the submit lock (as chart.rs, labels.rs and
/// prims.rs write theirs), and a count of the frames drawn while A was inside `configure`.
struct Writer {
    buffer: wgpu::Buffer,
    texture: wgpu::Texture,
    bytes: Vec<u8>,
    drawn: Arc<AtomicU64>,
    overlapped: Arc<AtomicU64>,
    configuring: Arc<AtomicBool>,
}

const TEXELS: u32 = 64;

impl Writer {
    fn new(
        gpu: &Gpu,
        drawn: Arc<AtomicU64>,
        overlapped: Arc<AtomicU64>,
        configuring: Arc<AtomicBool>,
    ) -> Self {
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("configure_race buffer"),
            size: 64 * 1024,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("configure_race texture"),
            size: wgpu::Extent3d {
                width: TEXELS,
                height: TEXELS,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Writer {
            buffer,
            texture,
            bytes: vec![0; 64 * 1024],
            drawn,
            overlapped,
            configuring,
        }
    }
}

impl Scene3d for Writer {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let n = self.drawn.fetch_add(1, Relaxed);
        if self.configuring.load(Relaxed) {
            self.overlapped.fetch_add(1, Relaxed);
        }
        self.bytes.fill(n as u8);
        frame.gpu.queue.write_buffer(&self.buffer, 0, &self.bytes);
        frame.gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &self.bytes[..(TEXELS * TEXELS * 4) as usize],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(TEXELS * 4),
                rows_per_image: Some(TEXELS),
            },
            wgpu::Extent3d {
                width: TEXELS,
                height: TEXELS,
                depth_or_array_layers: 1,
            },
        );
        clear(frame.encoder, frame.target);
        Wake::Frame
    }
}

/// What a run of A's resize loop saw.
#[derive(Debug, Default)]
struct Run {
    resizes: u64,
    refused: u64,
    a_frames: u64,
    a_skipped: u64,
    b_frames: u64,
    b_overlapped: u64,
    b_presents: u64,
    b_configures: u64,
    b_skipped: u64,
    stray_submits: u64,
    elapsed: Duration,
}

/// A's size on turn `i`: never the same twice in a row, so every turn reconfigures.
fn size_at(i: u64) -> (u32, u32) {
    (
        200 + (i % 7) as u32 * 13,
        150 + (i % 5) as u32 * 11 + (i % 2) as u32,
    )
}

/// One view A turn after its configure, as the producer draws (producer.rs, `run`): acquire outside the lock, a
/// queue write, a clear, submit+present under it.
fn a_frame(gpu: &Gpu, target: &Target, buffer: &wgpu::Buffer, bytes: &[u8]) -> bool {
    let wgpu::CurrentSurfaceTexture::Success(texture) = acquire(target, &Default::default()) else {
        return false;
    };
    gpu.queue.write_buffer(buffer, 0, bytes);
    let view = texture
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("configure_race A"),
        });
    clear(&mut encoder, &view);
    let _submitting = gpu.submit.lock();
    gpu.queue.submit([encoder.finish()]);
    gpu.queue.present(texture);
    true
}

/// A submitter that ignores the lock (the canary's harm): a clear of its own texture, submitted flat out.
fn stray(
    gpu: Arc<Gpu>,
    stop: Arc<AtomicBool>,
    count: Arc<AtomicU64>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("configure_race stray"),
            size: wgpu::Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        while !stop.load(Relaxed) {
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("stray"),
                });
            clear(&mut encoder, &view);
            gpu.queue.submit([encoder.finish()]);
            count.fetch_add(1, Relaxed);
            let _ = gpu.device.poll(wgpu::PollType::Poll);
        }
    })
}

/// A's resize loop of `resizes` turns beside view B's producer (and the stray submitter when `unlocked`).
fn race(gpu: Arc<Gpu>, resizes: u64, unlocked: bool) -> Run {
    let (layer_a, target_a) = target(&gpu);
    let (layer_b, target_b) = target(&gpu);
    let drawn = Arc::new(AtomicU64::new(0));
    let overlapped = Arc::new(AtomicU64::new(0));
    let configuring = Arc::new(AtomicBool::new(false));
    let build: Build = {
        let (drawn, overlapped, configuring) =
            (drawn.clone(), overlapped.clone(), configuring.clone());
        Box::new(move |gpu: &Gpu, _| {
            Box::new(Writer::new(gpu, drawn, overlapped, configuring)) as Box<dyn Scene3d>
        })
    };
    let b = Producer::start(
        gpu.clone(),
        target_b,
        build,
        240.0,
        "configure-race-b".into(),
    )
    .expect("B's producer");
    b.shared.resize(320, 200, 1.0);
    // B is drawing before A's first resize
    let started = Instant::now();
    while drawn.load(Relaxed) < 5 && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(2));
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stray_count = Arc::new(AtomicU64::new(0));
    let stray_thread = unlocked.then(|| stray(gpu.clone(), stop.clone(), stray_count.clone()));
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("configure_race A buffer"),
        size: 4096,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bytes = vec![7u8; 4096];
    let mut run = Run::default();
    let b_before = drawn.load(Relaxed);
    let t0 = Instant::now();
    for i in 0..resizes {
        configuring.store(true, Relaxed);
        let took = configure(&gpu, &target_a, size_at(i));
        configuring.store(false, Relaxed);
        run.resizes += 1;
        if !took {
            run.refused += 1;
            continue;
        }
        if a_frame(&gpu, &target_a, &buffer, &bytes) {
            run.a_frames += 1;
        } else {
            run.a_skipped += 1;
        }
    }
    run.elapsed = t0.elapsed();
    run.b_frames = drawn.load(Relaxed) - b_before;
    stop.store(true, Relaxed);
    if let Some(t) = stray_thread {
        t.join().expect("the stray submitter");
    }
    run.stray_submits = stray_count.load(Relaxed);
    run.b_overlapped = overlapped.load(Relaxed);
    run.b_presents = b.shared.presents.load(Relaxed);
    run.b_configures = b.shared.configures.load(Relaxed);
    run.b_skipped = b.shared.skipped.load(Relaxed);
    drop(b);
    drop(target_a);
    drop((layer_a, layer_b));
    run
}

fn headless() -> Option<Arc<Gpu>> {
    match Gpu::headless() {
        Ok(gpu) => Some(Arc::new(gpu)),
        Err(e) => {
            eprintln!("configure_race: BLOCKED, no Metal device: {e}");
            None
        }
    }
}

#[test]
fn a_resize_loop_in_one_view_is_never_refused_beside_another_views_acquires_and_writes() {
    let Some(gpu) = headless() else { return };
    let run = race(gpu, RESIZES, false);
    println!("configure_race gate: {run:?}");
    judge(&run);
}

/// The gate's verdict on one run: B drew inside A's configures, and nothing was refused or skipped.
fn judge(run: &Run) {
    assert!(
        run.b_overlapped > 0,
        "B never drew while A was configuring: the run did not exercise the race ({run:?})"
    );
    assert_eq!(
        run.refused, 0,
        "a configure was refused beside B's acquires and writes ({run:?})"
    );
    assert_eq!(run.b_skipped, 0, "view B skipped a frame ({run:?})");
    assert_eq!(run.a_skipped, 0, "view A skipped a frame ({run:?})");
    assert_eq!(run.b_configures, 1, "view B was configured once ({run:?})");
}

#[test]
#[ignore = "the long run, about 3 minutes: --lib a_long_resize_run -- --ignored"]
fn a_long_resize_run_is_never_refused() {
    let Some(gpu) = headless() else { return };
    let run = race(gpu, LONG_RESIZES, false);
    println!("configure_race long: {run:?}");
    judge(&run);
}

#[test]
fn a_submit_outside_the_lock_is_refused() {
    let Some(gpu) = headless() else { return };
    let run = race(gpu, CANARY_RESIZES, true);
    println!("configure_race canary: {run:?}");
    assert!(
        run.stray_submits > 0,
        "the stray submitter never ran ({run:?})"
    );
    assert!(
        run.refused > 0,
        "an unlocked submitter never failed a configure: the counter cannot see a refusal ({run:?})"
    );
}
