//! The bounds every recipe states, held for every built-in theme (cuelume's test/levels.test.mjs, ported): switching
//! themes changes the material and not the volume, no cue reaches the soft clip however hard it is struck, the room
//! leans no cue to one side, every cue is heard, and emphasis only ever leans one way.

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_cues::{
    Cue, Emphasis, Play, Renderer, SoundTheme, CLIP_KNEE, LEVEL_WINDOW_SECONDS,
};

fn themes() -> Vec<SoundTheme> {
    SoundTheme::BUILTIN
        .iter()
        .map(|name| SoundTheme::builtin(name).expect("built in"))
        .collect()
}

#[test]
fn every_cue_in_every_theme_is_as_loud_as_the_default_palettes_within_1_5_db() {
    let renderer = Renderer::new(48_000);
    let themes = themes();
    let (default, others) = themes
        .split_first()
        .expect("the default palette comes first");
    assert_eq!(default.name(), "default");
    let mut problems = Vec::new();
    for cue in Cue::ALL {
        let reference = renderer.level(default, cue, Emphasis::Normal, 8);
        for theme in others {
            let off = renderer.level(theme, cue, Emphasis::Normal, 8) - reference;
            if off.abs() > 1.5 {
                problems.push(format!(
                    "{} {cue} is {off:+.2} dB off the default palette",
                    theme.name()
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn no_cue_reaches_the_soft_clip_however_hard_it_is_struck() {
    // The hardest play is measured, not estimated: a strike moves every layer's pitch as well as its
    // level and raises a noise layer's filter. Every cue of every theme, one worker per core.
    let renderer = Renderer::new(48_000);
    let themes = themes();
    let jobs: Vec<(&SoundTheme, Cue)> = themes
        .iter()
        .flat_map(|theme| Cue::ALL.map(|cue| (theme, cue)))
        .collect();
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    let problems: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .chunks(jobs.len().div_ceil(workers))
            .map(|chunk| {
                let renderer = &renderer;
                scope.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|&(theme, cue)| past_the_knee(renderer, theme, cue))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("a worker finishes"))
            .collect()
    });
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// 64 varied plays of `cue` at its strongest, going forward and going back (a play whose layers going back are its
/// layers going forward renders the same samples, so it is not rendered twice); the hardest is then heard in both
/// channels. Says how far past the knee it peaks, if it does.
fn past_the_knee(renderer: &Renderer, theme: &SoundTheme, cue: Cue) -> Option<String> {
    let mut hardest: Option<(f32, Play)> = None;
    for seed in 0..64 {
        let forward = Play::new(Emphasis::Strong).seed(seed);
        let back = forward.back();
        let turns = renderer.layers(theme, cue, &back) != renderer.layers(theme, cue, &forward);
        let plays = if turns {
            vec![forward, back]
        } else {
            vec![forward]
        };
        for play in plays {
            let peak = loudness::peak(&renderer.render(theme, cue, &play));
            if hardest.is_none_or(|(top, _)| peak > top) {
                hardest = Some((peak, play));
            }
        }
    }
    let (_, play) = hardest?;
    let peak = renderer
        .render_stereo(theme, cue, &play)
        .iter()
        .map(|channel| loudness::peak(channel))
        .fold(0.0, f32::max);
    (f64::from(peak) >= CLIP_KNEE).then(|| {
        format!(
            "{} {cue} peaks at {peak:.3} (seed {}{})",
            theme.name(),
            play.seed,
            if play.back { ", going back" } else { "" }
        )
    })
}

#[test]
fn the_room_leans_no_cue_to_one_side_by_more_than_half_a_db() {
    let renderer = Renderer::new(48_000);
    let mut problems = Vec::new();
    for theme in themes() {
        for cue in Cue::ALL {
            for emphasis in Emphasis::ALL {
                let [left, right] =
                    renderer.render_stereo(&theme, cue, &Play::new(emphasis).exact());
                let lean = loudness::loudest(&left, 48_000, LEVEL_WINDOW_SECONDS)
                    - loudness::loudest(&right, 48_000, LEVEL_WINDOW_SECONDS);
                if lean.abs() > 0.5 {
                    problems.push(format!(
                        "{} {cue} {emphasis} leans {lean:+.2} dB",
                        theme.name()
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_cue_is_heard_and_emphasis_only_ever_leans_one_way() {
    let renderer = Renderer::new(48_000);
    let mut problems = Vec::new();
    for theme in themes() {
        for cue in Cue::ALL {
            let levels: Vec<f64> = Emphasis::ALL
                .iter()
                .map(|&emphasis| {
                    loudness::loudest(
                        &renderer.render(&theme, cue, &Play::new(emphasis).exact()),
                        48_000,
                        LEVEL_WINDOW_SECONDS,
                    )
                })
                .collect();
            for (emphasis, level) in Emphasis::ALL.iter().zip(&levels) {
                if !(-60.0..=-20.0).contains(level) {
                    problems.push(format!(
                        "{} {cue} {emphasis} is {level:.1} LUFS, outside -60 to -20",
                        theme.name()
                    ));
                }
            }
            if !(levels[0] <= levels[1] && levels[1] <= levels[2]) {
                problems.push(format!(
                    "{} {cue}: subtle, normal, strong at {levels:.2?} LUFS",
                    theme.name()
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_same_cue_renders_alike_at_44_1_and_96_khz() {
    let fast = Renderer::new(48_000);
    let mut problems = Vec::new();
    let theme = SoundTheme::default_palette();
    for rate in [44_100, 96_000] {
        let renderer = Renderer::new(rate);
        for cue in [
            Cue::Success,
            Cue::Error,
            Cue::Warning,
            Cue::Loading,
            Cue::Ready,
            Cue::Attention,
        ] {
            let play = Play::new(Emphasis::Normal).exact();
            let ours = renderer.render(&theme, cue, &play);
            let reference = fast.render(&theme, cue, &play);
            let seconds = |samples: &[f32], rate: u32| samples.len() as f64 / f64::from(rate);
            if (seconds(&ours, rate) - seconds(&reference, 48_000)).abs() > 0.001 {
                problems.push(format!(
                    "{cue} at {rate} Hz lasts {:.4} s",
                    seconds(&ours, rate)
                ));
            }
            let off = loudness::loudest(&ours, rate, LEVEL_WINDOW_SECONDS)
                - loudness::loudest(&reference, 48_000, LEVEL_WINDOW_SECONDS);
            if off.abs() > 0.5 {
                problems.push(format!("{cue} at {rate} Hz is {off:+.2} dB off 48 kHz"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
