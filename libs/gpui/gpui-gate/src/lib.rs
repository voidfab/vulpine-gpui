//! vulpine-gpui-gate: the GPUI library's proof tools, split out of vulpine-gpui-components so a window that builds the
//! kit never builds them. Dev-only: a window names this crate in its [dev-dependencies], or as an optional dependency
//! behind its own test feature; nothing here ships.
//!
//! - [`gate`] (feature `gate`): the native gate: a GPUI view drawn headless on Metal against a blessed baseline set,
//!   its accessibility tree read in process (`Headless`, `BaselineSet`, the tree and its queries, the warm-repaint
//!   allocation count); [`gate_host`] is which Mac drew a set, the stamp its manifest carries;
//! - [`capture`] (feature `capture`): the showcase capture kit, a scripted timeline filmed into numbered frames (a GPUI
//!   view headless with `gate`, a surface3d scene off screen with `scene`) and the stills' helpers;
//! - [`occlusion_probe`] (features `gate` and `kit`): what `NSWindow.occlusionState()` reports for a GPUI window, state
//!   by state;
//! - [`draw_occluded`]: the test-only switch (feature `test-draw-occluded`, `VULPINE_TEST_DRAW_OCCLUDED=1`) that keeps
//!   a window drawing while macOS reports it occluded, so on-screen proofs run with the session locked;
//! - [`shader_bench`]: the shader cold/warm driver; `profile_bench` and the audio, pixel and words cases beside it
//!   (feature `bench`): the kit's scenes drawn off screen under the profiler.
//!
//! The gate and the capture kit draw any GPUI view and need no kit; `kit` (vulpine-gpui-components) adds `Headless::new`, the
//! kit's set-up app, and the occlusion probe's AppKit reads, and `bench` the kit's scenes. None knows a vulpine type.

#[cfg(all(feature = "bench", target_os = "macos"))]
pub mod audio_bench;
#[cfg(feature = "capture")]
pub mod capture;
pub mod draw_occluded;
#[cfg(all(feature = "gate", target_os = "macos"))]
pub mod gate;
#[cfg(all(feature = "gate", target_os = "macos"))]
pub mod gate_host;
#[cfg(all(feature = "gate", feature = "kit", target_os = "macos"))]
pub mod occlusion_probe;
#[cfg(all(feature = "bench", target_os = "macos"))]
pub mod pixel_bench;
#[cfg(all(feature = "bench", target_os = "macos"))]
pub mod profile_bench;
pub mod shader_bench;
#[cfg(all(feature = "bench", target_os = "macos"))]
pub mod words_bench;
