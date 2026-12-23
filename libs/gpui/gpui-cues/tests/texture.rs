//! Texture on a layer: a pitch `contour` (the pitch moves through points, so a sound can rise and
//! fall like a call, which one exponential glide cannot), `grain` (a tone's wave held to a few levels before its
//! envelope, optionally dithered, so the grain rides the sound and dies with it) and `pulse` (the level gated at a
//! rate, a stutter). Each is read from a theme file, bounded, and heard as written.

use std::f64::consts::PI;

use vulpine_gpui_cues::{Cue, Emphasis, Play, Renderer, SoundTheme, ThemeError};

const RATE: u32 = 48_000;

/// A whole theme whose `cue` plays `recipe` and whose other cues are a quiet sine.
fn theme_with(cue: Cue, recipe: &str) -> Result<SoundTheme, ThemeError> {
    let rest: Vec<String> = Cue::ALL
        .iter()
        .filter(|other| **other != cue)
        .map(|other| {
            format!(r#""{other}": {{"masterGain": 0.3, "layers": [{{"kind": "tone", "waveform": "sine", "frequency": 440, "attack": 0.001, "decay": 0.1, "peak": 0.02}}]}}"#)
        })
        .collect();
    SoundTheme::from_json(&format!(
        r#"{{"name": "texture", "cues": {{"{cue}": {recipe}, {}}}}}"#,
        rest.join(", ")
    ))
}

/// One dry tone layer (no room, no variation) with `extra` fields added.
fn tone(frequency: f64, decay: f64, extra: &str) -> String {
    format!(
        r#"{{"masterGain": 0.1, "room": 0, "layers": [{{"kind": "tone", "waveform": "sine", "frequency": {frequency}, "attack": 0.001, "decay": {decay}, "peak": 0.5{extra}}}]}}"#
    )
}

fn play(theme: &SoundTheme, cue: Cue, play: Play) -> Vec<f32> {
    Renderer::new(RATE).render(theme, cue, &play)
}

fn window(samples: &[f32], from: f64, to: f64) -> &[f32] {
    let at = |t: f64| ((t * f64::from(RATE)) as usize).min(samples.len());
    &samples[at(from)..at(to)]
}

/// The pitch over a window, from its rising zero crossings.
fn pitch(samples: &[f32]) -> f64 {
    let rising: Vec<usize> = (1..samples.len())
        .filter(|&i| samples[i - 1] < 0.0 && samples[i] >= 0.0)
        .collect();
    assert!(rising.len() > 2, "too few cycles to read a pitch");
    let cycles = (rising.len() - 1) as f64;
    let span = (rising[rising.len() - 1] - rising[0]) as f64 / f64::from(RATE);
    cycles / span
}

/// The magnitude at `hz` over a Hann-windowed stretch (Goertzel).
fn magnitude(samples: &[f32], hz: f64) -> f64 {
    let n = samples.len() as f64;
    let w = 2.0 * PI * hz / f64::from(RATE);
    let (mut s1, mut s2) = (0.0, 0.0);
    for (i, sample) in samples.iter().enumerate() {
        let hann = 0.5 - 0.5 * (2.0 * PI * i as f64 / n).cos();
        let s = f64::from(*sample) * hann + 2.0 * w.cos() * s1 - s2;
        (s2, s1) = (s1, s);
    }
    (s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2)
        .max(0.0)
        .sqrt()
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-12).log10()
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / samples.len().max(1) as f64)
        .sqrt()
}

#[test]
fn a_contour_rises_then_falls_through_its_points() {
    let theme = theme_with(
        Cue::Tap,
        &tone(1000.0, 0.5, r#", "contour": [[0, 1], [0.05, 2], [0.1, 1]]"#),
    )
    .expect("a contour is read");
    let samples = play(&theme, Cue::Tap, Play::new(Emphasis::Normal).exact());
    let near = |got: f64, want: f64| (got / want - 1.0).abs() < 0.05;
    // halfway up an exponential rise from 1 to 2 is the square root of 2
    let rising = pitch(window(&samples, 0.020, 0.030));
    assert!(near(rising, 1000.0 * 2f64.sqrt()), "rising {rising}");
    let top = pitch(window(&samples, 0.046, 0.054));
    assert!(near(top, 2000.0), "top {top}");
    let held = pitch(window(&samples, 0.15, 0.20));
    assert!(near(held, 1000.0), "held after the last point {held}");
}

#[test]
fn a_contour_going_back_falls_where_it_rose() {
    let theme = theme_with(
        Cue::Toggle,
        &tone(1000.0, 0.5, r#", "contour": [[0, 1], [0.05, 2]]"#),
    )
    .expect("a contour is read");
    let back = play(
        &theme,
        Cue::Toggle,
        Play::new(Emphasis::Normal).exact().back(),
    );
    let late = pitch(window(&back, 0.10, 0.15));
    assert!(
        (late / 500.0 - 1.0).abs() < 0.05,
        "going back the rise to 2 is a fall to 1/2: {late}"
    );
}

#[test]
fn grain_holds_the_wave_to_a_few_levels_and_rides_the_envelope() {
    let clean = theme_with(Cue::Tap, &tone(500.0, 0.6, "")).expect("a plain tone");
    let grainy = theme_with(Cue::Tap, &tone(500.0, 0.6, r#", "grain": {"levels": 4}"#))
        .expect("grain is read");
    let exact = Play::new(Emphasis::Normal).exact();
    let third = |samples: &[f32], from: f64| {
        let part = window(samples, from, from + 0.04);
        db(magnitude(part, 1500.0) / magnitude(part, 500.0))
    };
    let plain = play(&clean, Cue::Tap, exact);
    let held = play(&grainy, Cue::Tap, exact);
    assert!(
        third(&plain, 0.02) < -60.0,
        "a sine has no third harmonic: {}",
        third(&plain, 0.02)
    );
    let early = third(&held, 0.02);
    let late = third(&held, 0.30);
    assert!(
        early > -30.0,
        "four levels add a strong third harmonic: {early}"
    );
    assert!(
        (early - late).abs() < 3.0,
        "the grain rides the envelope: {early} early, {late} late"
    );
}

#[test]
fn dithered_grain_is_a_noise_floor_that_falls_with_the_sound_and_repeats_with_its_seed() {
    let theme = theme_with(
        Cue::Tap,
        &tone(500.0, 0.6, r#", "grain": {"levels": 4, "dither": true}"#),
    )
    .expect("dithered grain is read");
    let exact = Play::new(Emphasis::Normal).exact();
    let samples = play(&theme, Cue::Tap, exact);
    // the noise between the 7th and 8th harmonics, averaged over 21 points so one window's luck does not decide it
    let floor = |from: f64| {
        let part = window(&samples, from, from + 0.04);
        let power = (0..21)
            .map(|k| magnitude(part, 3_600.0 + 15.0 * f64::from(k)).powi(2))
            .sum::<f64>()
            / 21.0;
        db(power.sqrt() / magnitude(part, 500.0))
    };
    let early = floor(0.02);
    let late = floor(0.30);
    assert!(
        early > -50.0,
        "dither spreads noise between the harmonics: {early}"
    );
    assert!(
        (early - late).abs() < 6.0,
        "the noise falls with the sound: {early} early, {late} late"
    );
    assert!(
        db(rms(window(&samples, 0.55, 0.6)) / rms(window(&samples, 0.01, 0.06))) < -40.0,
        "the grain dies with the sound, no hiss left behind"
    );
    assert_eq!(
        samples,
        play(&theme, Cue::Tap, exact),
        "the same play renders the same grain"
    );
    assert_ne!(
        samples,
        play(&theme, Cue::Tap, exact.seed(7)),
        "another seed, another grain"
    );
}

#[test]
fn pulse_gates_the_level_at_its_rate() {
    let theme = theme_with(
        Cue::Tap,
        &tone(2000.0, 2.0, r#", "pulse": {"rate": 20, "depth": 1}"#),
    )
    .expect("a pulse is read");
    let samples = play(&theme, Cue::Tap, Play::new(Emphasis::Normal).exact());
    for k in 1..5 {
        let at = f64::from(k) / 20.0;
        let crest = rms(window(&samples, at - 0.004, at + 0.004));
        let trough = rms(window(&samples, at + 0.021, at + 0.029));
        assert!(
            db(trough / crest) < -20.0,
            "pulse {k}: trough {trough} against crest {crest}"
        );
    }
}

#[test]
fn texture_out_of_range_is_refused_with_its_cue_and_layer() {
    let refused = |extra: &str| -> String {
        match theme_with(Cue::Tap, &tone(1000.0, 0.3, extra)).expect_err("refused") {
            ThemeError::Layer {
                cue,
                layer,
                problem,
            } => format!("{cue} {layer}: {problem}"),
            ThemeError::Json(message) => format!("json: {message}"),
            other => panic!("not a layer problem: {other}"),
        }
    };
    for (extra, words) in [
        (r#", "contour": []"#, "contour needs at least one point"),
        (
            r#", "contour": [[0.05, 1], [0.01, 2]]"#,
            "contour times must not go back",
        ),
        (r#", "contour": [[0, 1], [0.1, 30]]"#, "above 20000 Hz"),
        (r#", "contour": [[0, 1], [0.1, 0]]"#, "must be above 0"),
        (
            r#", "contour": [[0, 1]], "glideTo": 2000"#,
            "a contour or a glide, not both",
        ),
        (
            r#", "grain": {"levels": 1}"#,
            "grain levels 1 is outside 2 to 256",
        ),
        (
            r#", "grain": {"levels": 300}"#,
            "grain levels 300 is outside 2 to 256",
        ),
        (r#", "pulse": {"rate": 0}"#, "pulse rate 0 is outside"),
        (r#", "pulse": {"rate": 500}"#, "pulse rate 500 is outside"),
        (
            r#", "pulse": {"rate": 20, "depth": 1.5}"#,
            "pulse depth 1.5 is outside 0 to 1",
        ),
        (
            r#", "grain": {"levels": 4, "dithered": true}"#,
            "json: unknown field `dithered`",
        ),
    ] {
        let problem = refused(extra);
        assert!(problem.contains(words), "{extra}: {problem}");
        if !problem.starts_with("json") {
            assert!(problem.starts_with("tap layers[0]: "), "{problem}");
        }
    }
    let noisy = r#"{"masterGain": 0.1, "layers": [{"kind": "noise", "filterType": "bandpass", "filterFrequency": 2000, "attack": 0.001, "decay": 0.1, "peak": 0.1, "grain": {"levels": 4}}]}"#;
    let problem = theme_with(Cue::Tap, noisy).expect_err("grain on noise is refused");
    assert!(
        problem.to_string().contains("grain is for tone layers"),
        "{problem}"
    );
}

#[test]
fn a_noise_layer_takes_a_contour_and_a_pulse() {
    let noisy = r#"{"masterGain": 0.1, "room": 0, "layers": [{"kind": "noise", "filterType": "bandpass", "filterFrequency": 2000, "filterQ": 4, "attack": 0.001, "decay": 0.3, "peak": 0.4, "contour": [[0, 1], [0.05, 2]], "pulse": {"rate": 25}}]}"#;
    let theme = theme_with(Cue::Tap, noisy).expect("a noise layer moves and pulses");
    assert!(rms(&play(&theme, Cue::Tap, Play::new(Emphasis::Normal).exact())) > 0.0);
}

#[test]
fn every_example_direction_theme_parses_and_carries_all_fourteen_cues() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/themes");
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .map(|entry| entry.expect("a folder entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    assert!(files.len() >= 3, "three directions at least: {files:?}");
    let renderer = Renderer::new(RATE);
    for file in files {
        let text = std::fs::read_to_string(&file).expect("readable");
        let theme =
            SoundTheme::from_json(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        assert!(
            !theme.about().is_empty(),
            "{} says what it is",
            file.display()
        );
        for cue in Cue::ALL {
            for emphasis in Emphasis::ALL {
                let samples = renderer.render(&theme, cue, &Play::new(emphasis).exact());
                assert!(
                    rms(&samples) > 0.0,
                    "{} {cue} {emphasis} is heard",
                    theme.name()
                );
                assert!(
                    samples.iter().all(|v| v.abs() < 0.7),
                    "{} {cue} {emphasis} stays under the soft clip's knee",
                    theme.name()
                );
            }
        }
    }
}
