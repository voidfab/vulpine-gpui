//! The bone gaze route (VRM 1.0 `lookAt.md`, type `bone`): the eyes' share of a gaze turns the eye bones through the
//! file's range maps. omuzaki's preparation chooses this route for a model whose look-at is bone type (or absent) and
//! that has both eye bones (`prepare/avatar/gaze.rs`), and then its evaluator drives no gaze expression, so without
//! this the eyes of most VRoid-made models never move. omuzaki-stage's own bone route was left out with the stage
//! (`stage.rs`); this is it, on the channels the scene already writes (`eye_channels`).
//!
//! Each `eyeLook*` channel is a look of `0..=1` (1 = [`look_degrees`]`(1)`, 40 degrees, omuzaki's unit); the range map
//! of its direction turns that gaze angle into the eye's rotation, degrees: the inner map for an eye turning toward
//! the nose, the outer one away from it, the vertical maps up and down. Both eyes turn about their own rest in the
//! normalized space (+Y up, +Z ahead, +X the character's left): a yaw about Y, then a pitch about -X.

use omuzaki_anim_api::{Channel, ChannelBuf, HumanoidBone, HumanoidPose};
use omuzaki_avatar_api::gaze::{look_degrees, map_range, AvatarGaze, AvatarLookAt};
use omuzaki_core::glam::Quat;
use omuzaki_io_api::LookAtKind;

/// One eye's turn, degrees: yaw positive toward the character's left (+X), pitch positive up.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EyeTurn {
    pub yaw: f32,
    pub pitch: f32,
}

impl EyeTurn {
    /// The local rotation of an eye bone whose rest is the identity.
    pub fn rotation(self) -> Quat {
        Quat::from_rotation_y(self.yaw.to_radians())
            * Quat::from_rotation_x(-self.pitch.to_radians())
    }
}

/// The look-at an avatar's eye bones follow: `Some` only on the bone route (the file's maps, or the bone defaults for
/// a file with none).
pub fn bone_route(gaze: AvatarGaze, look_at: Option<AvatarLookAt>) -> Option<AvatarLookAt> {
    (gaze == AvatarGaze::Bone)
        .then(|| look_at.unwrap_or(AvatarLookAt::default_for(LookAtKind::Bone)))
}

/// The left and right eyes' turns for the `eyeLook*` channels in `channels`, through `look_at`'s range maps.
pub fn eye_turns(look_at: &AvatarLookAt, channels: &ChannelBuf) -> (EyeTurn, EyeTurn) {
    let mapped = |map, channel| map_range(map, look_degrees(channels.get(channel)));
    let pitch = |up, down| mapped(look_at.vertical_up, up) - mapped(look_at.vertical_down, down);
    // the left eye's outer side is +X, the right eye's inner side is +X
    let left = EyeTurn {
        yaw: mapped(look_at.horizontal_outer, Channel::EYE_LOOK_OUT_LEFT)
            - mapped(look_at.horizontal_inner, Channel::EYE_LOOK_IN_LEFT),
        pitch: pitch(Channel::EYE_LOOK_UP_LEFT, Channel::EYE_LOOK_DOWN_LEFT),
    };
    let right = EyeTurn {
        yaw: mapped(look_at.horizontal_inner, Channel::EYE_LOOK_IN_RIGHT)
            - mapped(look_at.horizontal_outer, Channel::EYE_LOOK_OUT_RIGHT),
        pitch: pitch(Channel::EYE_LOOK_UP_RIGHT, Channel::EYE_LOOK_DOWN_RIGHT),
    };
    (left, right)
}

/// `pose` with both eye bones turned by `turns` (on top of whatever the pose gave them).
pub fn turned(pose: &HumanoidPose, (left, right): (EyeTurn, EyeTurn)) -> HumanoidPose {
    let mut out = *pose;
    for (bone, turn) in [
        (HumanoidBone::LeftEye, left),
        (HumanoidBone::RightEye, right),
    ] {
        out.set(bone, (turn.rotation() * pose.get(bone)).normalize());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::gaze::GazePose;
    use crate::vrm_scene::eye_channels;
    use omuzaki_core::glam::Vec3;

    fn bone_defaults() -> AvatarLookAt {
        AvatarLookAt::default_for(LookAtKind::Bone)
    }

    #[test]
    fn only_the_bone_route_turns_eye_bones() {
        assert!(bone_route(AvatarGaze::Bone, None).is_some());
        for other in [
            AvatarGaze::NativeArkit,
            AvatarGaze::Presets,
            AvatarGaze::Inert,
        ] {
            assert_eq!(bone_route(other, Some(bone_defaults())), None, "{other:?}");
        }
    }

    #[test]
    fn a_gaze_to_the_character_s_left_turns_both_eyes_toward_plus_x_through_the_range_maps() {
        // a gaze at the eyes' full reach to the character's left and up: each channel at 1, a full 40 degree look
        let pose = GazePose {
            eyes: (12.0, 10.0),
            ..GazePose::default()
        };
        let mut channels = ChannelBuf::NEUTRAL;
        eye_channels(&pose, 12.0, 10.0, &mut channels);
        let (left, right) = eye_turns(&bone_defaults(), &channels);
        // the bone defaults map 90 degrees of gaze to 10 of eye: 40 -> 4.44
        let want = 40.0 / 90.0 * 10.0;
        for (side, turn) in [("left", left), ("right", right)] {
            assert!((turn.yaw - want).abs() < 1e-4, "{side}: {turn:?}");
            assert!((turn.pitch - want).abs() < 1e-4, "{side}: {turn:?}");
            let ahead = turn.rotation() * Vec3::Z;
            assert!(
                ahead.x > 0.05 && ahead.y > 0.05,
                "{side} looks left and up: {ahead:?}"
            );
        }
        // straight ahead: no turn at all
        let (left, right) = eye_turns(&bone_defaults(), &ChannelBuf::NEUTRAL);
        assert_eq!((left, right), (EyeTurn::default(), EyeTurn::default()));
    }

    #[test]
    fn the_inner_and_outer_maps_are_each_eye_s_own() {
        let mut look_at = bone_defaults();
        look_at.horizontal_inner.output_scale = 20.0;
        look_at.horizontal_outer.output_scale = 5.0;
        let mut channels = ChannelBuf::NEUTRAL;
        // looking to the character's right: the left eye turns in (toward the nose), the right eye out
        eye_channels(
            &GazePose {
                eyes: (-12.0, 0.0),
                ..GazePose::default()
            },
            12.0,
            10.0,
            &mut channels,
        );
        let (left, right) = eye_turns(&look_at, &channels);
        assert!((left.yaw + 40.0 / 90.0 * 20.0).abs() < 1e-4, "{left:?}");
        assert!((right.yaw + 40.0 / 90.0 * 5.0).abs() < 1e-4, "{right:?}");
    }

    #[test]
    fn the_turn_lands_on_the_eye_bones_only() {
        let base = HumanoidPose::REST;
        let turn = EyeTurn {
            yaw: 8.0,
            pitch: -3.0,
        };
        let posed = turned(&base, (turn, turn));
        for eye in [HumanoidBone::LeftEye, HumanoidBone::RightEye] {
            assert!(posed.get(eye).angle_between(base.get(eye)) > 0.1_f32.to_radians());
        }
        assert_eq!(posed.get(HumanoidBone::Head), base.get(HumanoidBone::Head));
        assert_eq!(turned(&base, Default::default()), base);
    }
}
