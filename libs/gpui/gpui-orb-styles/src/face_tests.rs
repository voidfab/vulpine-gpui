use super::*;
use crate::{find, STYLES};

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [96.0, 96.0];

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
}

/// The phase picks the registry's state and the signals follow who is speaking: the mic while the user speaks, the
/// voice while the agent does, the state's own otherwise; the mic off is idle.
#[test]
fn the_phase_picks_the_state_and_the_live_levels_feed_the_two_signals() {
    let at = |phase, input: f64, output: f64| FaceInputs {
        phase,
        input,
        output,
        ..FaceInputs::default()
    };
    let listening = at(Phase::Armed, 0.4, 0.9);
    assert_eq!(listening.state(), OrbState::Listening);
    assert_eq!(listening.signals().input, Some(0.4));
    assert_eq!(listening.signals().output, None);
    let speaking = at(Phase::Speaking, 0.1, 0.7);
    assert_eq!(speaking.signals().output, Some(0.7));
    assert_eq!(at(Phase::Thinking, 0.5, 0.5).signals(), Signals::default());
    let off = FaceInputs {
        audio_enabled: false,
        ..at(Phase::Speaking, 0.5, 0.5)
    };
    assert_eq!(off.state(), OrbState::Idle);
    let other = FaceInputs {
        style: find("dither").expect("dither"),
        ..FaceInputs::default()
    };
    assert_ne!(
        FaceInputs::default().rest_key(),
        other.rest_key(),
        "a new style wakes the face"
    );
}

/// Every style comes to rest at idle, and a change of style mid-speech goes on without a stall: the classic disc to
/// a registry style and back.
#[test]
fn every_style_rests_at_idle_and_styles_change_mid_speech() {
    for style in STYLES {
        let idle = FaceInputs {
            style,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&idle, 0.0);
        let rested = (1..=600).find(|k| face.step(&idle, *k as f64 * DT, RES).settled);
        assert!(rested.is_some_and(|k| k <= 2), "{}: {rested:?}", style.id);
    }
    let speaking = |style| FaceInputs {
        phase: Phase::Speaking,
        output: 0.6,
        style,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&speaking(CLASSIC), 0.0);
    for (k, id) in [
        (1, "classic"),
        (61, "radar"),
        (121, "galaxy"),
        (181, "classic"),
    ] {
        let inputs = speaking(find(id).expect(id));
        for j in 0..60 {
            let out = face.step(&inputs, (k + j) as f64 * DT, RES);
            assert!(!out.settled, "{id} rested while speaking");
        }
        assert_eq!(face.style().id, id);
    }
}

/// The mic off means the same in every style. The classic disc greys its tint pair toward the warm grey by 0.88 in
/// linear light; every registry style now fades its own palette by the same mix, where before it drew its idle colours
/// as if the mic were on (before the fix, 59 colours of 13 styles were kept; orbital declares no colour).
#[test]
fn the_mic_off_fades_every_style_to_the_same_grey() {
    let mut kept = Vec::new();
    for style in STYLES {
        let off = FaceInputs {
            style,
            audio_enabled: false,
            reduced_motion: true,
            ..FaceInputs::default()
        };
        let u = OrbFace::new(&off, 0.0).step(&off, 0.0, RES).uniforms;
        if std::ptr::eq(style, CLASSIC) {
            let tint = FaceInputs::default().colors[0].map(|b| f32::from(b) / 255.0);
            assert!(
                close(u.color(0), muted(tint)),
                "the classic disc's grey is the shared one: {:?} vs {:?}",
                u.color(0),
                muted(tint)
            );
            continue;
        }
        for (i, c) in style.colors.iter().enumerate() {
            let own = style
                .color_target(OrbState::Idle, c.key)
                .and_then(hex_rgb)
                .expect("a schema colour");
            if !close(u.color(i), muted(own)) {
                kept.push(format!("{}.{}", style.id, c.key));
            }
        }
    }
    assert!(
        kept.is_empty(),
        "kept their palette with the mic off: {kept:?}"
    );
}

#[test]
fn optics_changing_style_on_wake_does_not_pin_the_new_style_to_mute() {
    let asleep = FaceInputs {
        style: find("signal").unwrap(),
        audio_enabled: false,
        reduced_motion: true,
        ..Default::default()
    };
    let awake = FaceInputs {
        style: find("orbital").unwrap(),
        audio_enabled: true,
        ..asleep
    };
    let mut face = OrbFace::new(&asleep, 0.);
    let sleeping = face.step(&asleep, 0., RES).uniforms;
    assert_eq!(sleeping.param(asleep.style.param_index(MUTE).unwrap()), 1.);
    let waking = face.step(&awake, DT, RES).uniforms;
    assert_eq!(waking.param(awake.style.param_index(MUTE).unwrap()), 0.);
}

/// Registry styles receive the shared small-mode bit, without changing Classic or Iris's own small rendering.
#[test]
fn the_small_mode_reaches_the_shared_post_step() {
    for style in STYLES {
        let large = FaceInputs {
            style,
            small: false,
            ..FaceInputs::default()
        };
        let small = FaceInputs {
            small: true,
            ..large
        };
        let before = OrbFace::new(&large, 0.0)
            .step(&large, 0.0, RES)
            .uniforms
            .as_floats()[7];
        let after = OrbFace::new(&small, 0.0)
            .step(&small, 0.0, RES)
            .uniforms
            .as_floats()[7];
        assert_eq!(before, 0.0, "{}", style.id);
        let shared = !std::ptr::eq(style, CLASSIC) && !std::ptr::eq(style, IRIS);
        assert_eq!(after, if shared { 1.0 } else { 0.0 }, "{}", style.id);
    }
}

/// The fade glides back when the mic comes on: the style's own palette, nothing left of the grey.
#[test]
fn the_mic_on_again_restores_the_palette() {
    let style = find("phosphor").expect("phosphor");
    let off = FaceInputs {
        style,
        audio_enabled: false,
        ..FaceInputs::default()
    };
    let on = FaceInputs {
        audio_enabled: true,
        ..off
    };
    let mut face = OrbFace::new(&off, 0.0);
    for k in 1..=120 {
        face.step(&off, k as f64 * DT, RES);
    }
    let mut last = None;
    for k in 121..=600 {
        last = Some(face.step(&on, k as f64 * DT, RES));
    }
    let u = last.expect("stepped").uniforms;
    for (i, c) in style.colors.iter().enumerate() {
        let own = style
            .color_target(OrbState::Idle, c.key)
            .and_then(hex_rgb)
            .expect("a schema colour");
        assert!(
            close(u.color(i), own),
            "{}: {:?} vs {own:?}",
            c.key,
            u.color(i)
        );
    }
}

/// The look's level gain scales the signals a registry style reads, as it scales the classic disc's level gains.
#[test]
fn the_level_gain_scales_every_styles_signals() {
    let listening = FaceInputs {
        phase: Phase::Listening,
        input: 0.6,
        look: Some(PoseScales {
            level_gain: 0.5,
            ..PoseScales::DEFAULT
        }),
        ..FaceInputs::default()
    };
    let got = listening.signals().input.expect("a live level");
    assert!((got - 0.3).abs() < 1e-6, "{got}");
    let loud = FaceInputs {
        look: Some(PoseScales {
            level_gain: 2.0,
            ..PoseScales::DEFAULT
        }),
        ..listening
    };
    assert_eq!(loud.signals().input, Some(1.0), "clamped to 1");
}

/// Under Reduce Motion a face is a pure function of its inputs: two faces fed the same inputs at different clocks give
/// the same uniforms, in every style and phase. This is what lets a window's own capture be compared pixel for pixel
/// with a headless render of the same inputs.
#[test]
fn a_reduced_face_is_the_same_on_any_clock() {
    for style in STYLES {
        for phase in Phase::ALL {
            for audio_enabled in [true, false] {
                let inputs = FaceInputs {
                    style,
                    phase,
                    audio_enabled,
                    reduced_motion: true,
                    input: 0.6,
                    output: 0.7,
                    ..FaceInputs::default()
                };
                let a = OrbFace::new(&inputs, 0.0).step(&inputs, 0.0, RES);
                let mut later = OrbFace::new(&inputs, 3.0);
                later.step(&inputs, 3.0, RES);
                let b = later.step(&inputs, 7.5, RES);
                assert_eq!(
                    a.uniforms, b.uniforms,
                    "{} {phase:?} audio {audio_enabled}",
                    style.id
                );
                assert!(b.settled, "{} {phase:?}: a reduced face rests", style.id);
            }
        }
    }
}

/// The face tells every style whether it is a still (`still` in the block): 1 under Reduce Motion, 0 otherwise,
/// whichever drive runs. Inkblot draws its still face faint with the jaw shut from it.
#[test]
fn the_face_says_when_it_is_a_still() {
    for style in STYLES {
        for reduced_motion in [false, true] {
            let inputs = FaceInputs {
                phase: Phase::Speaking,
                output: 0.7,
                reduced_motion,
                style,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            let out = face.step(&inputs, DT, RES);
            assert_eq!(out.uniforms.still(), reduced_motion, "{}", style.id);
        }
    }
}
