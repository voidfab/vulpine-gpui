//! Golden tables: every spring preset, every easing preset and every motion character sampled at fixed
//! times, written as one text sheet. A test holds the sheet against a committed copy, so a change to a preset's
//! numbers shows in review as the lines that moved, not as a feel someone has to notice on screen.
//!
//! After compono's golden table (Apache-2.0, `examples/golden/table.rs`): presets in columns, fixed sample times in
//! rows, values to three places. The idea only; the sheet is written fresh over this crate's presets with [`trace`]'s
//! number format (`-0.000` prints as `0.000`).
//!
//! [`trace`]: crate::trace

use std::fmt::Write as _;

use crate::character::Character;
use crate::{Easing, Spring, SpringConfig};

/// The spring presets, by name, in the order the sheet prints them.
pub const SPRINGS: [(&str, SpringConfig); 5] = [
    ("default", SpringConfig::DEFAULT),
    ("gentle", SpringConfig::GENTLE),
    ("wobbly", SpringConfig::WOBBLY),
    ("stiff", SpringConfig::STIFF),
    ("snappy", SpringConfig::SNAPPY),
];

/// The named easings, by their CSS names.
pub const EASINGS: [Easing; 7] = [
    Easing::Linear,
    Easing::Ease,
    Easing::EaseIn,
    Easing::EaseOut,
    Easing::EaseInOut,
    Easing::STEP_START,
    Easing::STEP_END,
];

/// A spring runs from 0 to this, so its rest band (0.01) is a ten-thousandth of the travel.
pub const TRAVEL: f64 = 100.0;
/// When the springs are read, in ms.
pub const SPRING_MS: [u32; 15] = [
    0, 16, 33, 50, 75, 100, 150, 200, 250, 300, 400, 500, 750, 1000, 1500,
];
/// When the characters' entrances are read, in ms.
pub const ENTRANCE_MS: [u32; 10] = [0, 20, 40, 60, 80, 120, 160, 220, 300, 400];
/// A settle is looked for on a 1 ms grid up to here.
const SETTLE_LIMIT_MS: u32 = 10_000;
const WIDTH: usize = 12;

/// The sheet: the springs, the easings and the characters, one table after another.
pub fn sheet() -> String {
    let mut out = String::new();
    springs(&mut out);
    out.push('\n');
    easings(&mut out);
    out.push('\n');
    characters(&mut out);
    // No line ends in spaces (an empty cell at a row's end), so the committed copy passes the whitespace hooks.
    out.lines()
        .map(|line| line.trim_end().to_string() + "\n")
        .collect()
}

/// One value to three places, `-0.000` as `0.000`.
fn cell(out: &mut String, value: f64) {
    let value = if value.abs() < 0.0005 { 0.0 } else { value };
    let _ = write!(out, "{value:>WIDTH$.3}");
}

fn header(out: &mut String, title: &str, first: &str, columns: &[&str]) {
    let _ = writeln!(out, "# {title}");
    let _ = write!(out, "{first:<8}");
    for column in columns {
        let _ = write!(out, "{column:>WIDTH$}");
    }
    out.push('\n');
}

/// The first ms (1 ms grid) at which `spring` is at rest for good.
fn settles_ms(spring: &Spring) -> Option<u32> {
    (0..=SETTLE_LIMIT_MS).find(|ms| spring.is_settled(f64::from(*ms) / 1000.0))
}

fn springs(out: &mut String) {
    let names: Vec<&str> = SPRINGS.iter().map(|(name, _)| *name).collect();
    header(
        out,
        &format!("springs: 0 to {TRAVEL}, from rest"),
        "ms",
        &names,
    );
    let springs: Vec<Spring> = SPRINGS
        .iter()
        .map(|(_, config)| Spring::new(0.0, TRAVEL, 0.0, *config, 0.0))
        .collect();
    for ms in SPRING_MS {
        let _ = write!(out, "{ms:<8}");
        for spring in &springs {
            cell(out, spring.position(f64::from(ms) / 1000.0));
        }
        out.push('\n');
    }
    let _ = write!(out, "{:<8}", "settles");
    for spring in &springs {
        let text = settles_ms(spring).map_or_else(|| "never".to_string(), |ms| format!("{ms} ms"));
        let _ = write!(out, "{text:>WIDTH$}");
    }
    out.push('\n');
    let _ = write!(out, "{:<8}", "zeta");
    for (_, config) in SPRINGS {
        cell(out, config.damping_ratio());
    }
    out.push('\n');
}

fn easings(out: &mut String) {
    let names: Vec<String> = EASINGS.iter().map(Easing::css).collect();
    let names: Vec<&str> = names
        .iter()
        .map(|css| match css.as_str() {
            "steps(1, jump-start)" => "step-start",
            "steps(1, jump-end)" => "step-end",
            other => other,
        })
        .collect();
    header(out, "easings: progress to eased progress", "p", &names);
    for tenth in 0..=10u32 {
        let p = f64::from(tenth) / 10.0;
        let _ = write!(out, "{p:<8.1}");
        for easing in EASINGS {
            cell(out, easing.apply(p));
        }
        out.push('\n');
    }
}

fn characters(out: &mut String) {
    let keys: Vec<&str> = Character::ALL.iter().map(|c| c.key).collect();
    let mut columns = Vec::new();
    for key in &keys {
        columns.push(format!("{key} op"));
        columns.push(format!("{key} y"));
    }
    let columns: Vec<&str> = columns.iter().map(String::as_str).collect();
    header(
        out,
        "characters: one unit entering, opacity and rise offset (y)",
        "ms",
        &columns,
    );
    for ms in ENTRANCE_MS {
        let _ = write!(out, "{ms:<8}");
        for character in Character::ALL {
            let e = character.enter(0, 1, f64::from(ms) / 1000.0, false);
            cell(out, e.opacity);
            cell(out, e.offset);
        }
        out.push('\n');
    }
    for (label, read) in [
        (
            "enter",
            (|c: &Character| c.enter_secs * 1000.0) as fn(&Character) -> f64,
        ),
        ("exit", |c: &Character| c.exit_secs * 1000.0),
        ("stagger", |c: &Character| c.stagger_ms),
        ("hold x", |c: &Character| c.hold_bias),
    ] {
        let _ = write!(out, "{label:<8}");
        for character in Character::ALL {
            cell(out, read(&character));
            let _ = write!(out, "{:>WIDTH$}", "");
        }
        out.push('\n');
    }
    let _ = write!(out, "{:<8}", "glide");
    for character in Character::ALL {
        let spring = Spring::new(0.0, TRAVEL, 0.0, character.glide(), 0.0);
        let text = settles_ms(&spring).map_or_else(|| "never".to_string(), |ms| format!("{ms} ms"));
        let _ = write!(out, "{text:>WIDTH$}{:>WIDTH$}", "");
    }
    out.push('\n');
}
