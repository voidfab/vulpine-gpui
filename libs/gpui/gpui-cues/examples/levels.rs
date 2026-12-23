//! A usage map's levels baked into a theme: reads a score (the moments and the level each should play at), renders
//! each moment's play exactly as the theme writes it, and says how far it sits from its level. With `--write` it
//! writes each cue's `trimDb` into the theme file so the play lands on its level, and an app that plays the samples as
//! rendered plays the designed level. Renders to memory only; nothing here plays a sound.
//!
//!     cargo run --release --manifest-path libs/gpui/gpui-cues/Cargo.toml --example levels -- <score.txt> <theme.json> [--write | --write-to <file>]
//!
//! A score item counts when it names a cue, an emphasis and a level in LUFS (`=` is skipped), and is not placed on the
//! voice stand-in (`on`, `on-hiss`: those repeat a moment at its own level). Two items asking one play (the same cue,
//! emphasis and direction) for two levels are refused.

use std::collections::BTreeMap;
use std::fs;

use serde_json::{Map, Value};
use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_cues::{Cue, Emphasis, Play, Renderer, SoundTheme, LEVEL_WINDOW_SECONDS};

const RATE: u32 = 48_000;
/// A play counts as on its level within this many LU.
const WITHIN_LU: f64 = 0.05;

type Key = (Cue, Emphasis, bool);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `--write-to <file>` writes the trimmed theme there and leaves the theme read untouched
    let write_to = match args.iter().position(|a| a == "--write-to") {
        Some(at) if at + 1 < args.len() => Some(args.drain(at..=at + 1).nth(1).unwrap_or_default()),
        Some(_) => return Err("--write-to needs a file".into()),
        None => None,
    };
    let write = write_to.is_some() || args.iter().any(|a| a == "--write");
    let paths: Vec<&String> = args.iter().filter(|a| *a != "--write").collect();
    let [score, theme_path] = paths.as_slice() else {
        return Err("usage: levels <score.txt> <theme.json> [--write | --write-to <file>]".into());
    };
    let theme_path: &str = theme_path;
    let out_path = write_to.as_deref().unwrap_or(theme_path);
    let wanted = moments(&fs::read_to_string(score)?)?;
    let mut text = fs::read_to_string(theme_path)?;
    let renderer = Renderer::new(RATE);
    // the soft clip may bend a loud play a little: settle in a few passes
    for pass in 0..4 {
        let theme = SoundTheme::from_json(&text).map_err(|e| format!("{theme_path}: {e}"))?;
        let mut trims: BTreeMap<Key, f64> = BTreeMap::new();
        let mut off = 0.0f64;
        if pass == 0 {
            println!("{} ({})", theme.name(), theme.about());
        }
        for (&(cue, emphasis, back), &(level, ref label)) in &wanted {
            let measured = level_of(&renderer, &theme, cue, emphasis, back);
            let trim = theme.recipe(cue).trim_db[emphasis as usize][usize::from(back)];
            if pass == 0 || !write {
                println!(
                    "  {label:<46} {cue}/{emphasis}{} {measured:7.2} LUFS, designed {level:6.1} ({:+.2} LU; trim {trim:+.2} dB)",
                    if back { "/back" } else { "" },
                    measured - level
                );
            }
            off = off.max((measured - level).abs());
            trims.insert((cue, emphasis, back), trim + level - measured);
        }
        if !write || off <= WITHIN_LU {
            if write {
                if write_to.is_some() {
                    save(out_path, &text)?;
                }
                println!("every moment within {WITHIN_LU} LU of its level after {pass} pass(es): {out_path}");
            }
            return Ok(());
        }
        text = with_trims(&text, &trims)?;
        save(out_path, &text)?;
    }
    Err("the trims did not settle within 4 passes (a play near its clip?)".into())
}

/// The theme text written to `path`, its folder made first.
fn save(path: &str, text: &str) -> std::io::Result<()> {
    if let Some(folder) = std::path::Path::new(path).parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, text)
}

/// One exact play's K-weighted level over its loudest 100 ms.
fn level_of(
    renderer: &Renderer,
    theme: &SoundTheme,
    cue: Cue,
    emphasis: Emphasis,
    back: bool,
) -> f64 {
    let mut play = Play::new(emphasis).exact();
    if back {
        play = play.back();
    }
    loudness::loudest(
        &renderer.render(theme, cue, &play),
        RATE,
        LEVEL_WINDOW_SECONDS,
    )
}

/// The theme file with `trims` written into each cue's `trimDb` (rounded to 0.01 dB).
fn with_trims(
    text: &str,
    trims: &BTreeMap<Key, f64>,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut theme: Value = serde_json::from_str(text)?;
    for (&(cue, emphasis, back), &trim) in trims {
        let recipe = theme
            .get_mut("cues")
            .and_then(|cues| cues.get_mut(cue.name()))
            .and_then(Value::as_object_mut)
            .ok_or_else(|| format!("the theme has no {cue}"))?;
        let table = recipe
            .entry("trimDb")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or("trimDb is not an object")?;
        let key = if back {
            format!("{}Back", emphasis.name())
        } else {
            emphasis.name().to_string()
        };
        table.insert(key, Value::from((trim * 100.0).round() / 100.0));
    }
    Ok(serde_json::to_string_pretty(&theme)? + "\n")
}

/// The score's moments: each play and the level (and label) it is designed for.
fn moments(text: &str) -> Result<BTreeMap<Key, (f64, String)>, String> {
    let mut out: BTreeMap<Key, (f64, String)> = BTreeMap::new();
    for (number, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with("title ") || line.starts_with("section ") {
            continue;
        }
        let (fields, label) = line.split_once('|').unwrap_or((line, ""));
        let fields: Vec<&str> = fields.split_whitespace().collect();
        let [_, kind, emphasis, level, flags @ ..] = fields.as_slice() else {
            continue;
        };
        let Some(cue) = Cue::from_name(kind) else {
            continue;
        };
        if flags.iter().any(|f| f.starts_with("on")) || *level == "=" {
            continue;
        }
        let at = |why: String| format!("line {}: {why}", number + 1);
        let emphasis = Emphasis::from_name(emphasis)
            .ok_or_else(|| at(format!("{emphasis:?} is not an emphasis")))?;
        let level: f64 = level
            .parse()
            .map_err(|_| at(format!("level {level:?} is not a number")))?;
        let back = flags.contains(&"back");
        let label = label.trim().to_string();
        if let Some((held, held_label)) = out.get(&(cue, emphasis, back)) {
            if (held - level).abs() > 1e-9 {
                return Err(at(format!(
                    "{label:?} asks {cue}/{emphasis} for {level} LUFS, {held_label:?} for {held}"
                )));
            }
            continue;
        }
        out.insert((cue, emphasis, back), (level, label));
    }
    Ok(out)
}
