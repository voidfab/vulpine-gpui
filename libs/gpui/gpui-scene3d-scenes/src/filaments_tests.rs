//! The filaments' voice and level track: a `vulpine.level.v1` fixture read and sampled, a track that ends hushes the
//! voice, the presence's stand-in loops, the ladder's tiers get cheaper down the rungs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::filaments::*;
use vulpine_gpui_looks::glow::GlowResolve;

const TRACK: &str = r#"{"schema":"vulpine.level.v1","rate_hz":10,"source":"playback"}
{"t_ms":0,"out":0.0}
{"t_ms":100,"out":1.0}
{"t_ms":200,"out":0.5}
{"t_ms":300,"out":0.0}
"#;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn a_level_track_reads_and_samples_between_its_points() {
    let levels = LevelTrack::parse(TRACK).unwrap();
    assert_eq!(levels.rate_hz, 10.0);
    assert_eq!(levels.source, "playback");
    assert_eq!(levels.out, [0.0, 1.0, 0.5, 0.0]);
    assert!((levels.seconds() - 0.4).abs() < 1e-9);
    assert!((levels.at(0.05) - 0.5).abs() < 1e-6, "halfway up");
    assert!((levels.at(0.15) - 0.75).abs() < 1e-6, "halfway down");
    assert_eq!(levels.at(0.5), 0.0, "after the track: silence");
    assert_eq!(levels.at(-0.1), 0.0);
}

#[test]
fn a_level_track_refuses_what_is_not_one() {
    assert!(LevelTrack::parse("").is_err());
    assert!(LevelTrack::parse(r#"{"schema":"other","rate_hz":60}"#).is_err());
    assert!(LevelTrack::parse(r#"{"schema":"vulpine.level.v1","rate_hz":0}"#).is_err());
    let no_samples = r#"{"schema":"vulpine.level.v1","rate_hz":60}"#;
    assert!(LevelTrack::parse(no_samples).is_err());
    let words = "{\"schema\":\"vulpine.level.v1\",\"rate_hz\":60}\n{\"t_ms\":0,\"text\":\"hi\"}";
    assert!(
        LevelTrack::parse(words).is_err(),
        "a sample is a level, never words"
    );
}

#[test]
fn a_track_that_ends_hushes_the_voice_which_settles_then_rests() {
    let voice = Voice::default();
    let t0 = Instant::now();
    let quiet = voice.heard(t0);
    assert!(!quiet.speaking && !quiet.settling, "silent from the start");
    let levels = Arc::new(LevelTrack::parse(TRACK).unwrap());
    voice.speak_at(
        Speech::Levels {
            levels,
            looping: false,
        },
        t0,
    );
    assert_eq!(voice.source(), Some("level"));
    let h = voice.heard(t0 + ms(100));
    assert!(h.speaking && (h.level - 1.0).abs() < 1e-6, "{h:?}");
    // past the track's end: settling for AFTER_S, then nothing
    let h = voice.heard(t0 + ms(600));
    assert!(!h.speaking && h.settling, "{h:?}");
    assert_eq!(voice.source(), None);
    let after = Duration::from_secs_f64(AFTER_S);
    let h = voice.heard(t0 + ms(400) + after + ms(10));
    assert!(!h.speaking && !h.settling, "{h:?}");
}

#[test]
fn a_looping_track_and_the_presence_speak_until_hushed() {
    let voice = Voice::default();
    let t0 = Instant::now();
    let levels = Arc::new(LevelTrack::parse(TRACK).unwrap());
    voice.speak_at(
        Speech::Levels {
            levels,
            looping: true,
        },
        t0,
    );
    let h = voice.heard(t0 + ms(500));
    assert!(h.speaking && (h.level - 1.0).abs() < 1e-6, "looped: {h:?}");
    voice.hush_at(t0 + ms(600));
    let h = voice.heard(t0 + ms(700));
    assert!(!h.speaking && h.settling);
    voice.speak_at(Speech::Presence, t0);
    assert_eq!(voice.source(), Some("presence"));
    assert!(voice.heard(t0 + Duration::from_secs(60)).speaking);
}

#[test]
fn the_presence_stand_in_loops_and_pauses() {
    assert_eq!(presence_level(-1.0), 0.0);
    assert_eq!(presence_level(1.5), 0.0, "a pause is silence");
    assert_eq!(presence_level(1.5 + 4.2), 0.0, "the loop pauses again");
    let peak = (0..420)
        .map(|i| presence_level(i as f64 / 100.0))
        .fold(0.0f32, f32::max);
    assert!(peak > 0.6 && peak <= 1.0, "{peak}");
}

#[test]
fn every_rung_down_draws_less_and_is_held_to_a_smaller_budget() {
    assert_eq!(RUNGS.len(), TIERS.len());
    for pair in TIERS.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let cost = |t: ParticleBudget| t.particles as f32 * t.trail_scale;
        assert!(cost(b) < cost(a), "{b:?} is not cheaper than {a:?}");
    }
    for pair in RUNGS.windows(2) {
        assert!(pair[1].budget_ms < pair[0].budget_ms);
    }
    assert!(TIERS
        .iter()
        .all(|t| t.particles <= MAX_PARTICLES && t.particles % 64 == 0));
}

#[test]
fn the_link_holds_the_choice_and_a_power_override() {
    use vulpine_gpui_components::view3d::quality::{Choice, Power};
    let link = Link::new(Choice::Fixed(9));
    assert_eq!(link.choice(), Choice::Fixed(RUNGS.len() - 1));
    link.set_choice(Choice::Auto);
    assert_eq!(link.choice(), Choice::Auto);
    let lpm = Power::parse("lpm").unwrap();
    link.set_power_override(Some(lpm));
    assert_eq!(link.power(), lpm);
}

/// The trail's length is a time, not a frame count: one second of frames at 60 Hz and at 120 Hz leaves a lit strand at
/// the same weight, and one 60 Hz frame fades by exactly `FADE` (the baselines' rate).
#[test]
fn the_trail_fades_by_the_second_whatever_the_refresh_rate() {
    let weight = |hz: u32| -> f32 {
        let dt = 1.0 / hz as f32;
        (0..hz).fold(1.0f32, |w, _| w * (1.0 - fade_for(dt)))
    };
    let (at60, at120) = (weight(60), weight(120));
    assert!(
        (at60 - at120).abs() < 1e-4,
        "after a second: {at60} at 60 Hz, {at120} at 120 Hz"
    );
    assert!((fade_for(1.0 / 60.0) - FADE).abs() < 1e-6);
    assert_eq!(fade_for(0.0), 0.0, "no time, no fade");
}

/// Without a glow the tone is the per-channel curve, untouched; the glow swaps that one expression for the hue-kept
/// resolve (its functions first); a linear-light look keeps its gain whatever the glow says.
#[test]
fn the_curve_tone_is_the_old_text_and_the_glow_swaps_only_the_curve() {
    let plain = shader_for(&FilamentScene {
        glow: None,
        ..FilamentScene::default()
    });
    assert!(plain.contains("var col = vec3f(1.0) - exp(-t * 2.4);"));
    assert!(!plain.contains("glow_hue"));
    let look = FilamentScene {
        glow: Some(GlowResolve::new(GLOW_EXPOSURE, 0.35)),
        ..FilamentScene::default()
    };
    let glow = shader_for(&look);
    assert!(glow.starts_with(vulpine_gpui_looks::wgsl::GLOW_FN));
    assert!(glow.contains("var col = glow_hue(t, 2.4000, 0.3500);"));
    assert!(!glow.contains("exp(-t * 2.4)"));
    assert_eq!(
        glow.replace("var col = glow_hue(t, 2.4000, 0.3500);", ""),
        format!("{}\n{}", vulpine_gpui_looks::wgsl::GLOW_FN, plain)
            .replace("var col = vec3f(1.0) - exp(-t * 2.4);", ""),
        "nothing else moves"
    );
    let light = shader_for(&FilamentScene {
        light: Some(1.0),
        glow: Some(GlowResolve::MAPS),
        ..FilamentScene::default()
    });
    assert!(light.contains("var col = t * 1.0000;") && !light.contains("glow_hue("));
}

/// The Reduce Motion still under a look's glow, its link's switch on or off.
fn still(
    gpu: &vulpine_gpui_surface::Gpu,
    glow: Option<GlowResolve>,
    on: bool,
) -> vulpine_gpui_surface::offscreen::Picture {
    use vulpine_gpui_components::view3d::quality::Choice;
    let look = FilamentScene {
        reduce_motion: true,
        glow,
        ..FilamentScene::default()
    };
    let link = Arc::new(Link::new(Choice::Fixed(0)));
    link.set_power_override(Some(
        vulpine_gpui_components::view3d::quality::Power::default(),
    ));
    link.set_glow(on);
    let mut scene = Filaments::new(gpu, vulpine_gpui_surface::FORMAT, link, look);
    vulpine_gpui_surface::offscreen::render(gpu, &mut scene, (320, 320), 2.0, 0.0).expect("drawn")
}

/// The Reduce Motion still through today's curve and through the glow: the glow keeps the strands' ink, so far fewer
/// pixels go white, and the red eyes stay red.
#[test]
fn the_glow_tone_keeps_the_strands_ink_where_the_curve_goes_white() {
    let gpu = vulpine_gpui_surface::Gpu::headless().expect("a Metal device");
    let still = |glow: Option<GlowResolve>| still(&gpu, glow, true);
    let count = |pic: &vulpine_gpui_surface::offscreen::Picture| {
        let mut white = 0;
        let mut red = 0;
        for p in pic.rgba.as_chunks::<4>().0 {
            let [r, g, b, _] = p.map(i32::from);
            if r.min(g).min(b) > 235 {
                white += 1;
            }
            if r > 200 && r - g.max(b) > 90 {
                red += 1;
            }
        }
        (white, red)
    };
    let (white_today, _) = count(&still(None));
    let (white_glow, red_glow) = count(&still(Some(GlowResolve::new(GLOW_EXPOSURE, 0.35))));
    assert!(
        white_today > 0,
        "today's curve washes the densest strands white"
    );
    assert!(
        white_glow * 4 <= white_today,
        "the glow keeps the ink: {white_glow} white pixels against {white_today}"
    );
    assert!(red_glow > 0, "the eyes stay red");
}

/// The default look tones with the glow, switched on; the switch off draws exactly the per-channel
/// curve, and on again exactly the glow.
#[test]
fn the_default_look_resolves_to_the_glow_and_its_switch_turns_it_off() {
    assert_eq!(FilamentScene::default().glow, Some(DEFAULT_GLOW));
    assert_eq!(DEFAULT_GLOW, GlowResolve::new(GLOW_EXPOSURE, 0.35));
    assert!(
        shader_for(&FilamentScene::default()).contains("var col = glow_hue(t, 2.4000, 0.3500);")
    );
    assert!(
        Link::new(vulpine_gpui_components::view3d::quality::Choice::Auto).glow(),
        "the switch starts on"
    );
    let gpu = vulpine_gpui_surface::Gpu::headless().expect("a Metal device");
    let on = still(&gpu, FilamentScene::default().glow, true);
    let off = still(&gpu, FilamentScene::default().glow, false);
    let curve = still(&gpu, None, true);
    assert_eq!(off.rgba, curve.rgba, "off is the per-channel curve");
    assert_ne!(on.rgba, curve.rgba, "on is the glow");
}
