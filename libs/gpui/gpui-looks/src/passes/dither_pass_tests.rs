//! The dither pass drawn headless on a Metal device of its own (nothing on screen): every cell is the color
//! `crate::dither`'s CPU twin picks, crisp text keeps one flat palette color, and the pass answers its scene's wake (a
//! scene at rest draws nothing more).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::{DitherControl, DitherPass};
use crate::dither::{self, Dither, InkSet, Pattern, Text};
use crate::passes::{wgpu, Frame, Gpu, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, Picture};

const SIZE: (u32, u32) = (64, 48);

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A scene that fills the target with one color (stored as written: the format is BGRA bytes, no encode) and
/// answers `wake`; it counts its draws.
fn flat(color: [f64; 3], wake: Wake, draws: Arc<AtomicU64>) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        draws.fetch_add(1, Relaxed);
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flat"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: color[0],
                        g: color[1],
                        b: color[2],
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
        wake
    }
}

fn draw(gpu: &Gpu, look: Option<Dither>, color: [f64; 3], text: &[[f32; 4]]) -> Picture {
    let control = DitherControl::new(look);
    control.set_text(text.iter().copied());
    let draws = Arc::new(AtomicU64::new(0));
    let mut pass = DitherPass::new(gpu, FORMAT, flat(color, Wake::Idle, draws), control);
    render(gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn")
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The color as the 8-bit target stores it, back as 0..1.
fn stored(c: [f64; 3]) -> [f32; 3] {
    c.map(|v| f32::from(byte(v as f32)) / 255.0)
}

#[test]
fn every_cell_is_the_color_the_cpu_twin_picks() {
    let gpu = gpu();
    let tones = [[0.5, 0.45, 0.4], [0.9, 0.5, 0.2], [0.15, 0.2, 0.35]];
    for pattern in Pattern::ALL {
        for palette in [InkSet::Two, InkSet::Sixteen] {
            for tone in tones {
                let look = Dither::new().pattern(pattern).palette(palette).cell(1.0);
                let pic = draw(&gpu, Some(look), tone, &[]);
                let mut wrong = 0;
                for y in 0..SIZE.1 {
                    for x in 0..SIZE.0 {
                        let want = look.shade(stored(tone), x, y).map(byte);
                        let got = pic.pixel(x, y);
                        let near = (0..3).all(|c| got[c].abs_diff(want[c]) <= 1);
                        if !near {
                            wrong += 1;
                        }
                        assert_eq!(got[3], 255, "opaque");
                    }
                }
                // A tone on a threshold's edge may round the other way on the GPU: at most 1 % of the pixels.
                let all = SIZE.0 * SIZE.1;
                assert!(
                    wrong * 100 <= all,
                    "{pattern:?} {palette:?} {tone:?}: {wrong} of {all} differ from the CPU twin"
                );
            }
        }
    }
}

#[test]
fn a_mid_tone_shows_both_colors_and_cells_are_square() {
    let gpu = gpu();
    let look = Dither::new().pattern(Pattern::Bayer2).cell(4.0);
    let pic = draw(&gpu, Some(look), [0.45, 0.3, 0.2], &[]);
    let colors: std::collections::HashSet<[u8; 4]> = (0..SIZE.1)
        .flat_map(|y| (0..SIZE.0).map(move |x| (x, y)))
        .map(|(x, y)| pic.pixel(x, y))
        .collect();
    assert_eq!(colors.len(), 2, "two colors: {colors:?}");
    // A 4 px cell is one color throughout.
    for cy in 0..SIZE.1 / 4 {
        for cx in 0..SIZE.0 / 4 {
            let first = pic.pixel(cx * 4, cy * 4);
            for (dx, dy) in [(3, 0), (0, 3), (3, 3), (1, 2)] {
                assert_eq!(
                    pic.pixel(cx * 4 + dx, cy * 4 + dy),
                    first,
                    "cell ({cx}, {cy})"
                );
            }
        }
    }
}

#[test]
fn crisp_text_takes_one_flat_color_and_dithered_text_does_not() {
    let gpu = gpu();
    let tone = [0.45, 0.3, 0.2];
    let rect = [8.0, 8.0, 24.0, 16.0];
    let crisp = Dither::new().pattern(Pattern::Bayer4).cell(1.0);
    let lab = InkSet::Two.lab();
    let nearest = InkSet::Two.colors()[dither::nearest(dither::lab(stored(tone)), &lab)].map(byte);
    let pic = draw(&gpu, Some(crisp), tone, &[rect]);
    for y in 8..24 {
        for x in 8..32 {
            assert_eq!(
                pic.pixel(x, y)[..3],
                nearest,
                "({x}, {y}) inside the text run"
            );
        }
    }
    let outside: std::collections::HashSet<[u8; 4]> = (0..8).map(|x| pic.pixel(x, 30)).collect();
    assert_eq!(outside.len(), 2, "outside the run the tone dithers");
    let pic = draw(&gpu, Some(crisp.text(Text::Dithered)), tone, &[rect]);
    let inside: std::collections::HashSet<[u8; 4]> = (8..16).map(|x| pic.pixel(x, 12)).collect();
    assert_eq!(inside.len(), 2, "dithered text dithers");
}

#[test]
fn the_pass_answers_its_scenes_wake_and_off_draws_the_scene_plain() {
    let gpu = gpu();
    let draws = Arc::new(AtomicU64::new(0));
    let control = DitherControl::new(Some(Dither::new()));
    let mut pass = DitherPass::new(
        &gpu,
        FORMAT,
        flat([0.2, 0.6, 0.9], Wake::Idle, draws.clone()),
        control.clone(),
    );
    let pic = render(&gpu, &mut pass, SIZE, 2.0, 0.0).expect("drawn");
    assert_eq!(pic.wake, Wake::Idle);
    assert_eq!(control.counts().passes, 1);
    assert!(control.set(None), "a change asks for a frame");
    assert!(!control.set(None), "no change, no frame");
    let pic = render(&gpu, &mut pass, SIZE, 2.0, 0.0).expect("drawn");
    let plain = pic.pixel(5, 5);
    let want = [51u8, 153, 230, 255];
    assert!(
        (0..4).all(|c| plain[c].abs_diff(want[c]) <= 1),
        "the scene as itself: {plain:?}"
    );
    assert_eq!(control.counts().plain, 1);
    assert_eq!(draws.load(Relaxed), 2);
}

#[test]
fn the_uniform_block_carries_the_palette_and_at_most_eight_rects() {
    let look = Dither::new()
        .palette(InkSet::Vivid)
        .pattern(Pattern::BlueNoise);
    let rects = vec![[1.0, 2.0, 3.0, 4.0]; 12];
    let u = super::uniforms(&look, (100, 50), 2.0, &rects);
    assert_eq!(u[0], [100.0, 50.0, 4.0, 0.0]);
    let n = InkSet::Vivid.colors().len();
    assert_eq!(u[1], [n as f32, 8.0, 1.0, 0.0]);
    assert_eq!(u[2 + dither::MAX_COLORS][..3], InkSet::Vivid.colors()[0]);
    assert_eq!(u[2 + 2 * dither::MAX_COLORS + 7], [1.0, 2.0, 3.0, 4.0]);
    let control = DitherControl::default();
    control.set_text(rects);
    assert_eq!(control.text().len(), super::MAX_TEXT);
}
