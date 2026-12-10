//! The goo in a headless window (the native gate's Metal renderer, scale 2):
//!
//! - every device pixel of the group's box is the CPU twin's colour (`Goo::color`) over the ground, within a step of
//!   8 bits: two discs bridged, a box with a rim and a shadow, and the gap of a pair that has parted;
//! - a crisp mark painted after the goo keeps its exact colour;
//! - an ancestor's clip clips the goo;
//! - an empty group draws nothing and no paint is counted.

use gpui::{
    canvas, div, px, rgb, AppContext, Context, IntoElement, ParentElement, Render, Styled, Window,
};
use image::RgbaImage;

use crate::goo::{self, Goo, GooItem, GooLook, Rim, Shadow};

const WINDOW: (f32, f32) = (260.0, 180.0);
const GROUND: u32 = 0x10_14_1a;
const MARK: u32 = 0xff_7a_3d;
/// The group's box in window px.
const BOX: (f32, f32, f32, f32) = (20.0, 20.0, 200.0, 80.0);
/// The clipping parent of the second group (window px): narrower than its pieces.
const CLIP: (f32, f32, f32, f32) = (30.0, 120.0, 60.0, 40.0);
const SCALE: f32 = 2.0;

fn fill() -> gpui::Rgba {
    rgb(0xe8_ec_f2)
}

fn group() -> Goo {
    let look = GooLook::new(fill(), 10.0)
        .rim(Rim {
            width: 2.0,
            color: gpui::Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.6,
            },
        })
        .shadow(Shadow {
            offset: [0.0, 3.0],
            blur: 6.0,
            color: gpui::Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.45,
            },
        });
    Goo::new(
        [
            // two discs 5 px apart: bridged
            GooItem::disc(30.0, 40.0, 14.0),
            GooItem::disc(30.0 + 28.0 + 5.0, 40.0, 14.0),
            // a pill 30 px from the pair: apart
            GooItem::rect(110.0, 26.0, 70.0, 28.0, 14.0),
        ],
        look,
    )
}

struct Scene {
    empty: bool,
}

impl Render for Scene {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let empty = self.empty;
        let main = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let g = if empty {
                    Goo::new([], GooLook::new(fill(), 10.0))
                } else {
                    group()
                };
                goo::paint(window, bounds, &g);
            },
        );
        let clipped = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                goo::paint(
                    window,
                    bounds,
                    &Goo::new(
                        [GooItem::rect(0.0, 0.0, 120.0, 40.0, 0.0)],
                        GooLook::new(fill(), 0.0),
                    ),
                );
            },
        );
        div()
            .size_full()
            .relative()
            .bg(rgb(GROUND))
            .child(
                div()
                    .absolute()
                    .left(px(BOX.0))
                    .top(px(BOX.1))
                    .w(px(BOX.2))
                    .h(px(BOX.3))
                    .child(main.size_full())
                    // a crisp mark over the pill, painted after the goo
                    .child(
                        div()
                            .absolute()
                            .left(px(130.0))
                            .top(px(36.0))
                            .w(px(8.0))
                            .h(px(8.0))
                            .bg(rgb(MARK)),
                    ),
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
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .w(px(120.0))
                            .h(px(40.0))
                            .child(clipped.size_full()),
                    ),
            )
    }
}

fn px_at(image: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = image.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}

fn hex(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// The twin's pixel: the goo's premultiplied colour over the ground at the device pixel's centre, in 8 bits.
fn twin(goo: &Goo, x: u32, y: u32) -> [u8; 3] {
    let (lx, ly) = (
        (x as f32 + 0.5) / SCALE - BOX.0,
        (y as f32 + 0.5) / SCALE - BOX.1,
    );
    let c = goo.color(lx, ly, [BOX.2, BOX.3], SCALE);
    let g = hex(GROUND);
    [0, 1, 2].map(|i| {
        ((c[i] + g[i] as f32 / 255.0 * (1.0 - c[3])).clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

fn open(empty: bool) -> (vulpine_gpui_gate::gate::Headless, gpui::AnyWindowHandle) {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("goo", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Scene { empty })
        })
        .expect("opens headless");
    (gate, handle.into())
}

#[test]
fn the_gpu_draws_the_twins_merged_field_under_a_crisp_mark_clipped_by_its_parent() {
    let (mut gate, window) = open(false);
    let before = goo::this_thread();
    let shot = gate.capture(window).expect("capture");
    let after = goo::this_thread();
    assert_eq!(after.errors, before.errors, "no painter error");
    assert!(after.paints >= before.paints + 2, "{before:?} -> {after:?}");

    let goo = group();
    let (mut compared, mut worst) = (0u32, 0u8);
    let mark = |x: f32, y: f32| (129.5..138.5).contains(&x) && (35.5..44.5).contains(&y);
    for y in (BOX.1 * SCALE) as u32..((BOX.1 + BOX.3) * SCALE) as u32 {
        for x in (BOX.0 * SCALE) as u32..((BOX.0 + BOX.2) * SCALE) as u32 {
            let (lx, ly) = (x as f32 / SCALE - BOX.0, y as f32 / SCALE - BOX.1);
            if mark(lx, ly) {
                continue;
            }
            let (got, want) = (px_at(&shot, x, y), twin(&goo, x, y));
            worst = worst.max((0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap_or(0));
            compared += 1;
        }
    }
    eprintln!("goo: {compared} px against the twin, worst channel {worst}");
    assert!(compared > 50_000, "{compared}");
    assert!(
        worst <= 2,
        "the GPU's goo is the twin's (worst channel {worst})"
    );

    // The bridge: the pair's neck is filled; the gap to the pill is the ground (and the pill's shadow).
    let at = |x: f32, y: f32| {
        px_at(
            &shot,
            ((BOX.0 + x) * SCALE) as u32,
            ((BOX.1 + y) * SCALE) as u32,
        )
    };
    let neck = at(30.0 + 14.0 + 2.5, 40.0);
    assert!(
        neck[0] > 200,
        "the neck between the discs is filled: {neck:?}"
    );
    let gap = at(95.0, 40.0);
    assert!(gap[0] < 40, "the pair and the pill stay apart: {gap:?}");
    // The crisp mark is its own colour exactly.
    assert_eq!(at(134.0, 40.0), hex(MARK));
    // The clipped group stops at its parent's edge.
    let inside = px_at(
        &shot,
        ((CLIP.0 + 20.0) * SCALE) as u32,
        ((CLIP.1 + 20.0) * SCALE) as u32,
    );
    assert!(inside[0] > 200, "{inside:?}");
    let past = px_at(
        &shot,
        ((CLIP.0 + CLIP.2 + 4.0) * SCALE) as u32,
        ((CLIP.1 + 20.0) * SCALE) as u32,
    );
    assert_eq!(past, hex(GROUND), "right of the clip, nothing");
}

#[test]
fn an_empty_group_draws_nothing() {
    let (mut gate, window) = open(true);
    let before = goo::this_thread();
    let shot = gate.capture(window).expect("capture");
    let after = goo::this_thread();
    assert_eq!(after.errors, before.errors, "no painter error");
    let p = px_at(
        &shot,
        ((BOX.0 + 40.0) * SCALE) as u32,
        ((BOX.1 + 40.0) * SCALE) as u32,
    );
    assert_eq!(p, hex(GROUND));
}
