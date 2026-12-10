//! vulpine-gpui-audio-io: WAV bytes in and out, and how loud they are. Pure Rust on std alone (no GPUI, no vulpine
//! type), so a sound crate, a test or a command-line render can use it.
//!
//! - [`wav`]: a WAV writer (16- or 24-bit PCM, any number of channels) and reader (16- or 24-bit PCM or 32-bit float,
//!   plain or extensible), so a render reaches any player as it is and a voice line comes back in.
//! - [`loudness`]: the ITU-R BS.1770 meter: the K-weighting at any rate, BS.1770-4's gated integrated loudness for a
//!   whole render, the loudest window for a short sound and the sample peak.
//!
//! vulpine-gpui-music and vulpine-gpui-cues each carried a copy of both moved them here; the tests hold the writer to
//! each old copy byte for byte, and each crate's renders read the levels they read before. Nothing here plays a sound.

pub mod loudness;
pub mod wav;
