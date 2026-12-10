//! Per-play variation: a seed decides every play, so the same seed renders the same samples, and no play strays
//! outside its recipe's `vary`: the strike moves every layer's pitch by up to vary.pitch and its level by up to
//! vary.level (a noise layer's filter rises with the level too: a harder strike is brighter), each tone's modes move up
//! to MODE_JITTER more and each ring's length up to DECAY_JITTER.

use vulpine_gpui_cues::{
    render, Cue, Emphasis, Play, Renderer, SoundTheme, Source, Variation, DECAY_JITTER, MODE_JITTER,
};

#[test]
fn a_seed_renders_the_same_samples_every_time() {
    let theme = SoundTheme::default_palette();
    let first = render(Cue::Tap, Emphasis::Normal, &theme, 7, 48_000);
    assert!(!first.is_empty());
    assert_eq!(first, render(Cue::Tap, Emphasis::Normal, &theme, 7, 48_000));
    assert_ne!(first, render(Cue::Tap, Emphasis::Normal, &theme, 8, 48_000));
    let renderer = Renderer::new(48_000);
    let exact = Play::new(Emphasis::Normal).seed(7).exact();
    assert_eq!(
        renderer.render(&theme, Cue::Toggle, &exact),
        renderer.render(&theme, Cue::Toggle, &exact)
    );
}

#[test]
fn the_tap_varies_by_its_stated_pitch_and_level() {
    let tap = SoundTheme::default_palette().recipe(Cue::Tap).vary;
    assert_eq!(
        tap,
        Some(Variation {
            pitch: 0.012,
            level: 0.12
        })
    );
}

fn within(ratio: f64, low: f64, high: f64) -> bool {
    // a hair of slack for the ratio's own rounding, never for the bound
    ratio >= low - 1e-12 && ratio <= high + 1e-12
}

#[test]
fn no_play_strays_outside_its_recipes_vary() {
    let renderer = Renderer::new(48_000);
    let mut problems = Vec::new();
    let mut moved = 0usize;
    for name in SoundTheme::BUILTIN {
        let theme = SoundTheme::builtin(name).expect("built in");
        for cue in Cue::ALL {
            let Some(Variation { pitch, level }) = theme.recipe(cue).vary else {
                continue;
            };
            for emphasis in Emphasis::ALL {
                let exact = renderer.layers(&theme, cue, &Play::new(emphasis).exact());
                for seed in 0..64 {
                    let varied = renderer.layers(&theme, cue, &Play::new(emphasis).seed(seed));
                    assert_eq!(varied.len(), exact.len());
                    for (i, (v, e)) in varied.iter().zip(&exact).enumerate() {
                        let label = format!("{name} {cue} {emphasis} seed {seed} layer {i}");
                        let f = v.frequency() / e.frequency();
                        let (low, high) = match e.source {
                            Source::Tone { .. } => (
                                (1.0 - pitch) * (1.0 - MODE_JITTER),
                                (1.0 + pitch) * (1.0 + MODE_JITTER),
                            ),
                            // the strike's pitch moves every layer; its force raises a noise filter too
                            Source::Noise { .. } => {
                                ((1.0 - pitch) * (1.0 - level), (1.0 + pitch) * (1.0 + level))
                            }
                        };
                        if !within(f, low, high) {
                            problems.push(format!(
                                "{label}: pitch x{f:.5} outside {low:.5} to {high:.5}"
                            ));
                        }
                        if e.peak > 0.0 && !within(v.peak / e.peak, 1.0 - level, 1.0 + level) {
                            problems.push(format!("{label}: level x{:.5}", v.peak / e.peak));
                        }
                        if !within(v.decay / e.decay, 1.0 - DECAY_JITTER, 1.0 + DECAY_JITTER) {
                            problems.push(format!("{label}: ring x{:.5}", v.decay / e.decay));
                        }
                        moved += usize::from(v != e);
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(moved > 0, "no play varied at all");
}

#[test]
fn a_recipe_without_vary_plays_exactly_whatever_the_seed() {
    let renderer = Renderer::new(48_000);
    let theme = SoundTheme::default_palette();
    assert_eq!(theme.recipe(Cue::Success).vary, None);
    let exact = renderer.layers(&theme, Cue::Success, &Play::new(Emphasis::Normal).exact());
    for seed in 0..16 {
        assert_eq!(
            renderer.layers(
                &theme,
                Cue::Success,
                &Play::new(Emphasis::Normal).seed(seed)
            ),
            exact
        );
    }
}

#[test]
fn subtle_leaves_out_the_ornament_and_strong_adds_its_own_layer() {
    let renderer = Renderer::new(48_000);
    let theme = SoundTheme::default_palette();
    for cue in Cue::ALL {
        let recipe = theme.recipe(cue);
        let count = |emphasis: Emphasis| {
            renderer
                .layers(&theme, cue, &Play::new(emphasis).exact())
                .len()
        };
        let at = |emphasis: Emphasis| {
            recipe
                .layers
                .iter()
                .filter(|layer| layer.from <= emphasis)
                .count()
        };
        assert_eq!(count(Emphasis::Subtle), at(Emphasis::Subtle), "{cue}");
        assert_eq!(count(Emphasis::Normal), at(Emphasis::Normal), "{cue}");
        assert_eq!(count(Emphasis::Strong), recipe.layers.len(), "{cue}");
        assert!(
            count(Emphasis::Subtle) < count(Emphasis::Strong),
            "{cue}: strong plays a layer of its own"
        );
    }
}

#[test]
fn going_back_plays_a_reversible_cues_glides_backwards() {
    let renderer = Renderer::new(48_000);
    let theme = SoundTheme::default_palette();
    let forward = renderer.layers(&theme, Cue::Navigate, &Play::new(Emphasis::Normal).exact());
    let back = renderer.layers(
        &theme,
        Cue::Navigate,
        &Play::new(Emphasis::Normal).exact().back(),
    );
    assert_eq!(forward.len(), back.len());
    let mut reversed = 0;
    for (f, b) in forward.iter().zip(&back) {
        match f.glide_to {
            Some(to) => {
                assert_eq!(b.frequency(), to);
                assert_eq!(b.glide_to, Some(f.frequency()));
                reversed += 1;
            }
            None => assert_eq!(f, b),
        }
    }
    assert!(reversed > 0, "navigate's air glides");
    let tap = renderer.layers(&theme, Cue::Tap, &Play::new(Emphasis::Normal).exact());
    assert_eq!(
        renderer.layers(
            &theme,
            Cue::Tap,
            &Play::new(Emphasis::Normal).exact().back()
        ),
        tap
    );
}
