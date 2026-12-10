//! Every backdrop drawn on the GPU, headless: an opaque whole frame in either appearance, a picture of its own, the
//! drift and the sway move it, and drawn under an orb it fills only what the orb leaves.

use std::future::Future;
use std::task::{Context, Poll, Waker};

use super::*;
use crate::render::{picture, picture_layers, StyleRenderer, PICTURE_FORMAT};
use crate::{FaceInputs, OrbFace, Phase, CLASSIC};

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

const SIZE: (u32, u32) = (96, 64);

fn shot(gpu: &Gpu, renderer: &StyleRenderer, uniforms: &Uniforms) -> Vec<u8> {
    picture(&gpu.device, &gpu.queue, renderer, uniforms, SIZE)
}

fn frame(backdrop: &'static Backdrop, input: &BackdropIn) -> Uniforms {
    BackdropDrive::new(backdrop)
        .step(input, 0.0, [SIZE.0 as f32, SIZE.1 as f32], 1.0)
        .uniforms
}

fn change(a: &[u8], b: &[u8]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(p, q)| f64::from(p.abs_diff(*q)))
        .sum::<f64>()
        / (a.len() as f64 * 255.0)
}

fn mean_luma(rgba: &[u8]) -> f64 {
    let px: Vec<f64> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
        .collect();
    px.iter().sum::<f64>() / px.len() as f64 / 255.0
}

/// Every scene fills the whole frame, opaque to its corners (a wide frame too), in either appearance; the light one
/// lighter (Bloom's dark appearance is bright clouds over the dark, so the margin is modest); and no two scenes draw
/// the same picture.
#[test]
fn every_scene_draws_an_opaque_frame_of_its_own_in_either_appearance() {
    let gpu = gpu();
    let mut pictures = Vec::new();
    for backdrop in BACKDROPS {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, &backdrop.style);
        let dark = shot(&gpu, &renderer, &frame(backdrop, &BackdropIn::default()));
        let light_in = BackdropIn {
            dark: false,
            ..BackdropIn::default()
        };
        let light = shot(&gpu, &renderer, &frame(backdrop, &light_in));
        for (name, rgba) in [("dark", &dark), ("light", &light)] {
            assert!(
                rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
                "{} {name}: opaque everywhere",
                backdrop.id
            );
        }
        let (d, l) = (mean_luma(&dark), mean_luma(&light));
        assert!(
            l > d + 0.12,
            "{}: light {l:.3} over dark {d:.3}",
            backdrop.id
        );
        pictures.push((backdrop.id, dark));
    }
    for (i, (a, pa)) in pictures.iter().enumerate() {
        for (b, pb) in &pictures[i + 1..] {
            assert!(change(pa, pb) > 0.02, "{a} and {b} draw alike");
        }
    }
}

/// The drift and the sway each move the picture; the rest phase drawn twice is the same picture.
#[test]
fn the_drift_and_the_sway_move_every_scene() {
    let gpu = gpu();
    for backdrop in BACKDROPS {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, &backdrop.style);
        let rest = frame(backdrop, &BackdropIn::default());
        let a = shot(&gpu, &renderer, &rest);
        assert_eq!(
            a,
            shot(&gpu, &renderer, &rest),
            "{}: the same frame twice",
            backdrop.id
        );
        let mut later = rest;
        later.set_param(0, REST + 0.1);
        assert!(
            change(&a, &shot(&gpu, &renderer, &later)) > 0.005,
            "{}: the clock moves it",
            backdrop.id
        );
        let mut swung = rest;
        swung.set_param(2, -0.15);
        assert!(
            change(&a, &shot(&gpu, &renderer, &swung)) > 0.002,
            "{}: the sway moves it",
            backdrop.id
        );
    }
}

/// Drawn after an orb with `StyleRenderer::new_under`, a backdrop lands behind it: where the orb is opaque (its
/// centre) the picture is the orb's, where it is clear (a corner) the backdrop's, and the whole frame is opaque.
#[test]
fn a_backdrop_drawn_under_the_orb_fills_only_what_the_orb_leaves() {
    let gpu = gpu();
    let res = [SIZE.0 as f32, SIZE.1 as f32];
    let inputs = FaceInputs {
        phase: Phase::Idle,
        reduced_motion: true,
        style: CLASSIC,
        ..FaceInputs::default()
    };
    let orb = OrbFace::new(&inputs, 0.0).step(&inputs, 0.0, res).uniforms;
    let face = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, CLASSIC);
    let alone = picture(&gpu.device, &gpu.queue, &face, &orb, SIZE);
    for backdrop in BACKDROPS {
        let behind = frame(backdrop, &BackdropIn::default());
        let scene = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, &backdrop.style);
        let under =
            StyleRenderer::new_under(&gpu.device, &gpu.queue, PICTURE_FORMAT, &backdrop.style);
        let only = picture(&gpu.device, &gpu.queue, &scene, &behind, SIZE);
        let both = picture_layers(
            &gpu.device,
            &gpu.queue,
            &[(&face, &orb), (&under, &behind)],
            SIZE,
        );
        let at = |x: u32, y: u32| ((y * SIZE.0 + x) * 4) as usize;
        let centre = at(SIZE.0 / 2, SIZE.1 / 2);
        assert_eq!(
            alone[centre + 3],
            255,
            "the classic disc is opaque at its centre"
        );
        assert_eq!(
            &both[centre..centre + 4],
            &alone[centre..centre + 4],
            "{}: the orb in front",
            backdrop.id
        );
        assert_eq!(alone[3], 0, "the orb leaves the corner clear");
        assert_eq!(
            &both[0..4],
            &only[0..4],
            "{}: the backdrop behind",
            backdrop.id
        );
        assert!(
            both.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
            "{}: opaque everywhere",
            backdrop.id
        );
    }
}
