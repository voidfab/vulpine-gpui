//! vulpine-gpui-motion: the motion the native views share, with no toolkit in it.
//!
//! - [`Spring`]: an analytic damped spring (the under-, critically and over-damped closed forms), retargeted with its
//!   velocity handed over, so a value never jumps when its target moves. [`SteppedSpring`] (lifted from the fox's
//!   Field): the same spring stepped in substeps of at most 4 ms, for a host that moves its target every frame.
//! - [`Easing`]: the CSS easing set and `cubic-bezier()`; [`Tween`] and [`Keyframes`] for time-based motion.
//! - [`Stepper`]: many values on one clock, answering [`Stepper::needs_frame`] and [`Stepper::next_wake`] so a host
//!   asks its toolkit for a frame only while something moves, and for nothing once it settles.
//! - [`Rated`]: a value with a rate, `value + rate × (now − at)` inside its bounds for at most a horizon, so a
//!   puppeteer deciding at 2 to 5 Hz drives every frame between its decisions.
//! - [`Tick`]: an exact rational frame clock (the frame index at a time, never drifting, where a period cut to whole
//!   milliseconds does).
//! - [`follow`]: stick to the bottom, a list's tail followed on one spring ([`follow::Follow`]), shared by the
//!   conversation window and the Admin's event timeline.
//! - [`unfold`]: a box that grows out of an anchor box and folds back into it on one spring (the Glyph's settings sheet
//!   out of its face), with the content's fade tied to the same progress.
//! - [`cellfx`]: a transition grammar for grids of cells: where a reveal goes first (radial, spiral, diamond, diagonal,
//!   checker, wave, sweep, the Feistel shuffle), what it does to a cell, and the combinators that time it, settling at
//!   a closed-form time.
//! - [`ripple`]: water on a closed rim (a damped wave ring, after earwig) that a voice's level kicks and swells and
//!   that snaps exactly to rest, and [`ripple::switch_off`], a closing chip's CRT switch-off (a line, a dot, one
//!   ripple) as curves of time; both ask for no frame once settled.
//! - [`presence`]: an element that enters and exits (it stays mounted until its exit fade ends) and a hover that fades
//!   in and out in 150 ms, at 0 frames at rest; each way on its own curve, or a motion character's
//!   (`Presence::in_character`, the conversation window's Latest button).
//! - [`morph`]: rounded polygons as cubic outlines, a morph between any two cubic for cubic, the seven-shape thinking
//!   form and a wavy indeterminate bar (after gpui-material's loading indicator, re-derived).
//! - [`write`]: a vector path drawn on as a partial stroke and then filled, at equal slots or at one pen speed (ported
//!   from tellur; its notice is in `write`), asking for no frame once it lands.
//! - [`character`]: one motion character (calm, snappy, playful) a host reads every entrance, exit, stagger and glide
//!   from, after takumi-motion (MIT, `LICENSE-takumi-motion`); [`seam`], the loop seam gate.
//! - [`goo`]: liquid motion for a merging-blob layer: a body trailing a moved element with a droplet tail, a body that
//!   changes shape like jelly, a droplet split off and taken back; wall-clock steps substepped at 1/60 s and exact
//!   rest, after liquid-gooey (MIT, `LICENSE-liquid-gooey`).
//! - [`holo`]: a card washed in light as its state changes: a halftone bloom whose dots run a palette, rising from the
//!   card's foot and withdrawing to a rim in the new state's ink, then fading; a ceiling on the dots a frame paints,
//!   and nothing at rest. Our own code, from a design video.
//! - [`trace`]: a motion as a golden time/value table; [`coast`], throw-to-glide with a spring hand-off at a snap
//!   point; both after ginga (MIT, `LICENSE-ginga`).
//! - [`flight`]: a shared element's flight from seat to seat, its chrome and its landing glow, after fibo (MIT,
//!   `LICENSE-fibo`).
//! - [`ballistics`]: spectrum bars with an instant attack and a linear fall, and peak caps that hang then drop on a
//!   compounding velocity, the same at any frame rate; and a [`ballistics::Ramp`] that colours by height. Rest is exact
//!   (0 frames). [`ballistics::HeldPeak`] is a level meter's tick that holds, then falls in a line, on the readings'
//!   own clock (the orb's Halo meter).
//! - [`voice_env`]: a voice-envelope follower (loudness and five bands in, a listening glow's frame out: rise, lobes
//!   and hills), after audio-borealis (0BSD) and voice-glow (MIT); silence is exact rest.
//! - [`onsets`]: where a sound starts, read off its spectrum (per-group spectral flux over an adaptive threshold, after
//!   audio-viz-1, MIT, `LICENSE-audio-viz`): three pulses that decay on time, not frames; [`onsets::level`] (moved from
//!   the orb styles) reads them off one level instead: a kick envelope that fires at most three times a second and
//!   rests at 0 with no voice.
//! - [`wavefront`]: a screen carried into the next by one front, after Libraries.dev distortion-waves (MIT,
//!   `LICENSE-distortion-waves`): the front's one signed distance (a pill opening into an arc, or a ring), its swell,
//!   blur and colour, the sparks riding it and the rim it leaves, a pure function of progress (scrubbable, reversible,
//!   frozen for a still); progress 0 and 1 are the identity frames.
//! - [`wgsl`]: the WGSL every library's shaders share, the integer noise hash and `sstep`; and [`easing::smoothstep`],
//!   the one smoothstep of the libraries' Rust.
//! - Reduce-motion: a value the caller passes ([`Stepper::new`], [`Stepper::set_reduce_motion`]); with it on every
//!   motion snaps to where it would rest. `system_prefers_reduced_motion()` reads macOS's setting (feature `macos`).
//!
//! It depends on nothing beyond std, so any GPUI line (pre or fast) and any other toolkit can path-depend on it, and
//! its tests run without a window. It is not `no_std`: the closed forms need `exp`, `sin` and `cos`, which core does
//! not have without a libm dependency.

pub mod ballistics;
pub mod cellfx;
pub mod character;
pub mod coast;
pub mod dust;
pub mod easing;
pub mod flight;
pub mod follow;
pub mod goo;
pub mod holo;
pub mod morph;
pub mod onsets;
pub mod pointer;
pub mod presence;
mod rated;
#[cfg(all(feature = "macos", target_os = "macos"))]
mod reduce_motion;
pub mod ripple;
pub mod seam;
pub mod skin;
mod spring;
mod spring_step;
mod stepper;
mod tick;
mod timeline;
pub mod tone_sweep;
pub mod trace;
pub mod unfold;
pub mod voice_env;
pub mod wavefront;
pub mod wgsl;
pub mod write;

pub use easing::{Easing, StepPosition};
pub use rated::Rated;
#[cfg(all(feature = "macos", target_os = "macos"))]
pub use reduce_motion::system_prefers_reduced_motion;
pub use spring::{Spring, SpringConfig};
pub use spring_step::SteppedSpring;
pub use stepper::{Motion, Stepper, Wake};
pub use tick::Tick;
pub use timeline::{Keyframes, Repeat, Stop, Tween};
