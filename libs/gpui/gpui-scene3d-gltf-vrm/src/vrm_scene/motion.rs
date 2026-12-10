//! Bounded local demonstrations, not imported clips or decision-model verbs.
//! Normalized humanoid rotations go onto the same base pose the gaze consumes.

use omuzaki_anim_api::{HumanoidBone, HumanoidPose};
use omuzaki_core::glam::Quat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routine {
    Idle,
    Wave,
    Reset,
    /// Idle life on or off from now (a window's switch).
    Life(Life),
    /// Play the scene's clip of this index looping (`None`: stop), crossfading.
    Clip(Option<usize>),
    /// A quick head twitch the spring bones answer (a fox's ears flick, hair tosses), the head tipped toward the
    /// character's `right` or left for [`FLICK_S`] and back exactly; it is laid last, over the motion playing, the clip
    /// and the breath, which go on under it, and starts on the first frame drawn after it arrives (from rest, however
    /// long the scene rested). Nothing under reduced motion.
    Flick {
        right: bool,
    },
}

/// Whether the avatar lives at rest. `Alive`: it breathes (a slow chest and shoulder rise, the hips a few millimetres)
/// and blinks on the director's schedule while nothing else drives it, drawn at [`LIFE_HZ`]; `Still` (the default): at
/// rest it draws nothing, the contract every resting view keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Life {
    #[default]
    Still,
    Alive,
}

/// Frames a second while only idle life moves (a breath needs no more; the GPU draws half of 60).
pub const LIFE_HZ: f64 = 30.0;
/// One breath, seconds (about 14 a minute, a resting adult's).
pub const BREATH_S: f32 = 4.2;
/// How long a [`Routine::Flick`] turns the head, seconds (quick enough that the springs lag and overshoot).
pub const FLICK_S: f32 = 0.32;
/// How far a flick tips the head at its height, radians (about 7 degrees; a sixth of it as a turn).
const FLICK_RAD: f32 = 0.12;

/// `pose` with the head tipped `t` seconds into a flick toward the character's `right` (or left): up and back on a sine
/// squared, so it starts and ends at rest without a step.
fn flicked(pose: &HumanoidPose, t: f32, right: bool) -> HumanoidPose {
    let x = (t / FLICK_S).clamp(0.0, 1.0);
    let s = (std::f32::consts::PI * x).sin();
    // VRM faces +Z: a turn about +Z tips the head's top toward -X, the character's right
    let angle = FLICK_RAD * s * s * if right { 1.0 } else { -1.0 };
    let mut out = *pose;
    out.set(
        HumanoidBone::Head,
        (Quat::from_rotation_z(angle)
            * Quat::from_rotation_y(angle / 6.0)
            * pose.get(HumanoidBone::Head))
        .normalize(),
    );
    out
}

/// `base` breathing at `t` seconds: the chest and upper chest pitch back a little on the in-breath, the shoulders rise,
/// the hips lift a few millimetres. Smooth and periodic, so a loop never steps.
pub fn breathe(base: &HumanoidPose, t: f32) -> HumanoidPose {
    let phase = (t / BREATH_S * std::f32::consts::TAU).sin();
    // in-breath 0..1, eased (a breath lingers at its top and bottom)
    let inhale = 0.5 + 0.5 * phase;
    let mut pose = *base;
    pose.hips_offset.y += 0.002 * inhale;
    for (bone, rotation) in [
        (HumanoidBone::Chest, Quat::from_rotation_x(-0.020 * inhale)),
        (
            HumanoidBone::UpperChest,
            Quat::from_rotation_x(-0.012 * inhale),
        ),
        (
            HumanoidBone::LeftShoulder,
            Quat::from_rotation_z(0.030 * inhale),
        ),
        (
            HumanoidBone::RightShoulder,
            Quat::from_rotation_z(-0.030 * inhale),
        ),
    ] {
        pose.set(bone, (rotation * base.get(bone)).normalize());
    }
    pose
}

#[derive(Default)]
pub(super) struct Player {
    playing: Option<(Routine, f64)>,
    /// A flick over the motion playing (toward the right; when it started, `None` until its first frame).
    flick: Option<(bool, Option<f64>)>,
}

impl Player {
    pub(super) fn start(&mut self, motion: Routine, now: f64, reduced: bool) {
        if let Routine::Flick { right } = motion {
            // started by the first frame drawn: the stage's time from before that frame would step it by the frame's dt
            self.flick = (!reduced).then_some((right, None));
            return;
        }
        if motion == Routine::Reset {
            self.flick = None;
        }
        self.playing =
            (!reduced && matches!(motion, Routine::Idle | Routine::Wave)).then_some((motion, now));
    }

    /// `pose` with the flick under way laid over it, and whether it still runs. The stage lays it last (over the
    /// motion, the clip and the breath, so a clip's head track never erases it); a flick that has just arrived starts
    /// here, at this frame's own time, so its first frame is at rest.
    pub(super) fn flick(&mut self, pose: &HumanoidPose, now: f64) -> (HumanoidPose, bool) {
        let Some((right, start)) = &mut self.flick else {
            return (*pose, false);
        };
        let right = *right;
        let t = (now - *start.get_or_insert(now)).max(0.0) as f32;
        if t >= FLICK_S {
            self.flick = None;
            return (*pose, false);
        }
        (flicked(pose, t, right), true)
    }

    /// Whether the motion playing or a flick (one waiting for its first frame too) needs another frame; it starts
    /// neither.
    pub(super) fn active(&mut self, base: &HumanoidPose, now: f64) -> bool {
        let flicking = match self.flick {
            Some((_, None)) => true,
            Some((_, Some(start))) => ((now - start) as f32) < FLICK_S,
            None => false,
        };
        self.pose(base, now).1 || flicking
    }

    /// Returns the sampled pose of the motion playing (idle, wave) and whether another frame is needed.
    pub(super) fn pose(&mut self, base: &HumanoidPose, now: f64) -> (HumanoidPose, bool) {
        let Some((motion, start)) = self.playing else {
            return (*base, false);
        };
        let t = (now - start).max(0.0) as f32;
        if t >= 3.0 {
            self.playing = None;
            return (*base, false);
        }
        // Smooth onset and release: neither the shoulder nor wrist snaps at a boundary.
        let smooth = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        let envelope = smooth(t / 0.6) * smooth((3.0 - t) / 0.6);
        let mut pose = *base;
        match motion {
            Routine::Wave => {
                for (bone, rotation) in [
                    (
                        HumanoidBone::RightUpperArm,
                        Quat::from_rotation_z(-0.60 * envelope),
                    ),
                    (
                        HumanoidBone::RightLowerArm,
                        Quat::from_rotation_y(1.10 * envelope),
                    ),
                    (
                        HumanoidBone::RightHand,
                        Quat::from_rotation_x(0.25 * envelope * (t * 10.0).sin()),
                    ),
                ] {
                    pose.set(bone, (rotation * base.get(bone)).normalize());
                }
            }
            Routine::Idle => {
                pose.hips_offset.y += 0.003 * envelope * (t * 2.1).sin().powi(2);
                pose.set(
                    HumanoidBone::Chest,
                    (Quat::from_rotation_x(0.018 * envelope * (t * 2.1).sin())
                        * base.get(HumanoidBone::Chest))
                    .normalize(),
                );
            }
            Routine::Reset | Routine::Life(_) | Routine::Clip(_) | Routine::Flick { .. } => {}
        }
        (pose, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_breath_lifts_the_chest_and_shoulders_and_loops_without_a_step() {
        let base = HumanoidPose::REST;
        let top = breathe(&base, BREATH_S * 0.25);
        let bottom = breathe(&base, BREATH_S * 0.75);
        for bone in [
            HumanoidBone::Chest,
            HumanoidBone::LeftShoulder,
            HumanoidBone::RightShoulder,
        ] {
            assert!(
                top.get(bone).angle_between(base.get(bone)) > 0.01,
                "{bone:?} at the top"
            );
            assert!(
                bottom.get(bone).angle_between(base.get(bone)) < 1e-4,
                "{bone:?} at the bottom"
            );
            assert!(top.get(bone).is_normalized());
        }
        assert!(top.hips_offset.y > 0.0015 && top.hips_offset.y < 0.003);
        // the arms, the head and the legs are left to whatever else drives them
        for bone in [
            HumanoidBone::Head,
            HumanoidBone::LeftUpperArm,
            HumanoidBone::LeftUpperLeg,
        ] {
            assert_eq!(top.get(bone), base.get(bone), "{bone:?}");
        }
        // one period later it is the same pose: the loop never steps
        let a = breathe(&base, 1.3);
        let b = breathe(&base, 1.3 + BREATH_S);
        for bone in [HumanoidBone::Chest, HumanoidBone::LeftShoulder] {
            assert!(a.get(bone).angle_between(b.get(bone)) < 1e-3, "{bone:?}");
        }
    }

    #[test]
    fn a_flick_tips_the_head_over_the_motion_playing_then_returns_it_exactly() {
        let base = HumanoidPose::REST;
        let mut p = Player::default();
        p.start(Routine::Idle, 0.0, false);
        p.start(Routine::Flick { right: true }, 1.0, false);
        // its first frame starts it
        frame(&mut p, &base, 1.0);
        let mid = 1.0 + f64::from(FLICK_S) / 2.0;
        let (right, active) = frame(&mut p, &base, mid);
        assert!(active);
        let head = |pose: &HumanoidPose| pose.get(HumanoidBone::Head);
        assert!(
            head(&right).angle_between(head(&base)) > 0.1,
            "{:?}",
            head(&right)
        );
        // the breath under it goes on, the arms are untouched
        let (breath, _) = {
            let mut q = Player::default();
            q.start(Routine::Idle, 0.0, false);
            q.pose(&base, mid)
        };
        assert_eq!(
            right.get(HumanoidBone::Chest),
            breath.get(HumanoidBone::Chest)
        );
        assert_eq!(
            right.get(HumanoidBone::LeftUpperArm),
            base.get(HumanoidBone::LeftUpperArm)
        );
        // the other side tips the other way
        let mut q = Player::default();
        q.start(Routine::Flick { right: false }, 1.0, false);
        frame(&mut q, &base, 1.0);
        let (left, _) = frame(&mut q, &base, mid);
        assert!(head(&left).angle_between(head(&right)) > 0.2);
        // over by FLICK_S: the head back exactly, the breath still playing, then nothing
        let (after, active) = frame(&mut p, &base, 1.0 + f64::from(FLICK_S) + 0.01);
        assert_eq!(head(&after), head(&base));
        assert!(active, "the breath under it still plays");
        assert_eq!(frame(&mut p, &base, 3.5), (base, false));
        // the left one is over at its time too, with nothing under it
        assert_eq!(
            frame(&mut q, &base, 1.001 + f64::from(FLICK_S)),
            (base, false)
        );
    }

    /// One frame's pose as the stage builds it: the motion playing, then the flick laid over it.
    fn frame(p: &mut Player, base: &HumanoidPose, now: f64) -> (HumanoidPose, bool) {
        let (pose, playing) = p.pose(base, now);
        let (pose, flicking) = p.flick(&pose, now);
        (pose, playing || flicking)
    }

    /// The first frame after a flick arrives, as the stage draws it: the flick arrives at the stage's time before the
    /// frame (the draw asks whether a motion is active then), the frame samples at that time plus its dt (after a rest
    /// the first dt is the ease's cap, 0.1 s).
    fn first_frame_after(
        p: &mut Player,
        base: &HumanoidPose,
        arrived: f64,
        dt: f64,
    ) -> HumanoidPose {
        assert!(
            p.active(base, arrived),
            "a flick waiting for its first frame asks for one"
        );
        frame(p, base, arrived + dt).0
    }

    #[test]
    fn a_flick_after_a_rest_starts_from_rest_on_its_first_frame() {
        // The flick was started at the stage time from before the frame, and the first frame after a rest steps 0.1 s,
        // so the head jumped about 5 degrees in one frame
        let base = HumanoidPose::REST;
        let mut p = Player::default();
        p.start(Routine::Flick { right: true }, 10.0, false);
        let first = first_frame_after(&mut p, &base, 10.0, 0.1);
        let angle = first
            .get(HumanoidBone::Head)
            .angle_between(base.get(HumanoidBone::Head));
        assert!(
            angle < 0.2 * FLICK_RAD,
            "the first frame tipped the head {angle} rad"
        );
        // and the next frame, a normal 60th of a second on, moves it a little, not a jump
        let (second, _) = frame(&mut p, &base, 10.1 + 1.0 / 60.0);
        let step = second
            .get(HumanoidBone::Head)
            .angle_between(first.get(HumanoidBone::Head));
        assert!(
            step > 0.0 && step < 0.2 * FLICK_RAD,
            "the second frame stepped {step} rad"
        );
    }

    #[test]
    fn a_flick_under_reduced_motion_or_after_a_reset_draws_nothing() {
        let base = HumanoidPose::REST;
        let mut p = Player::default();
        p.start(Routine::Flick { right: true }, 0.0, true);
        assert!(!p.active(&base, 0.0));
        assert_eq!(frame(&mut p, &base, 0.1), (base, false));
        p.start(Routine::Flick { right: true }, 1.0, false);
        p.start(Routine::Reset, 1.05, false);
        assert!(!p.active(&base, 1.05));
        assert_eq!(frame(&mut p, &base, 1.1), (base, false));
    }

    #[test]
    fn a_life_switch_is_not_a_played_motion() {
        let mut p = Player::default();
        p.start(Routine::Life(Life::Alive), 0.0, false);
        assert_eq!(
            p.pose(&HumanoidPose::REST, 0.5),
            (HumanoidPose::REST, false)
        );
    }

    #[test]
    fn wave_moves_actual_arm_and_wrist_rotations_then_returns_exactly_to_base() {
        let base = HumanoidPose::REST;
        let mut p = Player::default();
        p.start(Routine::Wave, 10.0, false);
        assert_eq!(p.pose(&base, 10.0).0, base);
        let (pose, active) = p.pose(&base, 11.0);
        assert!(active);
        for bone in [
            HumanoidBone::RightUpperArm,
            HumanoidBone::RightLowerArm,
            HumanoidBone::RightHand,
        ] {
            assert!(pose.get(bone).angle_between(base.get(bone)) > 0.05);
            assert!(pose.get(bone).is_normalized());
        }
        assert_eq!(
            pose.get(HumanoidBone::LeftUpperArm),
            base.get(HumanoidBone::LeftUpperArm)
        );
        assert_eq!(p.pose(&base, 13.0), (base, false));
    }

    #[test]
    fn reset_interruption_and_reduced_motion_have_no_lingering_pose() {
        let base = HumanoidPose::REST;
        let mut p = Player::default();
        p.start(Routine::Wave, 0.0, false);
        p.start(Routine::Reset, 1.0, false);
        assert_eq!(p.pose(&base, 1.0), (base, false));
        p.start(Routine::Wave, 2.0, true);
        assert_eq!(p.pose(&base, 2.1), (base, false));
        p.start(Routine::Idle, 3.0, false);
        assert_ne!(p.pose(&base, 4.0).0, base);
        assert_eq!(p.pose(&base, 6.0), (base, false));
    }
}
