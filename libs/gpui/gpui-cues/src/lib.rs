//! vulpine-gpui-cues: themed interface sounds as data, rendered offline to samples.
//!
//! Fourteen cues ([`Cue`]) name interface jobs, not synthesis styles; a [`SoundTheme`] is a JSON file giving each one a
//! recipe of layers (a sine or a burst of filtered noise, swelling in along a straight line and falling away
//! exponentially, optionally moved through a pitch contour, held to a few levels or pulsed), and [`render`] turns a
//! cue, an [`Emphasis`] and a seed into samples: the layers of that emphasis, bent by the play's strike (so no two
//! plays match), each ringing faintly into a small shared room.
//!
//! A port of cuelume (MIT, Copyright (c) 2026 Daniel Belyi; `LICENSE-cuelume`), re-derived in Rust from its
//! TypeScript and its offline renderer; `tests/parity.rs` holds every built-in cue to what cuelume renders. Pure DSP:
//! no GPU, no GPUI, no vulpine type, and nothing here plays a sound. An app renders a cue once and plays the samples
//! itself, behind its own policy: [`policy`] holds the role contract (what a sound is for) and the check an app makes
//! before every play (off by default, silent in quiet hours and when muted).
//!
//! A cue's WAV bytes and its K-weighted level come from vulpine-gpui-audio-io, the WAV writer and BS.1770 meter the
//! motion layer's sound crates share: `vulpine_gpui_audio_io::wav::encode` at 16 bits, and
//! `vulpine_gpui_audio_io::loudness::loudest` over [`LEVEL_WINDOW_SECONDS`].

mod bank;
mod cue;
mod dsp;
pub mod policy;
mod render;
mod theme;

pub use bank::{Bank, FileSink, NullSink, Sink};
pub use cue::{Cue, Emphasis};
pub use policy::{Policy, QuietHours, Role, Silence, Sound};
pub use render::{
    render, Part, Play, Renderer, CLIP_KNEE, DECAY_JITTER, LEVEL_WINDOW_SECONDS, MODE_JITTER,
    RELEASE_GAP,
};
pub use theme::{
    Filter, Layer, Recipe, SoundTheme, Source, Stutter, ThemeError, ToneGrain, Variation,
    MAX_CONTOUR_POINTS, MAX_FREQUENCY, MAX_GRAIN_LEVELS, MAX_LAYERS, MAX_LAYER_SECONDS,
    MAX_MASTER_GAIN, MAX_PEAK, MAX_PULSE_HZ, MAX_Q_DB, MAX_TRIM_DB, MAX_VARY,
};
