//! The ASCII face on the one face every host steps ([`crate::OrbFace`]). Asleep it comes to rest and asks for no frame;
//! waking, the reveal's progress travels (it is not lit at once); under Reduce Motion it is lit at once with no travel
//! and rests.

use super::ASCII;
use crate::{FaceInputs, FrameOut, OrbFace, Phase};

const RES: [f32; 2] = [296.0, 296.0];

fn inputs(phase: Phase, reduced: bool) -> FaceInputs {
    FaceInputs {
        style: &ASCII,
        phase,
        audio_enabled: true,
        reduced_motion: reduced,
        ..FaceInputs::default()
    }
}

fn wake(out: &FrameOut) -> f32 {
    out.uniforms.param(ASCII.param_index("wake").expect("wake"))
}

#[test]
fn asleep_it_comes_to_rest_and_asks_for_no_frame() {
    let idle = inputs(Phase::Idle, false);
    let mut face = OrbFace::new(&idle, 0.0);
    let mut settled_at = None;
    let mut last = None;
    for k in 0..600 {
        let now = f64::from(k) / 60.0;
        let out = face.step(&idle, now, RES);
        if out.settled {
            settled_at.get_or_insert(now);
            if let Some(prev) = &last {
                assert_eq!(
                    &out.uniforms, prev,
                    "a settled frame is the same frame ({now} s)"
                );
            }
            last = Some(out.uniforms);
        }
    }
    let at = settled_at.expect("the sleeping face comes to rest");
    assert!(at < 3.0, "at rest after {at} s");
}

#[test]
fn waking_the_reveal_travels_from_asleep_to_lit() {
    let mut face = OrbFace::new(&inputs(Phase::Idle, false), 0.0);
    for k in 0..120 {
        face.step(&inputs(Phase::Idle, false), f64::from(k) / 60.0, RES);
    }
    let listening = inputs(Phase::Listening, false);
    let mut seen = Vec::new();
    for k in 120..360 {
        let out = face.step(&listening, f64::from(k) / 60.0, RES);
        assert!(!out.settled, "a listening face moves");
        seen.push(wake(&out));
    }
    assert!(
        seen[0] < 0.2,
        "the first waking frame is not lit at once: {}",
        seen[0]
    );
    assert!(
        seen.iter().any(|w| (0.3..0.7).contains(w)),
        "the reveal passes through its middle"
    );
    assert!(
        seen.windows(2).all(|p| p[1] >= p[0] - 1e-4),
        "the reveal never goes back while waking"
    );
    assert!(*seen.last().unwrap() > 0.98, "awake within four seconds");
}

#[test]
fn under_reduce_motion_it_is_lit_at_once_and_rests() {
    let mut face = OrbFace::new(&inputs(Phase::Idle, true), 0.0);
    let first = face.step(&inputs(Phase::Idle, true), 0.0, RES);
    assert_eq!(wake(&first), 0.0);
    let woken = face.step(&inputs(Phase::Listening, true), 1.0 / 60.0, RES);
    assert_eq!(wake(&woken), 1.0, "no reveal travel");
    assert!(woken.uniforms.still(), "the state's still");
}

/// The Look page's Opal coat reaches the face as a pin on its `opal` param, 1 on and 0 off, at once (no glide); a face
/// without the param is left alone.
#[test]
fn the_opal_coat_is_pinned_on_and_off() {
    let opal = ASCII
        .param_index(crate::opal::COAT)
        .expect("the ASCII face declares the coat");
    let listening = inputs(Phase::Listening, false);
    let mut face = OrbFace::new(&listening, 0.0);
    assert_eq!(
        face.step(&listening, 0.0, RES).uniforms.param(opal),
        0.0,
        "it ships off"
    );
    face.set_opal_coat(true);
    assert_eq!(
        face.step(&listening, 1.0 / 60.0, RES).uniforms.param(opal),
        1.0
    );
    face.set_opal_coat(false);
    assert_eq!(
        face.step(&listening, 2.0 / 60.0, RES).uniforms.param(opal),
        0.0
    );
    // A face without the param: the same frames with the switch on as off.
    let seal = FaceInputs {
        style: crate::faces::find("cast/seal").expect("Seal").style,
        ..listening
    };
    let (mut plain, mut switched) = (OrbFace::new(&seal, 0.0), OrbFace::new(&seal, 0.0));
    switched.set_opal_coat(true);
    for k in 0..30 {
        let now = f64::from(k) / 60.0;
        assert_eq!(
            switched.step(&seal, now, RES).uniforms,
            plain.step(&seal, now, RES).uniforms,
            "Seal has no coat to pin"
        );
    }
}
