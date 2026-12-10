//! Themes as data: the built-in files parse and carry every cue, and a broken theme file is refused with the cue, the
//! layer and the rule it broke, never half-read.

use vulpine_gpui_cues::{Cue, SoundTheme, ThemeError};

#[test]
fn every_built_in_theme_parses_and_carries_all_fourteen_cues() {
    for name in SoundTheme::BUILTIN {
        let theme = SoundTheme::builtin(name).unwrap_or_else(|| panic!("{name} is built in"));
        assert_eq!(theme.name(), name);
        assert!(!theme.about().is_empty(), "{name} says what it is");
        for cue in Cue::ALL {
            assert!(!theme.recipe(cue).layers.is_empty(), "{name} {cue}");
        }
    }
    assert!(SoundTheme::builtin("disco").is_none());
}

#[test]
fn a_cue_pads_to_a_column_like_any_string() {
    assert_eq!(format!("[{:<8}]", Cue::Tap), "[tap     ]");
    assert_eq!(
        format!("[{:>8}]", vulpine_gpui_cues::Emphasis::Strong),
        "[  strong]"
    );
}

#[test]
fn every_cue_name_round_trips() {
    for (i, cue) in Cue::ALL.into_iter().enumerate() {
        assert_eq!(cue.index(), i);
        assert_eq!(Cue::from_name(cue.name()), Some(cue));
    }
}

fn with_tap(tap: &str) -> String {
    let rest: Vec<String> = Cue::ALL[1..]
        .iter()
        .map(|cue| {
            format!(r#""{cue}": {{"masterGain": 0.3, "layers": [{{"kind": "tone", "waveform": "sine", "frequency": 440, "attack": 0.001, "decay": 0.1, "peak": 0.02}}]}}"#)
        })
        .collect();
    format!(
        r#"{{"name": "mine", "cues": {{"tap": {tap}, {}}}}}"#,
        rest.join(", ")
    )
}

const GOOD_TAP: &str = r#"{"masterGain": 0.3, "layers": [{"kind": "noise", "filterType": "bandpass", "filterFrequency": 2000, "attack": 0.001, "decay": 0.01, "peak": 0.1}]}"#;

#[test]
fn a_persons_theme_file_is_read() {
    let theme = SoundTheme::from_json(&with_tap(GOOD_TAP)).expect("a whole theme");
    assert_eq!(theme.name(), "mine");
    assert_eq!(theme.recipe(Cue::Tap).room, 1.0);
}

#[test]
fn a_broken_theme_file_is_refused_with_its_cue_layer_and_rule() {
    let refused = |tap: &str| SoundTheme::from_json(&with_tap(tap)).expect_err("refused");
    let layer = |problem: ThemeError| match problem {
        ThemeError::Layer {
            cue,
            layer,
            problem,
        } => format!("{cue} {layer}: {problem}"),
        other => panic!("not a layer problem: {other}"),
    };
    let square = r#"{"masterGain": 0.3, "layers": [{"kind": "tone", "waveform": "square", "frequency": 440, "attack": 0.001, "decay": 0.1, "peak": 0.02}]}"#;
    assert!(layer(refused(square)).starts_with("tap layers[0]: waveform \"square\""));
    let backwards = r#"{"masterGain": 0.3, "layers": [{"kind": "noise", "filterType": "bandpass", "filterFrequency": 2000, "attack": 0.001, "decay": -0.01, "peak": 0.1}]}"#;
    assert!(layer(refused(backwards)).contains("decay -0.01 must be above 0"));
    let endless = r#"{"masterGain": 0.3, "layers": [{"kind": "noise", "filterType": "lowpass", "filterFrequency": 2000, "attack": 0.001, "decay": 60, "peak": 0.1}]}"#;
    assert!(layer(refused(endless)).contains("more than 10 s"));
    let mixed = r#"{"masterGain": 0.3, "layers": [{"kind": "noise", "waveform": "sine", "filterType": "lowpass", "filterFrequency": 2000, "attack": 0.001, "decay": 0.1, "peak": 0.1}]}"#;
    assert!(layer(refused(mixed)).contains("a noise layer takes no waveform"));
    let typo = r#"{"masterGain": 0.3, "layers": [{"kind": "noise", "filterType": "lowpass", "filterFreq": 2000, "attack": 0.001, "decay": 0.1, "peak": 0.1}]}"#;
    assert!(matches!(refused(typo), ThemeError::Json(message) if message.contains("filterFreq")));
    let wild = r#"{"masterGain": 0.3, "vary": {"pitch": 2, "level": 0.1}, "layers": [{"kind": "noise", "filterType": "lowpass", "filterFrequency": 2000, "attack": 0.001, "decay": 0.1, "peak": 0.1}]}"#;
    assert!(
        matches!(refused(wild), ThemeError::Recipe { cue: Cue::Tap, problem } if problem.contains("vary.pitch"))
    );
}

#[test]
fn a_theme_without_every_cue_or_with_a_stranger_is_refused() {
    let short = with_tap(GOOD_TAP).replace(r#""count": "#, r#""tally": "#);
    assert_eq!(
        SoundTheme::from_json(&short),
        Err(ThemeError::UnknownCue("tally".into()))
    );
    let theme = SoundTheme::default_palette();
    assert_eq!(theme.recipe(Cue::Count).layers.len(), 4);
    let missing = r#"{"name": "half", "cues": {}}"#;
    assert_eq!(
        SoundTheme::from_json(missing),
        Err(ThemeError::MissingCue(Cue::Tap))
    );
}

/// A tap recipe with one field of its first layer, or of the recipe, set to `value`.
fn tap_with(recipe: &str, layer: &str) -> String {
    format!(
        r#"{{"masterGain": 0.3{recipe}, "layers": [{{"kind": "noise", "filterType": "lowpass", "filterFrequency": 2000, "attack": 0.001, "decay": 0.1, "peak": 0.1{layer}}}]}}"#
    )
}

#[test]
fn a_theme_file_past_full_scale_or_hearing_is_refused() {
    // A theme's masterGain, peak and a lowpass or highpass Q in dB are bounded, or a person's theme renders
    // samples far past full scale; frequencies stop at the top of hearing
    let tone = |frequency: &str| {
        format!(
            r#"{{"masterGain": 0.3, "layers": [{{"kind": "tone", "waveform": "sine", "frequency": {frequency}, "attack": 0.001, "decay": 0.1, "peak": 0.02}}]}}"#
        )
    };
    let cases = [
        (
            tap_with("", "").replace(r#""masterGain": 0.3"#, r#""masterGain": 1e6"#),
            "tap: masterGain 1000000 is outside 0 to 2",
        ),
        (
            tap_with("", "").replace(r#""peak": 0.1"#, r#""peak": 2"#),
            "tap layers[0]: peak 2 is outside 0 to 1",
        ),
        (
            tap_with("", r#", "filterQ": 60"#),
            "tap layers[0]: a lowpass filterQ 60 dB is outside -40 to 40",
        ),
        (
            tap_with("", r#", "filterQ": -41"#).replace("lowpass", "highpass"),
            "tap layers[0]: a highpass filterQ -41 dB is outside -40 to 40",
        ),
        (
            tone("30000"),
            "tap layers[0]: frequency 30000 is above 20000 Hz",
        ),
        (
            tap_with("", "").replace("2000", "25000"),
            "tap layers[0]: filterFrequency 25000 is above 20000 Hz",
        ),
        (
            tap_with("", r#", "glideTo": 21000"#),
            "tap layers[0]: glideTo 21000 is above 20000 Hz",
        ),
    ];
    for (tap, words) in cases {
        let problem = SoundTheme::from_json(&with_tap(&tap)).expect_err(words);
        assert_eq!(problem.to_string(), words);
    }
}

#[test]
fn a_theme_file_at_every_bound_is_read() {
    // a bandpass Q is linear and its peak gain is one whatever the Q, so it has no upper bound
    for tap in [
        tap_with("", r#", "filterQ": 40"#).replace(r#""masterGain": 0.3"#, r#""masterGain": 2"#),
        tap_with("", r#", "filterQ": -40, "glideTo": 20000"#).replace(r#""peak": 0.1"#, r#""peak": 1"#),
        tap_with("", r#", "filterQ": 200"#).replace("lowpass", "bandpass").replace("2000", "20000"),
        r#"{"masterGain": 0.3, "layers": [{"kind": "tone", "waveform": "sine", "frequency": 20000, "attack": 0.001, "decay": 0.1, "peak": 0.02}]}"#.to_string(),
    ] {
        SoundTheme::from_json(&with_tap(&tap)).unwrap_or_else(|problem| panic!("{tap}: {problem}"));
    }
}
