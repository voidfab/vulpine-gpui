//! The bring-your-own avatar: one trait every loader's avatar meets, so the puppeteering director drives any of them. A
//! user brings the asset; the loader for its format family (glTF and VRM, FBX and OBJ, later MMD) reads it into
//! something that implements [`Avatar`]: what the asset already holds (its clips, its morph targets), a clip played or
//! held, a morph weight set, the gaze aimed.
//!
//! Nothing here authors or edits: the clips and the morphs are the asset's own. The words are plain names and
//! numbers, so no renderer, no decision type and no app type crosses the trait. [`drive`] is the director's side: a
//! frame's named weights and gaze laid onto any avatar, with what the avatar could not take said back.

use std::fmt;

/// One clip the asset carries.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipInfo {
    /// The clip's name in the file (empty when the file names none).
    pub name: String,
    /// Its length, seconds.
    pub seconds: f32,
}

/// How a clip plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Play {
    /// From its start to its end, then held on its last pose.
    #[default]
    Once,
    /// From its start, again and again.
    Loop,
    /// Held where it is.
    Hold,
    /// Sampled at `seconds` on the caller's clock (the voice's played-audio clock), wrapped by the clip's length (a
    /// negative time is the clip's start); a frame's step moves it nothing, so a paused reply holds the pose and a seek
    /// lands it ([`crate::clock::clip_time`]). The caller plays it again with each new time.
    At { seconds: f32 },
}

/// Where the avatar looks, degrees from straight ahead: yaw to the avatar's left is positive, pitch up is positive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gaze {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

/// A bring-your-own avatar, whatever its format.
pub trait Avatar {
    /// Why a file could not be read as this avatar.
    type Error: fmt::Display;

    /// Reads an avatar from its file's bytes (`name` is the file's name, for the words of a report).
    fn load(bytes: &[u8], name: &str) -> Result<Self, Self::Error>
    where
        Self: Sized;

    /// The asset's own clips, in the file's order (empty for a static model).
    fn clips(&self) -> Vec<ClipInfo>;

    /// Plays clip `index` from its start, or holds it where it is; false when the asset has no such clip.
    fn play(&mut self, index: usize, play: Play) -> bool;

    /// The asset's morph targets by name (empty when it has none).
    fn morphs(&self) -> Vec<String>;

    /// Sets morph `name` to `weight`, clamped to `0..=1` (a NaN is 0); false when the asset has no such morph.
    fn set_morph(&mut self, name: &str, weight: f32) -> bool;

    /// Aims the gaze; false when the asset has no gaze (a glTF without a look-at rig).
    fn set_gaze(&mut self, gaze: Gaze) -> bool;
}

/// A weight in `0..=1`, a NaN as 0: what every [`Avatar::set_morph`] stores.
pub fn unit_weight(weight: f32) -> f32 {
    if weight.is_nan() {
        0.0
    } else {
        weight.clamp(0.0, 1.0)
    }
}

/// What one [`drive`] laid onto an avatar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Driven {
    /// The morphs the avatar took.
    pub set: usize,
    /// The names it has no morph for, in the frame's order (a VRM 0.x file without `surprised`, say).
    pub missing: Vec<String>,
    /// Whether the avatar took the gaze (false when none was given, or the avatar has none).
    pub gazed: bool,
}

/// The director's frame laid onto `avatar`: each named weight set as a morph, and the gaze aimed when one is given.
pub fn drive<A: Avatar + ?Sized>(
    avatar: &mut A,
    weights: &[(&str, f32)],
    gaze: Option<Gaze>,
) -> Driven {
    let mut out = Driven::default();
    for &(name, weight) in weights {
        if avatar.set_morph(name, weight) {
            out.set += 1;
        } else {
            out.missing.push(name.to_string());
        }
    }
    out.gazed = gaze.is_some_and(|g| avatar.set_gaze(g));
    out
}
