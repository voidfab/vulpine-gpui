//! The transparent ground and the zoom. A post that reads coverage from alpha (the
//! [diorama](https://github.com/sloemo01/diorama) sticker) needs the ground cleared to nothing and the model's edge
//! pixels premultiplied; a small tile frames the model larger.

use std::sync::Arc;

use super::{Control, MeshyScene, Source, TextureBudget};
use crate::fixture::{self, SphereSpec};
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{Gpu, FORMAT};

const SIZE: (u32, u32) = (160, 120);

fn draw(control: &Arc<Control>) -> Picture {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut scene = MeshyScene::new(
        &gpu,
        FORMAT,
        Source::Bytes(fixture::sphere(&SphereSpec::default()).into()),
        TextureBudget::default(),
        control.clone(),
    );
    render(&gpu, &mut scene, SIZE, 1.0, 0.0).expect("drawn")
}

fn covered(p: &Picture) -> usize {
    p.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 127)
        .count()
}

#[test]
fn a_transparent_ground_clears_to_nothing_and_keeps_the_model_premultiplied() {
    let control = Arc::new(Control::default());
    assert!(!control.transparent_ground(), "off by default");
    let opaque = draw(&control);
    assert_eq!(
        opaque.pixel(0, 0)[3],
        255,
        "the ground is opaque by default"
    );

    control.set_transparent_ground(true);
    let clear = draw(&control);
    assert_eq!(clear.pixel(0, 0), [0, 0, 0, 0], "the corner is nothing");
    let (cx, cy) = (SIZE.0 / 2, SIZE.1 / 2);
    assert_eq!(clear.pixel(cx, cy)[3], 255, "the model is opaque");
    // the model's own pixels are as drawn over the ground
    let (a, b) = (opaque.pixel(cx, cy), clear.pixel(cx, cy));
    assert!((0..3).all(|k| a[k].abs_diff(b[k]) <= 1), "{a:?} {b:?}");
    // premultiplied: no channel over its alpha, and the antialiased edge has partial alpha
    let px = clear.rgba.as_chunks::<4>().0;
    assert!(px
        .iter()
        .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    assert!(px.iter().any(|p| p[3] > 0 && p[3] < 255), "a soft edge");
}

#[test]
fn the_zoom_scales_the_model_about_the_center() {
    let control = Arc::new(Control::default());
    control.set_transparent_ground(true);
    assert_eq!(control.zoom(), 1.0);
    let whole = covered(&draw(&control));
    // smaller than whole, so nothing is cut off by the frame: the area goes with the zoom's square
    control.set_zoom(0.7);
    assert_eq!(control.zoom(), 0.7);
    let picture = draw(&control);
    let zoomed = covered(&picture);
    let ratio = zoomed as f32 / whole.max(1) as f32;
    assert!(
        (0.4..0.6).contains(&ratio),
        "area x{ratio} at 0.7 ({whole} -> {zoomed})"
    );
    assert!(
        picture.pixel(SIZE.0 / 2, SIZE.1 / 2)[3] == 255,
        "still on the center"
    );
    control.set_zoom(f32::NAN);
    assert_eq!(control.zoom(), 1.0);
}

/// A turn of the turntable turns the model from its starting yaw: none draws the picture as before, a quarter turn
/// another one, and a turn that is not a number is none.
#[test]
fn a_turn_turns_the_model_from_its_starting_yaw() {
    let gpu = Gpu::headless().expect("a Metal device");
    let fox = |control: &Arc<Control>| {
        let mut scene = MeshyScene::new(
            &gpu,
            FORMAT,
            Source::Bytes(fixture::FOX.into()),
            TextureBudget::default(),
            control.clone(),
        );
        render(&gpu, &mut scene, SIZE, 1.0, 0.0).expect("drawn")
    };
    let control = Arc::new(Control::default());
    control.set_transparent_ground(true);
    assert_eq!(control.turn(), 0.0);
    let before = fox(&control);
    control.set_turn(0.0);
    assert_eq!(fox(&control).rgba, before.rgba, "a turn of 0 is no turn");
    // And no turn is the picture from before the turn existed: the turn reaches the picture only through the
    // camera's yaw, which with no turn and no spin is the starting yaw itself, bit for bit, so the camera (and the
    // frame) are the ones every earlier build drew
    let yaw = super::gpu::yaw_at(0.0, None);
    assert_eq!(yaw.to_bits(), super::gpu::YAW.to_bits());
    let camera = |yaw: f32| {
        super::gpu::camera_floats(
            ([0.1, 0.2, 0.3], 1.5),
            yaw,
            super::gpu::PITCH,
            1.5,
            true,
            true,
            [1.0, 0.0],
        )
    };
    assert_eq!(camera(yaw), camera(super::gpu::YAW));
    let spun = super::gpu::yaw_at(0.25, Some(1.0));
    assert!((spun - (super::gpu::YAW + 0.25 + std::f32::consts::TAU)).abs() < 1e-5);
    control.set_turn(std::f32::consts::FRAC_PI_2);
    let turned = fox(&control);
    let moved = before
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(turned.rgba.as_chunks::<4>().0)
        .filter(|(a, b)| a[3].abs_diff(b[3]) > 127)
        .count();
    assert!(
        moved > 300,
        "a quarter turn moves the silhouette: {moved} pixels"
    );
    control.set_turn(f32::NAN);
    assert_eq!(control.turn(), 0.0);
}
