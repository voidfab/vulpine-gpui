//! A VRM as a bring-your-own avatar: the expressions the file declares as the core's morphs, set by name, and a
//! gaze, through [`Avatar`], so the director that puppets a Live2D fox or a glTF puppets a VRM by the same words. The
//! renderer (omuzaki's, on a view's device) reads [`VrmAvatar::weights`] and [`VrmAvatar::gaze`] each frame; nothing
//! here draws.
//!
//! - **The map**: avatar-puppet.v1 names its eleven expressions by their VRM 1.0 presets, so a puppet name is the
//!   preset's own. A morph name resolves, in order, as the file's own expression of that name (preset or custom),
//!   then as a VRM 0.x preset id (`Joy`, `sorrow`, `a`, compared without case) onto the 1.0 preset the file holds.
//!   A name the file has no expression for is refused (false), so [`vulpine_gpui_scene3d::avatar::drive`] reports it:
//!   a 0.x file has no `surprised`.
//! - **No clips**: a VRM's motion is a `.vrma` ([`crate::vrma`]), read separately; `clips` is empty.
//! - **The gaze** is taken when the model can show one (a look-at bone route or look presets), clamped to what a
//!   head and eyes can turn, and read back by the renderer.

use omuzaki_avatar_api::avatar::ImportedAvatar;
use omuzaki_avatar_api::gaze::AvatarGaze;
use omuzaki_io_api::{ExpressionName, PresetExpression};
use vulpine_gpui_scene3d::avatar::{unit_weight, Avatar, ClipInfo, Gaze, Play};

use crate::vrm::{self, ImportError};

/// The most a gaze turns, degrees (yaw, pitch): beyond it the avatar would look behind itself.
pub const GAZE_LIMIT_DEG: (f32, f32) = (90.0, 45.0);

/// A VRM's expressions and gaze, as the director sets them.
#[derive(Clone, Debug)]
pub struct VrmAvatar {
    name: String,
    expressions: Vec<ExpressionName>,
    weights: Vec<f32>,
    can_gaze: bool,
    gaze: Gaze,
}

impl VrmAvatar {
    /// An avatar holding `expressions` (the file's declared ones, in its order), able to show a gaze or not.
    pub fn from_parts(name: &str, expressions: Vec<ExpressionName>, can_gaze: bool) -> VrmAvatar {
        VrmAvatar {
            name: name.to_string(),
            weights: vec![0.0; expressions.len()],
            expressions,
            can_gaze,
            gaze: Gaze::default(),
        }
    }

    /// An avatar of an imported VRM.
    pub fn from_imported(name: &str, avatar: &ImportedAvatar) -> VrmAvatar {
        let expressions = avatar.expressions.iter().map(|e| e.name.clone()).collect();
        VrmAvatar::from_parts(name, expressions, avatar.gaze != AvatarGaze::Inert)
    }

    /// The file's name, as the caller gave it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Each expression's name and the weight last set (0 until set).
    pub fn weights(&self) -> impl Iterator<Item = (&str, f32)> {
        self.expressions
            .iter()
            .map(ExpressionName::as_str)
            .zip(self.weights.iter().copied())
    }

    /// The gaze last taken.
    pub fn gaze(&self) -> Gaze {
        self.gaze
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        let exact = ExpressionName::parse(name)
            .ok()
            .and_then(|n| self.expressions.iter().position(|e| *e == n));
        exact.or_else(|| {
            let preset = PresetExpression::from_vrm0_preset(name)?;
            self.expressions
                .iter()
                .position(|e| *e == ExpressionName::Preset(preset))
        })
    }
}

impl Avatar for VrmAvatar {
    type Error = ImportError;

    fn load(bytes: &[u8], name: &str) -> Result<VrmAvatar, ImportError> {
        let imported = vrm::import(bytes, name)?;
        Ok(VrmAvatar::from_imported(name, &imported.avatar))
    }

    fn clips(&self) -> Vec<ClipInfo> {
        Vec::new()
    }

    fn play(&mut self, _index: usize, _play: Play) -> bool {
        false
    }

    fn morphs(&self) -> Vec<String> {
        self.expressions
            .iter()
            .map(|e| e.as_str().to_string())
            .collect()
    }

    fn set_morph(&mut self, name: &str, weight: f32) -> bool {
        match self.index_of(name) {
            Some(i) => {
                self.weights[i] = unit_weight(weight);
                true
            }
            None => false,
        }
    }

    fn set_gaze(&mut self, gaze: Gaze) -> bool {
        if !self.can_gaze {
            return false;
        }
        let turn = |deg: f32, limit: f32| {
            if deg.is_nan() {
                0.0
            } else {
                deg.clamp(-limit, limit)
            }
        };
        self.gaze = Gaze {
            yaw_deg: turn(gaze.yaw_deg, GAZE_LIMIT_DEG.0),
            pitch_deg: turn(gaze.pitch_deg, GAZE_LIMIT_DEG.1),
        };
        true
    }
}

#[cfg(test)]
#[path = "vrm_avatar_tests.rs"]
mod tests;
