//! Light on one element in a headless window (the native gate's Metal renderer, scale 2):
//!
//! - the glow round a row of lit cells is the CPU twin's sum (`Light::radiance`) added to the ground, pixel for pixel
//!   within a step of 8 bits, and nothing past the light's reach changes;
//! - the cells' crisp cores, painted after the light, keep their exact color;
//! - an ancestor's clip clips the light;
//! - a trail holds where a mark was while the element moves and lets go when it rests.

use gpui::{
    canvas, div, px, rgb, AppContext, Context, IntoElement, ParentElement, Render, Styled, Window,
};
use image::RgbaImage;

use crate::light;
use crate::look::{self, Figure};
use vulpine_gpui_looks::light::{Bloom, Emitter, Light, Trail};

const WINDOW: (f32, f32) = (260.0, 180.0);
const GROUND: u32 = 0x0e110f;
const LIT: u32 = 0xc4ee4c;
/// The cells' box in window px.
const BOX: (f32, f32) = (40.0, 40.0);
const CELL: f32 = 10.0;
const GAP: f32 = 4.0;
const SCALE: f32 = 2.0;
/// The clipping parent of the second row (window px): narrower than the light's reach.
const CLIP: (f32, f32, f32, f32) = (40.0, 110.0, 80.0, 30.0);

fn lit() -> gpui::Rgba {
    rgb(LIT)
}

fn cells(x0: f32, n: usize) -> Vec<Emitter> {
    (0..n)
        .map(|i| Emitter::rect(x0 + i as f32 * (CELL + GAP), 0.0, CELL, CELL, lit()))
        .collect()
}

struct Scene {
    /// The first cell's left edge in the box, px.
    x0: f32,
    time: f64,
    trail: bool,
}

impl Scene {
    fn light(&self) -> Light {
        let light = Light::new(cells(self.x0, 4), Bloom::CELL);
        if self.trail {
            light.trail(Trail::P31, 1, self.time)
        } else {
            light
        }
    }
}

impl Render for Scene {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let first = self.light();
        let x0 = self.x0;
        let row = move |light: Light| {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    light::paint(window, bounds, light.clone());
                    let marks: Vec<Figure> = cells(x0, 4)
                        .iter()
                        .map(|e| {
                            let [x0, y0, x1, y1] = e.extent();
                            Figure::Rect {
                                x: x0,
                                y: y0,
                                w: x1 - x0,
                                h: y1 - y0,
                                color: lit(),
                                radius: 0.0,
                            }
                        })
                        .collect();
                    let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                    look::paint(&marks, origin, window, cx);
                },
            )
        };
        div()
            .size_full()
            .relative()
            .bg(rgb(GROUND))
            .child(
                div()
                    .absolute()
                    .left(px(BOX.0))
                    .top(px(BOX.1))
                    .w(px(4.0 * (CELL + GAP) + 80.0))
                    .h(px(CELL))
                    .child(row(first).size_full()),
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
                            .top(px(10.0))
                            .w(px(4.0 * (CELL + GAP)))
                            .h(px(CELL))
                            .child(row(Light::new(cells(0.0, 4), Bloom::CELL)).size_full()),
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

/// The twin's pixel: the ground plus the light at the device pixel's centre, in 8 bits.
fn twin(light: &Light, x: u32, y: u32) -> [u8; 3] {
    let (lx, ly) = (
        (x as f32 + 0.5) / SCALE - BOX.0,
        (y as f32 + 0.5) / SCALE - BOX.1,
    );
    let r = light.radiance(lx, ly);
    let g = hex(GROUND);
    [0, 1, 2].map(|c| ((g[c] as f32 / 255.0 + r[c]).clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[test]
fn a_rows_light_is_its_twins_sum_under_crisp_cores_clipped_by_its_parent() {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("light", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Scene {
                x0: 0.0,
                time: 0.0,
                trail: false,
            })
        })
        .expect("opens headless");
    let window = handle.into();
    let before = light::snapshot();
    let shot = gate.capture(window).expect("capture");
    let after = light::snapshot();
    assert_eq!(after.errors, before.errors, "no painter error");
    assert!(after.paints >= before.paints + 2, "{before:?} -> {after:?}");

    let light = Light::new(cells(0.0, 4), Bloom::CELL);
    let pad = light.pad();
    // Every device pixel of the first row's padded box that no cell covers: the twin, within a step.
    let (mut compared, mut worst, mut brightest) = (0u32, 0u8, 0u8);
    let x_end = BOX.0 + 4.0 * (CELL + GAP) + pad;
    let y_end = BOX.1 + CELL + pad;
    for y in ((BOX.1 - pad) * SCALE) as u32..(y_end * SCALE) as u32 {
        for x in ((BOX.0 - pad) * SCALE) as u32..(x_end * SCALE) as u32 {
            let (lx, ly) = (x as f32 / SCALE - BOX.0, y as f32 / SCALE - BOX.1);
            let on_cell = (0..4).any(|i| {
                let cx = i as f32 * (CELL + GAP);
                lx >= cx - 0.5 && lx < cx + CELL + 0.5 && (-0.5..CELL + 0.5).contains(&ly)
            });
            if on_cell {
                continue;
            }
            let (got, want) = (px_at(&shot, x, y), twin(&light, x, y));
            worst = worst.max((0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap_or(0));
            brightest = brightest.max(got[1].saturating_sub(hex(GROUND)[1]));
            compared += 1;
        }
    }
    eprintln!("light: {compared} px against the twin, worst channel {worst}, brightest +{brightest} green");
    assert!(compared > 5_000, "{compared}");
    assert!(
        worst <= 2,
        "the GPU's sum is the twin's (worst channel {worst})"
    );
    assert!(brightest >= 40, "the gaps glow (+{brightest})");

    // The cores are the cells' own color, exactly: the light is under them.
    for i in 0..4 {
        let cx = BOX.0 + i as f32 * (CELL + GAP) + CELL / 2.0;
        let core = px_at(
            &shot,
            (cx * SCALE) as u32,
            ((BOX.1 + CELL / 2.0) * SCALE) as u32,
        );
        assert_eq!(core, hex(LIT), "cell {i}'s core");
    }
    // Past the reach, the ground.
    let far = px_at(
        &shot,
        ((x_end + 4.0) * SCALE) as u32,
        ((BOX.1 + 2.0) * SCALE) as u32,
    );
    assert_eq!(far, hex(GROUND));
    // The clipped row: its light stops at its parent's edge (inside it the cells glow).
    let inside = px_at(
        &shot,
        ((CLIP.0 + CELL + GAP / 2.0) * SCALE) as u32,
        ((CLIP.1 + 10.0 + CELL / 2.0) * SCALE) as u32,
    );
    assert!(inside[1] > hex(GROUND)[1] + 20, "{inside:?}");
    let above = px_at(
        &shot,
        ((CLIP.0 + CELL / 2.0) * SCALE) as u32,
        ((CLIP.1 - 1.0) * SCALE) as u32,
    );
    assert_eq!(above, hex(GROUND), "above the clip, nothing");
    let past = px_at(
        &shot,
        ((CLIP.0 + CLIP.2 + 2.0) * SCALE) as u32,
        ((CLIP.1 + 10.0 + CELL / 2.0) * SCALE) as u32,
    );
    assert_eq!(past, hex(GROUND), "right of the clip, nothing");
}

#[test]
fn a_trail_holds_where_a_mark_was_and_lets_go_at_rest() {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("light trail", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Scene {
                x0: 0.0,
                time: 10.0,
                trail: true,
            })
        })
        .expect("opens headless");
    let window = handle.into();
    gate.capture(window).expect("frame at the first place");
    let set = |gate: &mut vulpine_gpui_gate::gate::Headless, x0: f32, time: f64, trail: bool| {
        gate.app()
            .update(|cx| {
                handle.update(cx, |scene, _, cx| {
                    scene.x0 = x0;
                    scene.time = time;
                    scene.trail = trail;
                    cx.notify();
                })
            })
            .expect("updates");
        gate.draw(window).expect("draws");
    };
    // One frame later the row has moved 60 px right: where its first cell was, the trail holds its light.
    let passes = light::snapshot().trail_passes;
    set(&mut gate, 60.0, 10.0 + 1.0 / 60.0, true);
    let moving = gate.capture(window).expect("frame after the move");
    assert!(light::snapshot().trail_passes > passes, "a trail pass ran");
    let old = (
        ((BOX.0 + CELL / 2.0) * SCALE) as u32,
        ((BOX.1 + CELL / 2.0) * SCALE) as u32,
    );
    let held = px_at(&moving, old.0, old.1);
    let without = Light::new(cells(60.0, 4), Bloom::CELL);
    let glow_only = twin(&without, old.0, old.1);
    eprintln!("light trail: old place {held:?}, the moved row's glow alone {glow_only:?}");
    assert!(
        held[1] > glow_only[1] + 60,
        "the old place still glows: {held:?} vs {glow_only:?}"
    );
    // At rest (no trail) the old place shows only the moved row's glow: nothing is held.
    set(&mut gate, 60.0, 10.0 + 2.0 / 60.0, false);
    let rest = gate.capture(window).expect("frame at rest");
    let now = px_at(&rest, old.0, old.1);
    assert!(
        now[1].abs_diff(glow_only[1]) <= 2,
        "{now:?} vs {glow_only:?}"
    );
}
