//! A glTF model as a bring-your-own avatar: its own clips played on the CPU and its morph targets set over them,
//! through the core's [`Avatar`] trait, so the director drives a glTF the way it drives a VRM or a 2D puppet.
//!
//! - **The clips** are the file's ([`glb::read`] keeps them as a [`Rig`]); [`GltfAvatar::advance`] moves the playing
//!   one on, [`GltfAvatar::pose`] samples it and [`Rig::deform`] places the vertices.
//! - **The morphs**: glTF names no morph target in a standard place (a mesh's `extras.targetNames` is a convention),
//!   so a morph is named by the node that holds its weights and its index there: `"3:0"` is node 3's first target.
//!   A weight set here is laid over the clip's for that target until it is set again.
//! - **No gaze**: a glTF has no look-at rig, so [`Avatar::set_gaze`] answers false (a VRM's is the VRM scene's).
//! - A static model is an avatar too, with no clip and no morph.
//!
//! The avatar puppeting contract (the kit's `surface3d::avatar`): what every avatar scene draws from, whatever the rig.
//! The VRM scene ([`crate::vrm_scene`], feature `vrm-scene`), the Live2D model and the puppet2d fox
//! (vulpine-gpui-scene3d-live2d) all consume it; none of it links a renderer.
//!
//! - **Picks** ([`picks`]: [`Expression`], [`Pick`], [`Command`]) eased by one [`Ease`] (moved here from the VRM
//!   scene), the lips ([`LipTrack`]) and the expression question ([`mood`]: decision.v1's `expression` choice, the
//!   reply guard, [`FakeStream`]).
//! - **The override table** ([`face`]): VRM 1.0's block/blend rule for the blink, the look-at and the mouth, so an
//!   emotion never fights a blink or the lips; [`Ease::face`] composes a frame under it.
//! - **The gaze split** ([`gaze`]): one aim shared over spine, chest, neck, head and eyes (bevy_vrm1's weights, limits
//!   and smoothing); the eyes lead, the body follows.
//! - **The clip retarget** ([`retarget`]): VRMA's four-quaternion rest-pose formula, one clip library for every rig.
//! - **Picks over decision.v1 with guards** ([`instinct`]: the five typed questions and their gate; [`director`]: dwell,
//!   apex cap, per-family onset and release, the blink schedule), so a model's picks never flicker the face.
//!
//! The wire ([`wire`]: [`DecisionRequest`], [`DecisionAnswer`] and the reply guard) is the library's own. The real
//! model client is the app's (an [`ExpressionDriver`]): the library links none.

pub mod director;
pub mod face;
pub mod gaze;
pub mod instinct;
mod lips;
mod mood;
mod picks;
// The mouth from the played audio (`Command::Mouth`).
#[cfg(test)]
mod played_tests;
pub mod retarget;
#[cfg(test)]
mod tests;
pub mod wire;

pub use lips::{LipTrack, Lips, EASE_MS as LIP_EASE_MS};
pub use mood::{
    decide, expression_answer, expression_question, expression_request, face_from_answer,
    mood_weights, picks_from_answer, ExpressionDriver, FakeStream, Mood, FLOOR, GUARD_TOLERANCE,
    QUESTION,
};
pub use picks::{
    picks_from_nouls, stream_pick, Command, Ease, Expression, Pick, PickError, Weights,
    EXPRESSIONS, MOUTH_CLOSE_TAU_S, MOUTH_OPEN_TAU_S, MOUTH_STALE_S,
};
pub use wire::{
    DecisionAnswer, DecisionAnswerValue, DecisionQuestion, DecisionQuestionType, DecisionRequest,
};

use vulpine_gpui_scene3d::anim::{Pose, Rig};
use vulpine_gpui_scene3d::avatar::{unit_weight, Avatar, ClipInfo, Gaze, Play};
use vulpine_gpui_scene3d::clock::clip_time;

use crate::glb::GlbError;

/// Why a file could not be loaded as a [`GltfAvatar`]: the file's name and the reader's refusal.
#[derive(Debug)]
pub struct LoadError {
    pub name: String,
    pub error: GlbError,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.name, self.error)
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// A glTF model's rig, the clip it plays and the morph weights set over it.
#[derive(Clone, Debug)]
pub struct GltfAvatar {
    name: String,
    rig: Rig,
    /// Each morph's (node, target), in node order.
    morphs: Vec<(usize, usize)>,
    /// The weight set over each morph (parallel to `morphs`), `None` while the clip's own is drawn.
    set: Vec<Option<f32>>,
    clip: Option<(usize, Play)>,
    /// The playing clip's time, seconds.
    t: f32,
}

impl GltfAvatar {
    /// The file's name, as the caller gave it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The model's rig (empty for a static model).
    pub fn rig(&self) -> &Rig {
        &self.rig
    }

    /// The playing clip's time, seconds.
    pub fn time(&self) -> f32 {
        self.t
    }

    /// Moves the playing clip on by `dt` seconds: a clip played once stops on its end, a looped one wraps, a held one
    /// stays, and one played `At` a time stays on it (the voice's clock moves it, not the frame's).
    pub fn advance(&mut self, dt: f32) {
        let Some((index, play)) = self.clip else {
            return;
        };
        let duration = self.rig.clips.get(index).map_or(0.0, |c| c.duration);
        self.t = clip_time(play, self.t, dt, duration);
    }

    /// Poses the rig: the playing clip at its time (the rest pose without one), then each morph set here laid over
    /// the clip's weight. [`Rig::deform`] reads the result.
    pub fn pose(&self, pose: &mut Pose) {
        self.rig.pose(self.clip.map(|(c, _)| (c, self.t)), pose);
        for (&(node, target), set) in self.morphs.iter().zip(&self.set) {
            if let (Some(w), Some(weights)) = (set, pose.weights_mut(node))
                && let Some(slot) = weights.get_mut(target)
            {
                *slot = *w;
            }
        }
    }
}

impl Avatar for GltfAvatar {
    type Error = LoadError;

    fn load(bytes: &[u8], name: &str) -> Result<GltfAvatar, LoadError> {
        let model = crate::registry::read_glb(bytes).map_err(|error| LoadError {
            name: name.to_string(),
            error,
        })?;
        let rig = model.rig.unwrap_or_default();
        let morphs: Vec<(usize, usize)> = rig
            .nodes
            .iter()
            .enumerate()
            .flat_map(|(n, node)| (0..node.weights.len()).map(move |k| (n, k)))
            .collect();
        Ok(GltfAvatar {
            name: name.to_string(),
            set: vec![None; morphs.len()],
            morphs,
            rig,
            clip: None,
            t: 0.0,
        })
    }

    fn clips(&self) -> Vec<ClipInfo> {
        self.rig
            .clips
            .iter()
            .map(|c| ClipInfo {
                name: c.name.clone(),
                seconds: c.duration,
            })
            .collect()
    }

    fn play(&mut self, index: usize, play: Play) -> bool {
        if index >= self.rig.clips.len() {
            return false;
        }
        let duration = self.rig.clips[index].duration;
        self.t = match play {
            Play::Hold => self.t,
            Play::At { .. } => clip_time(play, self.t, 0.0, duration),
            Play::Once | Play::Loop => 0.0,
        };
        self.clip = Some((index, play));
        true
    }

    fn morphs(&self) -> Vec<String> {
        self.morphs
            .iter()
            .map(|(n, k)| format!("{n}:{k}"))
            .collect()
    }

    fn set_morph(&mut self, name: &str, weight: f32) -> bool {
        let Some((n, k)) = name.split_once(':') else {
            return false;
        };
        let (Ok(n), Ok(k)) = (n.parse::<usize>(), k.parse::<usize>()) else {
            return false;
        };
        match self.morphs.iter().position(|&m| m == (n, k)) {
            Some(i) => {
                self.set[i] = Some(unit_weight(weight));
                true
            }
            None => false,
        }
    }

    fn set_gaze(&mut self, _gaze: Gaze) -> bool {
        false
    }
}
