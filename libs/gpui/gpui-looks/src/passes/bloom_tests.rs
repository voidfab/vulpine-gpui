//! The bloom drawn headless on a Metal device of its own, half floats read back unclipped: a flat field is the CPU
//! twin's answer, a 4x core's glow spills past SDR white beside it with its warm hue kept, the clamped glow never
//! passes white, the split puts one over the other and nothing glows under the threshold.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::{
    flat, levels_for, prefilter, Bloom, BloomControl, BloomMode, Knee, Settings, SOURCE_FORMAT,
};
use crate::passes::edr_orbs::Orbs;
use crate::passes::{wgpu, Frame, Gpu, Wake};
use vulpine_gpui_surface::offscreen::{render_float, FloatPicture};

const SIZE: (u32, u32) = (96, 64);

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn fill(rgb: [f32; 3], draws: Arc<AtomicU64>) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        assert_eq!(
            f.format, SOURCE_FORMAT,
            "the scene draws linear half floats"
        );
        draws.fetch_add(1, Relaxed);
        let [r, g, b] = rgb.map(f64::from);
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fill"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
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
}

fn pixel(pic: &FloatPicture, x: u32, y: u32) -> [f32; 4] {
    pic.rgba[(y * pic.width + x) as usize]
}

fn top(p: [f32; 4]) -> f32 {
    p[0].max(p[1]).max(p[2])
}

fn settings(glow: BloomMode) -> Settings {
    Settings {
        glow,
        ..Settings::default()
    }
}

/// The orb (one column, its core at 4x white) through the bloom.
fn orb(gpu: &Gpu, glow: BloomMode) -> FloatPicture {
    let orbs = Orbs::new(gpu, SOURCE_FORMAT, &[4.0]);
    let mut bloom = Bloom::new(gpu, SOURCE_FORMAT, orbs, BloomControl::new(settings(glow)));
    render_float(gpu, &mut bloom, SIZE, 1.0, 0.0).expect("drawn")
}

#[test]
fn the_knee_passes_nothing_under_it_eases_in_and_keeps_the_hue() {
    let knee = Knee::default();
    assert_eq!(
        prefilter([0.4, 0.3, 0.2], knee),
        [0.0; 3],
        "under the knee: no glow"
    );
    let mut last = 0.0;
    for step in 0..60 {
        let v = step as f32 * 0.1;
        let out = prefilter([v, v * 0.4, v * 0.1], knee);
        assert!(
            out[0] >= last - 1e-6,
            "monotonic at {v}: {} after {last}",
            out[0]
        );
        if out[0] > 0.0 {
            assert!((out[1] / out[0] - 0.4).abs() < 1e-4, "the hue holds at {v}");
        }
        last = out[0];
    }
    let hot = prefilter([4.0, 1.6, 0.4], knee);
    assert!(
        (hot[0] - (4.0 - knee.threshold)).abs() < 1e-3,
        "past the knee it is the excess: {hot:?}"
    );
}

#[test]
fn a_flat_field_is_the_cpu_twins_answer() {
    let gpu = gpu();
    for glow in [BloomMode::Edr, BloomMode::Clamped, BloomMode::Off] {
        for rgb in [
            [0.3, 0.2, 0.1],
            [1.0, 0.95, 0.9],
            [4.0, 1.6, 0.4],
            [2.0, 2.0, 2.0],
        ] {
            let draws = Arc::new(AtomicU64::new(0));
            let s = settings(glow);
            let mut bloom = Bloom::new(
                &gpu,
                SOURCE_FORMAT,
                fill(rgb, draws.clone()),
                BloomControl::new(s),
            );
            let pic = render_float(&gpu, &mut bloom, SIZE, 1.0, 0.0).expect("drawn");
            let want = match glow {
                BloomMode::Off => rgb,
                g => flat(rgb, s, g == BloomMode::Clamped),
            };
            for (x, y) in [(0, 0), (48, 32), (95, 63)] {
                let got = pixel(&pic, x, y);
                for c in 0..3 {
                    let tol = 5e-3 * want[c].max(1.0);
                    assert!(
                        (got[c] - want[c]).abs() <= tol,
                        "{glow:?} {rgb:?} at ({x},{y}): {got:?} against {want:?}"
                    );
                }
            }
            assert_eq!(draws.load(Relaxed), 1, "the scene draws once a frame");
        }
    }
}

#[test]
fn a_4x_core_glows_past_white_beside_it_with_its_hue_and_the_cut_stays_at_white() {
    let gpu = gpu();
    let off = orb(&gpu, BloomMode::Off);
    let edr = orb(&gpu, BloomMode::Edr);
    let cut = orb(&gpu, BloomMode::Clamped);
    let peak = |p: &FloatPicture| p.rgba.iter().copied().map(top).fold(0.0f32, f32::max);
    assert!(peak(&off) > 3.5, "the core is 4x white: {}", peak(&off));
    assert!(
        peak(&edr) > peak(&off),
        "the glow adds to the core: {} over {}",
        peak(&edr),
        peak(&off)
    );
    assert!(
        peak(&cut) <= 1.0 + 1e-3,
        "the cut never passes white: {}",
        peak(&cut)
    );
    // Beside the core (inside the orb's disc), the glow lifts the light past white and keeps it warm.
    let (cx, cy) = (
        SIZE.0 / 2,
        (0.5 * (1.0 - 0.12) * SIZE.1 as f32 * 0.5) as u32,
    );
    let at = (cx + 7, cy);
    let (before, after) = (pixel(&off, at.0, at.1), pixel(&edr, at.0, at.1));
    assert!(
        top(after) > 1.0,
        "the glow spills past white at {at:?}: {after:?}"
    );
    assert!(
        top(after) > top(before) + 0.05,
        "the glow adds light at {at:?}: {before:?} -> {after:?}"
    );
    let added: [f32; 3] = std::array::from_fn(|c| after[c] - before[c]);
    assert!(
        added[0] > added[1] && added[1] > added[2],
        "the added light is warm (orange), not white: {added:?}"
    );
    // Far from the orb the ground stays dark.
    assert!(
        top(pixel(&edr, 2, 2)) < 0.2,
        "the corner stays dark: {:?}",
        pixel(&edr, 2, 2)
    );
}

#[test]
fn the_split_cuts_the_top_half_and_lets_the_bottom_pass_white() {
    let gpu = gpu();
    let draws = Arc::new(AtomicU64::new(0));
    let rgb = [4.0, 1.6, 0.4];
    let s = settings(BloomMode::Split);
    let mut bloom = Bloom::new(&gpu, SOURCE_FORMAT, fill(rgb, draws), BloomControl::new(s));
    let pic = render_float(&gpu, &mut bloom, SIZE, 1.0, 0.0).expect("drawn");
    assert!(top(pixel(&pic, 10, 5)) <= 1.0 + 1e-3, "top: cut");
    assert!(top(pixel(&pic, 10, 60)) > 4.0, "bottom: past white");
}

#[test]
fn the_chain_fits_the_drawable_and_tiny_ones_still_draw() {
    assert_eq!(levels_for((1680, 1040), 6), 6);
    assert_eq!(levels_for((8, 8), 6), 2, "4 then 2 px");
    assert_eq!(levels_for((2, 2), 6), 0);
    let gpu = gpu();
    let draws = Arc::new(AtomicU64::new(0));
    let mut bloom = Bloom::new(
        &gpu,
        SOURCE_FORMAT,
        fill([3.0; 3], draws),
        BloomControl::default(),
    );
    let pic = render_float(&gpu, &mut bloom, (3, 2), 1.0, 0.0).expect("drawn");
    assert!(
        pic.rgba.iter().all(|p| p.iter().all(|c| c.is_finite())),
        "{:?}",
        pic.rgba
    );
}
