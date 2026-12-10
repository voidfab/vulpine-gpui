//! The one-device contract's smallest proof, headless. Two surfaces (two CAMetalLayers in no window, nothing on screen,
//! nothing audible) each with a real producer, both on the slot's one device; the device is destroyed (as a GPU reset
//! leaves it: lost) and both views must move to ONE replacement at epoch 1, rebuild their scenes once each and present
//! again, while the slot hands that replacement to a caller after the loss. A consumer outside the views (an
//! [`EpochBound`] texture) is made again once per device it meets, and a wish the process device does not cover gets a
//! private device, counted.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2_quartz_core::CAMetalLayer;

use super::producer::{Build, Producer, Target};
use super::{wgpu, DeviceSlot, DeviceWish, EpochBound, Frame, Gpu, Scene3d, Wake};

/// The slot's key in these tests (a registryID; any value names one MTLDevice here).
const KEY: u64 = 7;

/// How long a test waits for the producers before it fails.
const PATIENCE: Duration = Duration::from_secs(20);

fn open(wish: &DeviceWish) -> Result<Gpu, super::Surface3dError> {
    Gpu::headless_with(wish)
}

/// A CAMetalLayer in no window, and a surface over it on `gpu`.
fn target(gpu: &Gpu) -> (Retained<CAMetalLayer>, Target) {
    let layer = CAMetalLayer::new();
    let ptr = Retained::as_ptr(&layer) as *mut std::ffi::c_void;
    // SAFETY: the layer is returned beside the surface and every test drops the producer (which owns the surface)
    // before the layer.
    let surface = unsafe {
        gpu.instance
            .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(ptr))
    }
    .expect("a surface over a CAMetalLayer");
    let target = Target {
        surface,
        layer: ptr as usize,
        color: super::OutputColor::Srgb,
        alpha: wgpu::CompositeAlphaMode::Opaque,
        snapshot: None,
    };
    (layer, target)
}

/// A scene that clears its frame and rests, and counts its rebuilds.
struct Clear {
    rebuilt: Arc<AtomicU64>,
}

impl Scene3d for Clear {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("one_device clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLUE),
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

    fn rebuild(&mut self, _gpu: &Gpu, _format: wgpu::TextureFormat) -> bool {
        self.rebuilt.fetch_add(1, Relaxed);
        true
    }
}

fn build(rebuilt: Arc<AtomicU64>) -> Build {
    Box::new(move |_: &Gpu, _| Box::new(Clear { rebuilt }) as Box<dyn Scene3d>)
}

/// Waits for `done` (polled every 5 ms) up to [`PATIENCE`]; false when it never came.
fn wait_for(mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

#[test]
fn two_surfaces_on_the_process_device_move_to_one_replacement_after_a_loss() {
    let slot = DeviceSlot::new();
    let a = slot
        .share(KEY, &DeviceWish::default(), open)
        .expect("the process device");
    let timed = DeviceWish {
        features: wgpu::Features::TIMESTAMP_QUERY,
        ..DeviceWish::default()
    };
    let b = slot
        .share(KEY, &timed, |_| panic!("a second device was opened"))
        .expect("the same device");
    assert!(
        Arc::ptr_eq(&a, &b),
        "two views, two wishes inside the process wish: one device"
    );
    assert_eq!((a.epoch(), slot.private_opens()), (0, 0));
    assert!(
        a.caps.asked.contains(DeviceWish::renderer().features),
        "the slot opened its device with the renderer's list, not the first view's"
    );

    let (layer_a, target_a) = target(&a);
    let (layer_b, target_b) = target(&b);
    let rebuilt = Arc::new(AtomicU64::new(0));
    let pa = Producer::start(
        a.clone(),
        target_a,
        build(rebuilt.clone()),
        60.0,
        "one-device-a".into(),
    )
    .expect("A's producer");
    let pb = Producer::start(
        b.clone(),
        target_b,
        build(rebuilt.clone()),
        60.0,
        "one-device-b".into(),
    )
    .expect("B's producer");
    pa.shared.resize(64, 48, 1.0);
    pb.shared.resize(48, 64, 1.0);
    let presented = |p: &Producer| p.shared.presents.load(Relaxed);
    assert!(
        wait_for(|| presented(&pa) >= 1 && presented(&pb) >= 1),
        "both surfaces present on the one device"
    );
    let before = (presented(&pa), presented(&pb));

    // the forced loss: the shared device destroyed, both views asked for a frame
    a.device.destroy();
    pa.shared.wake();
    pb.shared.wake();
    let lost = |p: &Producer| p.shared.device_lost.load(Relaxed);
    assert!(
        wait_for(|| lost(&pa) == 1
            && lost(&pb) == 1
            && presented(&pa) > before.0
            && presented(&pb) > before.1),
        "both views found the loss and presented again (lost {} {}, presents {:?} -> {} {})",
        lost(&pa),
        lost(&pb),
        before,
        presented(&pa),
        presented(&pb)
    );
    let now_a = pa.shared.current.get().expect("A moved to a replacement");
    let now_b = pb.shared.current.get().expect("B moved to a replacement");
    assert!(
        Arc::ptr_eq(&now_a, &now_b),
        "both surfaces rebound to ONE replacement, not one each"
    );
    assert_eq!(now_a.epoch(), 1, "the replacement is the next epoch");
    assert!(!now_a.is_lost() && a.is_lost());
    assert_eq!(rebuilt.load(Relaxed), 2, "each scene rebuilt once");
    assert!(!pa.shared.stopped.load(Relaxed) && !pb.shared.stopped.load(Relaxed));
    assert_eq!(now_a.errors(), 0, "no wgpu error on the replacement");

    // the slot follows the loss: a caller after it gets the device the views moved to, and no third is opened
    let after = slot
        .share(KEY, &DeviceWish::default(), |_| {
            panic!("a third device was opened")
        })
        .expect("the replacement");
    assert!(Arc::ptr_eq(&after, &now_a));
    let current = slot.current(KEY).expect("kept").expect("not lost");
    assert!(Arc::ptr_eq(&current, &now_a));
    assert_eq!(slot.private_opens(), 0);

    drop((pa, pb));
    drop((layer_a, layer_b));
}

/// A small texture on `gpu`, written once: what a consumer outside the views keeps (an imported frame, a model's
/// weights).
fn texture(gpu: &Gpu) -> wgpu::Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("one_device consumer"),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue.write_texture(
        texture.as_image_copy(),
        &[0x80; 64],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(16),
            rows_per_image: Some(4),
        },
        texture.size(),
    );
    gpu.queue.submit([]);
    texture
}

/// The slot's device once it has moved to `epoch`. wgpu-core 30 reports a destroyed device lost only from a poll that
/// finds its queue empty, so a consumer may see the loss a poll or more after the destroy (its submitted work drains
/// first); until then the slot still answers the old device.
fn after_loss(slot: &DeviceSlot, epoch: u64) -> Arc<Gpu> {
    let mut seen = None;
    let moved = wait_for(|| {
        let gpu = slot.current(KEY).expect("kept").expect("replaced");
        let moved = gpu.epoch() == epoch;
        seen = Some(gpu);
        moved
    });
    let gpu = seen.expect("asked at least once");
    assert!(
        moved,
        "the slot moved to epoch {epoch} (at {})",
        gpu.epoch()
    );
    gpu
}

#[test]
fn a_consumer_outside_the_views_remakes_its_texture_once_per_device() {
    let slot = DeviceSlot::new();
    let gpu = slot
        .share(KEY, &DeviceWish::default(), open)
        .expect("the process device");
    let mut kept = EpochBound::new(&gpu, texture);
    let _ = kept.get(&gpu, texture);
    assert_eq!((kept.made(), kept.epoch()), (1, 0), "the same device: kept");

    gpu.device.destroy();
    let now = after_loss(&slot, 1);
    let _ = kept.get(&now, texture);
    let _ = kept.get(&now, texture);
    assert_eq!(
        (kept.made(), kept.epoch()),
        (2, 1),
        "made again once on the replacement"
    );
    let _ = now.device.poll(wgpu::PollType::wait_indefinitely());
    assert_eq!(now.errors(), 0, "the remade texture is the new device's");

    // a lost replacement is replaced in turn, and the consumer follows again
    now.device.destroy();
    let third = after_loss(&slot, 2);
    let _ = kept.get(&third, texture);
    assert_eq!((kept.made(), kept.epoch()), (3, 2));
}

#[test]
fn a_wish_outside_the_process_device_gets_a_private_one_and_is_counted() {
    let slot = DeviceSlot::new();
    let shared = slot
        .share(KEY, &DeviceWish::default(), open)
        .expect("the process device");
    let opted = DeviceWish {
        // SAFETY: the private device is opened with wgpu's experimental opt-in and no experimental feature asked
        // for, so nothing experimental is used.
        experimental: unsafe { wgpu::ExperimentalFeatures::enabled() },
        ..DeviceWish::default()
    };
    let private = slot.share(KEY, &opted, open).expect("a private device");
    assert!(!Arc::ptr_eq(&shared, &private));
    assert_eq!(
        slot.private_opens(),
        1,
        "counted, so a gate can hold it at 0"
    );
    // the private device is never kept: the slot still hands out its own
    let again = slot
        .share(KEY, &DeviceWish::default(), |_| panic!("reopened"))
        .expect("the process device");
    assert!(Arc::ptr_eq(&shared, &again));
}
