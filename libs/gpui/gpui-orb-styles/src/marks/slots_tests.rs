//! Mark slots drawn headless on a Metal device of their own. Each mark lands in its own place at its own size; a
//! resting mark is drawn once and then only copied; a live one is drawn every frame; a slot's picture is the library's
//! own picture of that mark.

use std::future::Future;
use std::task::{Context, Poll, Waker};

use super::super::{mark, MarkDriver, MarkPhase};
use super::*;
use crate::render::picture;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

fn gpu() -> Gpu {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("a Metal adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .expect("a Metal device");
    Gpu { device, queue }
}

/// 192 px wide: a row of 768 bytes, the 256-byte multiple a texture copy needs.
const SIZE: (u32, u32) = (192, 96);

/// One frame of `slots` over a cleared target, read back as RGBA rows; and how many pictures it redrew.
fn frame(gpu: &Gpu, slots: &mut MarkSlots, items: &[MarkSlot<'_>]) -> (Vec<u8>, usize) {
    let extent = wgpu::Extent3d {
        width: SIZE.0,
        height: SIZE.1,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("slots test"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: PICTURE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    let redrawn = slots.draw(
        &gpu.device,
        &gpu.queue,
        &mut encoder,
        &view,
        SIZE,
        1.0,
        Some(wgpu::Color::TRANSPARENT),
        items,
    );
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("slots test"),
        size: u64::from(SIZE.0 * SIZE.1 * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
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
                bytes_per_row: Some(SIZE.0 * 4),
                rows_per_image: Some(SIZE.1),
            },
        },
        extent,
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let rgba = slice.get_mapped_range().expect("mapped").to_vec();
    (rgba, redrawn)
}

/// The square `side` pixels from (x, y) of a frame.
fn cut(rgba: &[u8], x: u32, y: u32, side: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for row in y..y + side {
        let from = ((row * SIZE.0 + x) * 4) as usize;
        out.extend_from_slice(&rgba[from..from + (side * 4) as usize]);
    }
    out
}

#[test]
fn each_mark_lands_in_its_place_and_a_resting_mark_is_drawn_once() {
    let gpu = gpu();
    let mut slots = MarkSlots::new(&gpu.device, PICTURE_FORMAT);
    assert!(slots.is_empty());
    let gem = MarkState::still(Mark::Gem, MarkPhase::Idle);
    let ring = MarkState::still(Mark::Ring, MarkPhase::Speaking);
    let items = [
        MarkSlot {
            id: "gem",
            which: Mark::Gem,
            size: 64.0,
            state: &gem,
            live: false,
            at: [8.0, 16.0],
        },
        MarkSlot {
            id: "ring",
            which: Mark::Ring,
            size: 32.0,
            state: &ring,
            live: false,
            at: [100.0, 40.0],
        },
        // a form not drawn yet, and a slot off the target: skipped, never a panic
        MarkSlot {
            id: "twist",
            which: Mark::Twist,
            size: 32.0,
            state: &gem,
            live: false,
            at: [0.0, 0.0],
        },
        MarkSlot {
            id: "off",
            which: Mark::Gem,
            size: 32.0,
            state: &gem,
            live: false,
            at: [170.0, 80.0],
        },
    ];
    let (first, redrawn) = frame(&gpu, &mut slots, &items);
    assert_eq!(redrawn, 3, "the gem, the ring and the one off the target");
    // each slot's square is the library's own picture of that mark
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, &MARK_STYLE);
    let own = |which: Mark, size: f32, st: &MarkState| {
        let u = mark(which, size, 1.0, st).expect("drawn");
        picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &u,
            (size as u32, size as u32),
        )
    };
    assert_eq!(cut(&first, 8, 16, 64), own(Mark::Gem, 64.0, &gem));
    assert_eq!(cut(&first, 100, 40, 32), own(Mark::Ring, 32.0, &ring));
    assert!(cut(&first, 8, 16, 64).iter().any(|b| *b != 0), "not blank");
    // between and around them the target is clear
    assert!(cut(&first, 76, 0, 20).iter().all(|b| *b == 0));
    assert!(
        cut(&first, 150, 60, 32).iter().all(|b| *b == 0),
        "the slot off the target drew nothing"
    );
    // the same frame again: nothing is redrawn, and the picture is the same
    let (second, redrawn) = frame(&gpu, &mut slots, &items);
    assert_eq!(redrawn, 0);
    assert_eq!(first, second);
    assert_eq!(slots.redraws(), 3);
    // a live mark is drawn every frame; the resting one beside it is not
    let mut driver = MarkDriver::new(Mark::Gem);
    driver.set(MarkPhase::Thinking);
    driver.step(0.05, 0.0);
    assert!(driver.needs_frame());
    let live = driver.state([0.0; 4]);
    let moving = [
        MarkSlot {
            id: "gem",
            which: Mark::Gem,
            size: 64.0,
            state: &live,
            live: true,
            at: [8.0, 16.0],
        },
        items[1],
    ];
    for _ in 0..2 {
        assert_eq!(frame(&gpu, &mut slots, &moving).1, 1);
    }
    // a slot at another size is another picture, drawn afresh
    let grown = [MarkSlot {
        size: 48.0,
        ..items[1]
    }];
    let (third, redrawn) = frame(&gpu, &mut slots, &grown);
    assert_eq!(redrawn, 1);
    assert_eq!(cut(&third, 100, 40, 48), own(Mark::Ring, 48.0, &ring));
    assert_eq!(slots.len(), 3, "a form not drawn yet holds nothing");
    slots.forget("off");
    assert_eq!(slots.len(), 2);
}
