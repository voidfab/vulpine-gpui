//! The port renders what cuelume's own offline renderer renders. The fixture holds, for every built-in theme, cue and
//! emphasis, what cuelume's scripts/sound.mjs made of it (no strike, seed 0, the press and its release, 48 kHz): the
//! sample count, the peak, the energy, the K-weighted level of each channel and four probe samples. It was exported
//! from cuelume 0.2.8's TypeScript.

use serde_json::Value;
use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_cues::{Cue, Emphasis, Play, Renderer, SoundTheme, LEVEL_WINDOW_SECONDS};

const PEAK_TOLERANCE: f64 = 1e-5;
const PROBE_TOLERANCE: f64 = 1e-5;
const ENERGY_TOLERANCE: f64 = 1e-4;
const LEVEL_TOLERANCE_DB: f64 = 0.01;

fn number(row: &Value, key: &str) -> f64 {
    row[key]
        .as_f64()
        .unwrap_or_else(|| panic!("fixture row has no {key}"))
}

#[test]
fn every_cue_renders_as_cuelume_renders_it() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/cuelume-reference.json"))
        .expect("the fixture is JSON");
    assert_eq!(fixture["sampleRate"].as_u64(), Some(48_000));
    let rows = fixture["rows"].as_array().expect("rows");
    assert_eq!(
        rows.len(),
        SoundTheme::BUILTIN.len() * Cue::ALL.len() * Emphasis::ALL.len()
    );
    let renderer = Renderer::new(48_000);
    let mut problems = Vec::new();
    for row in rows {
        let theme_name = row["theme"].as_str().expect("theme");
        let theme = SoundTheme::builtin(theme_name).expect("a built-in theme");
        let cue = Cue::from_name(row["cue"].as_str().expect("cue")).expect("a cue");
        let emphasis =
            Emphasis::from_name(row["emphasis"].as_str().expect("emphasis")).expect("an emphasis");
        let label = format!("{theme_name} {cue} {emphasis}");
        let [left, right] = renderer.render_stereo(&theme, cue, &Play::new(emphasis).exact());
        let samples = row["samples"].as_u64().expect("samples") as usize;
        if left.len() != samples || right.len() != samples {
            problems.push(format!(
                "{label}: {} samples, cuelume {samples}",
                left.len()
            ));
            continue;
        }
        let peak = f64::from(loudness::peak(&left));
        if (peak - number(row, "peak")).abs() > PEAK_TOLERANCE {
            problems.push(format!(
                "{label}: peak {peak:.6}, cuelume {:.6}",
                number(row, "peak")
            ));
        }
        let energy: f64 = left.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
        let reference = number(row, "energy");
        if ((energy - reference) / reference).abs() > ENERGY_TOLERANCE {
            problems.push(format!(
                "{label}: energy {energy:.6}, cuelume {reference:.6}"
            ));
        }
        for (channel, samples, key) in [(0, &left, "lufs"), (1, &right, "lufsRight")] {
            let level = loudness::loudest(samples, 48_000, LEVEL_WINDOW_SECONDS);
            if (level - number(row, key)).abs() > LEVEL_TOLERANCE_DB {
                problems.push(format!(
                    "{label}: channel {channel} at {level:.3} LUFS, cuelume {:.3}",
                    number(row, key)
                ));
            }
        }
        let probes = row["probe"].as_array().expect("probe");
        for (at, expected) in [100usize, 1000, 4000, 12000].into_iter().zip(probes) {
            let ours = left.get(at).copied().map_or(0.0, f64::from);
            let expected = expected.as_f64().expect("a probe sample");
            if (ours - expected).abs() > PROBE_TOLERANCE {
                problems.push(format!(
                    "{label}: sample {at} is {ours:.7}, cuelume {expected:.7}"
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} of {} renders differ:\n{}",
        problems.len(),
        rows.len(),
        problems.join("\n")
    );
}
