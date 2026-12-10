//! A mood's palette on the faces.

use super::*;
use crate::faces::FACES;
use crate::{FaceInputs, OrbFace, Phase};

const CALM: Triad = Triad {
    ink: [132, 208, 196],
    ember: [48, 120, 116],
    field: [6, 14, 14],
};

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [96.0, 96.0];

fn display(rgb: [u8; 3]) -> [f32; 3] {
    rgb.map(|c| f32::from(c) / 255.0)
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-3)
}

/// The colour a face draws for its key after `seconds` of `inputs`.
fn drawn(inputs: &FaceInputs, key: &str, seconds: f64) -> [f32; 3] {
    let mut face = OrbFace::new(inputs, 0.0);
    let index = inputs
        .style
        .colors
        .iter()
        .position(|c| c.key == key)
        .unwrap_or_else(|| panic!("{} has no colour {key}", inputs.style.id));
    let mut now = 0.0;
    let mut color = [0.0; 3];
    for _ in 0..(seconds / DT).round() as usize {
        now += DT;
        color = face.step(inputs, now, RES).uniforms.color(index);
    }
    color
}

fn on(face: &crate::faces::Face, mood: Option<Triad>) -> FaceInputs {
    FaceInputs {
        style: face.style,
        phase: Phase::Listening,
        input: 0.4,
        mood,
        ..FaceInputs::default()
    }
}

/// Every face has a rule, and it names only colours the face declares.
#[test]
fn every_face_is_tinted_in_its_own_colour_keys() {
    for face in FACES {
        let tint = overrides(face.style.id, &CALM);
        assert!(!tint.is_empty(), "{} has no tint rule", face.style.id);
        for (key, _) in tint {
            assert!(
                face.style.colors.iter().any(|c| c.key == key),
                "{} has no colour {key}",
                face.style.id
            );
        }
    }
    assert!(
        overrides("dither", &CALM).is_empty(),
        "an orb is not a face"
    );
}

/// The steady palette is the faces' own colours: tinting by it changes nothing, so a host that always sends one
/// (steady, the schema's defaults) draws what it drew before.
#[test]
fn the_steady_palette_is_each_faces_own_colours() {
    let steady = Triad {
        ink: [232, 196, 140],
        ember: [180, 120, 48],
        field: [18, 10, 6],
    };
    // The ASCII face leans its eyes and screen toward a mood (its coat stays blue), so no palette is its own.
    for face in FACES
        .iter()
        .filter(|f| f.style.id.starts_with("cast/") && f.style.id != "cast/ascii")
    {
        for (key, rgb) in overrides(face.style.id, &steady) {
            let own = face.style.colors.iter().find(|c| c.key == key).unwrap();
            assert_eq!(
                crate::hex_rgb(own.default).map(|c| c.map(|v| (v * 255.0).round() as u8)),
                Some(rgb),
                "{} {key}",
                face.style.id
            );
        }
    }
}

#[test]
fn the_scanners_lamp_leans_toward_the_ink_as_the_page_mixes_it() {
    let scanner = overrides("scanner/scanner", &CALM);
    assert_eq!(scanner[0], ("accent", mix([255, 0, 0], CALM.ink, 0.62)));
    let bar = overrides("scanner/led", &CALM);
    assert_eq!(bar[0], ("accent", mix([255, 18, 8], CALM.ink, 0.6)));
    assert_eq!(scanner[1], ("field", CALM.field));
}

/// The palette reaches the face's uniforms, gliding in on the driver's spring; Reduce Motion lands it at once.
#[test]
fn a_mood_recolours_each_face_and_a_face_without_one_keeps_its_own() {
    for face in FACES {
        let key = overrides(face.style.id, &CALM)[0].0;
        let own = drawn(&on(face, None), key, 1.0);
        let want = display(overrides(face.style.id, &CALM)[0].1);
        let tinted = drawn(&on(face, Some(CALM)), key, 4.0);
        assert!(
            close(tinted, want),
            "{} {key}: {tinted:?} is not {want:?}",
            face.style.id
        );
        assert!(
            !close(own, want),
            "{} {key} already wore the calm palette",
            face.style.id
        );
        let still = FaceInputs {
            reduced_motion: true,
            ..on(face, Some(CALM))
        };
        assert!(
            close(drawn(&still, key, 0.1), want),
            "{} under Reduce Motion",
            face.style.id
        );
    }
}

/// The mic off fades the face to its grey whatever the mood says (the same grey for every mood).
#[test]
fn the_mic_off_fade_wins_over_the_mood() {
    for face in FACES {
        let key = overrides(face.style.id, &CALM)[0].0;
        let asleep = |mood| FaceInputs {
            audio_enabled: false,
            ..on(face, mood)
        };
        let calm = drawn(&asleep(Some(CALM)), key, 2.0);
        let none = drawn(&asleep(None), key, 2.0);
        assert!(
            close(calm, none),
            "{} {key}: asleep in a mood is not the grey",
            face.style.id
        );
    }
}

/// A new palette wakes a resting face; the same one does not.
#[test]
fn a_new_palette_wakes_a_resting_face() {
    let face = &FACES[4];
    let rest = |mood| {
        FaceInputs {
            phase: Phase::Idle,
            ..on(face, mood)
        }
        .rest_key()
    };
    assert_ne!(rest(None), rest(Some(CALM)));
    assert_eq!(rest(Some(CALM)), rest(Some(CALM)));
}

/// A mood that arrives and leaves moves the face, then it comes to rest again (0 frames idle).
#[test]
fn a_face_comes_to_rest_in_a_mood_and_after_it() {
    let face = &FACES[4];
    let mut run = OrbFace::new(&on(face, Some(CALM)), 0.0);
    let idle = |mood| FaceInputs {
        phase: Phase::Idle,
        ..on(face, mood)
    };
    let mut now = 0.0;
    let mut settled = false;
    for _ in 0..240 {
        now += DT;
        settled = run.step(&idle(Some(CALM)), now, RES).settled;
    }
    assert!(settled, "an idle face in a mood rests");
    let mut moved = false;
    for _ in 0..3 {
        now += DT;
        moved |= !run.step(&idle(None), now, RES).settled;
    }
    assert!(moved, "the mood leaving moves the face");
    for _ in 0..240 {
        now += DT;
        settled = run.step(&idle(None), now, RES).settled;
    }
    assert!(settled, "and it rests again");
}

/// The Iris wears the mood's ink and ember as the web Iris does (`moodPalette`), easing in over a third of a second,
/// without the host's tint pair; with no mood it keeps its own steady palette.
#[test]
fn the_iris_wears_the_moods_ink_and_ember() {
    let iris = |mood| FaceInputs {
        style: crate::IRIS,
        phase: Phase::Listening,
        input: 0.3,
        mood,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&iris(Some(CALM)), 0.0);
    let (mut now, mut out) = (0.0, None);
    for _ in 0..90 {
        now += DT;
        out = Some(face.step(&iris(Some(CALM)), now, RES));
    }
    let u = out.unwrap().uniforms;
    assert!(close(u.color(0), display(CALM.ink)), "{:?}", u.color(0));
    assert!(close(u.color(1), display(CALM.ember)), "{:?}", u.color(1));
    let mut plain = OrbFace::new(&iris(None), 0.0);
    let mut out = None;
    let mut now = 0.0;
    for _ in 0..90 {
        now += DT;
        out = Some(plain.step(&iris(None), now, RES));
    }
    let u = out.unwrap().uniforms;
    assert!(
        close(u.color(0), display([232, 196, 140])),
        "{:?}",
        u.color(0)
    );
    assert!(
        close(u.color(1), display([180, 120, 48])),
        "{:?}",
        u.color(1)
    );
}

/// The ASCII face's lean starts from its own eyes and screen, so tint.rs's two colours can never drift from the face's
/// schema (the brand's fox orange and ink).
#[test]
fn the_ascii_lean_starts_from_the_faces_own_colours() {
    let own = |key: &str| {
        let hex = crate::faces::ascii::ASCII
            .colors
            .iter()
            .find(|c| c.key == key)
            .expect("the colour")
            .default;
        crate::hex_rgb(hex).map(|c| c.map(|v| (v * 255.0).round() as u8))
    };
    assert_eq!(own("accent"), Some(ASCII_ACCENT), "the eyes are #ff7a3d");
    assert_eq!(own("field"), Some(ASCII_FIELD), "the screen is #080a22");
    assert_eq!(ASCII_ACCENT, [0xff, 0x7a, 0x3d]);
    assert_eq!(ASCII_FIELD, [0x08, 0x0a, 0x22]);
}
