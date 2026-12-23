//! vulpine-gpui-music: generated music, offline. Pure Rust on std and vulpine-gpui-audio-io alone (no GPUI, no vulpine type), so a
//! GPUI app, a test or a command-line render can use it.
//!
//! The parts, bottom up: [`osc`] (PolyBLEP saw and pulse, the Szabo supersaw, LFO shapes, noise), [`filter`] (the
//! eurorack-js ladder, cookbook biquads with `rlpf`, k-synth's one-pole pair, a resonator), [`env`] (SuperCollider's
//! perc and asr), [`fx`] (Freeverb and the eurorack-js Verb), [`drum`] (808 kick, clap and hat, the 909 kick), [`sws`]
//! (sine-wave speech: a voice sung by sines on its formants, snapped to a scale), [`chop`] (best-splice chops),
//! [`vowel`] (the five-band vowel filter), [`pitch`] (a YIN / pYIN frame pitch tracker), [`tune`] (auto-tune by
//! TD-PSOLA, the voice's formants kept; a scale, a melody, or speech tidied without notes), [`stream`] (the same tune
//! on a stream, 30 ms or less behind its input), [`patch`] (the genre voices behind one [`patch::Patch`] trait),
//! [`mix`] (the stereo bus), [`master`] (the wavenerd lookahead limiter) and [`analysis`] (RT60, FFT, golden hashes).
//! WAV bytes and loudness (BS.1770 LUFS, the peak) come from vulpine-gpui-audio-io, shared with vulpine-gpui-cues.
//!
//! Every render is deterministic: noise comes from [`rng::Rng`] with a seed a part names. Every ported file names its
//! upstream, its file and lines, and the upstream's notice sits beside this crate as LICENSE-<upstream>. Nothing here
//! plays sound; renders go to files.

pub mod analysis;
pub mod choir;
pub mod chop;
pub mod drum;
pub mod env;
pub mod filter;
pub mod fx;
pub mod master;
pub mod mix;
pub mod osc;
pub mod patch;
pub mod pitch;
mod psola;
pub mod rng;
pub mod stream;
pub mod sws;
pub mod tune;
pub mod vowel;
