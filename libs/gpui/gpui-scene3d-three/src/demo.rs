//! Scripted, music-synced scenes on three-rs.
//!
//! Always built, with no GPU type and no piece in them: `beat` (bars, beats and sixteenths at a tempo) and
//! `transport` (play, pause and restart over a length, 0 frames at rest).
//!
//! Behind the `demo` feature, off by default: FOXFIRE, the showcase's demoscene piece. Eleven parts over 84 bars at
//! 125 BPM, every frame a pure function of its time: `timeline` (its script), `music` (its track and synth),
//! `font` and `fox` (its pixels), and, with `three`, `stage` and `scene`, which draw it.

pub mod beat;
pub mod transport;

#[cfg(feature = "demo")]
pub mod compose;
#[cfg(feature = "demo")]
pub mod font;
#[cfg(feature = "demo")]
pub mod fox;
#[cfg(feature = "demo")]
pub mod music;
#[cfg(feature = "demo")]
pub mod timeline;

#[cfg(all(feature = "demo", feature = "three"))]
pub mod scene;
#[cfg(all(feature = "demo", feature = "three"))]
pub mod stage;

#[cfg(all(feature = "demo", feature = "three"))]
pub use scene::{DemoScene, DrawStats};
