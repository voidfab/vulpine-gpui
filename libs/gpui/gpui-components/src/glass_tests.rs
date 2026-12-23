//! Glass in a headless window (the native gate's Metal renderer, scale 2):
//!
//! - a card mid-sweep under a tilt, and one projected in perspective, are their CPU twin's (`GlassUniforms::pixel` over
//!   the ground) pixel for pixel within 2 levels of 8 bits, the corners' own pixels the ground's;
//! - each slab is one draw a frame, the same slab is the same picture twice, and the window asks for no frame;
//! - an ancestor's clip clips it.

use gpui::{
    canvas, div, px, rgb, AppContext, Context, IntoElement, ParentElement, Render, Styled, Window,
};
use image::RgbaImage;

use crate::glass;
use vulpine_gpui_looks::glass_quad::GlassQuad;
use vulpine_gpui_looks::glass_slab::Facing;

const WINDOW: (f32, f32) = (320.0, 260.0);
const GROUND: u32 = 0x0a_0c_10;
const SCALE: f32 = 2.0;
/// The clipping parent's box: narrower than the third card.
const CLIP: (f32, f32, f32, f32) = (20.0, 200.0, 60.0, 40.0);

/// A card at a fractional place, mid-sweep; a slab seen turned; a third card inside the clip.
fn slabs() -> [GlassQuad; 3] {
    let tilt = Facing {
        yaw: 0.5,
        pitch: -0.2,
    };
    [
        GlassQuad {
            tilt,
            sweep: Some(0.45),
            ..GlassQuad::flat((168.0, 44.0), (20.3, 16.7), 1.0, 9.0)
        },
        GlassQuad {
            corners: [(40.0, 82.0), (232.0, 96.0), (226.0, 180.0), (46.0, 190.0)],
            tilt,
            opacity: 0.8,
            ..GlassQuad::flat((220.0, 130.0), (0.0, 0.0), 1.0, 14.0)
        },
        GlassQuad::flat((168.0, 44.0), (CLIP.0, CLIP.1), 1.0, 9.0),
    ]
}

struct Fixed;

impl Render for Fixed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let [card, turned, clipped] = slabs();
        div()
            .size_full()
            .relative()
            .bg(rgb(GROUND))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, _| {
                        assert!(glass::paint(window, &card));
                        assert!(glass::paint(window, &turned));
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(CLIP.0))
                    .top(px(CLIP.1))
                    .w(px(CLIP.2))
                    .h(px(CLIP.3))
                    .overflow_hidden()
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |_, (), window, _| {
                                assert!(glass::paint(window, &clipped));
                            },
                        )
                        .size_full(),
                    ),
            )
    }
}

fn ground() -> [f32; 3] {
    [GROUND >> 16, GROUND >> 8, GROUND].map(|v| (v & 0xff) as f32 / 255.0)
}

fn at(image: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = image.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}

/// The slab's box in device pixels, and its worst channel against the twin over it, with how many pixels it lit.
fn against_the_twin(shot: &RgbaImage, slab: &GlassQuad) -> (u8, usize, (u32, u32)) {
    let (x0, y0, x1, y1) = slab.bounds(SCALE);
    let [x0, y0, x1, y1] = [x0, y0, x1, y1].map(|v| (v * SCALE).round() as u32);
    let u = slab.uniforms(SCALE).expect("a slab");
    let glints = slab.glints();
    assert!(!glints.is_empty(), "glints are compared too");
    let (mut worst, mut lit, mut place) = (0, 0, (0, 0));
    for y in y0..y1 {
        for x in x0..x1 {
            let c = u.pixel(&glints, ((x - x0) as f32 + 0.5, (y - y0) as f32 + 0.5));
            let g = ground();
            let want = [0, 1, 2]
                .map(|k| ((c[k] + g[k] * (1.0 - c[3])).clamp(0.0, 1.0) * 255.0).round() as u8);
            let got = at(shot, x, y);
            let d = (0..3).map(|k| got[k].abs_diff(want[k])).max().unwrap_or(0);
            if d > worst {
                (worst, place) = (d, (x, y));
            }
            lit += usize::from(c[3] > 0.0);
        }
    }
    (worst, lit, place)
}

#[test]
fn a_slab_is_its_twin_one_draw_and_the_same_twice() {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("glass", WINDOW.0, WINDOW.1, |_, cx| cx.new(|_| Fixed))
        .expect("opens headless");
    let window = handle.into();
    let shot = gate.capture(window).expect("capture");
    let before = glass::counts();
    assert_eq!((before.errors, before.painters), (0, 1), "{before:?}");

    let [card, turned, clipped] = slabs();
    for (name, slab) in [("card", card), ("turned", turned)] {
        let (worst, lit, place) = against_the_twin(&shot, &slab);
        eprintln!("glass: {name} {lit} px lit, worst channel {worst} at {place:?}");
        assert!(lit > 5000, "{name}: {lit}");
        assert!(
            worst <= 2,
            "{name}: {worst} levels from the twin at {place:?}"
        );
    }
    // the card's corner pixel is the ground's own
    let ground = [(GROUND >> 16) as u8, (GROUND >> 8) as u8, GROUND as u8];
    let (cx, cy) = (card.corners[0].0 * SCALE, card.corners[0].1 * SCALE);
    assert_eq!(at(&shot, cx.ceil() as u32, cy.ceil() as u32), ground);
    // clipped by its parent: glass inside, the ground past it
    let y = ((CLIP.1 + 20.0) * SCALE) as u32;
    let edge = ((CLIP.0 + CLIP.2) * SCALE) as u32;
    assert_ne!(at(&shot, edge - 8, y), ground);
    assert!(clipped.corners[1].0 > CLIP.0 + CLIP.2 + 20.0);
    assert_eq!(at(&shot, edge + 8, y), ground, "past the clip");

    // one draw a slab in the next frame, and the same picture
    handle
        .update(gate.app(), |_, _, cx| cx.notify())
        .expect("the view");
    let again = gate.capture(window).expect("capture");
    let after = glass::counts();
    assert_eq!(after.errors, 0);
    assert!(
        after.draws > before.draws && (after.draws - before.draws).is_multiple_of(3),
        "one draw each for three slabs a frame: {before:?} {after:?}"
    );
    assert!(shot == again, "the same slabs are the same picture");
    let asked = gate
        .app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window");
    assert_eq!(asked, 0, "glass asks for no frame");
}
