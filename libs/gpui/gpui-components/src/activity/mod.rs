//! Eleven typed pixel activity glyphs and a 3 by 3 progress mark on one shared 80 ms stepped clock. A small grid of
//! cells says what something is doing (thinking, reading, creating, needs you, done, ...): each activity has its own
//! cell motion as well as its own colour, so the states read without colour. Library-shaped: an activity and a step in,
//! cell brightness out ([`cells`], pure); the caller names it and places it, nothing here knows what it reports.
//!
//! - [`Activity`]: the eleven glyphs, ported from neko's `NekoActivity.intensity` (MIT, Copyright (c) 2026 Neko
//!   contributors; SwiftUI), the time quantized to the clock's steps.
//! - [`Mark`]: the 3 by 3 status mark (dots that ripple, fill with progress, dip, or settle into a shape), ported from
//!   ELYTerminal's `sessions/orb.rs` (MIT, Copyright (c) 2026 ELYTerminal contributors).
//! - [`clock`]: one 80 ms step for every glyph, so they move together and a window draws once a step, not once a frame.
//!   A host view holds a [`Beat`]; with every glyph settled, idle or under Reduce Motion it asks no frame at all.
//! - [`led`] and [`pill`]: the same states on a 7 by 7 round-LED dot matrix, and the status pill it sits in (tinted
//!   glow, a highlight across the words, a crossfade between activities, a tour of stops played once as a view).
//!   [`pill::decor_for`] is the LED twin of [`decor`].

pub mod cells;
pub mod clock;
pub mod led;
pub mod mark;
pub mod paint;
pub mod pill;
pub mod rows;

pub use cells::{Activity, ALL};
pub use clock::{Beat, STEP};
pub use mark::{Mark, Status};
pub use paint::{color, decor, glyph, mark};
pub use rows::{row, row_sized};
