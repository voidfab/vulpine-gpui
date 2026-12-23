//! The example direction themes (examples/themes/*.json) and Contact Call, the one picked (themes/contact-call.json),
//! keep the rule a click breaks: a cue's sample peak stays
//! within a bound of its level (K-weighted, the loudest 100 ms), so a quiet cue never hides a sharp spike that is
//! heard louder than its level says and that rattles a small speaker. The alarm, the loudest sound a theme makes,
//! keeps the tightest bound.

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_cues::{Cue, Emphasis, Play, Renderer, SoundTheme, LEVEL_WINDOW_SECONDS};

const RATE: u32 = 48_000;
/// The most a cue's sample peak may sit over its level, in dB.
const MAX_CREST_DB: f64 = 18.0;
/// The same for the alarm (attention, strong), which plays loudest.
const MAX_ALARM_CREST_DB: f64 = 13.0;

fn example_themes() -> Vec<SoundTheme> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/themes");
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .map(|entry| entry.expect("a folder entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    let mut themes: Vec<SoundTheme> = files
        .iter()
        .map(|file| {
            let text = std::fs::read_to_string(file).expect("readable");
            SoundTheme::from_json(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
        })
        .collect();
    themes.push(SoundTheme::contact_call());
    themes
}

#[test]
fn no_example_cue_hides_a_spike_over_its_level() {
    let renderer = Renderer::new(RATE);
    let mut over = Vec::new();
    for theme in example_themes() {
        for cue in Cue::ALL {
            for emphasis in Emphasis::ALL {
                let samples = renderer.render(&theme, cue, &Play::new(emphasis).exact());
                let level = loudness::loudest(&samples, RATE, LEVEL_WINDOW_SECONDS);
                let peak = 20.0 * f64::from(loudness::peak(&samples)).max(1e-9).log10();
                let crest = peak - level;
                let bound = if cue == Cue::Attention && emphasis == Emphasis::Strong {
                    MAX_ALARM_CREST_DB
                } else {
                    MAX_CREST_DB
                };
                if crest > bound {
                    over.push(format!(
                        "{} {cue} {emphasis}: peak {crest:.1} dB over its level (bound {bound})",
                        theme.name()
                    ));
                }
            }
        }
    }
    assert!(
        over.is_empty(),
        "cues that would click:\n{}",
        over.join("\n")
    );
}
