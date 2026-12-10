//! A live voice contour, the pitch and the level of the last few seconds drawn while someone speaks, in three looks to
//! pick from, and a weekly card of rates and ranges.
//!
//! - [`trace`]: the samples (a pitch in Hz or none, a level 0..1, a time) and the clock rules: silence is not kept, a
//!   long pause folds to the settle, the strip stops [`trace::ContourTune::settle`] after the last sample, and from then on a
//!   frame is the same frame, so the view asks for none.
//! - [`paint`]: the looks as pure [`crate::chart::Chart`]s: [`Variant::Dots`] (an LED strip, the pitch the lit row and
//!   the level a Bayer-dithered halo), [`Variant::Phosphor`] (a scope beam with persistence over the kit's CRT) and
//!   [`Variant::Ribbon`] (a band in the caller's colour, as thick as the level).
//! - [`view`]: [`ContourView`], the GPUI view: a frame asked only while the strip moves, one timer for a queued
//!   sample, nothing at rest; with reduced motion, one wake when the words settle.
//! - [`week`]: "your week in voice", pace, range and the busiest hour on the kit's charts. Rates and ranges only.
//! - [`fixtures`]: synthetic contours made in code (a rising question, a flat statement, a long lively sentence,
//!   silence, a strobe for the flash tests); [`gallery`]: the options page that shows them.
//!
//! Library-shaped: numbers and colours in, no vulpine type, nothing read.
//!
//! Dots is the look. A caller says what its samples carry ([`paint::Feed`]: a pitch and a level, or the level only,
//! never a pitch it was not given); the dot strip steps by columns ([`Trace::next_step`]: one wake a column step while
//! it moves, not a frame at the display's rate) and its halo is full at mid levels. Phosphor and Ribbon stay here as
//! Labs looks, held by the unit properties only (the native gate draws Dots).
//!
//! [`speech`] shapes a level-only strip as speech (column means, a compressive meter scale, three forms, a rule board
//! with no plate); its [`speech::STRIP`] is the conversation window's voice strip. No face draws one.

pub mod fixtures;
pub mod gallery;
pub mod paint;
pub mod speech;
pub mod trace;
pub mod view;
pub mod week;

#[cfg(test)]
mod tests;

pub use paint::{ContourChart, Feed, LevelLook, Variant};
pub use trace::{ContourTune, Placed, Sample, StripView, Trace};
pub use view::ContourView;
