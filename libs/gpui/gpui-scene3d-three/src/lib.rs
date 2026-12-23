//! three-rs on the GPUI library's engine (lifted into the renderers layer).
//!
//! [three-rs](https://github.com/voidfab/three-rs) is a Rust port of three.js core and its WebGPU renderer. Here it
//! is adopted on a `surface3d` view's own device (`Renderer::with_device`), so everything it draws lives on the
//! host's Metal device and presents into the host's frame:
//!
//! * the expression-stream scenes ([`Morph`], [`Robot`], [`Plain`]) and their counters, re-exported at the root;
//! * [`animation`], the robot's bounded clip exercise;
//! * [`demo`]: a beat clock and a transport for scripted scenes and, behind the `demo` feature (off by default),
//!   FOXFIRE: a timeline of parts, an in-crate synth and the scene that plays them;
//! * [`gallery`]: the three-rs parity gallery, one scene per three.js page the fork's grader passes, keyed by the
//!   page's name (the scenes behind the `gallery` feature);
//! * [`panel`]: GPUI in the scene, a live GPUI subtree drawn as a texture on any mesh with the pointer routed back
//!   through a raycast into the subtree's hitboxes (its scene, [`panel_stage`], and its GPUI half behind `panel`);
//! * [`point_sprites`]: a point cloud as one instanced draw of round, soft-edged dots (feature `three`);
//! * [`tile_ring`]: a ring of live panels, GPUI panels on glass tiles round a slowly turning ring whose tile under
//!   the pointer rises and whose clicked tile flies flat to the front for its host's card (feature `panel`; its GPUI
//!   half, [`tile_ring_view`], behind `panel-live`).
//!
//! macOS only (the engine's Metal surface); on every other target the crate is empty. No type of any application.
#![cfg(target_os = "macos")]

pub mod animation;
pub mod demo;
pub mod gallery;
pub mod panel;
#[cfg(feature = "panel")]
pub mod panel_bend;
#[cfg(feature = "panel")]
pub mod panel_stage;
#[cfg(feature = "three")]
pub mod point_sprites;
mod stream;
#[cfg(feature = "panel")]
pub mod tile_ring;
#[cfg(feature = "panel-live")]
pub mod tile_ring_view;

pub use stream::*;
