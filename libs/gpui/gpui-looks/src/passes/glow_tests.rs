//! The glow resolve drawn headless on a Metal device of its own, half floats read back: the GPU's resolve is its CPU
//! twin's, a dense bundle of the filaments' red stays red through the glow and goes white through the clip, a lone
//! strand keeps its hue, and the pass draws its scene once a frame and answers the scene's wake.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::{Bundle, GlowControl, GlowPass, Strands, ACCUM_FORMAT};
use crate::glow::{GlowResolve, Resolve};
use crate::passes::{wgpu, Frame, Gpu, Wake};
use vulpine_gpui_surface::offscreen::{render_float, FloatPicture};

const SIZE: (u32, u32) = (64, 48);
/// The signal filaments' eye red.
const RED: [f32; 3] = [1.0, 0.16, 0.20];

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn fill(rgba: [f32; 4], draws: Arc<AtomicU64>, wake: Wake) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        assert_eq!(f.format, ACCUM_FORMAT, "the scene sums into half floats");
        draws.fetch_add(1, Relaxed);
        let [r, g, b, a] = rgba.map(f64::from);
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fill"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        wake
    }
}

fn pixel(pic: &FloatPicture, x: u32, y: u32) -> [f32; 4] {
    pic.rgba[(y * pic.width + x) as usize]
}

fn red_lead(p: [f32; 4]) -> f32 {
    p[0] - p[1].max(p[2])
}

#[test]
fn the_resolve_on_the_gpu_is_its_cpu_twin() {
    let gpu = gpu();
    let sums = [
        [0.02, 0.003, 0.004, 0.02],
        [2.0, 0.32, 0.4, 1.0],
        [9.6, 1.5, 1.9, 4.0],
        [0.5, 0.5, 0.5, 0.5],
        [0.0, 0.0, 0.0, 0.0],
    ];
    let resolves = [
        Resolve::Clip,
        Resolve::Glow(GlowResolve::MAPS),
        Resolve::Glow(GlowResolve::new(2.4, 0.0)),
        Resolve::Glow(GlowResolve::per_channel(2.4)),
    ];
    for sum in sums {
        for resolve in resolves {
            let draws = Arc::new(AtomicU64::new(0));
            let scene = fill(sum, draws, Wake::Idle);
            let mut pass = GlowPass::new(&gpu, ACCUM_FORMAT, scene, GlowControl::new(resolve));
            let pic = render_float(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
            let got = pixel(&pic, 10, 10);
            let want = resolve.apply(sum);
            for c in 0..4 {
                assert!(
                    (got[c] - want[c]).abs() <= 2e-3 + want[c] * 2e-3,
                    "{sum:?} {resolve:?} channel {c}: {} vs {}",
                    got[c],
                    want[c]
                );
            }
        }
    }
}

fn bundle_through(gpu: &Gpu, count: u32, resolve: Resolve) -> [f32; 4] {
    let strands = Strands::new(
        gpu,
        ACCUM_FORMAT,
        &[Bundle {
            spread: 0.0,
            height: 0.0,
            ..Bundle::new(count, RED)
        }],
    );
    let mut pass = GlowPass::new(gpu, ACCUM_FORMAT, strands, GlowControl::new(resolve));
    let pic = render_float(gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    pixel(&pic, SIZE.0 / 2, SIZE.1 / 2)
}

#[test]
fn a_dense_red_bundle_stays_red_through_the_glow_and_goes_white_through_the_clip() {
    let gpu = gpu();
    let clip = bundle_through(&gpu, 60, Resolve::Clip);
    assert!(
        clip[..3].iter().all(|&c| c >= 0.99),
        "the clip washes it white: {clip:?}"
    );
    let glow = bundle_through(&gpu, 60, Resolve::Glow(GlowResolve::MAPS));
    assert!(glow[0] > 0.99, "it glows: {glow:?}");
    assert!(red_lead(glow) > 0.4, "it stays red: {glow:?}");
    let kept = bundle_through(&gpu, 60, Resolve::Glow(GlowResolve::new(1.0, 0.0)));
    assert!(red_lead(kept) > 0.75, "hue kept: {kept:?}");
}

#[test]
fn a_lone_strand_keeps_its_hue_and_most_of_its_light() {
    let gpu = gpu();
    let clip = bundle_through(&gpu, 1, Resolve::Clip);
    let glow = bundle_through(&gpu, 1, Resolve::Glow(GlowResolve::MAPS));
    assert!(clip[0] > 0.1, "the strand is drawn: {clip:?}");
    for c in 1..3 {
        let want = RED[c] / RED[0];
        assert!(
            (glow[c] / glow[0] - want).abs() < 0.03,
            "hue: {glow:?} vs {want}"
        );
    }
    // k = 1: t(m) / m is 1 - m / 2 + ..., so a strand of core light 0.26 keeps over 85% of it
    assert!(
        glow[0] >= 0.85 * clip[0] && glow[0] <= clip[0] + 1e-3,
        "{glow:?} vs {clip:?}"
    );
}

#[test]
fn it_draws_its_scene_once_a_frame_and_answers_the_scenes_wake() {
    let gpu = gpu();
    for wake in [Wake::Idle, Wake::Frame] {
        let draws = Arc::new(AtomicU64::new(0));
        let scene = fill([0.3, 0.2, 0.1, 0.4], draws.clone(), wake);
        let mut pass = GlowPass::new(&gpu, ACCUM_FORMAT, scene, GlowControl::default());
        let pic = render_float(&gpu, &mut pass, SIZE, 2.0, 0.0).expect("drawn");
        assert_eq!(pic.wake, wake);
        assert_eq!(draws.load(Relaxed), 1);
    }
}

#[test]
fn the_control_says_when_it_changed() {
    // The pass's default control resolves to the glow; the cut is a switch away
    let control = GlowControl::default();
    assert_eq!(control.resolve(), Resolve::Glow(GlowResolve::MAPS));
    assert!(!control.set(Resolve::Glow(GlowResolve::MAPS)));
    assert!(control.set(Resolve::Clip));
    assert!(!control.set(Resolve::Clip));
    assert_eq!(control.resolve(), Resolve::Clip);
}
