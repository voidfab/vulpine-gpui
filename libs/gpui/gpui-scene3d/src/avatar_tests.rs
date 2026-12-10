//! The two traits' director sides on fakes (the glTF avatar's own tests are in its loader crate).

use crate::avatar::{drive, unit_weight, Avatar, ClipInfo, Driven, Gaze, Play};
use crate::puppet::{drive_params, Param, Puppet2d, Set2d};

/// An avatar with two morphs and no gaze, recording what it was told.
#[derive(Default)]
struct Fake {
    weights: [f32; 2],
    played: Option<(usize, Play)>,
}

impl Avatar for Fake {
    type Error = String;

    fn load(bytes: &[u8], _name: &str) -> Result<Fake, String> {
        if bytes.is_empty() {
            Err("empty".into())
        } else {
            Ok(Fake::default())
        }
    }

    fn clips(&self) -> Vec<ClipInfo> {
        vec![ClipInfo {
            name: "wave".into(),
            seconds: 1.5,
        }]
    }

    fn play(&mut self, index: usize, play: Play) -> bool {
        let ok = index < self.clips().len();
        if ok {
            self.played = Some((index, play));
        }
        ok
    }

    fn morphs(&self) -> Vec<String> {
        vec!["happy".into(), "aa".into()]
    }

    fn set_morph(&mut self, name: &str, weight: f32) -> bool {
        match self.morphs().iter().position(|m| m == name) {
            Some(i) => {
                self.weights[i] = unit_weight(weight);
                true
            }
            None => false,
        }
    }

    fn set_gaze(&mut self, _gaze: Gaze) -> bool {
        false
    }
}

#[test]
fn the_director_sets_what_the_avatar_has_and_names_what_it_lacks() {
    assert!(Fake::load(b"", "none").is_err());
    let mut fake = Fake::load(b"x", "fake").unwrap();
    let driven = drive(
        &mut fake,
        &[("happy", 0.6), ("surprised", 1.0), ("aa", 2.0)],
        Some(Gaze {
            yaw_deg: 10.0,
            pitch_deg: 0.0,
        }),
    );
    assert_eq!(
        driven,
        Driven {
            set: 2,
            missing: vec!["surprised".into()],
            gazed: false,
        }
    );
    // clamped to 0..=1
    assert_eq!(fake.weights, [0.6, 1.0]);
    assert!(fake.play(0, Play::Loop));
    assert!(!fake.play(1, Play::Once));
    assert_eq!(fake.played, Some((0, Play::Loop)));
    // through a trait object too
    let dynamic: &mut dyn Avatar<Error = String> = &mut fake;
    assert_eq!(drive(dynamic, &[("aa", f32::NAN)], None).set, 1);
    assert_eq!(fake.weights[1], 0.0);
}

#[test]
fn a_weight_is_a_unit_and_a_nan_is_zero() {
    assert_eq!(unit_weight(-1.0), 0.0);
    assert_eq!(unit_weight(0.25), 0.25);
    assert_eq!(unit_weight(7.0), 1.0);
    assert_eq!(unit_weight(f32::NAN), 0.0);
}

/// A puppet of two parameters.
struct Two {
    params: Vec<Param>,
    values: Vec<f32>,
}

impl Puppet2d for Two {
    fn params(&self) -> Vec<Param> {
        self.params.clone()
    }

    fn set_param(&mut self, id: &str, value: f32) -> bool {
        match self.params.iter().position(|p| p.id == id) {
            Some(i) => {
                self.values[i] = self.params[i].clamp(value);
                true
            }
            None => false,
        }
    }

    fn param(&self, id: &str) -> Option<f32> {
        let i = self.params.iter().position(|p| p.id == id)?;
        Some(self.values[i])
    }
}

#[test]
fn a_puppet_takes_its_parameters_in_range_and_names_the_rest() {
    let angle = Param {
        id: "ParamAngleX".into(),
        min: -30.0,
        max: 30.0,
        default: 0.0,
    };
    let eye = Param {
        id: "ParamEyeLOpen".into(),
        min: 0.0,
        max: 1.0,
        default: 1.0,
    };
    let mut two = Two {
        values: vec![angle.default, eye.default],
        params: vec![angle, eye],
    };
    let set = drive_params(
        &mut two,
        &[
            ("ParamAngleX", 45.0),
            ("ParamEyeLOpen", f32::NAN),
            ("ParamMouthOpenY", 1.0),
        ],
    );
    assert_eq!(
        set,
        Set2d {
            set: 2,
            missing: vec!["ParamMouthOpenY".into()],
        }
    );
    assert_eq!(two.param("ParamAngleX"), Some(30.0));
    // a NaN is the rest value
    assert_eq!(two.param("ParamEyeLOpen"), Some(1.0));
    assert_eq!(two.param("ParamMouthOpenY"), None);
    assert_eq!(two.params().len(), 2);
}
