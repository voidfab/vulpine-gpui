//! The terminal look over the 2D puppets: the glyph pass (`super::glyphs`) wraps the puppet2d fox and the textured
//! Live2D fox (vulpine-gpui-scene3d-live2d, a dev-dependency) as any scene. These two tests were the renderers' own
//! (the kit's `surface3d::{puppet2d, live2d}` tests) until the Live2D loader left the kit: a renderer links no look, so
//! the look's tests draw the renderer.

use super::glyphs::{GlyphControl, GlyphMethod, GlyphPass, GlyphStyle as GlyphLook, Ink};
use vulpine_gpui_scene3d_live2d::fixture::FoxModel;
use vulpine_gpui_scene3d_live2d::life::OwnMotions;
use vulpine_gpui_scene3d_live2d::puppet2d::{Puppet2d, CENTER, EXTENT};
use vulpine_gpui_scene3d_live2d::{Framing, Live2d, Staging};
use vulpine_gpui_surface::offscreen::render;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn orange(px: [u8; 4]) -> bool {
    px[0] > 200 && (90..150).contains(&px[1]) && px[2] < 80
}

/// Still (no blink of its own), as the Live2D scene's own tests stage it.
fn fixed() -> Staging {
    Staging {
        framing: Framing::Fixed {
            center: CENTER,
            extent: EXTENT,
        },
        life: OwnMotions::STILL,
        ..Staging::default()
    }
}

fn fox_scene(gpu: &Gpu) -> Live2d {
    Live2d::new(gpu, FORMAT, Box::new(FoxModel::new()), fixed()).expect("the fox")
}

#[test]
fn the_terminal_look_draws_the_fox_as_cells_and_rests_with_it() {
    let gpu = gpu();
    let fox = Puppet2d::fox(&gpu, FORMAT).expect("the fox");
    let control = GlyphControl::new(Some(GlyphLook::new(Ink::Source).mode(GlyphMethod::Braille)));
    let mut pass = GlyphPass::new(&gpu, FORMAT, fox, control.clone());
    let picture = render(&gpu, &mut pass, (240, 240), 2.0, 0.0).expect("a picture");
    assert_eq!(picture.wake, Wake::Idle);
    let lit = picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 120 && p[3] > 0)
        .count();
    assert!(lit > 200, "{lit} lit pixels");
    // cells, not the fox's flat fill: far fewer orange pixels than the plain picture holds
    let mut plain = Puppet2d::fox(&gpu, FORMAT).expect("the fox");
    let flat = render(&gpu, &mut plain, (240, 240), 2.0, 0.0).expect("plain");
    let orange_plain = flat
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| orange([p[0], p[1], p[2], p[3]]))
        .count();
    let orange_cells = picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| orange([p[0], p[1], p[2], p[3]]))
        .count();
    assert!(
        orange_cells < orange_plain,
        "cells {orange_cells} plain {orange_plain}"
    );
    assert_eq!(control.counts().passes, 1);
}

#[test]
fn the_terminal_look_draws_the_live2d_fox_as_cells() {
    let gpu = gpu();
    let scene = fox_scene(&gpu);
    let control = GlyphControl::new(Some(GlyphLook::new(Ink::Source).mode(GlyphMethod::Braille)));
    let mut pass = GlyphPass::new(&gpu, FORMAT, scene, control.clone());
    let picture = render(&gpu, &mut pass, (240, 240), 2.0, 0.0).expect("a picture");
    assert_eq!(picture.wake, Wake::Idle);
    let lit = picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 120 && p[3] > 0)
        .count();
    assert!(lit > 200, "{lit} lit pixels");
    assert_eq!(control.counts().passes, 1);
}
