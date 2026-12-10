use super::*;
use crate::{find, STYLES};

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [260.0, 260.0];

fn style(id: &str) -> &'static OrbStyle {
    find(id).unwrap_or_else(|| panic!("no style {id}"))
}

fn step(state: OrbState, input: Option<f32>, output: Option<f32>) -> Step {
    Step {
        state,
        signals: Signals { input, output },
        reduced_motion: false,
        resolution: RES,
    }
}

/// A speech-shaped output level for frame `k` (a recorded trace's shape: syllables at about 4 Hz).
fn voice(k: usize) -> f32 {
    let t = k as f32 * DT as f32;
    (0.55 + 0.35 * (t * 25.0).sin() * (t * 3.1).sin()).clamp(0.0, 1.0)
}

/// Idle comes to rest: the first frame is drawn, the second says rest, and from then on nothing moves.
#[test]
fn every_style_comes_to_rest_at_idle_and_stays() {
    for s in STYLES {
        let mut d = OrbDriver::new(s, OrbState::Idle, 0.0);
        let idle = step(OrbState::Idle, None, None);
        assert!(
            !d.step(&idle, DT).settled,
            "{}: the first frame is drawn",
            s.id
        );
        let rest = d.step(&idle, 2.0 * DT);
        assert!(
            rest.settled,
            "{}: a fresh idle orb rests on its second frame",
            s.id
        );
        let later = d.step(&idle, 10.0);
        assert!(later.settled);
        assert_eq!(
            rest.uniforms, later.uniforms,
            "{}: nothing moves at rest",
            s.id
        );
    }
}

/// From any moving state back to idle, every style settles within a few seconds (the springs settle, motion reaches
/// 0 and the clocks stop), so the window's frames go to 0.
#[test]
fn every_style_settles_after_speaking() {
    for s in STYLES {
        let mut d = OrbDriver::new(s, OrbState::Speaking, 0.0);
        for k in 1..=120 {
            assert!(
                !d.step(
                    &step(OrbState::Speaking, Some(0.0), Some(voice(k))),
                    k as f64 * DT
                )
                .settled
            );
        }
        let rested = (121..=600).find(|k| {
            d.step(&step(OrbState::Idle, None, None), *k as f64 * DT)
                .settled
        });
        let k = rested.unwrap_or_else(|| panic!("{} never rested", s.id));
        assert!(k < 121 + 300, "{} took {} frames to rest", s.id, k - 120);
    }
}

#[test]
fn thinking_never_rests() {
    let mut d = OrbDriver::new(style("radar"), OrbState::Thinking, 0.0);
    assert!((1..=600).all(|k| !d
        .step(&step(OrbState::Thinking, None, None), k as f64 * DT)
        .settled));
}

/// The clocks' per-frame advances, frame by frame, for the integrated params and `anim`.
fn advances(prev: &Uniforms, next: &Uniforms, s: &OrbStyle) -> Vec<f32> {
    let mut out = vec![next.clocks_and_levels()[1] - prev.clocks_and_levels()[1]];
    for (i, p) in s.params.iter().enumerate() {
        if p.integrate {
            out.push(next.param(i) - prev.param(i));
        }
    }
    out
}

/// The integrated clock: a state change mid-speech (speaking to thinking, the voice still feeding the
/// output) changes how fast each rate clock runs, never where it is. Frame to frame, a clock's advance changes by at
/// most a sliver; a clock computed as `time × rate` (no integration) jumps by `time × Δrate` at the change, which the
/// same bound refuses.
#[test]
fn a_state_change_mid_speech_has_no_phase_jump() {
    let s = style("dither");
    let mut d = OrbDriver::new(s, OrbState::Speaking, 0.0);
    let mut prev = d
        .step(&step(OrbState::Speaking, Some(0.1), Some(voice(0))), 0.0)
        .uniforms;
    let mut prev_adv: Option<Vec<f32>> = None;
    let mut worst = 0.0f32;
    for k in 1..=360 {
        let state = if k < 180 {
            OrbState::Speaking
        } else {
            OrbState::Thinking
        };
        let next = d
            .step(&step(state, Some(0.1), Some(voice(k))), k as f64 * DT)
            .uniforms;
        let adv = advances(&prev, &next, s);
        for a in &adv {
            assert!(*a >= 0.0 && *a < 0.2, "frame {k}: a clock advanced {a}");
        }
        if let Some(p) = &prev_adv {
            for (a, b) in adv.iter().zip(p) {
                worst = worst.max((a - b).abs());
            }
        }
        prev_adv = Some(adv);
        prev = next;
    }
    assert!(
        worst < 0.005,
        "a clock's advance changed by {worst} between two frames"
    );
    // The un-integrated clock the bound refuses: `speed` moves 1.3 -> 1.6 at t = 3 s.
    let naive_jump = (3.0 * (1.6 - 1.3)) as f32;
    assert!(naive_jump > worst * 100.0);
}

/// A style change mid-speech carries the shared clocks and the signals over: `time`, `anim` and the two levels go on
/// from where they were.
#[test]
fn a_style_change_mid_speech_keeps_the_shared_clocks() {
    let mut d = OrbDriver::new(style("dither"), OrbState::Speaking, 0.0);
    let mut prev = [0.0f32; 4];
    for k in 1..=240 {
        let now = k as f64 * DT;
        if k == 120 {
            d.set_style(style("thermal"), OrbState::Speaking, now);
        }
        let u = d
            .step(&step(OrbState::Speaking, Some(0.2), Some(voice(k))), now)
            .uniforms;
        let cl = u.clocks_and_levels();
        if k > 1 {
            assert!(
                (cl[0] - prev[0]).abs() < 0.02,
                "frame {k}: time jumped {} -> {}",
                prev[0],
                cl[0]
            );
            assert!(
                (cl[1] - prev[1]).abs() < 0.03,
                "frame {k}: anim jumped {} -> {}",
                prev[1],
                cl[1]
            );
            assert!(
                (cl[3] - prev[3]).abs() < 0.1,
                "frame {k}: the output level jumped"
            );
        }
        prev = cl;
    }
    assert_eq!(d.style().id, "thermal");
}

#[test]
fn reduce_motion_draws_one_still_frame() {
    for s in STYLES {
        let mut d = OrbDriver::new(s, OrbState::Speaking, 0.0);
        let still = Step {
            reduced_motion: true,
            ..step(OrbState::Speaking, Some(0.9), Some(voice(3)))
        };
        let first = d.step(&still, DT);
        let second = d.step(&still, 2.0 * DT);
        assert!(second.settled, "{}: a reduced frame is final", s.id);
        assert_eq!(first.uniforms, second.uniforms, "{}: and still", s.id);
        // Live levels are not read: the frame is the state's own at t = 1 (orbkit's).
        let [i, o] = synth_levels(OrbState::Speaking, 1.0);
        assert_eq!(&second.uniforms.clocks_and_levels()[2..], &[i, o]);
    }
}

/// Resolution order: a pin is uploaded as is; an explicit value beats the per-state override, which beats the
/// style's preset; all of them glide except the pin.
#[test]
fn pins_explicit_values_and_state_overrides_resolve_in_orbkits_order() {
    let s = style("dither");
    let gain = s.param_index("gain").expect("gain");
    let cells = s.param_index("cells").expect("cells");
    let mut d = OrbDriver::new(s, OrbState::Idle, 0.0);
    d.overrides_mut().pins.insert("cells".into(), 64.0);
    d.overrides_mut()
        .state_params
        .entry(OrbState::Idle)
        .or_default()
        .insert("gain".into(), 2.0);
    let first = d.step(&step(OrbState::Idle, None, None), DT).uniforms;
    assert_eq!(first.param(cells), 64.0, "a pin is uploaded as is");
    assert!(
        first.param(gain) < 1.1,
        "the override glides from the preset's 1.0"
    );
    let later = (2..=600)
        .map(|k| d.step(&step(OrbState::Idle, None, None), k as f64 * DT))
        .find(|f| f.settled)
        .expect("settles");
    assert_eq!(later.uniforms.param(gain), 2.0);
    d.overrides_mut().params.insert("gain".into(), 3.0);
    let settled = (601..=1200)
        .map(|k| d.step(&step(OrbState::Idle, None, None), k as f64 * DT))
        .find(|f| f.settled)
        .expect("settles");
    assert_eq!(
        settled.uniforms.param(gain),
        3.0,
        "explicit beats the state override"
    );
}

/// The state's colours cross-fade on the spring rather than cut.
#[test]
fn a_state_change_cross_fades_the_colours() {
    let s = style("dither");
    let paper = s.color_index("paper").expect("paper");
    let mut d = OrbDriver::new(s, OrbState::Idle, 0.0);
    let idle = d
        .step(&step(OrbState::Idle, None, None), DT)
        .uniforms
        .color(paper);
    let next = d
        .step(&step(OrbState::Speaking, None, None), 2.0 * DT)
        .uniforms
        .color(paper);
    let target = hex_rgb("#ffd9a4").expect("hex");
    assert!(
        (next[2] - idle[2]).abs() < 0.05,
        "a cut, not a fade: {idle:?} -> {next:?}"
    );
    let end = (3..=600)
        .map(|k| {
            d.step(&step(OrbState::Speaking, None, None), k as f64 * DT)
                .uniforms
                .color(paper)
        })
        .last()
        .expect("frames");
    assert!(
        end.iter().zip(target).all(|(a, b)| (a - b).abs() < 1e-3),
        "{end:?}"
    );
}

/// Read Mercury's stillness as the flow clock running at a tenth while the output is silent. While the face listens it
/// hands the driver no output level (asserted here at the face), so the driver synthesizes the listening state's own
/// (0.3) and the flow clock runs at 0.559 of a style's rates; a tenth is a pause while the agent speaks. A look still
/// while it listens is still because its own motion waits for a voice, or its listening rates are small. Every registry
/// style on the driver is read.
#[test]
fn quiet_listening_runs_the_flow_clock_at_0_56_and_a_speaking_pause_at_a_tenth() {
    use crate::{FaceInputs, Phase};
    for s in STYLES
        .iter()
        .filter(|s| s.id != "classic" && s.id != "iris")
    {
        let at = |phase: Phase| {
            let inputs = FaceInputs {
                style: s,
                phase,
                audio_enabled: true,
                ..FaceInputs::default()
            };
            let signals = inputs.signals();
            if phase == Phase::Listening {
                assert_eq!(
                    signals.output, None,
                    "{}: the face hands no output level while listening",
                    s.id
                );
            }
            let mut d = OrbDriver::new(s, inputs.state(), 0.0);
            for k in 1..=300 {
                d.step(
                    &Step {
                        state: inputs.state(),
                        signals,
                        reduced_motion: false,
                        resolution: RES,
                    },
                    k as f64 * DT,
                );
            }
            d.speed_and_motion(300.0 * DT).0
        };
        let (listening, speaking) = (at(Phase::Listening), at(Phase::Speaking));
        assert!(
            (listening - 0.559).abs() < 1e-3,
            "{}: listening {listening:.4}",
            s.id
        );
        assert!(
            (speaking - 0.1).abs() < 1e-3,
            "{}: a speaking pause {speaking:.4}",
            s.id
        );
    }
}

/// Every renamed style's clocks start where they did under its old orbkit id: the rename moves no frame.
#[test]
fn a_renamed_style_seeds_its_clocks_from_its_old_id() {
    for (old, new) in crate::ALIASES {
        let style = style(new);
        let renamed = OrbDriver::new(style, OrbState::Listening, 0.0);
        assert_eq!(
            renamed.anim,
            seed(old, "anim"),
            "{new} starts where {old} did"
        );
        assert_eq!(
            renamed.clocks,
            style
                .params
                .iter()
                .map(|p| seed(old, p.key))
                .collect::<Vec<_>>(),
            "{new}'s param clocks are {old}'s"
        );
    }
    assert_eq!(
        seed_id("mercury"),
        "mercury",
        "a style that was never renamed seeds from its id"
    );
}
