//! The glTF and VRM loader, on the core (`vulpine_gpui_scene3d`).
//!
//! - [`glb`]: a bounded GLB reader: the default scene flattened into world-space triangles, metallic-roughness
//!   materials with KHR_materials_ior and KHR_materials_specular, the embedded images, and the model's own skins,
//!   morph targets and clips as a `vulpine_gpui_scene3d::anim::Rig` (moved from the kit's `surface3d::meshy::glb`).
//! - [`avatar`]: a glTF model as a bring-your-own avatar (`vulpine_gpui_scene3d::avatar::Avatar`): its clips played on
//!   the CPU, its morph targets set over them; and the avatar puppeting contract every avatar scene consumes (the kit's
//!   `surface3d::avatar`).
//! - [`fixture`] (feature `fixture`, and in tests): models authored in code (CC0) and the Khronos sample fox (moved
//!   from the kit's `surface3d::meshy::fixture`).
//! - [`vrma`]: a VRM animation (`.vrma`) read as normalized humanoid rotations, hips motion and expression weights,
//!   ready for any VRM.
//! - [`vrm`] (feature `vrm`): a VRM 1.0 or 0.x file imported and prepared as an avatar through omuzaki's vendored
//!   crates (moved out of the kit's VRM scene, which draws what it returns).
//! - [`vrm_scene`] (feature `vrm-scene`): that VRM drawn as a surface3d scene on the engine (MToon, morphs, rig, spring
//!   bones), driven by the avatar contract's picks (the kit's `surface3d::vrm`).
//! - [`meshy`] (feature `meshy`): a static glTF/GLB model lit on the engine, its textures held to a byte budget (the
//!   kit's `surface3d::meshy`).
//!
//! A user's model files are never read here at build time or committed: a model is read from bytes the caller holds.

pub mod avatar;
#[cfg(any(test, feature = "fixture"))]
pub mod fixture;
pub mod glb;
#[cfg(feature = "meshy")]
pub mod meshy;
pub mod registry;
#[cfg(feature = "vrm")]
pub mod vrm;
#[cfg(feature = "vrm")]
pub mod vrm_avatar;
#[cfg(feature = "vrm-scene")]
pub mod vrm_scene;
pub mod vrma;

#[cfg(test)]
mod anim_tests;
#[cfg(test)]
mod avatar_tests;
#[cfg(test)]
mod registry_tests;
#[cfg(test)]
mod vrma_tests;
