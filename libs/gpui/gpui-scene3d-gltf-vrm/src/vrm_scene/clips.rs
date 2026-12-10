//! VRM animation clips on the VRM scene. A [`Vrma`] (the loader's `.vrma` reader: rotations already in VRM's normalized
//! space) is bound once to the model (its bones by name, its hips' motion scaled by the model's hips height over the
//! clip's), then played looping on the scene's clock and crossfaded: starting, switching or stopping a clip blends from
//! the pose last drawn over [`CROSSFADE_S`], so nothing snaps.
//!
//! A clip replaces the rotations of the bones it names on the scene's base pose (the arms at ease) and leaves the
//! others to the base; the gaze, the breath and the springs are laid on after it, as on any pose.

use crate::vrma::{Sample, Vrma};
use omuzaki_anim_api::{HumanoidBone, HumanoidPose};
use omuzaki_core::glam::{Quat, Vec3};

/// How long a clip takes to blend in or out, seconds.
pub const CROSSFADE_S: f64 = 0.4;

/// A clip bound to one model.
struct Bound {
    clip: Vrma,
    bones: Vec<Option<HumanoidBone>>,
    hips_scale: f32,
}

/// The scene's clip library and what plays.
#[derive(Default)]
pub(super) struct Clips {
    library: Vec<Bound>,
    /// The clip playing and when it started, on the scene's clock.
    playing: Option<(usize, f64)>,
    /// The pose a crossfade starts from and when it started.
    fade: Option<(HumanoidPose, f64)>,
    sample: Sample,
    /// The pose the last frame drew (the next fade's start; `None` before the first frame).
    last: Option<HumanoidPose>,
}

impl Clips {
    /// `library` bound to a model whose rest hips stand `hips_height` metres up.
    pub(super) fn new(library: Vec<Vrma>, hips_height: f32) -> Clips {
        let library = library
            .into_iter()
            .map(|clip| Bound {
                bones: clip.bones().map(HumanoidBone::from_name).collect(),
                hips_scale: if clip.rest_hips_height() > 0.05 {
                    hips_height / clip.rest_hips_height()
                } else {
                    1.0
                },
                clip,
            })
            .collect();
        Clips {
            library,
            ..Clips::default()
        }
    }

    /// The clips' names, in library order.
    pub(super) fn names(&self) -> Vec<String> {
        self.library.iter().map(|b| b.clip.name.clone()).collect()
    }

    /// Plays clip `which` looping from `now` (`None`: stops), crossfading from the pose last drawn. An index past the
    /// library stops too.
    pub(super) fn play(&mut self, which: Option<usize>, now: f64) {
        let which = which.filter(|i| *i < self.library.len());
        if which == self.playing.map(|(i, _)| i) {
            return;
        }
        self.fade = self.last.map(|pose| (pose, now));
        self.playing = which.map(|i| (i, now));
    }

    /// Whether a clip plays or a fade runs at `now`.
    pub(super) fn active(&self, now: f64) -> bool {
        self.playing.is_some() || self.fade.is_some_and(|(_, at)| now - at < CROSSFADE_S)
    }

    /// `base` with the clip at `now` laid on, blended in from the last fade's start.
    pub(super) fn pose(&mut self, base: &HumanoidPose, now: f64) -> HumanoidPose {
        let mut pose = *base;
        if let Some((i, start)) = self.playing {
            let bound = &self.library[i];
            let length = f64::from(bound.clip.duration).max(1e-3);
            let t = (now - start).rem_euclid(length) as f32;
            bound.clip.sample(t, &mut self.sample);
            for (bone, q) in bound.bones.iter().zip(&self.sample.rotations) {
                if let Some(bone) = bone {
                    pose.set(*bone, Quat::from_array(*q).normalize());
                }
            }
            if let Some(h) = self.sample.hips {
                pose.hips_offset += Vec3::from_array(h) * bound.hips_scale;
            }
        }
        if let Some((from, at)) = self.fade {
            let s = ((now - at) / CROSSFADE_S).clamp(0.0, 1.0) as f32;
            if s >= 1.0 {
                self.fade = None;
            } else {
                pose = from.lerp(&pose, s * s * (3.0 - 2.0 * s));
            }
        }
        // every frame's pose is the next fade's start, the base's too: a clip started from rest blends in
        self.last = Some(pose);
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::vrma::{idle_vrma, left_arm_motion};

    fn idle() -> Clips {
        Clips::new(
            vec![Vrma::read(&idle_vrma()).expect("the fixture VRMA")],
            0.95 * 0.5,
        )
    }

    #[test]
    fn a_clip_crossfades_in_loops_and_crossfades_out_to_the_base() {
        let base = HumanoidPose::REST;
        let mut clips = idle();
        assert_eq!(clips.names(), ["idle"]);
        // nothing plays: the base, nothing active
        assert_eq!(clips.pose(&base, 0.0), base);
        assert!(!clips.active(0.0));
        clips.play(Some(0), 1.0);
        // at its start the base is still drawn (the fade from rest begins there), half-way the arm is between, and
        // past the crossfade the clip is drawn whole
        assert_eq!(clips.pose(&base, 1.0), base);
        let arm_at = |p: &HumanoidPose| p.get(HumanoidBone::LeftUpperArm);
        let between =
            arm_at(&clips.pose(&base, 1.0 + CROSSFADE_S / 2.0)).angle_between(arm_at(&base));
        let first = clips.pose(&base, 1.0 + CROSSFADE_S);
        let arm = arm_at(&first);
        let whole = arm.angle_between(arm_at(&base));
        assert!(
            between > 0.3 * whole && between < 0.7 * whole,
            "{between} of {whole}"
        );
        let t = CROSSFADE_S as f32;
        assert!(arm.angle_between(Quat::from_array(left_arm_motion(t))) < 0.02);
        // a loop later it is the same pose again
        let again = clips.pose(&base, 1.0 + CROSSFADE_S + 4.0);
        assert!(again.get(HumanoidBone::LeftUpperArm).angle_between(arm) < 1e-3);
        // bones the clip does not name keep the base
        assert_eq!(
            first.get(HumanoidBone::LeftFoot),
            base.get(HumanoidBone::LeftFoot)
        );
        // the hips bob scaled to the model: the clip's 4 mm on 0.95 m hips is 2 mm on these
        let mid = clips.pose(&base, 1.0 + 2.0);
        assert!(
            (mid.hips_offset.y - 0.002).abs() < 1e-4,
            "{:?}",
            mid.hips_offset
        );
        // stop: it fades back to the base over CROSSFADE_S, never a snap
        clips.play(None, 6.0);
        assert!(clips.active(6.0));
        let held = clips.last.expect("the last drawn pose");
        let half = clips.pose(&base, 6.0 + CROSSFADE_S / 2.0);
        let gap = |p: &HumanoidPose| {
            p.get(HumanoidBone::LeftUpperArm)
                .angle_between(base.get(HumanoidBone::LeftUpperArm))
        };
        assert!(
            gap(&half) > 0.2 && gap(&half) < gap(&held) - 0.2,
            "half way: {}",
            gap(&half)
        );
        assert_eq!(clips.pose(&base, 6.0 + CROSSFADE_S + 0.01), base);
        assert!(!clips.active(6.0 + CROSSFADE_S + 0.01));
    }

    #[test]
    fn a_switch_starts_from_the_pose_last_drawn_and_an_unknown_clip_stops() {
        let base = HumanoidPose::REST;
        let mut clips = idle();
        clips.play(Some(0), 0.0);
        let drawn = clips.pose(&base, 0.5);
        clips.play(Some(7), 0.5);
        assert_eq!(clips.playing, None, "an index past the library stops");
        let start = clips.pose(&base, 0.5);
        assert!(
            start
                .get(HumanoidBone::LeftUpperArm)
                .angle_between(drawn.get(HumanoidBone::LeftUpperArm))
                < 1e-4
        );
    }
}
