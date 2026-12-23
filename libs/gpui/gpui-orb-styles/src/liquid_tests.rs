use super::*;

#[test]
fn liquid_focus_engages_before_the_colour_change_and_retargets_without_a_jump() {
    use OrbState::{Idle, Listening, Speaking};
    let mut driver = OrbDriver::new(&LIQUID, Idle, 0.);
    let mut draw = |state, now| {
        driver
            .step(
                &Step {
                    state,
                    signals: Signals {
                        input: Some(0.7),
                        output: Some(0.85),
                    },
                    reduced_motion: false,
                    resolution: [64.; 2],
                },
                now,
            )
            .uniforms
    };
    let get = |u: &Uniforms, key| u.param(LIQUID.param_index(key).unwrap());
    let start = draw(Listening, 0.);
    let engaged = draw(Listening, 0.22);
    assert_eq!(
        get(&engaged, "sigma"),
        LIQUID.param_target(Listening, "sigma").unwrap()
    );
    // A whole-range gesture needs longer: bound every 60 Hz frame to 6%.
    assert!((0.3..0.5).contains(&get(&engaged, "listen")));
    assert!(get(&engaged, "sigma") > get(&start, "sigma"));
    let middle = draw(Listening, 0.33);
    let reverse = draw(Speaking, 0.33);
    assert_eq!(get(&middle, "sigma"), get(&reverse, "sigma"));
    assert_eq!(middle.color(2), reverse.color(2));
    let end = draw(Speaking, 0.99);
    assert_eq!(
        get(&end, "sigma"),
        LIQUID.param_target(Speaking, "sigma").unwrap()
    );
    assert_eq!(get(&end, "talk"), 1.);
    assert_eq!(get(&end, "listen"), 0.);
    assert_ne!(middle.color(2), end.color(2));
    draw(Idle, 1.);
    assert!(get(&draw(Idle, 1.60), "talk") > 0.);
    assert_eq!(get(&draw(Idle, 1.66), "talk"), 0.);
}

/// A straight support line or a single crest recoloured purple is not a
/// thinking cue. Check for bright folds on both sides of center at 64 px,
/// ignoring the rim and hue. The input here is silent.
#[test]
#[cfg(feature = "wgpu")]
fn thinking_opens_two_folds_away_from_the_support_line() {
    use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
    let gpu = crate::alive_tests::gpu();
    let mut weak = Vec::new();
    for style in [&LIQUID, find("wave-silk").unwrap()] {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let mut driver = OrbDriver::new(style, OrbState::Thinking, 0.);
        let request = Step {
            state: OrbState::Thinking,
            signals: Signals {
                input: Some(0.),
                output: Some(0.),
            },
            reduced_motion: false,
            resolution: [64.; 2],
        };
        for i in 0..120 {
            let u = driver.step(&request, f64::from(i) / 30.).uniforms;
            if i % 10 != 0 {
                continue;
            }
            let shot = picture(&gpu.device, &gpu.queue, &renderer, &u, (64, 64));
            let mut counts = [0; 2];
            for (n, p) in shot.as_chunks::<4>().0.iter().enumerate() {
                let y = n / 64;
                if (17..47).contains(&(n % 64))
                    && ((17..26).contains(&y) || (38..47).contains(&y))
                    && u16::from(p[0]) + 2 * u16::from(p[1]) + u16::from(p[2]) > 620
                {
                    counts[usize::from(y > 32)] += 1;
                }
            }
            if counts.contains(&0) {
                weak.push((style.id, i, counts));
            }
        }
    }
    assert!(weak.is_empty(), "no second fold: {weak:?}");
}

#[test]
fn liquid_twelve_finishes_use_all_three_currents_without_touching_the_voice() {
    let mut programs = [0; 3];
    let mut colors = std::collections::HashSet::new();
    for finish in LIQUID_FINISHES {
        let mut driver = OrbDriver::new(&LIQUID, OrbState::Idle, 0.);
        finish.apply(driver.overrides_mut());
        let sample = |d: &mut OrbDriver, state| {
            d.step(
                &Step {
                    state,
                    signals: Signals::default(),
                    resolution: [64.; 2],
                    reduced_motion: true,
                },
                1.,
            )
            .uniforms
        };
        let idle = sample(&mut driver, OrbState::Idle);
        let thinking = sample(&mut driver, OrbState::Thinking);
        assert_ne!(idle.color(0), thinking.color(0));
        programs[idle.param(LIQUID.param_index("program").unwrap()) as usize] += 1;
        assert!(
            colors.insert(thinking.color(1).map(f32::to_bits)),
            "{}",
            finish.name
        );
        let speaking = sample(&mut driver, OrbState::Speaking);
        assert_eq!(speaking.param(LIQUID.param_index("talk").unwrap()), 1.);
    }
    assert_eq!(programs, [4, 4, 4]);
}

#[test]
fn liquid_glass_has_a_wave_program_and_variance_preserving_frost() {
    let style = find("liquid").expect("Liquid missing from the Labs registry");
    assert!(style.labs);
    let source = style.wgsl();
    let parsed = naga::front::wgsl::parse_str(&source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
    for name in [
        "fbm_blurred",
        "ridge_s",
        "pow_s",
        "step_s",
        "liquid_siri",
        "liquid_spectrum",
        "liquid_aurora",
    ] {
        assert!(
            parsed
                .functions
                .iter()
                .any(|(_, f)| f.name.as_deref() == Some(name)),
            "{name}"
        );
    }
    assert!(
        style.param_target(OrbState::Listening, "sigma")
            > style.param_target(OrbState::Speaking, "sigma")
    );
    assert!(style.param_target(OrbState::Speaking, "sigma").is_some());
}

#[test]
fn silk_uses_the_live_envelope_and_parks_the_trace() {
    let style = find("wave-silk").expect("Wave Silk missing from the Labs registry");
    assert_eq!(style.params.len(), 6, "first partial word in silk_height");
    assert!(style.params.len() + 5 * 5 <= MAX_PARAMS);
    let mut drive = OrbDriver::new(style, OrbState::Idle, 0.);
    let mut step = Step {
        state: OrbState::Speaking,
        signals: Signals {
            input: Some(0.),
            output: Some(0.8),
        },
        reduced_motion: false,
        resolution: [128.; 2],
    };
    let tail = |u: &Uniforms| (style.params.len()..MAX_PARAMS).any(|i| u.param(i) != 0.);
    assert!(tail(&drive.step(&step, 0.).uniforms));
    step.reduced_motion = true;
    let still = drive.step(&step, 1.);
    assert!(still.settled);
    assert!(!tail(&still.uniforms));
    step.reduced_motion = false;
    assert!(tail(&drive.step(&step, 2.).uniforms));
    step.state = OrbState::Idle;
    for i in 1..360 {
        drive.step(&step, 2. + f64::from(i) / 60.);
    }
    let parked = drive.step(&step, 8.);
    assert!(!tail(&parked.uniforms));
    assert!(parked.settled);
}
