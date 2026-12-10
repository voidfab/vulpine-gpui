//! The round-5 styles drawn headless on a Metal device of their own (nothing on screen): the half block draws each half
//! its own snapped color, the octant splits a cell into two colors by blocks, every block pixel is a palette color,
//! auto-levels stretch a dim frame over the palette, and a flow streams, lands exactly on the still ramp and rests.

use std::collections::BTreeSet;

use super::modes_tests::{gpu, white_where, Pattern};
use super::styles::{redmean, snap, style_words, CUBE_LEVELS, FLOW_S, HANDHELD4};
use super::{BlockColors, GlyphControl, GlyphMethod, GlyphPass, GlyphStyle, Ink};
use crate::passes::{Gpu, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, Picture};

/// 10 x 10 cells of 10 x 12 px at scale 1.
const SIZE: (u32, u32) = (100, 120);
const CW: u32 = 10;
const CH: u32 = 12;

fn look(mode: GlyphMethod, palette: BlockColors) -> GlyphStyle {
    GlyphStyle::new(Ink::Phosphor)
        .cell(CW as f32)
        .mode(mode)
        .palette(palette)
        .backdrop(true)
}

fn pass_of(gpu: &Gpu, bodies: &[&str], look: GlyphStyle) -> (GlyphPass<Pattern>, GlyphControl) {
    let (pattern, _) = Pattern::new(gpu, bodies, Wake::Idle);
    let control = GlyphControl::new(Some(look));
    (
        GlyphPass::new(gpu, FORMAT, pattern, control.clone()),
        control,
    )
}

fn draw(gpu: &Gpu, bodies: &[&str], look: GlyphStyle) -> Picture {
    let (mut pass, _) = pass_of(gpu, bodies, look);
    render(gpu, &mut pass, SIZE, 1.0, 0.0).expect("render")
}

fn rgb(p: &Picture, x: u32, y: u32) -> [u8; 3] {
    let px = p.pixel(x, y);
    [px[0], px[1], px[2]]
}

fn bytes(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v * 255.0).round() as u8)
}

#[test]
fn the_snap_takes_the_nearest_color_by_redmean() {
    assert_eq!(redmean([0.5, 0.5, 0.5], [0.5, 0.5, 0.5]), 0.0);
    // green counts four times, blue more as the pair is less red
    assert!(redmean([0.0; 3], [0.0, 0.1, 0.0]) > redmean([0.0; 3], [0.1, 0.0, 0.0]));
    assert!(redmean([0.0; 3], [0.0, 0.0, 0.1]) > redmean([1.0, 0.0, 0.0], [1.0, 0.0, 0.1]));
    assert_eq!(snap([0.9, 0.9, 0.9], BlockColors::Cga), [1.0, 1.0, 1.0]);
    assert_eq!(
        snap([0.1, 0.8, 0.8], BlockColors::Cga),
        BlockColors::Cga.colors()[1]
    );
    assert_eq!(snap([0.0, 0.0, 0.0], BlockColors::Handheld), HANDHELD4[0]);
    assert_eq!(
        snap([1.0, 1.0, 1.0], BlockColors::Signal),
        BlockColors::Signal.colors()[4]
    );
    // the cube snaps each channel on its own
    assert_eq!(
        snap([0.5, 0.0, 0.95], BlockColors::Cube),
        [CUBE_LEVELS[2], 0.0, 1.0]
    );
    for palette in BlockColors::ALL {
        assert_eq!(BlockColors::parse(palette.id()), Some(palette));
        assert!(!palette.colors().is_empty());
    }
    assert_eq!(BlockColors::parse("gameboy"), None);
}

#[test]
fn the_style_words_carry_the_palette_and_the_flow() {
    let look = look(GlyphMethod::HalfBlock, BlockColors::Cga).auto_levels(true);
    let w = style_words(&look, 0.5);
    let f = |i: usize| f32::from_bits(w[i]);
    assert_eq!((f(0), f(1), f(2), f(3)), (0.0, 4.0, 1.0, 0.5));
    assert_eq!(
        (f(4), f(5), f(6), f(7)),
        (0.0, 0.0, 0.0, 1.0),
        "black first"
    );
    assert_eq!((f(16), f(17), f(18)), (1.0, 1.0, 1.0), "white last");
    assert_eq!(w[20], 0, "past the palette, nothing");
    let cube = style_words(&look.palette(BlockColors::Cube), 2.0);
    assert_eq!(
        (f32::from_bits(cube[0]), f32::from_bits(cube[1])),
        (1.0, 1.0)
    );
}

#[test]
fn a_half_block_draws_each_half_its_own_snapped_color() {
    let gpu = gpu();
    let body =
        "if (l.y < 0.5) { return vec4f(0.9, 0.9, 0.9, 1.0); } return vec4f(0.1, 0.8, 0.8, 1.0);";
    let picture = draw(
        &gpu,
        &[body],
        look(GlyphMethod::HalfBlock, BlockColors::Cga),
    );
    let (white, cyan) = (bytes([1.0; 3]), bytes(BlockColors::Cga.colors()[1]));
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            let want = if y % CH < CH / 2 { white } else { cyan };
            assert_eq!(rgb(&picture, x, y), want, "pixel {x},{y}");
        }
    }
    // the same picture with nothing drawn and no backdrop: nothing
    let look = look(GlyphMethod::HalfBlock, BlockColors::Cga).backdrop(false);
    let none = draw(&gpu, &["return vec4f(0.0);"], look);
    assert!(none.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
}

#[test]
fn an_octant_cell_shows_two_colors_in_blocks() {
    let gpu = gpu();
    // the top-left quarter of every cell white, the rest black: the two upper-left blocks white
    let body =
        "if (l.x < 0.5 && l.y < 0.5) { return vec4f(1.0); } return vec4f(0.0, 0.0, 0.0, 1.0);";
    let picture = draw(&gpu, &[body], look(GlyphMethod::Octant, BlockColors::Cga));
    let (bw, bh) = (CW / 2, CH / 4);
    for cy in 0..10 {
        for cx in 0..10 {
            for k in 0..8 {
                let (sx, sy) = (k % 2, k / 2);
                let x = cx * CW + sx * bw + bw / 2;
                let y = cy * CH + sy * bh + bh / 2;
                let want = if sx == 0 && sy < 2 { 255 } else { 0 };
                assert_eq!(rgb(&picture, x, y), [want; 3], "cell {cx},{cy} block {k}");
            }
        }
    }
    // a flat cell is one color
    let flat = draw(
        &gpu,
        &["return vec4f(0.5, 0.5, 0.5, 1.0);"],
        look(GlyphMethod::Octant, BlockColors::Cga),
    );
    let first = rgb(&flat, 0, 0);
    assert!((0..SIZE.1).all(|y| (0..SIZE.0).all(|x| rgb(&flat, x, y) == first)));
}

#[test]
fn every_block_pixel_is_a_palette_color() {
    let gpu = gpu();
    let body = "return vec4f(uv.x, uv.y, 1.0 - uv.x * uv.y, 1.0);";
    for palette in BlockColors::ALL {
        let allowed: BTreeSet<[u8; 3]> = palette.colors().iter().map(|c| bytes(*c)).collect();
        let levels: BTreeSet<u8> = CUBE_LEVELS
            .iter()
            .map(|l| (l * 255.0).round() as u8)
            .collect();
        for mode in [GlyphMethod::HalfBlock, GlyphMethod::Octant] {
            for auto in [false, true] {
                let picture = draw(&gpu, &[body], look(mode, palette).auto_levels(auto));
                let mut seen = BTreeSet::new();
                for p in picture.rgba.as_chunks::<4>().0 {
                    let c = [p[0], p[1], p[2]];
                    let ok = if palette == BlockColors::Cube {
                        c.iter().all(|v| levels.contains(v))
                    } else {
                        allowed.contains(&c)
                    };
                    assert!(
                        ok,
                        "{palette:?} {mode:?} levels {auto}: {c:?} is off the palette"
                    );
                    assert_eq!(p[3], 255);
                    seen.insert(c);
                }
                assert!(seen.len() > 1, "{palette:?} {mode:?}: more than one color");
            }
        }
    }
}

#[test]
fn auto_levels_stretch_a_dim_frame_over_the_palette() {
    let gpu = gpu();
    let body = "let g = 0.06 + 0.16 * uv.x; return vec4f(g, g * 0.9, g * 0.8, 1.0);";
    let colors = |auto: bool| -> BTreeSet<[u8; 3]> {
        let picture = draw(
            &gpu,
            &[body],
            look(GlyphMethod::HalfBlock, BlockColors::Handheld).auto_levels(auto),
        );
        picture
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2]])
            .collect()
    };
    let (plain, stretched) = (colors(false), colors(true));
    eprintln!(
        "auto-levels: {} colors plain, {} stretched",
        plain.len(),
        stretched.len()
    );
    assert!(
        plain.len() < 4,
        "a dim frame reaches only the dark end: {plain:?}"
    );
    assert_eq!(stretched.len(), 4, "stretched, it reaches every color");
    assert!(stretched.contains(&bytes(HANDHELD4[3])), "the lightest");
}

#[test]
fn a_flow_streams_then_lands_on_the_still_ramp_and_rests() {
    let gpu = gpu();
    let body = white_where("uv.x < 0.6 && uv.y > 0.3 && uv.y < 0.7");
    let flow = look(GlyphMethod::Flow, BlockColors::Signal);
    let (mut pass, control) = pass_of(&gpu, &[&body], flow);
    let ramp = draw(&gpu, &[&body], flow.mode(GlyphMethod::Ramp));
    // the pixels that differ from the ramp by more than one level in a channel
    let off = |p: &Picture| {
        p.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(ramp.rgba.as_chunks::<4>().0)
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 1))
            .count()
    };
    let start = render(&gpu, &mut pass, SIZE, 1.0, 10.0).expect("render");
    assert_eq!(start.wake, Wake::Frame, "a flow draws every frame");
    assert_eq!(off(&start), 0, "it starts on the still picture");
    let mid = render(&gpu, &mut pass, SIZE, 1.0, 10.0 + FLOW_S * 0.5).expect("render");
    assert_eq!(mid.wake, Wake::Frame);
    let moved = off(&mid);
    assert!(
        moved > 500,
        "half way, the columns stream: {moved} pixels moved"
    );
    let landed = render(&gpu, &mut pass, SIZE, 1.0, 10.0 + FLOW_S).expect("render");
    assert_eq!(
        landed.wake,
        Wake::Idle,
        "landed, it rests as its scene does"
    );
    assert_eq!(off(&landed), 0, "landed, it is the still ramp");
    let later = render(&gpu, &mut pass, SIZE, 1.0, 30.0).expect("render");
    assert_eq!((later.wake, off(&later)), (Wake::Idle, 0));
    // a change of look begins it again
    assert!(control.set(Some(flow.cell(12.0))));
    let again = render(&gpu, &mut pass, SIZE, 1.0, 31.0).expect("render");
    assert_eq!(again.wake, Wake::Frame);
    assert_eq!(control.counts().passes, 5);
    eprintln!("flow: {moved} of {} pixels moved half way", SIZE.0 * SIZE.1);
}

#[test]
fn the_styles_shaders_parse_and_validate() {
    for (label, wgsl) in super::styles::sources() {
        let module = crate::passes::wgpu::naga::front::wgsl::parse_str(&wgsl)
            .map_err(|e| e.emit_to_string(&wgsl))
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        crate::passes::wgpu::naga::valid::Validator::new(
            crate::passes::wgpu::naga::valid::ValidationFlags::all(),
            crate::passes::wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{label}: {e:?}"));
    }
}

#[test]
fn the_flow_clock_loops_while_held_and_lands_when_let_go() {
    use super::styles::flow_clock;
    assert_eq!(flow_clock(0.5, false), (0.5, false));
    assert_eq!(
        flow_clock(0.5, true),
        (0.5, false),
        "a wave runs its course"
    );
    assert_eq!(flow_clock(FLOW_S, false), (FLOW_S as f32, false), "landed");
    assert_eq!(
        flow_clock(FLOW_S + 9.0, true),
        (0.0, true),
        "held: a new wave"
    );
    assert_eq!(flow_clock(-1.0, false), (0.0, false));
}

#[test]
fn a_held_flow_streams_in_waves_until_let_go_then_lands_and_rests() {
    let gpu = gpu();
    let body = white_where("uv.x < 0.6 && uv.y > 0.3 && uv.y < 0.7");
    let flow = look(GlyphMethod::Flow, BlockColors::Signal);
    let (mut pass, control) = pass_of(&gpu, &[&body], flow);
    let ramp = draw(&gpu, &[&body], flow.mode(GlyphMethod::Ramp));
    let off = |p: &Picture| {
        p.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(ramp.rgba.as_chunks::<4>().0)
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 1))
            .count()
    };
    // the first wave runs and lands; at rest the pass draws nothing more
    render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
    let landed = render(&gpu, &mut pass, SIZE, 1.0, FLOW_S).expect("render");
    assert_eq!(landed.wake, Wake::Idle);
    // the model thinks: held, a new wave begins on the next frame and keeps streaming past one wave's length
    assert!(control.hold_flow(true), "a change");
    assert!(!control.hold_flow(true), "no change");
    assert!(control.flow_held());
    let begun = render(&gpu, &mut pass, SIZE, 1.0, 5.0).expect("render");
    assert_eq!(
        (begun.wake, off(&begun)),
        (Wake::Frame, 0),
        "a wave starts still"
    );
    let mut moved = 0;
    for i in 1..=12 {
        let p = render(&gpu, &mut pass, SIZE, 1.0, 5.0 + 0.45 * f64::from(i)).expect("render");
        assert_eq!(p.wake, Wake::Frame, "held at {i}: it streams");
        moved = moved.max(off(&p));
    }
    assert!(moved > 500, "the waves stream: {moved} pixels moved");
    // the reply starts: let go, the running wave lands within one wave and the pass rests
    assert!(control.hold_flow(false));
    let at = 5.0 + 0.45 * 12.0;
    let landed = render(&gpu, &mut pass, SIZE, 1.0, at + FLOW_S).expect("render");
    assert_eq!(
        (landed.wake, off(&landed)),
        (Wake::Idle, 0),
        "landed, still"
    );
}
