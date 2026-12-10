//! The shared puppeting contract on the puppet2d fox: the non-humanoid path. The fox has no VRM bones and no Live2D
//! standard parameters, so it keeps the contract's expression semantics and maps them by a recipe onto its own five
//! parameters, as the avatar spot check asked: the same picks, override table, director and gaze as the VRM and the
//! Live2D model.
//!
//! - A recipe ([`recipe`]) says where each parameter goes at a full pick, as a share of the way from its default
//!   toward its maximum (positive) or minimum (negative), Live2D's rule (`live2d/drive.rs`). Picks add, clamped.
//! - The gaze turns the face (`angle_x`, positive toward the viewer's right) by the whole aim: the fox has no eyes of
//!   its own to lead with, so the body's and the eyes' shares both land on the turn. It has no pitch parameter.

use vulpine_gpui_scene3d_gltf_vrm::avatar::face::Composed;
use vulpine_gpui_scene3d_gltf_vrm::avatar::gaze::GazePose;
use vulpine_gpui_scene3d_gltf_vrm::avatar::Expression;

use super::rig::Param;

/// The parameter the gaze turns.
pub const TURN: &str = "angle_x";

/// Where each fox parameter goes at a full pick of `expression` (a share of its range from the default, -1..=1).
pub fn recipe(expression: Expression) -> &'static [(&'static str, f32)] {
    match expression {
        Expression::Blink => &[("eye_open", -1.0)],
        Expression::Happy => &[("eye_open", -0.25), ("mouth_open", 0.15)],
        Expression::Angry => &[("ear", -0.5), ("eye_open", -0.2)],
        Expression::Sad => &[("ear", -1.0), ("eye_open", -0.3)],
        Expression::Relaxed => &[("ear", -0.2), ("eye_open", -0.4)],
        Expression::Surprised => &[("mouth_open", 0.5)],
        Expression::Aa => &[("mouth_open", 1.0)],
        Expression::Ih => &[("mouth_open", 0.35)],
        Expression::Ou => &[("mouth_open", 0.45)],
        Expression::Ee => &[("mouth_open", 0.45)],
        Expression::Oh => &[("mouth_open", 0.8)],
    }
}

/// `share` of the way from `p`'s default toward its maximum (positive) or minimum (negative), as an offset.
fn offset(p: &Param, share: f32) -> f32 {
    if share >= 0.0 {
        share * (p.max - p.default)
    } else {
        share * (p.default - p.min)
    }
}

/// `base` (one value per parameter) with the face's recipes and the gaze's turn added, each clamped to its range.
pub fn posed(params: &[Param], base: &[f32], face: &Composed, gaze: &GazePose) -> Vec<f32> {
    let mut out = base.to_vec();
    let mut touched = vec![false; out.len()];
    let index = |id: &str| params.iter().position(|p| p.id == id);
    for e in Expression::ALL {
        let w = face.get(e);
        if w <= 0.0 {
            continue;
        }
        for &(id, share) in recipe(e) {
            if let Some(i) = index(id)
                && let Some(v) = out.get_mut(i)
            {
                *v += w * offset(&params[i], share);
                touched[i] = true;
            }
        }
    }
    let yaw = gaze.aim().0;
    if yaw != 0.0
        && let Some(i) = index(TURN)
        && let Some(v) = out.get_mut(i)
    {
        *v += yaw;
        touched[i] = true;
    }
    for (i, v) in out.iter_mut().enumerate() {
        if touched[i] {
            let p = &params[i];
            *v = v.clamp(p.min.min(p.max), p.max.max(p.min));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::puppet2d::fox::fox;
    use vulpine_gpui_scene3d_gltf_vrm::avatar::face::compose;
    use vulpine_gpui_scene3d_gltf_vrm::avatar::{Expression, EXPRESSIONS};

    fn at(params: &[Param], values: &[f32], id: &str) -> f32 {
        values[params.iter().position(|p| p.id == id).expect("a fox param")]
    }

    #[test]
    fn the_fox_blinks_droops_talks_and_turns_from_the_shared_contract() {
        let rig = fox();
        let base = rig.defaults();
        let mut w = [0.0; EXPRESSIONS];
        w[Expression::Blink.index()] = 1.0;
        w[Expression::Sad.index()] = 1.0;
        w[Expression::Aa.index()] = 0.5;
        let face = compose(&w);
        let gaze = GazePose {
            eyes: (10.0, 0.0),
            body: [(0.0, 0.0), (0.0, 0.0), (0.0, 0.0), (8.0, 0.0)],
        };
        let out = posed(&rig.params, &base, &face, &gaze);
        // sad blends the blink out (the override table), so the eyes only take sad's own droop
        assert!(at(&rig.params, &out, "eye_open") > 0.5);
        assert_eq!(at(&rig.params, &out, "ear"), 0.0, "sad droops the ears");
        assert!((at(&rig.params, &out, "mouth_open") - 0.5).abs() < 1e-6);
        assert!(
            (at(&rig.params, &out, TURN) - 18.0).abs() < 1e-4,
            "the whole aim turns it"
        );
        // a plain blink shuts the eye; values stay in range
        let mut b = [0.0; EXPRESSIONS];
        b[Expression::Blink.index()] = 1.0;
        let shut = posed(&rig.params, &base, &compose(&b), &GazePose::default());
        assert_eq!(at(&rig.params, &shut, "eye_open"), 0.0);
        let far = GazePose {
            eyes: (90.0, 0.0),
            ..GazePose::default()
        };
        let turned = posed(&rig.params, &base, &compose(&[0.0; EXPRESSIONS]), &far);
        assert_eq!(
            at(&rig.params, &turned, TURN),
            30.0,
            "clamped to the fox's range"
        );
    }
}
