//! What each shared [`Expression`] is on a VRM: its VRM preset and the ARKit channels omuzaki's preparation composes
//! from it. The expression itself is in the shared puppeting contract (`crate::avatar`), so a
//! Live2D or puppet2d scene names it without linking omuzaki; these two maps stay here, beside the one renderer that
//! needs them. The gaze's eye channels live here too.

use omuzaki_anim_api::{Channel, ChannelBuf};
use omuzaki_io_api::PresetExpression;

use crate::avatar::gaze::GazePose;
use crate::avatar::Expression;

impl Expression {
    /// The VRM preset the expression is (its [`question`](Expression::question) is the preset's VRM 1.0 name).
    pub fn preset(self) -> PresetExpression {
        match self {
            Expression::Blink => PresetExpression::Blink,
            Expression::Happy => PresetExpression::Happy,
            Expression::Aa => PresetExpression::Aa,
            Expression::Angry => PresetExpression::Angry,
            Expression::Sad => PresetExpression::Sad,
            Expression::Relaxed => PresetExpression::Relaxed,
            Expression::Surprised => PresetExpression::Surprised,
            Expression::Ih => PresetExpression::Ih,
            Expression::Ou => PresetExpression::Ou,
            Expression::Ee => PresetExpression::Ee,
            Expression::Oh => PresetExpression::Oh,
        }
    }

    /// The ARKit channels the expression drives on a model without its preset, each at the pick's weight: the
    /// channels omuzaki's preparation composes from the preset (`prepare/arkit.rs`'s rules). Relaxed, surprised and
    /// ih have none.
    pub fn channels(self) -> &'static [Channel] {
        match self {
            Expression::Blink => &[Channel::EYE_BLINK_LEFT, Channel::EYE_BLINK_RIGHT],
            Expression::Happy => &[Channel::MOUTH_SMILE_LEFT, Channel::MOUTH_SMILE_RIGHT],
            Expression::Aa => &[Channel::JAW_OPEN],
            Expression::Angry => &[Channel::BROW_DOWN_LEFT, Channel::BROW_DOWN_RIGHT],
            Expression::Sad => &[Channel::BROW_INNER_UP],
            Expression::Ou => &[Channel::MOUTH_PUCKER],
            Expression::Ee => &[Channel::MOUTH_STRETCH_LEFT, Channel::MOUTH_STRETCH_RIGHT],
            Expression::Oh => &[Channel::MOUTH_FUNNEL],
            Expression::Relaxed | Expression::Surprised | Expression::Ih => &[],
        }
    }
}

/// The eyes' share of a gaze on the ARKit `eyeLook*` channels (offsets from straight ahead when no look-at goal is set,
/// omuzaki's `ik.rs`). Yaw is positive toward the character's left (+X, the viewer's right): the left eye looks out,
/// the right eye in. Each channel is the angle over the eyes' reach, `0..=1`.
pub fn eye_channels(
    pose: &GazePose,
    reach_yaw_deg: f32,
    reach_pitch_deg: f32,
    channels: &mut ChannelBuf,
) {
    let (yaw, pitch) = pose.eyes;
    let x = (yaw / reach_yaw_deg.max(f32::EPSILON)).clamp(-1.0, 1.0);
    let y = (pitch / reach_pitch_deg.max(f32::EPSILON)).clamp(-1.0, 1.0);
    let (left, right) = (x.max(0.0), (-x).max(0.0));
    channels.set(Channel::EYE_LOOK_OUT_LEFT, left);
    channels.set(Channel::EYE_LOOK_IN_RIGHT, left);
    channels.set(Channel::EYE_LOOK_IN_LEFT, right);
    channels.set(Channel::EYE_LOOK_OUT_RIGHT, right);
    let (up, down) = (y.max(0.0), (-y).max(0.0));
    channels.set(Channel::EYE_LOOK_UP_LEFT, up);
    channels.set(Channel::EYE_LOOK_UP_RIGHT, up);
    channels.set(Channel::EYE_LOOK_DOWN_LEFT, down);
    channels.set(Channel::EYE_LOOK_DOWN_RIGHT, down);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_question_is_its_vrm_preset_s_name() {
        for e in Expression::ALL {
            assert_eq!(e.question(), e.preset().as_str(), "{e:?}");
        }
    }

    #[test]
    fn a_gaze_to_the_viewer_s_right_turns_the_left_eye_out_and_the_right_eye_in() {
        let pose = GazePose {
            eyes: (6.0, -5.0),
            ..GazePose::default()
        };
        let mut channels = ChannelBuf::NEUTRAL;
        eye_channels(&pose, 12.0, 10.0, &mut channels);
        assert!((channels.get(Channel::EYE_LOOK_OUT_LEFT) - 0.5).abs() < 1e-6);
        assert!((channels.get(Channel::EYE_LOOK_IN_RIGHT) - 0.5).abs() < 1e-6);
        assert_eq!(channels.get(Channel::EYE_LOOK_IN_LEFT), 0.0);
        assert!((channels.get(Channel::EYE_LOOK_DOWN_LEFT) - 0.5).abs() < 1e-6);
        assert_eq!(channels.get(Channel::EYE_LOOK_UP_RIGHT), 0.0);
    }

    #[test]
    fn the_gaze_turns_the_head_toward_plus_x_and_pitches_it_up() {
        use omuzaki_anim_api::{HumanoidBone, HumanoidPose};
        use omuzaki_core::glam::Vec3;

        let rest = HumanoidPose::REST;
        let posed =
            super::super::stage::gazed(&rest, &[(0.0, 0.0), (0.0, 0.0), (0.0, 0.0), (30.0, 20.0)]);
        let forward = posed.get(HumanoidBone::Head) * Vec3::Z;
        assert!(forward.x > 0.4, "yaw toward +X: {forward:?}");
        assert!(forward.y > 0.3, "pitch up: {forward:?}");
        // untouched bones keep the base
        assert_eq!(
            posed.get(HumanoidBone::Spine),
            rest.get(HumanoidBone::Spine)
        );
        // no gaze: the base itself
        assert_eq!(super::super::stage::gazed(&rest, &[(0.0, 0.0); 4]), rest);
    }
}
