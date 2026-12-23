//! The kv grid's rows and their options: what each option makes of a value, what a row says, a page's words drawn as
//! their row, and the glow that never moves its row.

use super::*;
use crate::a11y::read_back;

#[test]
fn the_grid_is_a_named_list() {
    let node = read_back(kv(
        "kv",
        "Home",
        KEY_WIDTH,
        [
            KvRow::text("Room", "Room A").led(Tone::Ok),
            KvRow::text("Presence", "someone home"),
        ],
    ))
    .expect("a node");
    assert_eq!((node.role(), node.label()), (Role::List, Some("Home")));
}

#[test]
fn a_row_with_no_option_draws_its_value_as_given() {
    let plan = KvRow::text("Room", "Room A").led(Tone::Ok).plan();
    assert_eq!(
        plan,
        Plan {
            styled: false,
            mono: false,
            ink: None,
            lines: 0,
            glow_box: false,
            glow: 0
        }
    );
}

#[test]
fn a_mono_value_is_small_and_soft_unless_inked() {
    let soft = KvRow::text("App", "com.example.mail").mono().plan();
    assert_eq!(
        (soft.styled, soft.mono, soft.ink),
        (true, true, Some(Tone::Soft))
    );
    let plain = KvRow::text("Path", "~/.config/x.toml")
        .mono()
        .ink(Tone::Plain)
        .plan();
    assert_eq!(plain.ink, Some(Tone::Plain));
    let warn = KvRow::text("Mic", "Off").ink(Tone::Warn).plan();
    assert_eq!(
        (warn.styled, warn.mono, warn.ink),
        (true, false, Some(Tone::Warn))
    );
}

#[test]
fn lines_under_the_value_stack_and_are_said_after_it() {
    let row = KvRow::text("Room A", "Last spoke 2m ago")
        .under(KvLine::new("Playing the radio", Tone::Muted))
        .under(KvLine::mono("airplay", Tone::Muted));
    assert_eq!(
        row.says.as_ref(),
        "Last spoke 2m ago \u{b7} Playing the radio \u{b7} airplay"
    );
    assert_eq!(
        row.under,
        [
            KvLine {
                words: "Playing the radio".into(),
                tone: Tone::Muted,
                mono: false
            },
            KvLine {
                words: "airplay".into(),
                tone: Tone::Muted,
                mono: true
            },
        ]
    );
    let plan = row.plan();
    assert_eq!((plan.lines, plan.glow_box), (2, false));
}

#[test]
fn a_row_says_the_callers_words_whatever_lines_it_draws() {
    let line = || KvLine::mono("bridge up", Tone::Muted);
    for row in [
        KvRow::text("Link", "Connected")
            .says("Connected: bridge up")
            .under(line()),
        KvRow::text("Link", "Connected")
            .under(line())
            .says("Connected: bridge up"),
    ] {
        assert_eq!(
            (row.says.as_ref(), row.under.len()),
            ("Connected: bridge up", 1)
        );
    }
}

#[test]
fn the_small_grid_sets_its_rows_small_and_lets_a_long_key_wrap() {
    assert_eq!((SMALL.size, SMALL.keys_wrap), (theme::SIZE_SMALL, true));
    assert_eq!((BODY.size, BODY.keys_wrap), (theme::SIZE_BODY, false));
    let node = read_back(kv_small(
        "kv",
        "Facts",
        120.0,
        [KvRow::text(
            "A label as long as a report lets one be, all of it",
            "kept",
        )],
    ))
    .expect("a node");
    assert_eq!((node.role(), node.label()), (Role::List, Some("Facts")));
}

#[test]
fn a_row_that_can_glow_keeps_its_box_at_any_strength() {
    for (strength, glow) in [(0, 0), (40, 40), (100, 100), (250, 100)] {
        let plan = KvRow::text("Room A", "just now").lit(strength).plan();
        assert_eq!((plan.styled, plan.glow_box, plan.glow), (true, true, glow));
    }
}

#[test]
fn a_pages_words_draw_as_their_row_whatever_face_draws_them() {
    let words = [
        KvWords::new("Body", "Capsule"),
        KvWords::new("App", "com.example.mail").mono(),
        KvWords::new("Theme", "Could not be read").led(Tone::Warn),
    ];
    let drawn: Vec<KvRow> = words.iter().map(KvRow::from).collect();
    let said: Vec<(&str, &str, Option<Tone>, bool)> = drawn
        .iter()
        .map(|r| (r.key.as_ref(), r.says.as_ref(), r.led, r.mono))
        .collect();
    assert_eq!(
        said,
        [
            ("Body", "Capsule", None, false),
            ("App", "com.example.mail", None, true),
            ("Theme", "Could not be read", Some(Tone::Warn), false),
        ]
    );
}

#[test]
fn a_row_says_its_value_and_lines_to_a_screen_reader() {
    let row = read_back(row_node(
        0,
        KvRow::text("Room A", "Last spoke just now")
            .under(KvLine::new("Playing the radio", Tone::Muted))
            .lit(100),
        KEY_WIDTH,
    ))
    .expect("a node");
    assert_eq!(
        (row.role(), row.label(), row.description()),
        (
            Role::ListItem,
            Some("Room A"),
            Some("Last spoke just now \u{b7} Playing the radio")
        )
    );
}

/// The glow is a fox light beside the value: lit at 100 the grid shows fox pixels, at 0 none, and the row is
/// the same size either way (its box is there at any strength).
#[cfg(target_os = "macos")]
#[test]
fn the_glow_lights_the_value_and_never_moves_the_row() {
    use gpui::{AppContext, Context, Render, Window};

    struct Grid(u8);
    impl Render for Grid {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .bg(rgb(theme::role::GROUND))
                .p(px(16.0))
                .child(kv(
                    "kv",
                    "Rooms",
                    120.0,
                    [
                        KvRow::text("Room A", "Last spoke just now")
                            .under(KvLine::new("Playing the radio", Tone::Muted))
                            .lit(self.0)
                            .led(Tone::Ok),
                        KvRow::text("Office", "Quiet").lit(0),
                    ],
                ))
        }
    }
    let mut gate = crate::test_gate::headless();
    let mut shots = Vec::new();
    for strength in [0u8, 100] {
        let handle = gate
            .open("kv-glow", 420.0, 140.0, move |_, cx| {
                cx.new(|_| Grid(strength))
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
    assert_eq!(fox(&shots[0]), 0, "a row at 0 does not glow");
    assert!(
        fox(&shots[1]) > 200,
        "a row at 100 glows fox: {}",
        fox(&shots[1])
    );
    // The words continue across the right half. Lighting the transparent text box would tint
    // the glyphs and the ground here even though the keys appeared not to move.
    let (w, h) = shots[0].dimensions();
    assert!(
        (0..h).all(|y| (w / 2..w).all(|x| shots[0].get_pixel(x, y) == shots[1].get_pixel(x, y)))
    );
    // The key column stays on the same pixel rows.
    let key_rows = |shot: &image::RgbaImage| {
        let (w, h) = shot.dimensions();
        (0..h)
            .filter(|&y| (0..w / 4).any(|x| shot.get_pixel(x, y).0[..3].iter().any(|&c| c > 90)))
            .collect::<Vec<u32>>()
    };
    assert!(!key_rows(&shots[0]).is_empty(), "the keys are drawn");
    assert_eq!(
        key_rows(&shots[0]),
        key_rows(&shots[1]),
        "the rows did not move"
    );
}
