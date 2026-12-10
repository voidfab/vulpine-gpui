//! A face's breath at rest, on a stepped clock.
//!
//! A face at rest draws no frame (the house rule: 0 frames at rest), so until now the ASCII fox, the dotted looks and the
//! Cast faces sat as dead stills at idle. This lets a face that asks for it breathe and peek at rest without leaving
//! rest: one frame a step ([`STEP_S`], [`FRAMES_PER_MINUTE`] frames a minute), the picture bit-identical between
//! steps, and the host woken by the face's own time ([`crate::OrbFace::next_step`], surface3d's `Wake::At`) instead
//! of a frame loop.
//!
//! - A style opts in by declaring [`BREATH`] (0 at the bottom of a breath, 1 at its top) and, if it has eyes,
//!   [`PEEK`] (1 for the one step an eye opens). The face pins both after the driver's step, so the driver's springs,
//!   clocks and "at rest" are untouched; a style that declares neither never asks for a step.
//! - The host turns it on ([`crate::OrbFace::set_breathing`]); off, a face rests exactly as before.
//! - It breathes only at rest in the idle state with the mic on: never while a state moves (it moves anyway), never
//!   asleep behind the mic-off shutter, never under Reduce Motion.
//! - The first step of a rest is the bottom of a breath ([`BREATH`] 0, no peek): the frame a face settles on is the
//!   frame it showed before this module, so a still taken at rest is unchanged.
//! - The breath dozes. After [`DOZE_AFTER_S`] at rest the step stretches to [`DOZE_STEP_S`] ([`DOZE_FRAMES_PER_MINUTE`]
//!   frames a minute), so a Glyph left alone costs a quarter of the frames and wakeups and its window's idle drawable
//!   release finds it quiet again. Any wake (a state, the mic, a hide) starts the next rest awake.

use crate::{OrbStyle, Uniforms};

/// The param a face declares to breathe at rest: 0..1, the breath's swell, stepped.
pub const BREATH: &str = "breath";

/// The param a face with eyes declares to peek at rest: 1 for the one step an eye opens, else 0.
pub const PEEK: &str = "peek";

/// The breath's other name, for a face whose own clock already has the name [`BREATH`] (the SVG face's Line turns its
/// tonearm's ring on a rate called `breath`): pinned the same way, 0 at the bottom of a breath.
pub const SETTLE: &str = "settle";

/// Seconds a step: one frame each, nothing drawn between. Measured on the Glyph's window (release): a step costs about
/// two wakeups, so 0.5 s put a breathing window at 4.7 to 4.95 wakeups a second against the idle row's limit of 5 and
/// 0.8 s at 4.0 to 4.3; a second keeps a margin (at most 4).
pub const STEP_S: f64 = 1.0;

/// Steps a breath: a breath every six seconds, ten a minute (a sleeping animal's).
pub const STEPS_PER_BREATH: u64 = 6;

/// Frames a resting, breathing face asks for in a minute.
pub const FRAMES_PER_MINUTE: u32 = 60;

/// Seconds of rest before the breath dozes: a Glyph left alone this long stretches its step to [`DOZE_STEP_S`], so it
/// costs a quarter of the frames and wakeups for the rest of the night. A whole number of breaths, so the doze starts
/// at the bottom of one.
pub const DOZE_AFTER_S: f64 = 180.0;

/// Seconds a step once the breath dozes (a breath every 24 s).
pub const DOZE_STEP_S: f64 = 4.0;

/// Frames a dozing face asks for in a minute.
pub const DOZE_FRAMES_PER_MINUTE: u32 = 15;

/// One step's picture: the swell, the peek and when the next step is due (seconds after the rest began).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    pub breath: f32,
    pub peek: f32,
    pub next: f64,
}

/// The steps a rest takes awake, before the breath dozes.
const AWAKE_STEPS: u64 = (DOZE_AFTER_S / STEP_S) as u64;

/// The step `rested` seconds into a rest falls in: [`STEP_S`] each for the first [`DOZE_AFTER_S`], then [`DOZE_STEP_S`]
/// each. A wake a hair early (a timer's rounding) counts as the step it was asked for, so a host never spins on the
/// same deadline.
fn step_index(rested: f64) -> u64 {
    if !rested.is_finite() || rested <= 0.0 {
        return 0;
    }
    let awake = (rested / STEP_S + 1e-6).floor() as u64;
    if awake < AWAKE_STEPS {
        return awake;
    }
    let dozing = ((rested - DOZE_AFTER_S).max(0.0) / DOZE_STEP_S + 1e-6).floor() as u64;
    AWAKE_STEPS + dozing
}

/// When step `k` begins, seconds into the rest.
fn step_start(k: u64) -> f64 {
    if k <= AWAKE_STEPS {
        k as f64 * STEP_S
    } else {
        DOZE_AFTER_S + (k - AWAKE_STEPS) as f64 * DOZE_STEP_S
    }
}

/// The share of breaths an eye peeks in (at the top of the breath, never in the first): about one every twenty
/// seconds.
const PEEK_SHARE: f64 = 0.45;

/// A breath's number to 0..1, the same on every host (splitmix64's finaliser).
fn hash(n: u64) -> f64 {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x >> 40) as f64 / f64::from(1u32 << 24)
}

/// Whether step `k` is a peek: the top of a breath the hash picks, never the rest's first breath.
fn peeks(k: u64) -> bool {
    let breath = k / STEPS_PER_BREATH;
    breath >= 1 && k % STEPS_PER_BREATH == STEPS_PER_BREATH / 2 && hash(breath) < PEEK_SHARE
}

/// The beat `rested` seconds into a rest: a function of the step alone, so every moment of a step is the same beat.
pub fn at(rested: f64) -> Beat {
    let k = step_index(rested);
    let phase = (k % STEPS_PER_BREATH) as f64 / STEPS_PER_BREATH as f64;
    Beat {
        breath: (0.5 - 0.5 * (std::f64::consts::TAU * phase).cos()) as f32,
        peek: if peeks(k) { 1.0 } else { 0.0 },
        next: step_start(k + 1),
    }
}

/// Whether `style` breathes at rest: it declares [`BREATH`] (or [`SETTLE`]) or [`PEEK`] as a plain param (a rate param
/// of that name is the style's own clock, never pinned).
pub fn breathes(style: &OrbStyle) -> bool {
    [BREATH, SETTLE, PEEK].into_iter().any(|key| {
        style
            .param_index(key)
            .is_some_and(|i| !style.params[i].integrate)
    })
}

/// A face's breath at rest: whether the host wants it, when the face's rest began and the next step it asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IdleBreath {
    on: bool,
    since: Option<f64>,
    next: Option<f64>,
}

impl IdleBreath {
    /// The host's switch (off by default: a face rests as before).
    pub fn set(&mut self, on: bool) {
        self.on = on;
    }

    pub fn on(&self) -> bool {
        self.on
    }

    /// When the next step is due (the host's clock), if the face breathes now.
    pub fn next(&self) -> Option<f64> {
        self.next
    }

    /// After a face's step at `now`: `resting` says the face is at rest in the idle state with the mic on and no
    /// Reduce Motion. Pins this step's beat into `uniforms` for a style that declares [`BREATH`] or [`PEEK`].
    pub fn after_step(
        &mut self,
        style: &OrbStyle,
        uniforms: &mut Uniforms,
        resting: bool,
        now: f64,
    ) {
        // A rate param of the same name is a style's own clock (the SVG face's Line turns its tonearm's ring on one):
        // not a breath at rest, so never pinned and never stepped; such a face breathes on [`SETTLE`].
        let declared = |key| {
            style
                .param_index(key)
                .filter(|i| !style.params[*i].integrate)
        };
        let breath = declared(BREATH).or_else(|| declared(SETTLE));
        let peek = declared(PEEK);
        if !(self.on && resting) || (breath.is_none() && peek.is_none()) {
            self.since = None;
            self.next = None;
            return;
        }
        let since = *self.since.get_or_insert(now);
        let beat = at(now - since);
        if let Some(i) = breath {
            uniforms.set_param(i, beat.breath);
        }
        if let Some(i) = peek {
            uniforms.set_param(i, beat.peek);
        }
        self.next = Some(since + beat.next);
    }
}

#[cfg(test)]
#[path = "breath_tests.rs"]
mod tests;

/// A breath is soft on the GPU (wgpu).
#[cfg(all(test, feature = "wgpu"))]
#[path = "breath_gpu_tests.rs"]
mod gpu_tests;
