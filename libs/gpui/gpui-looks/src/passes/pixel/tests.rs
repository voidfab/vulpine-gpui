//! The pixel look. The CPU rules (the canvas, the placement, the pulse, the 9-slice, the font) and the pass drawn
//! headless on a Metal device of its own (nothing on screen): a board comes through texel for texel, and the pass rests
//! with its scene except while a pulse plays. The tests that draw the kit's 2D fox through the pass stay with that
//! renderer, in the kit's `surface3d::pixel_fox_tests`.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::sprite::{
    self, frame, nine_slice, texel, text_width, Board, Edges, FrameInks, SpriteLink, SpriteScene,
    FRAME_INSET, FRAME_SIDE,
};
use super::*;
use crate::passes::FORMAT;
use vulpine_gpui_surface::offscreen::render;

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

#[test]
fn the_canvas_keeps_its_rows_and_follows_the_aspect_in_whole_eighths() {
    assert_eq!(canvas_for((800, 600), Canvas::Rows(72)), (96, 72));
    assert_eq!(canvas_for((1000, 600), Canvas::Rows(72)), (120, 72));
    assert_eq!(canvas_for((333, 257), Canvas::Rows(72)), (96, 72));
    assert_eq!(canvas_for((300, 900), Canvas::Rows(72)), (24, 72));
    assert_eq!(canvas_for((640, 480), Canvas::Fixed(90, 40)), (90, 40));
    for size in [(1, 1), (37, 999), (4000, 90)] {
        let (w, h) = canvas_for(size, Canvas::Rows(48));
        assert_eq!(h, 48);
        assert!(w >= 8 && w % 8 == 0, "{size:?} gave {w}");
    }
}

#[test]
fn nearest_puts_whole_texels_on_whole_pixels() {
    let at = place((800, 600), (96, 72), Scaling::Nearest);
    assert_eq!(
        at,
        Fitting {
            scale: 8.0,
            offset: [16.0, 12.0]
        }
    );
    for size in [(200, 150), (333, 257), (640, 480), (1513, 977)] {
        let canvas = canvas_for(size, Canvas::Rows(48));
        let at = place(size, canvas, Scaling::Nearest);
        assert_eq!(at.scale.fract(), 0.0, "{size:?}");
        assert!(at.scale >= 1.0);
        assert_eq!(at.offset.map(f32::fract), [0.0, 0.0]);
        let picture = at.picture(canvas);
        assert!(picture[0] <= size.0 as f32 && picture[1] <= size.1 as f32);
    }
    // a drawable smaller than the canvas crops it, centered, at one pixel a texel
    let small = place((50, 40), (96, 72), Scaling::Nearest);
    assert_eq!(
        small,
        Fitting {
            scale: 1.0,
            offset: [-23.0, -16.0]
        }
    );
}

#[test]
fn sharp_and_linear_fill_the_short_side_on_a_whole_pixel_origin() {
    for present in [Scaling::Sharp, Scaling::Linear] {
        // the width binds here (1000 / 120 under 610 / 72)
        let at = place((1000, 610), (120, 72), present);
        assert!((at.scale - 1000.0 / 120.0).abs() < 1e-4);
        assert_eq!(at.offset[0], 0.0);
        assert_eq!(at.offset.map(f32::fract), [0.0, 0.0]);
    }
}

#[test]
fn a_pulse_coarsens_to_eight_then_resolves() {
    assert_eq!(divisor(-0.01), 1);
    assert_eq!(divisor(PULSE_S), 1);
    let steps: Vec<u32> = (0..48)
        .map(|i| divisor(PULSE_S * f64::from(i) / 48.0))
        .collect();
    assert_eq!(steps[0], 2);
    let peak = steps.iter().position(|d| *d == 8).expect("reaches 8");
    assert!(steps[..peak].windows(2).all(|w| w[0] <= w[1]), "{steps:?}");
    let last_peak = steps.iter().rposition(|d| *d == 8).expect("8");
    assert!(
        steps[last_peak..].windows(2).all(|w| w[0] >= w[1]),
        "{steps:?}"
    );
    assert_eq!(PULSE_STEPS.iter().max(), Some(&8));
    // every divisor keeps the rows whole for the canvases the looks use
    for rows in [48u32, 72, 96, 128] {
        assert!(PULSE_STEPS.iter().all(|d| rows % d == 0));
    }
}

#[test]
fn the_ramp_snaps_to_its_nearest_color_and_ember_holds_the_foxs_colors() {
    let ramp = Ramp::ember();
    assert!(ramp.colors().len() <= MAX_COLORS);
    for c in ramp.colors() {
        assert_eq!(ramp.colors()[ramp.nearest(*c)], *c);
        assert!(ramp.holds(texel(*c)));
    }
    // the fox rig's orange and cream are ramp colors, so a flat face stays itself
    assert!(ramp.holds(texel([0.93, 0.47, 0.16])));
    assert!(ramp.holds(texel([0.98, 0.92, 0.82])));
    assert!(!ramp.holds([0, 200, 0, 255]));
    assert_eq!(Ramp::new([]).colors().len(), 1);
}

fn inks() -> FrameInks {
    FrameInks {
        outline: texel(EMBER[1]),
        light: texel(EMBER[8]),
        mid: texel(EMBER[6]),
        shadow: texel(EMBER[3]),
        fill: texel(EMBER[0]),
    }
}

#[test]
fn nine_slice_keeps_its_corners_and_tiles_its_edges_with_no_seam() {
    let src = frame(inks());
    assert_eq!((src.width, src.height), (FRAME_SIDE, FRAME_SIDE));
    let run = FRAME_SIDE - 2 * FRAME_INSET;
    for (w, h) in [(24, 24), (61, 37), (97, 30), (200, 64)] {
        let out = nine_slice(&src, FRAME_INSET, w, h, Edges::Tile);
        assert_eq!((out.width, out.height), (w, h));
        for y in 0..FRAME_INSET {
            for x in 0..FRAME_INSET {
                assert_eq!(out.get(x, y), src.get(x, y), "top left");
                assert_eq!(
                    out.get(w - 1 - x, h - 1 - y),
                    src.get(FRAME_SIDE - 1 - x, FRAME_SIDE - 1 - y),
                    "bottom right"
                );
            }
            // the top edge repeats the source's run at its pitch: the wrap has no seam
            for x in FRAME_INSET..w - FRAME_INSET {
                let sx = FRAME_INSET + (x - FRAME_INSET) % run;
                assert_eq!(out.get(x, y), src.get(sx, y), "top edge at {x}");
            }
        }
    }
    // the rivets keep an eight-texel pitch along a tiled edge
    let long = nine_slice(&src, FRAME_INSET, 8 * 12, 24, Edges::Tile);
    // (along the band's run, past the bevel's lit corner column)
    let rivets: Vec<u32> = (3..long.width - 3)
        .filter(|x| long.get(*x, 2) == inks().light)
        .collect();
    assert!(rivets.len() >= 10, "{rivets:?}");
    assert!(rivets.windows(2).all(|w| w[1] - w[0] == 8), "{rivets:?}");
    // stretched edges keep the corners too
    let stretched = nine_slice(&src, FRAME_INSET, 50, 30, Edges::Stretch);
    assert_eq!(stretched.get(0, 0), src.get(0, 0));
    assert_eq!(stretched.get(49, 29), src.get(23, 23));
}

#[test]
fn the_font_draws_every_character_it_names() {
    for c in sprite::charset() {
        assert!(sprite::glyph(c).is_some(), "{c}");
    }
    assert_eq!(sprite::glyph('a'), sprite::glyph('A'));
    assert_eq!(text_width("1287 MS"), 7 * 4 - 1);
    let ink = texel(EMBER[8]);
    let mut board = Board::new(32, 8, texel(EMBER[0]));
    assert_eq!(board.text(1, 1, "OK 9", ink), text_width("OK 9"));
    let inked = board.sprite().texels.iter().filter(|t| **t == ink).count();
    // O is 8 texels, K 10, the space none, 9 is 11
    assert_eq!(inked, 8 + 10 + 11);
}

/// A scene that counts its draws and answers `wake`.
fn counted(wake: Wake, draws: Arc<AtomicU64>) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        draws.fetch_add(1, Relaxed);
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("counted"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.93,
                        g: 0.47,
                        b: 0.16,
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

#[test]
fn the_pass_rests_with_its_scene_and_a_pulse_plays_then_rests() {
    let gpu = gpu();
    let draws = Arc::new(AtomicU64::new(0));
    let control = PixelControl::new(Some(PixelLook::default()), Ramp::ember());
    let mut pass = PixelPass::new(
        &gpu,
        FORMAT,
        counted(Wake::Idle, draws.clone()),
        control.clone(),
    );
    let size = (320, 240);
    assert_eq!(
        render(&gpu, &mut pass, size, 1.0, 1.0).expect("drawn").wake,
        Wake::Idle
    );
    control.pulse();
    assert_eq!(
        render(&gpu, &mut pass, size, 1.0, 2.0).expect("drawn").wake,
        Wake::Frame
    );
    let full = canvas_for(size, PixelLook::default().canvas);
    let mid = render(&gpu, &mut pass, size, 1.0, 2.0 + PULSE_S * 0.4).expect("drawn");
    assert_eq!(mid.wake, Wake::Frame);
    assert_eq!(
        control.canvas(),
        (full.0 / 8, full.1 / 8),
        "coarse mid-pulse"
    );
    let after = render(&gpu, &mut pass, size, 1.0, 2.0 + PULSE_S + 0.01).expect("drawn");
    assert_eq!(after.wake, Wake::Idle);
    assert_eq!(control.canvas(), full);
    let counts = control.counts();
    assert_eq!(counts.pulses, 1);
    assert_eq!(counts.pulsing, 2);
    assert_eq!(counts.frames, 4);
    assert_eq!(draws.load(Relaxed), 4, "the scene drew once a frame");
    // a timed wake passes through untouched
    let mut timed = PixelPass::new(
        &gpu,
        FORMAT,
        counted(Wake::At(9.0), draws),
        PixelControl::new(Some(PixelLook::default()), Ramp::ember()),
    );
    assert_eq!(
        render(&gpu, &mut timed, size, 1.0, 1.0)
            .expect("drawn")
            .wake,
        Wake::At(9.0)
    );
}

#[test]
fn a_framed_board_comes_through_texel_for_texel() {
    let gpu = gpu();
    let mut board = Board::new(40, 24, texel(EMBER[0]));
    board.blit(
        &nine_slice(&frame(inks()), FRAME_INSET, 38, 22, Edges::Tile),
        1,
        1,
    );
    board.text(12, 10, "OK", texel(EMBER[8]));
    let link = SpriteLink::new(board.sprite().clone());
    let scene = SpriteScene::new(&gpu, FORMAT, link.clone());
    let look = PixelLook {
        canvas: Canvas::Fixed(40, 24),
        present: Scaling::Nearest,
        snap: true,
        ground: Ground::Ramp,
    };
    let mut pass = PixelPass::new(
        &gpu,
        FORMAT,
        scene,
        PixelControl::new(Some(look), Ramp::ember()),
    );
    let pic = render(&gpu, &mut pass, (200, 120), 1.0, 0.0).expect("drawn");
    assert_eq!(pic.wake, Wake::Idle);
    for y in 0..120 {
        for x in 0..200 {
            let want = board.sprite().get(x / 5, y / 5);
            let got = pic.pixel(x, y);
            assert!(
                (0..3).all(|c| got[c].abs_diff(want[c]) <= 1),
                "({x}, {y}): {got:?} for {want:?}"
            );
        }
    }
    assert_eq!(link.uploads.load(Relaxed), 1);
    // the same picture again uploads nothing
    assert!(!link.show(board.sprite().clone()));
    render(&gpu, &mut pass, (200, 120), 1.0, 1.0).expect("drawn");
    assert_eq!(link.uploads.load(Relaxed), 1);
}
