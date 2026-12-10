//! Every on-screen row runs as a show. Each test that opens a window on the screen declares its scene, its claim in
//! plain words and what its live numbers mean (tests/show/rows.rs), starts the show (`show::begin`), and is held to the
//! show's properties; and every property catches its planted canary (tests/show/checks.rs). No window: the registry and
//! the checks are pure.

mod show {
    #[path = "checks.rs"]
    pub mod checks;
    #[path = "rows.rs"]
    pub mod rows;
}

use show::checks::{self, Align, LabelBox, Rect, Role};
use show::rows::{self, ON_SCREEN, ROWS};

fn words(id: &str, text: &str, role: Role) -> LabelBox {
    let slot = Rect {
        x: 0.0,
        y: 0.0,
        w: 400.0,
        h: 20.0,
    };
    LabelBox {
        id: id.into(),
        container: "hud".into(),
        text: text.into(),
        role,
        align: Align::Start,
        slot,
        ink: slot,
        size: 15.0,
        tabular: true,
        live: false,
    }
}

#[test]
fn every_on_screen_row_declares_a_scene_and_a_claim() {
    for test in ON_SCREEN {
        let row =
            rows::row(test).unwrap_or_else(|| panic!("{test}: no show row (tests/show/rows.rs)"));
        assert!(!row.title.is_empty(), "{test}: no title");
        assert!(!row.claim.is_empty(), "{test}: no claim");
        assert!(!row.scene.is_empty(), "{test}: no scene");
        assert!(
            !row.scene_plain.is_empty(),
            "{test}: no plain scene (the rollback)"
        );
        assert!(!row.measures.is_empty(), "{test}: no live number explained");
        for p in row.properties {
            assert!(
                checks::PROPERTIES.contains(p),
                "{test}: unknown property {p}"
            );
        }
        for p in checks::TEXT_PROPERTIES {
            assert!(row.properties.contains(&p), "{test}: not held to {p}");
        }
        if !row.looks.is_empty() {
            for p in checks::MODEL_PROPERTIES {
                assert!(
                    row.properties.contains(&p),
                    "{test}: shows a look but is not held to {p}"
                );
            }
        }
        let source = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/{test}.rs")),
        )
        .unwrap_or_else(|e| panic!("{test}: {e}"));
        assert!(
            source.contains("mod show;") && source.contains("show::begin("),
            "{test}: does not start the show (`#[path = \"show/mod.rs\"] mod show;` and `show::begin`)"
        );
    }
    for row in &ROWS {
        assert!(
            ON_SCREEN.contains(&row.test),
            "{}: a row for no on-screen test",
            row.test
        );
    }
}

#[test]
fn the_rows_words_are_formatted() {
    for row in &ROWS {
        let mut labels = vec![
            words("title", row.title, Role::Title),
            words("claim", row.claim, Role::Claim),
            words("scene", row.scene, Role::Note),
        ];
        for m in row.measures {
            labels.push(words(m.name, m.name, Role::Note));
            labels.push(words(m.means, m.means, Role::Note));
        }
        for l in &labels {
            assert_eq!(checks::text_formatted(l), Ok(()), "{}", row.test);
            assert_eq!(checks::numbers_formatted(l), Ok(()), "{}", row.test);
        }
    }
}

#[test]
fn every_property_catches_its_canary() {
    checks::selftest();
}

/// Menlo's advance at the HUD's data size (14 pt): every glyph 0.602 em wide.
fn mono_14(s: &str) -> f32 {
    s.chars().count() as f32 * 14.0 * 0.602
}

/// Idle_wakeups' strip HUD painted "settled … · canary … wakeups/s" 379 px wide in a 287 px box beside its name, and
/// over the name. A value that does not fit beside its name goes under it, wrapped to the column: every line fits,
/// nothing is lost, and a number keeps its unit.
#[test]
fn a_long_value_fits_its_box() {
    let value = "settled 9.7 wakeups/s · canary 61.0 wakeups/s";
    // the strip's column (1360 pt less the padding and two gaps, over three), the column HUD's, and narrower
    for inner in [423.3f32, 438.0, 300.0, 200.0] {
        if checks::value_beside(mono_14(value), 124.0, 12.0, inner) {
            assert!(
                mono_14(value) <= inner - 136.0,
                "{inner}: a value judged to fit beside its name does not"
            );
        }
        let lines = checks::wrap_with(value, inner, mono_14);
        for l in &lines {
            assert!(mono_14(l) <= inner, "{inner}: '{l}' is wider than its box");
            let boxed = words(l, l, Role::Measure);
            assert_eq!(checks::numbers_formatted(&boxed), Ok(()), "{inner}: '{l}'");
        }
        assert_eq!(lines.join(" "), value, "{inner}: the wrap lost words");
    }
    // the live run's case: 379 px does not fit the 287 px beside the name, so it goes under it
    assert!(!checks::value_beside(379.0, 124.0, 12.0, 423.3));
    assert!(checks::value_beside(120.0, 124.0, 12.0, 423.3));
}

/// A run below its window (the strip HUD grown past its height) is reported, not only one outside its container.
#[test]
fn a_run_outside_its_window_is_reported() {
    let window = Rect {
        x: 0.0,
        y: 0.0,
        w: 400.0,
        h: 200.0,
    };
    let containers: std::collections::BTreeMap<String, Rect> = [
        ("hud".to_string(), Rect { h: 400.0, ..window }),
        ("window".to_string(), window),
    ]
    .into();
    let mut low = words("low", "Below the window", Role::Note);
    low.slot.y = 300.0;
    low.ink.y = 300.0;
    assert!(checks::text_within_component(&low, &containers).is_err());
    low.slot.y = 100.0;
    low.ink.y = 100.0;
    assert_eq!(checks::text_within_component(&low, &containers), Ok(()));
}
