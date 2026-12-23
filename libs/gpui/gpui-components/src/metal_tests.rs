//! Liquid metal in a headless window (the native gate's Metal renderer, scale 2):
//!
//! - a pill's rim at a fixed time, a fixed dent and a fixed glow is its CPU twin's (`Ring::pixel` over the ground),
//!   pixel for pixel within 2 levels of 8 bits, and nothing past its padded box changes;
//! - at rest a metal pill asks for no frame; the pointer within reach makes it ask, and once the pointer stops it
//!   asks for none again after the hold; under Reduce Motion the pointer makes it ask for nothing;
//! - its content changing in place settles for a moment, then rests.

use gpui::{
    div, point, px, rgb, AppContext, Context, IntoElement, Modifiers, MouseMoveEvent,
    ParentElement, PlatformInput, Render, Styled, Window,
};
use image::RgbaImage;

use crate::metal;
use vulpine_gpui_looks::metal::{dent, hotspot, Alloy, Ground, MetalLook, Ring};

const WINDOW: (f32, f32) = (240.0, 120.0);
const GROUND: u32 = 0x15181d;
/// The pill's box in window px.
const BOX: (f32, f32, f32, f32) = (60.0, 40.0, 96.0, 24.0);
const SCALE: f32 = 2.0;

fn look() -> MetalLook {
    MetalLook::preset(Alloy::Chromatic, Ground::Dark)
}

/// The fixed frame the twin test draws: 3.7 s in, a dent from a pointer on the top edge, a glow at the left end.
fn fixed() -> Ring {
    let size = [BOX.2, BOX.3];
    let field = dent::Field {
        center: [BOX.2 * 0.4, 0.0],
        push: [0.0, 2.5],
        liquid: 0.12,
        s2b: 2.0 * 6.0 * 6.0,
        s2l: 2.0 * 4.5 * 4.5,
        reach: 8.0,
    };
    let glow = hotspot::Glow {
        point: [4.0, BOX.3 * 0.5],
        opacity: 0.7,
        tint: [0.8, 0.9, 1.0],
    };
    Ring::new(size, BOX.3 / 2.0, 2.0, look())
        .at(3.7)
        .dented(Some(field))
        .glowing(Some(glow))
}

struct Fixed;

impl Render for Fixed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().bg(rgb(GROUND)).child(
            div()
                .absolute()
                .left(px(BOX.0))
                .top(px(BOX.1))
                .w(px(BOX.2))
                .h(px(BOX.3))
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        |bounds, (), window, _| metal::paint(window, bounds, fixed()),
                    )
                    .size_full(),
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

/// The twin's pixel: the ring's premultiplied colour over the ground, in 8 bits.
fn twin(ring: &Ring, x: u32, y: u32) -> [u8; 3] {
    let p = [
        (x as f32 + 0.5) / SCALE - BOX.0,
        (y as f32 + 0.5) / SCALE - BOX.1,
    ];
    let m = ring.pixel(p, SCALE);
    let g = hex(GROUND);
    [0, 1, 2].map(|c| {
        ((m[c] + g[c] as f32 / 255.0 * (1.0 - m[3])).clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

#[test]
fn a_pills_metal_rim_is_its_twin_within_two_levels() {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("metal", WINDOW.0, WINDOW.1, |_, cx| cx.new(|_| Fixed))
        .expect("opens headless");
    let window = handle.into();
    let before = metal::snapshot();
    let shot = gate.capture(window).expect("capture");
    let after = metal::snapshot();
    assert_eq!(after.errors, before.errors, "no painter error");
    assert!(after.paints > before.paints, "{before:?} -> {after:?}");

    let ring = fixed();
    let pad = ring.pad();
    let (mut compared, mut worst, mut lit) = (0u32, 0u8, 0u32);
    let (x0, y0) = (
        ((BOX.0 - pad) * SCALE) as u32,
        ((BOX.1 - pad) * SCALE) as u32,
    );
    let (x1, y1) = (
        ((BOX.0 + BOX.2 + pad) * SCALE) as u32,
        ((BOX.1 + BOX.3 + pad) * SCALE) as u32,
    );
    let mut at = (0, 0);
    for y in y0..y1 {
        for x in x0..x1 {
            let (got, want) = (px_at(&shot, x, y), twin(&ring, x, y));
            let d = (0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap_or(0);
            if d > worst {
                worst = d;
                at = (x, y);
            }
            if want != hex(GROUND) {
                lit += 1;
            }
            compared += 1;
        }
    }
    eprintln!("metal: {compared} px against the twin ({lit} lit), worst channel {worst} at {at:?}");
    assert!(lit > 800, "the rim and the glow light the box ({lit})");
    assert!(
        worst <= 2,
        "the GPU's metal is the twin's (worst channel {worst} at {at:?})"
    );
    // Past the padded box, the ground.
    assert_eq!(px_at(&shot, x1 + 4, y1 + 4), hex(GROUND));
    // The rim's inside is the ground (the metal is a rim, not a fill).
    let mid = px_at(
        &shot,
        ((BOX.0 + BOX.2 * 0.75) * SCALE) as u32,
        ((BOX.1 + BOX.3 * 0.5) * SCALE) as u32,
    );
    assert_eq!(mid, hex(GROUND), "the rim leaves the pill's inside alone");
}

/// A pill with a metal rim whose words can change.
struct Pill {
    words: &'static str,
}

impl Render for Pill {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let key = self.words.len() as u64;
        div().size_full().relative().bg(rgb(GROUND)).child(
            div()
                .absolute()
                .left(px(BOX.0))
                .top(px(BOX.1))
                .w(px(BOX.2))
                .h(px(BOX.3))
                .relative()
                .child(self.words)
                .child(
                    metal::rim(look(), BOX.3 / 2.0, metal::PILL_RIM, key)
                        .absolute()
                        .inset_0(),
                ),
        )
    }
}

fn asked(gate: &mut vulpine_gpui_gate::gate::Headless, window: gpui::AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn mouse(
    gate: &mut vulpine_gpui_gate::gate::Headless,
    window: gpui::AnyWindowHandle,
    x: f32,
    y: f32,
) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(x), px(y)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })
        .expect("the window");
}

/// Draws `n` frames 1/60 s apart from `*t`, returning the frames asked over them.
fn run(
    gate: &mut vulpine_gpui_gate::gate::Headless,
    window: gpui::AnyWindowHandle,
    t: &mut f64,
    n: usize,
) -> usize {
    let mut total = 0;
    for _ in 0..n {
        *t += 1.0 / 60.0;
        metal::set_clock(Some(*t));
        gate.draw(window).expect("draws");
        total += asked(gate, window);
    }
    total
}

#[test]
fn a_fine_rim_does_not_split_into_primary_colours() {
    for ground in [Ground::Light, Ground::Dark] {
        for alloy in Alloy::ALL {
            let full = MetalLook::preset(alloy, ground);
            assert_eq!(metal::rim_finish(full, 44.), full);
            let fine = metal::rim_finish(full, 20.);
            if alloy != Alloy::Mercury {
                assert!(fine.shift_blue <= 0.2 && fine.shift_red <= 0.2);
                assert!(fine.softness > full.softness && fine.opacity < full.opacity);
            }
        }
    }
}

#[test]
fn a_parked_rim_relights_when_the_alloy_changes_and_text_never_hunts() {
    let mut gate = crate::test_gate::headless();
    let window = gate
        .open("alloy", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Pill { words: "up" })
        })
        .unwrap();
    let id = gpui::AnyWindowHandle::from(window).window_id();
    let bounds = gpui::Bounds::new(point(px(8.), px(8.)), gpui::size(px(96.), px(24.)));
    metal::set_clock(Some(10.));
    let parked = |look| metal::step(id, bounds, 12., 1.5, look, 0, None, true);
    let gold = MetalLook::preset(Alloy::Gold, Ground::Dark);
    let first = parked(look());
    let second = parked(gold);
    assert!(!second.animating);
    assert_ne!(
        first.ring.glow.unwrap().tint,
        second.ring.glow.unwrap().tint
    );
    assert_eq!(second.ring.glow, parked(gold).ring.glow);
    let text = Ring::new([96., 24.], 0., 0., gold).mode(metal::Coverage::Text);
    let moving = metal::advance(id, bounds, text, Some(1), Some([20., 12.]), false);
    assert!(moving.animating && moving.pointer.is_some());
    assert!(moving.ring.glow.is_none() && moving.ring.dent.is_none());
    metal::set_clock(None);
}

#[test]
fn a_metal_pill_rests_at_zero_frames_wakes_under_the_pointer_and_settles() {
    let mut gate = crate::test_gate::headless();
    let mut t = 100.0;
    metal::set_clock(Some(t));
    metal::set_reduced(false);
    let handle = gate
        .open("metal-rest", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Pill { words: "up" })
        })
        .expect("opens headless");
    let window = handle.into();
    mouse(&mut gate, window, 2.0, WINDOW.1 - 2.0);
    run(&mut gate, window, &mut t, 2);
    assert_eq!(
        run(&mut gate, window, &mut t, 3),
        0,
        "at rest: no frame asked"
    );

    // The pointer over the pill's top edge: the metal flows and the rim dents.
    mouse(&mut gate, window, BOX.0 + 30.0, BOX.1 + 3.0);
    let woke = run(&mut gate, window, &mut t, 10);
    assert!(
        woke >= 9,
        "the pointer within reach asks for frames ({woke})"
    );

    // A pointer held still: after the hold the pill rests again, the dent where it was.
    let held = run(
        &mut gate,
        window,
        &mut t,
        (metal::HOLD * 60.0) as usize + 30,
    );
    assert!(held > 0);
    assert_eq!(
        run(&mut gate, window, &mut t, 3),
        0,
        "a still pointer stops the flow after the hold"
    );

    // The pointer leaves: the dent springs back, then nothing.
    mouse(&mut gate, window, 2.0, WINDOW.1 - 2.0);
    run(&mut gate, window, &mut t, 180);
    assert_eq!(
        run(&mut gate, window, &mut t, 3),
        0,
        "back at rest once the pointer left"
    );
    metal::set_clock(None);
}

#[test]
fn reduce_motion_holds_the_metal_still_under_the_pointer() {
    let mut gate = crate::test_gate::headless();
    let mut t = 200.0;
    metal::set_clock(Some(t));
    metal::set_reduced(true);
    let handle = gate
        .open("metal-reduced", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Pill { words: "up" })
        })
        .expect("opens headless");
    let window = handle.into();
    run(&mut gate, window, &mut t, 2);
    let still = gate.capture(window).expect("capture");
    mouse(&mut gate, window, BOX.0 + 30.0, BOX.1 + 3.0);
    assert_eq!(
        run(&mut gate, window, &mut t, 10),
        0,
        "Reduce Motion: the pointer asks for nothing"
    );
    let after = gate.capture(window).expect("capture");
    assert!(
        still == after,
        "Reduce Motion: a still metal under the pointer"
    );
    let before = metal::snapshot();
    gate.capture(window).expect("capture");
    assert!(
        metal::snapshot().paints > before.paints,
        "the still metal is still drawn"
    );
    metal::set_reduced(false);
    metal::set_clock(None);
}

#[test]
fn a_change_in_place_settles_then_rests() {
    let mut gate = crate::test_gate::headless();
    let mut t = 300.0;
    metal::set_clock(Some(t));
    metal::set_reduced(false);
    let handle = gate
        .open("metal-settle", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Pill { words: "up" })
        })
        .expect("opens headless");
    let window = handle.into();
    mouse(&mut gate, window, 2.0, WINDOW.1 - 2.0);
    run(&mut gate, window, &mut t, 3);
    assert_eq!(run(&mut gate, window, &mut t, 3), 0);
    let view = handle;
    gate.app()
        .update(|cx| {
            view.update(cx, |pill, _, cx| {
                pill.words = "degraded";
                cx.notify();
            })
        })
        .expect("the view");
    let settling = run(&mut gate, window, &mut t, 30);
    assert!(
        settling >= 29,
        "a change in place flows for a moment ({settling})"
    );
    run(&mut gate, window, &mut t, (metal::SETTLE * 60.0) as usize);
    assert_eq!(run(&mut gate, window, &mut t, 3), 0, "then rests");
    metal::set_clock(None);
}

/// A status pill that wears whatever the window publishes.
struct StatusPill;

impl Render for StatusPill {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().bg(rgb(GROUND)).child(
            div()
                .absolute()
                .left(px(BOX.0))
                .top(px(BOX.1))
                .child(crate::status::pill("degraded", crate::theme::Tone::Warn)),
        )
    }
}

#[test]
fn a_status_pill_wears_metal_only_while_the_window_publishes_it() {
    let mut gate = crate::test_gate::headless();
    metal::set_clock(Some(400.0));
    metal::set_pills(None);
    let handle = gate
        .open("metal-status", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| StatusPill)
        })
        .expect("opens headless");
    let window = handle.into();
    let plain = gate.capture(window).expect("capture");
    metal::set_pills(Some(look()));
    gate.app()
        .update(|cx| handle.update(cx, |_, _, cx| cx.notify()))
        .expect("the view");
    let worn = gate.capture(window).expect("capture");
    let changed = plain
        .pixels()
        .zip(worn.pixels())
        .filter(|(a, b)| a.0.iter().zip(b.0.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count();
    assert!(
        changed > 200,
        "the pill's rim is metal ({changed} px changed)"
    );
    // A quiet (property) pill keeps its line edge.
    assert!(!crate::status::quiet(crate::theme::Tone::Warn));
    metal::set_pills(None);
    gate.app()
        .update(|cx| handle.update(cx, |_, _, cx| cx.notify()))
        .expect("the view");
    let back = gate.capture(window).expect("capture");
    assert!(back == plain, "off: the pill as it was");
    metal::set_clock(None);
}

/// One ring drawn alone at BOX on the ground, for the twin.
struct One(Ring);

impl Render for One {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let ring = self.0;
        div().size_full().relative().bg(rgb(GROUND)).child(
            div()
                .absolute()
                .left(px(BOX.0))
                .top(px(BOX.1))
                .w(px(BOX.2))
                .h(px(BOX.3))
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| metal::paint(window, bounds, ring),
                    )
                    .size_full(),
                ),
        )
    }
}

/// The worst channel between the GPU's drawing of `ring` and its twin over its padded box.
fn worst_against_twin(name: &str, ring: Ring) -> (u8, u32) {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open(name, WINDOW.0, WINDOW.1, move |_, cx| cx.new(|_| One(ring)))
        .expect("opens headless");
    let shot = gate.capture(handle.into()).expect("capture");
    let pad = ring.pad();
    let (mut worst, mut lit) = (0u8, 0u32);
    for y in ((BOX.1 - pad) * SCALE) as u32..((BOX.1 + BOX.3 + pad) * SCALE) as u32 {
        for x in ((BOX.0 - pad) * SCALE) as u32..((BOX.0 + BOX.2 + pad) * SCALE) as u32 {
            let (got, want) = (px_at(&shot, x, y), twin(&ring, x, y));
            worst = worst.max((0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap_or(0));
            if want != hex(GROUND) {
                lit += 1;
            }
        }
    }
    eprintln!("metal {name}: worst channel {worst}, {lit} lit");
    (worst, lit)
}

#[test]
fn mercury_a_badge_and_a_lit_shaded_rim_are_their_twins_within_two_levels() {
    let size = [BOX.2, BOX.3];
    let mercury = Ring::new(
        size,
        BOX.3 / 2.0,
        2.5,
        MetalLook::preset(Alloy::Mercury, Ground::Dark),
    )
    .at(2.3);
    let badge = Ring::new(size, BOX.3 / 2.0, 0.0, look())
        .mode(vulpine_gpui_looks::metal::Coverage::Badge)
        .at(1.1);
    let shaded = fixed()
        .inner(0.8)
        .lit(Some(vulpine_gpui_looks::metal::Light {
            at: [30.0, 2.0],
            sigma: 10.0,
            amount: 0.8,
        }));
    for (name, ring, min_lit) in [
        ("mercury", mercury, 600),
        ("badge", badge, 3000),
        ("shaded", shaded, 800),
    ] {
        let (worst, lit) = worst_against_twin(name, ring);
        assert!(lit > min_lit, "{name} lights its box ({lit})");
        assert!(
            worst <= 2,
            "{name}: the GPU is the twin (worst channel {worst})"
        );
    }
}

/// After the hold a still pointer has stopped the flow; moving it again within reach wakes the window (the listener
/// refreshes it) and the metal flows again, while moving over a flowing pill wakes nothing.
#[test]
fn after_the_hold_a_move_within_reach_wakes_the_window_and_the_flow_starts_again() {
    let mut gate = crate::test_gate::headless();
    let mut t = 500.0;
    metal::set_clock(Some(t));
    metal::set_reduced(false);
    let handle = gate
        .open("metal-wake", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Pill { words: "up" })
        })
        .expect("opens headless");
    let window = handle.into();
    mouse(&mut gate, window, BOX.0 + 30.0, BOX.1 + 3.0);
    run(
        &mut gate,
        window,
        &mut t,
        (metal::HOLD * 60.0) as usize + 30,
    );
    assert_eq!(
        run(&mut gate, window, &mut t, 3),
        0,
        "the hold is over: at rest"
    );
    let before = metal::snapshot().wakes;
    mouse(&mut gate, window, BOX.0 + 36.0, BOX.1 + 4.0);
    assert!(
        metal::snapshot().wakes > before,
        "a move within reach of a resting pill wakes the window"
    );
    assert!(
        run(&mut gate, window, &mut t, 5) >= 4,
        "and the metal flows again"
    );
    metal::set_clock(None);
}
