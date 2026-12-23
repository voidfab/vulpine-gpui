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
//!   and nothing at rest.
//! - [`golden`]: every spring, easing and character preset sampled at fixed times as one sheet a test holds
//!   against its committed copy, after compono (Apache-2.0).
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
//! - [`dot_flip`]: a switch's state as a glyph of square dots that scatters and gathers as the other state's glyph,
//!   with the knob's eased travel and a rim light that runs round it and warms; a pure function of progress, 0 frames
//!   at rest.
//! - [`state_face`]: the state of something that works on its own (an agent, a job) as a small face of dots on a
//!   tile: eight states, their faces on a honeycomb grid and each one's move (a scan, a happy squint with a sheen and a
//!   burst, a blink, a shake), a pure function of the state and its age; moves stop once the state is old, 0 frames at
//!   rest.
//! - [`boot`]: a dormant screen waking (the tube from a dot to a line to the glass, a layout grid, each part tracing,
//!   igniting and flickering on its own schedule, some failing a try first, one closing sweep); [`shatter`], a
//!   picture burst into grains of its own light that swirl once and land as the next picture, and its pixelate cells;
//!   [`fling_deck`], pages side by side dragged and thrown onto a page; [`relief`], a picture's grains lifted into a
//!   point cloud with depth and turned in perspective; [`scan`], one bright line swept down a picture on an eased
//!   curve, the grains it passes lit and lifted toward white, its band and corner brackets fading as it lands;
//!   [`fan_dial`], a small radial picker blooming out of a control whose choice changed, a sprung needle swinging to
//!   the new sector before the fan folds back; [`ring_instrument`], a round readout of live values on concentric rings
//!   (a segmented gauge, a counter-turning tick ring, a sprung sweep hand, an iris of spokes, a seven-segment numeral)
//!   that assembles ring by ring and pulls one ring out to read it; [`arm`], one page in two skins (plain and lit) and
//!   a front from a control that carries each part across as it reaches it, re-tracing its outline, reversible mid-way
//!   without a jump; [`strands`], a bundle of fine light strands streaming from one box to another, twisting once
//!   and converging, its heads arriving in a ripple. Pure functions of time, 0 frames at rest.
//! - [`swarm`]: a fixed set of dots that stands in one shape (a grid, a ring, a ball in perspective, a word in a dot
//!   font, a picture's edge) and flows into another from a press: every dot has a place in every shape, the front is
//!   [`wavefront`]'s, each dot rides its own critically damped spring, and they stand still with 0 frames asked.
//! - [`callout`]: tags hung on elbowed leader lines off points a host projects each frame (a turning object's parts,
//!   a track's blips): two columns that never overlap each other or the frame's edge, a side change only past the
//!   middle by a margin, and a dimmed tag for a point facing away. A pure function of its inputs.
//! - [`track_plot`]: moving points on a plot with range rings and a slow sweep: blips, phosphor trails, lock brackets
//!   that close on a new track, a dashed last-known line for a lost one, and callout's tags held by a backlash so
//!   they never jitter; a pinned track slows the sweep over it and docks its card under the tags, a key steps the
//!   pin, and a box locks the tracks inside it. A far jump breaks a trail, a moving track can lead with dots along its
//!   fitted velocity, and a lost one can keep a search ring that widens and stands. Only the sweep asks for frames once the tracks are still, and it
//!   pauses to 0.
//! - [`feed_overlay`]: marks over a video feed from a sidecar of tracks (`feed-tracks 1`, documented there): boxes with
//!   brackets that close on a new thing, fading trails, a dashed box where a thing was last seen, callout's tags, the
//!   clip-to-tile fit under letterboxing, a tick ruler and rolling digits. Read at the shown frame's own time, so marks
//!   and picture never drift; nothing asked while the feed is paused. It detects nothing.
//! - [`reticle`]: a lock-on mark that puts itself together round a target box (corner brackets closing in, a
//!   hexagon and a ring counter-turning and snapping square, a tick arc sweeping round, a stem reaching out to a label
//!   that types), each piece on a spring in its place in the order, and comes apart as the same schedule played
//!   backwards, faster; [`reticle::fit`] keeps every piece off the target and inside the bounds, and a moving target
//!   is followed on a spring; [`reticle::fit_clear`] puts the label where it covers none of a page's boxes and holds it
//!   there. 0 frames once the last piece settles on a still target.
//! - [`macro_cam`]: a camera that glides from a page's flat view down beside one box and lies almost along the page
//!   there: a thin band across the box sharp, the rest softened by its distance along the page, no row drawn past
//!   twice its read size, and the exact flat view again on the way back; [`macro_cam::defocus`], the softened copies,
//!   a disc in linear light. 0 frames at rest, flat or close.
//! - [`rain_mask`]: a mark condensing out of falling grains: short streaks of dots and dashes down a strip of cells that
//!   stay where they pass any alpha picture's cover, thinning until only its cells stand for the host's crisp picture to
//!   come up over; let go, they drop out of the strip's foot. A pure function of a seed and the time, 0 frames at rest.
//! - [`iris`]: an empty disc in a ring of fine woven fibres that stand on [`ripple`]'s water: it swells with a level,
//!   leans toward a point, and a flare draws the fibres out into rays that close to the same calm, to the bit.
//! - [`wgsl`]: the WGSL every library's shaders share, the integer noise hash and `sstep`; and [`easing::smoothstep`],
//!   the one smoothstep of the libraries' Rust.
//! - [`flow`]: whole animations as data (`Seq`, `All`, `Any`, `Stagger`, `LoopFor` over eased moves), a pure function
//!   of time that says when it comes to rest, after Motion Canvas's flow (MIT, re-derived); [`cue_sheet`], a scene as
//!   data on it: named cues driving host actions by key, loaded from a few lines of text (an unknown key refused by
//!   name), read at any time as a pure function, and a playhead that fires each cue once forward and unfires it back.
//! - [`beat`]: a status ring's 30/s beat on display frames (every 4th frame at 120 Hz, every 2nd at 60) that rests when
//!   no ring is live or drawn, after cornercase-gpui (MIT OR Apache-2.0, re-derived).
//! - [`step_clock`]: motion's [`step_clock::StepClock`] (each step cut to a cap, so a stall costs one step, not a jump)
//!   and [`step_clock::Clocks`], that clock beside an age clock on the wall, so ages stay true across an idle window.
//! - Reduce-motion: a value the caller passes ([`Stepper::new`], [`Stepper::set_reduce_motion`]); with it on every
//!   motion snaps to where it would rest. `system_prefers_reduced_motion()` reads macOS's setting (feature `macos`).
//!
//! It depends on nothing beyond std, so any GPUI line (pre or fast) and any other toolkit can path-depend on it, and
//! its tests run without a window. It is not `no_std`: the closed forms need `exp`, `sin` and `cos`, which core does
//! not have without a libm dependency.

pub mod arm;
pub mod ballistics;
pub mod beat;
pub mod boot;
pub mod callout;
pub mod cellfx;
pub mod character;
pub mod coast;
pub mod cue_sheet;
pub mod dot_flip;
pub mod dust;
pub mod easing;
pub mod fan_dial;
pub mod feed_overlay;
pub mod flight;
pub mod fling_deck;
pub mod flow;
pub mod follow;
pub mod golden;
pub mod goo;
pub mod holo;
pub mod iris;
pub mod layer_tilt;
pub mod macro_cam;
pub mod morph;
pub mod onsets;
pub mod plan_run;
pub mod pointer;
#[cfg(test)]
mod pond_tests;
pub mod presence;
pub mod rain_mask;
pub mod rated;
#[cfg(all(feature = "macos", target_os = "macos"))]
mod reduce_motion;
pub mod relief;
pub mod reticle;
pub mod ring_instrument;
pub mod ripple;
pub mod scan;
pub mod seam;
pub mod shatter;
pub mod siri9;
pub mod skin;
mod spring;
mod spring_step;
pub mod state_face;
pub mod step_clock;
mod stepper;
pub mod strands;
pub mod swarm;
pub mod swim;
pub mod text_fx;
mod tick;
mod timeline;
pub mod tone_sweep;
pub mod trace;
pub mod track_plot;
pub mod unfold;
pub mod voice_env;
pub mod wave;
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
