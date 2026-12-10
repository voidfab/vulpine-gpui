//! The puppet-to-VRM expression map and the gaze, on an in-memory expression table (no model file).

use omuzaki_io_api::{ExpressionName, PresetExpression};
use vulpine_gpui_scene3d::avatar::{drive, Avatar, Gaze};

use super::{VrmAvatar, GAZE_LIMIT_DEG};

/// avatar-puppet.v1's eleven expressions, by their VRM 1.0 preset names.
const PUPPET: [&str; 11] = [
    "happy",
    "angry",
    "sad",
    "relaxed",
    "surprised",
    "blink",
    "aa",
    "ih",
    "ou",
    "ee",
    "oh",
];

fn names(list: &[&str]) -> Vec<ExpressionName> {
    list.iter()
        .map(|n| ExpressionName::parse(n).unwrap())
        .collect()
}

fn weight(a: &VrmAvatar, name: &str) -> f32 {
    a.weights()
        .find(|(n, _)| *n == name)
        .map(|(_, w)| w)
        .unwrap()
}

#[test]
fn every_puppet_expression_is_a_vrm_1_preset_the_avatar_takes() {
    let mut a = VrmAvatar::from_parts("m.vrm", names(&PUPPET), true);
    assert_eq!(a.morphs(), PUPPET);
    let frame: Vec<(&str, f32)> = PUPPET.iter().map(|n| (*n, 0.5)).collect();
    let out = drive(&mut a, &frame, None);
    assert_eq!((out.set, out.missing.len()), (11, 0));
    assert!(a.weights().all(|(_, w)| w == 0.5));
}

#[test]
fn a_vrm_0x_files_ids_resolve_and_surprised_is_named_missing() {
    // a 0.x import is normalized to 1.0 presets, except `surprised`, which 0.x has none of
    let mut a = VrmAvatar::from_parts(
        "tiger.vrm",
        names(&["happy", "sad", "relaxed", "aa"]),
        false,
    );
    let out = drive(
        &mut a,
        &[
            ("surprised", 1.0),
            ("Joy", 0.7),
            ("sorrow", 0.2),
            ("A", 1.0),
        ],
        None,
    );
    assert_eq!(out.set, 3);
    assert_eq!(out.missing, ["surprised"]);
    assert_eq!(weight(&a, "happy"), 0.7);
    assert_eq!(weight(&a, "sad"), 0.2);
    assert_eq!(weight(&a, "aa"), 1.0);
}

#[test]
fn a_custom_expression_is_set_by_its_own_name_and_weights_are_unit() {
    let mut a = VrmAvatar::from_parts("m.vrm", names(&["happy", "smug"]), false);
    assert!(a.set_morph("smug", 3.0));
    assert!(a.set_morph("happy", f32::NAN));
    assert!(!a.set_morph("Smug", 1.0), "custom names are case-sensitive");
    assert!(!a.set_morph("", 1.0));
    assert_eq!(weight(&a, "smug"), 1.0);
    assert_eq!(weight(&a, "happy"), 0.0);
    assert!(PresetExpression::parse("smug").is_none());
}

#[test]
fn the_gaze_is_taken_clamped_only_when_the_model_can_show_one() {
    let mut blind = VrmAvatar::from_parts("m.vrm", names(&["happy"]), false);
    assert!(!blind.set_gaze(Gaze {
        yaw_deg: 10.0,
        pitch_deg: 0.0
    }));
    let mut a = VrmAvatar::from_parts("m.vrm", names(&["happy"]), true);
    assert!(a.set_gaze(Gaze {
        yaw_deg: 400.0,
        pitch_deg: -80.0
    }));
    assert_eq!(
        a.gaze(),
        Gaze {
            yaw_deg: GAZE_LIMIT_DEG.0,
            pitch_deg: -GAZE_LIMIT_DEG.1
        }
    );
    assert!(a.set_gaze(Gaze {
        yaw_deg: f32::NAN,
        pitch_deg: 5.0
    }));
    assert_eq!(
        a.gaze(),
        Gaze {
            yaw_deg: 0.0,
            pitch_deg: 5.0
        }
    );
    assert!(a.clips().is_empty());
}

/// CoolTiger (CC0, VRM 0.x) read from `VRM_DIR`, the folder of sample VRMs the caller names; skipped where it is
/// unset or holds none. Never committed.
#[test]
fn a_real_vrm_loads_as_an_avatar_and_takes_the_puppets_words() {
    let Some(dir) = std::env::var_os("VRM_DIR").filter(|v| !v.is_empty()) else {
        eprintln!("skipped: VRM_DIR is not set");
        return;
    };
    let path = std::path::Path::new(&dir).join("283_CoolTiger.vrm");
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("skipped: {} is not there", path.display());
        return;
    };
    let mut a = VrmAvatar::load(&bytes, "283_CoolTiger.vrm").expect("the tiger loads");
    assert!(
        a.set_morph("happy", 0.8),
        "a 0.x Joy reads as happy: {:?}",
        a.morphs()
    );
    assert!(a.set_morph("aa", 1.0));
    let out = drive(&mut a, &[("surprised", 1.0)], None);
    assert_eq!(out.missing, ["surprised"], "0.x has no surprised");
    assert!(a.set_gaze(Gaze {
        yaw_deg: 20.0,
        pitch_deg: 5.0
    }));
}
