//! three-rs on the GPUI library's engine (lifted into the renderers layer).
//!
//! [three-rs](https://github.com/voidfab/three-rs) is a Rust port of three.js core and its WebGPU renderer. Here it
//! is adopted on a `surface3d` view's own device (`Renderer::with_device`), so everything it draws lives on the
//! host's Metal device and presents into the host's frame:
//!
//! * the expression-stream scenes ([`Morph`], [`Robot`], [`Plain`]) and their counters, re-exported at the root as
//!   the spike's `three_rs_scenes` library offered them;
//! * [`animation`], the robot's bounded clip exercise;
//! * [`demo`]: a beat clock and a transport for scripted scenes and, behind the `demo` feature (off by default),
//!   FOXFIRE: a timeline of parts, an in-crate synth and the scene that plays them.
//!
//! macOS only (the engine's Metal surface); on every other target the crate is empty. No type of any application.
#![cfg(target_os = "macos")]

pub mod animation;
pub mod demo;
mod stream;

pub use stream::*;
