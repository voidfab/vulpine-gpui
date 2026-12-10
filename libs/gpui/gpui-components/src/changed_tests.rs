//! The just-changed glow's timing and look, and the timed rows' names, without a window: the properties the Admin's
//! Home, Room speakers, Dictation, Glyph, Speech text and Reads pages draw by; the wrapper on any element and the lit
//! timed line.

use super::*;

#[test]
fn a_new_event_glows_from_the_poll_that_brought_it_then_fades() {
    let mut memory = GlowMemory::default();
    // The first look at an old event: no glow, so opening the window does not light everything.
    assert_eq!(memory.observe("camera-1", Some(1_000), 60_000), 0);
    // The first look at an event 2 s old: what is left of the glow.
    assert_eq!(memory.observe("camera-2", Some(58_000), 60_000), 75);
    // A newer event read 20 s after it happened glows in full from now.
    assert_eq!(memory.observe("camera-1", Some(40_000), 62_000), 100);
    assert_eq!(memory.observe("camera-1", Some(40_000), 64_000), 75);
    assert_eq!(memory.observe("camera-1", Some(40_000), 68_000), 25);
    assert_eq!(memory.observe("camera-1", Some(40_000), 70_000), 0);
    // No event, no glow; another subject's memory is its own.
    assert_eq!(memory.observe("camera-3", None, 70_000), 0);
    assert_eq!(memory.observe("camera-2", Some(58_000), 62_000), 50);
    // An older event than the window knows does not light it again.
    assert_eq!(memory.observe("camera-1", Some(30_000), 70_000), 0);
}

/// The hold and the curve: eight seconds, full at the start, falling in a line, never 0 before its end.
#[test]
fn the_glow_lasts_eight_seconds_and_falls_in_a_line() {
    assert_eq!(GLOW_MS, 8_000);
    assert_eq!(strength(0), 100);
    assert_eq!(strength(80), 99);
    assert_eq!(strength(2_000), 75);
    assert_eq!(strength(4_000), 50);
    assert_eq!(strength(6_000), 25);
    assert_eq!(strength(GLOW_MS - 1), 1);
    assert_eq!(strength(GLOW_MS), 0);
    assert_eq!(strength(u64::MAX), 0);
    let fade: Vec<u8> = (0..GLOW_MS).step_by(50).map(strength).collect();
    assert!(fade.windows(2).all(|w| w[0] >= w[1]), "it never brightens");
    assert!(fade.iter().all(|s| *s >= 1), "lit until its end");
}

/// The look: the house fox (#ff7a3d) around the box, never inside it, its opacity, blur and spread falling with the
/// glow (at 100: 0.85, 14 px, 3 px; at 50: 0.425, 9 px, 2 px), under every token file.
#[test]
fn the_shadow_is_the_house_fox_falling_with_the_glow() {
    assert_eq!(FOX, 0xff7a3d);
    let fox = gpui::rgb(FOX);
    for (s, alpha, blur, spread) in [
        (100, 0.85, 14.0, 3.0),
        (50, 0.425, 9.0, 2.0),
        (10, 0.085, 5.0, 1.2),
    ] {
        let shadow = shadow(s);
        let color = gpui::Rgba::from(shadow.color);
        assert!(
            (color.r - fox.r).abs() < 1e-3
                && (color.g - fox.g).abs() < 1e-3
                && (color.b - fox.b).abs() < 1e-3
        );
        assert!((color.a - alpha).abs() < 1e-3, "{s}: alpha {}", color.a);
        assert_eq!(shadow.blur_radius, gpui::px(blur), "{s}: blur");
        assert!(
            (f32::from(shadow.spread_radius) - spread).abs() < 1e-4,
            "{s}: spread"
        );
        assert_eq!(shadow.offset, gpui::point(gpui::px(0.0), gpui::px(0.0)));
        assert!(!shadow.inset, "around the box, never inside it");
    }
    assert_eq!(
        shadow(200).blur_radius,
        shadow(100).blur_radius,
        "past full is full"
    );
}

/// The still lights on the poll that brings a newer record and fades over the glow's length on the motion clock; a
/// first look at an old record lights nothing, at a fresh one what is left of the glow; a change met hours late lights
/// nothing (the Admin's Glyph page).
#[test]
fn the_clocked_glow_lights_on_a_change_then_fades_on_the_motion_clock() {
    let mut lit = ClockedGlow::default();
    let poll = 1_000_000;
    assert_eq!(
        lit.observe(Some(poll - 60_000), poll, 10.0),
        0,
        "an old change"
    );
    assert_eq!(lit.observe(Some(poll - 60_000), poll + 4_000, 14.0), 0);
    assert_eq!(
        lit.observe(Some(poll + 3_000), poll + 4_000, 14.0),
        100,
        "a newer change"
    );
    assert_eq!(lit.observe(Some(poll + 3_000), poll + 4_000, 16.0), 75);
    assert_eq!(lit.observe(Some(poll + 3_000), poll + 8_000, 18.0), 50);
    assert_eq!(
        lit.observe(Some(poll + 3_000), poll + 12_000, 22.0),
        0,
        "faded"
    );
    let mut fresh = ClockedGlow::default();
    assert_eq!(
        fresh.observe(Some(poll - 2_000), poll, 5.0),
        75,
        "what is left"
    );
    assert_eq!(ClockedGlow::default().observe(None, poll, 5.0), 0);
    assert_eq!(
        lit.observe(Some(poll + 20_000), poll + 3_600_000, 40.0),
        0,
        "met an hour late"
    );
    // A newer change younger than the glow lights in full from the poll that brings it, even after a late one.
    assert_eq!(
        lit.observe(Some(poll + 3_598_000), poll + 3_600_000, 41.0),
        100,
        "a change 2 s old, seen now"
    );
}

#[test]
fn a_row_is_named_by_its_parts_that_have_words() {
    let parts: Parts = vec![
        ("Room A".to_string(), Tone::Strong),
        (String::new(), Tone::Muted),
        ("played".to_string(), Tone::Plain),
    ];
    assert_eq!(said(&parts), "Room A \u{b7} played");
    assert_eq!(said(&[]), "");
}

/// The wrapper sets the kit's shadow at the strength asked, and nothing at 0 (the element as it was).
#[test]
fn glowing_sets_the_shadow_only_while_lit() {
    use gpui::div;
    assert_eq!(glowing(div(), 0).style().box_shadow, None, "dark at 0");
    assert_eq!(
        glowing(div(), 60).style().box_shadow,
        Some(vec![shadow(60)]),
        "the house glow at its strength"
    );
    assert_eq!(
        glowing(div().rounded(gpui::px(3.0)), 100)
            .style()
            .corner_radii,
        div().rounded(gpui::px(3.0)).style().corner_radii,
        "the element keeps its own corners"
    );
}

/// A lit line says its words in the order given, the reading last, an element and an empty word adding none.
#[test]
fn a_lit_line_says_its_words_in_order() {
    let line = LitRow::new()
        .child(gpui::div())
        .words("Ran out of time", Tone::Plain)
        .words("", Tone::Muted)
        .age("2m ago")
        .reading("timeout")
        .lit(250);
    assert_eq!(line.says(), "Ran out of time \u{b7} 2m ago \u{b7} timeout");
    assert_eq!(line.glow, 100, "past full is full");
    assert_eq!(LitRow::default().says(), "");
    assert_eq!(LitRow::default().gap, theme::space::M);
}

/// The glow is a fox shadow around the line's age: lit at 100 the line shows fox pixels, at 0 none, and its words sit
/// on the same pixels either way (the age's box is there at any strength).
#[cfg(target_os = "macos")]
#[test]
fn a_lit_line_glows_on_its_age_and_never_moves() {
    use gpui::{div, AppContext, Context, Render, Window};

    struct Line(u8);
    impl Render for Line {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .bg(rgb(theme::role::GROUND))
                .p(px(16.0))
                .child(
                    LitRow::new()
                        .age("just now")
                        .words("Room A", Tone::Soft)
                        .words("played to the end", Tone::Ok)
                        .reading("speak_ok")
                        .lit(self.0),
                )
        }
    }
    let mut gate = crate::test_gate::headless();
    let mut shots = Vec::new();
    for strength in [0u8, 100] {
        let handle = gate
            .open("lit-line", 420.0, 80.0, move |_, cx| {
                cx.new(|_| Line(strength))
            })
            .expect("opens headless");
        shots.push(gate.capture(handle.into()).expect("capture"));
    }
    let fox = |shot: &image::RgbaImage| {
        shot.pixels()
            .filter(|p| {
                let [r, g, b, _] = p.0.map(u16::from);
                r > 120 && r > g + 40 && g > b + 10
            })
            .count()
    };
    assert_eq!(shots[0].dimensions(), shots[1].dimensions());
    assert_eq!(fox(&shots[0]), 0, "a line at 0 does not glow");
    assert!(
        fox(&shots[1]) > 100,
        "a line at 100 glows fox: {}",
        fox(&shots[1])
    );
    // the words right of the age (which no glow reaches) are drawn on the same pixels either way: nothing moved
    let words = |shot: &image::RgbaImage| {
        let (w, h) = shot.dimensions();
        (0..h)
            .flat_map(|y| (w / 2..w).map(move |x| (x, y)))
            .filter(|&(x, y)| shot.get_pixel(x, y).0[..3].iter().any(|&c| c > 90))
            .collect::<Vec<(u32, u32)>>()
    };
    assert!(!words(&shots[0]).is_empty(), "the words are drawn");
    assert_eq!(words(&shots[0]), words(&shots[1]), "the line did not move");
}

/// GPUI paints a shadow under the whole box, so an element with no ground of its own lit by [`glowing`] is flooded fox
/// inside (the Admin's Home camera "loading…" box); [`glowing_on`] fills it with the ground it sits on while it glows,
/// so the glow shows only around it, and at 0 leaves it as it was.
#[cfg(target_os = "macos")]
#[test]
fn glowing_on_keeps_an_unfilled_box_its_ground() {
    use gpui::{div, AppContext, Context, Render, Window};

    struct Unfilled(bool, u8, f32);
    impl Render for Unfilled {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let ground = rgb(theme::role::GROUND);
            let unfilled = div()
                .w(px(120.0))
                .h(px(60.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(rgb(theme::role::LINE));
            let unfilled = if self.0 {
                glowing_on(
                    unfilled,
                    self.1,
                    Rgba {
                        a: self.2,
                        ..ground
                    },
                )
            } else {
                glowing(unfilled, self.1)
            };
            div().size_full().bg(ground).p(px(30.0)).child(unfilled)
        }
    }
    let mut gate = crate::test_gate::headless();
    let mut shot = |on: bool, strength: u8, alpha: f32| {
        let handle = gate
            .open("unfilled", 180.0, 120.0, move |_, cx| {
                cx.new(|_| Unfilled(on, strength, alpha))
            })
            .expect("opens headless");
        gate.capture(handle.into()).expect("capture")
    };
    let (plain, on, dark) = (
        shot(false, 100, 1.0),
        shot(true, 100, 1.0),
        shot(true, 0, 1.0),
    );
    // a see-through ground would let the shadow under the box show through it: glowing_on fills with it opaque
    let thin = shot(true, 100, 0.2);
    let fox = |p: &image::Rgba<u8>| {
        let [r, g, b, _] = p.0.map(u16::from);
        r > 120 && r > g + 40 && g > b + 10
    };
    let scale = plain.width() / 180;
    let centre = |shot: &image::RgbaImage| *shot.get_pixel(90 * scale, 60 * scale);
    let ground = |shot: &image::RgbaImage| *shot.get_pixel(2, 2);
    assert!(
        fox(&centre(&plain)),
        "glowing floods an unfilled box: {:?}",
        centre(&plain)
    );
    assert_eq!(
        centre(&on),
        ground(&on),
        "glowing_on keeps its inside the ground"
    );
    assert_eq!(
        centre(&thin),
        ground(&thin),
        "glowing_on fills with its ground opaque, even one given see-through"
    );
    assert!(
        on.pixels().filter(|p| fox(p)).count() > 100,
        "and glows around it"
    );
    assert_eq!(dark.pixels().filter(|p| fox(p)).count(), 0, "at 0 no glow");
    assert_eq!(centre(&dark), ground(&dark), "and no fill of its own");
}
