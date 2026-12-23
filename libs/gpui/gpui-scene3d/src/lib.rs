//! The renderers layer's core (layer 2): what every 3D or 2D model the library draws is posed and framed by, whatever
//! file it came from.
//!
//! - [`anim`]: a model's own rig on the CPU: its node hierarchy, skins, morph targets and animation clips, sampled at
//!   any time and applied to its vertices (moved from the kit's `surface3d::meshy::anim`).
//! - [`camera`]: the camera's framing: a vertical field that keeps the reference horizontal field on a narrow view,
//!   and the pan that centers a subject's drawn extent (moved from the kit's `surface3d::framing`).
//! - [`director`]: the camera filmed rather than placed: poses, a shake with an impulse kick, shots with cuts and
//!   blends, a subject framed.
//! - [`look`]: the PS1 look's numbers: the vertex snap and its WGSL twin, the 320 x 240 rung.
//! - [`point_feed`]: a point feed: a spinning range sensor over any range function makes points on a beat, an
//!   ageing ring buffer holds them, a caller's ramp colours them by range or height, and a seeded test scene of numbers.
//! - [`clock`]: a clip on the played-audio clock and the hop anchored to an onset.
//! - [`avatar`]: the bring-your-own avatar, one trait every loader's avatar meets (load, clips, morphs, gaze), so the
//!   puppeteering director drives any of them.
//! - [`puppet`]: the 2D puppet, parameters by id; an app-edge Live2D adapter implements it (the Cubism runtime is
//!   proprietary and never enters the library).
//!
//! Library-shaped: no dependency, no vulpine type. The loaders (one crate per format family, each behind the
//! consumer's feature) build on it: glTF and VRM in `libs/gpui/gpui-scene3d-gltf-vrm`.

pub mod anim;
pub mod avatar;
pub mod camera;
pub mod clock;
pub mod director;
pub mod look;
pub mod point_feed;
pub mod puppet;
pub mod registry;

#[cfg(test)]
mod avatar_tests;
#[cfg(test)]
mod registry_tests;
