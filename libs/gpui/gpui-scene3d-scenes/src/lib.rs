//! The GPUI library's ready scenes (the kit's `surface3d` scenes), each drawn on the kit's labeled surface3d view and
//! woken only while it moves:
//!
//! * [`filaments`]: the signal filaments, a voice drawn as strands, on the kit's quality ladder;
//! * [`strand_looks`]: Signal Carrier and Signal Pelt, two styles beside the filaments on the same link;
//! * [`lattice`]: the thinking lattice, a dot field lit the way the model is working;
//! * [`life3d`]: the living lattice, a 3D cellular automaton on a dot-matrix board;
//! * [`chladni`], [`stars`], [`moments`], [`spectro`], [`ripple`]: the audio-reactive figures, the starfield,
//!   the moments tile, the spectrogram and the ripple field.
//!
//! macOS only (the kit's 3D view, `view3d`, and the engine's Metal surface); on every other target the crate is empty.
//! No type of any application.
#![cfg(target_os = "macos")]

pub mod chladni;
pub mod filaments;
pub mod lattice;
// The living lattice, a 3D cellular automaton on a dot-matrix board.
pub mod life3d;
pub mod moments;
pub mod ripple;
pub mod spectro;
pub mod stars;
pub mod strand_looks;

#[cfg(test)]
mod device_loss_tests;
#[cfg(test)]
mod filaments_tests;
#[cfg(test)]
mod hdr_measure_tests;
#[cfg(test)]
mod hdr_white_measure_tests;
#[cfg(test)]
mod strand_looks_tests;
