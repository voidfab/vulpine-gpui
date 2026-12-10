//! The ring light's numbers, the page's (`FaceLayer.tsx`).

use super::*;
use crate::faces::FACES;
use crate::{FaceInputs, Phase, Triad};

fn on(phase: Phase, input: f64, output: f64) -> FaceInputs {
    FaceInputs {
        style: FACES[4].style,
        phase,
        input,
        output,
        ring: Some(Ring { vad: 0.25 }),
        ..FaceInputs::default()
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

/// `ringStrength` and `faceGlowLevel`: the rim and the halo by phase, each lifted by the level (the voice while the
/// assistant speaks, the mic otherwise), never past 1.
#[test]
fn the_rim_and_halo_follow_the_phase_and_the_level() {
    let rest = look(&on(Phase::Idle, 0.0, 0.0)).unwrap();
    assert!(close(rest.rim, 0.34) && close(rest.halo, 0.1));
    let listening = look(&on(Phase::Listening, 0.5, 0.9)).unwrap();
    assert!(
        close(listening.rim, 0.55 + 0.5 * 0.2) && close(listening.halo, 0.28 + 0.5 * 0.3),
        "the mic, not the voice"
    );
    let speaking = look(&on(Phase::Speaking, 0.5, 0.8)).unwrap();
    assert!(
        close(speaking.rim, 0.7 + 0.8 * 0.2) && close(speaking.halo, 0.42 + 0.8 * 0.3),
        "the voice, not the mic"
    );
    let armed = look(&on(Phase::Armed, 1.0, 0.0)).unwrap();
    assert!(close(armed.rim, 1.0) && close(armed.halo, 0.8));
    let thinking = look(&on(Phase::Thinking, 0.0, 0.0)).unwrap();
    assert!(close(thinking.rim, 0.3) && close(thinking.halo, 0.18));
}

/// The arc fills while the turn is about to be taken (listening, armed) by the page's `1 - vad`; the comet runs while
/// the assistant thinks; neither with the mic off.
#[test]
fn the_arc_listens_and_the_comet_thinks() {
    assert_eq!(
        look(&on(Phase::Listening, 0.0, 0.0)).unwrap().arc,
        Some(0.75)
    );
    assert_eq!(look(&on(Phase::Armed, 0.0, 0.0)).unwrap().arc, Some(0.75));
    for phase in [Phase::Idle, Phase::Thinking, Phase::Speaking] {
        assert_eq!(look(&on(phase, 0.0, 0.0)).unwrap().arc, None, "{phase:?}");
    }
    assert!(look(&on(Phase::Thinking, 0.0, 0.0)).unwrap().comet);
    assert!(!look(&on(Phase::Speaking, 0.0, 0.0)).unwrap().comet);
    let off = FaceInputs {
        audio_enabled: false,
        ..on(Phase::Thinking, 0.0, 0.0)
    };
    let off = look(&off).unwrap();
    assert!(!off.comet && off.arc.is_none());
    assert!(
        close(off.rim, 0.22) && close(off.halo, 0.0),
        "asleep: a dim rim, no halo"
    );
    assert_eq!(
        off.ink,
        [118.0 / 255.0, 111.0 / 255.0, 100.0 / 255.0],
        "the page's grey ink"
    );
}

/// The ring wears the mood's ink; a face without a mood wears the steady one.
#[test]
fn the_ring_wears_the_moods_ink() {
    let calm = Triad {
        ink: [132, 208, 196],
        ember: [0; 3],
        field: [0; 3],
    };
    let moody = FaceInputs {
        mood: Some(calm),
        ..on(Phase::Listening, 0.0, 0.0)
    };
    assert_eq!(
        look(&moody).unwrap().ink,
        [132.0 / 255.0, 208.0 / 255.0, 196.0 / 255.0]
    );
    assert_eq!(
        look(&on(Phase::Listening, 0.0, 0.0)).unwrap().ink,
        [232.0 / 255.0, 196.0 / 255.0, 140.0 / 255.0]
    );
}

/// The switch is the page's: off, no ring; and an orb draws its own ring light, so a style that is not a face gets
/// none here.
#[test]
fn no_switch_no_ring_and_an_orb_has_its_own() {
    assert_eq!(
        look(&FaceInputs {
            ring: None,
            ..on(Phase::Listening, 0.2, 0.0)
        }),
        None
    );
    let orb = FaceInputs {
        style: crate::find("dither").unwrap(),
        ..on(Phase::Listening, 0.2, 0.0)
    };
    assert_eq!(look(&orb), None);
}

/// Only the comet moves, and Reduce Motion holds it at the top: a still ring asks for no frames.
#[test]
fn only_the_comet_asks_for_frames_and_reduce_motion_holds_it() {
    let thinking = look(&on(Phase::Thinking, 0.0, 0.0)).unwrap();
    assert!(moving(&thinking, false) && !moving(&thinking, true));
    for phase in [Phase::Idle, Phase::Listening, Phase::Armed, Phase::Speaking] {
        assert!(
            !moving(&look(&on(phase, 0.3, 0.3)).unwrap(), false),
            "{phase:?}"
        );
    }
    let turn = |now, reduced| uniforms(&thinking, 0.5, 2.0, now, reduced)[10];
    assert!(close(turn(0.9, false), 0.5) && close(turn(1.8, false), 0.0));
    assert_eq!(turn(0.9, true), 0.0);
    let still = uniforms(
        &look(&on(Phase::Idle, 0.0, 0.0)).unwrap(),
        0.5,
        2.0,
        0.9,
        false,
    );
    assert_eq!(still[10], -1.0, "no comet");
    assert_eq!(still[9], -1.0, "no arc");
}

#[test]
fn the_ring_fragment_is_valid_wgsl_with_its_entry_points() {
    let module = naga::front::wgsl::parse_str(RING_WGSL).expect("the ring's WGSL parses");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .expect("the ring's WGSL is valid");
    for entry in ["vs", "fs"] {
        assert!(
            module.entry_points.iter().any(|e| e.name == entry),
            "{entry}"
        );
    }
    naga::back::msl::write_string(
        &module,
        &info,
        &naga::back::msl::Options::default(),
        &naga::back::msl::PipelineOptions::default(),
    )
    .expect("and to Metal");
    assert_eq!(to_bytes(&[0.0; RING_FLOATS]).len(), RING_FLOATS * 4);
}
