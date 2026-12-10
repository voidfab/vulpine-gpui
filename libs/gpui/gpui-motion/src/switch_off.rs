//! The CRT switch-off: a closing chip squeezes to a line on a spring, the line shrinks to a dot, the dot closes and
//! lets go of one faint ripple, then nothing is left and nothing asks for a frame. Pure curves of the seconds since the
//! close; `vulpine_gpui_components::wave_edge::paint_switch_off` draws a [`Collapse`].
//!
//! Ported from earwig (the overlay pill's switch-off; MIT, Copyright (c) 2026 Alex Decious; the notice is
//! `libs/gpui/gpui-motion/LICENSE-earwig`): the collapse spring whose overshoot thins the line on a log scale, the
//! stretch as it flattens, the line into the dot, the dot's close and the ripple's rise and fade, with earwig's
//! timings. Added here: [`Collapse::reduced`], Reduce Motion's plain fade with no squeeze and no ripple.

use crate::easing::smoothstep;

/// The whole switch-off: past this nothing is drawn (a few frames past [`END`]'s last trace in earwig).
pub const DURATION: f32 = 0.4;
/// When the ripple's last trace is gone: [`at`] answers `None` from here.
pub const END: f32 = 0.38;
/// Reduce Motion's fade.
pub const REDUCED: f32 = 0.12;

/// The content's fade, done before the chip squeezes past it.
const FADE: f32 = 0.05;
/// The squeeze to a line: a spring (rad/s, damping ratio) whose overshoot thins the line.
const COLLAPSE: (f32, f32) = (32., 0.7);
/// How much the overshoot thins the line, on a log scale of the chip's height.
const SPRING_THIN: f32 = 1.5;
/// Line thickness and dot diameter, px.
pub const LINE: f32 = 3.;
const DOT: f32 = LINE;
/// How much wider the chip grows as it flattens.
const STRETCH: f32 = 0.03;
/// Seconds over which the line shrinks to the dot.
const SHRINK: (f32, f32) = (0.13, 0.265);
/// The tint comes in below this share of the height.
const TINTS_FROM: f32 = 0.3;
/// When the dot has closed.
const CLOSED: f32 = 0.315;
/// The ripple's final diameter (px), peak opacity, and the share of its life it takes to rise.
pub const RIPPLE_SIZE: f32 = 34.;
const RIPPLE_OPACITY: f32 = 0.55;
const RIPPLE_RISE: f32 = 0.15;

/// One frame of the switch-off, centred where the chip was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collapse {
    pub width: f32,
    pub height: f32,
    /// What is left of the chip's picture (its ripples, its content): 1 whole, 0 a line.
    pub picture: f32,
    /// From the chip's own colours (0) to the line's ink (1).
    pub tint: f32,
    /// The glow around the line and the dot.
    pub glow: f32,
    pub alpha: f32,
    /// The content's opacity (a label inside the chip).
    pub content: f32,
    pub ripple: Option<Ripple>,
}

/// A faint ring spreading from the centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ripple {
    pub diameter: f32,
    pub opacity: f32,
}

/// The switch-off of a `width` x `height` chip `t` seconds in; `None` once nothing is left.
pub fn at(t: f32, width: f32, height: f32) -> Option<Collapse> {
    let t = if t.is_finite() { t.max(0.) } else { END };
    if t >= END {
        return None;
    }
    let full = height.max(LINE);
    let squash = spring(t, COLLAPSE);
    let collapsed = if squash >= 0. {
        LINE + (full - LINE) * squash
    } else {
        LINE * (full / LINE).powf(SPRING_THIN * squash)
    };
    let picture = ((collapsed - LINE) / (full - LINE).max(f32::EPSILON)).clamp(0., 1.);

    let shrink = progress(t, SHRINK.0, SHRINK.1);
    let stretched = width * (1. + STRETCH * (1. - picture));
    let long = stretched + (DOT - stretched) * smoothstep(0.0, 1.0, shrink);
    // Never taller than wide, so the line ends as a round dot.
    let mut size = (long, collapsed.min(long));
    // The dot contracts evenly while it fades.
    let close = progress(t, SHRINK.1, CLOSED);
    if close > 0. {
        let diameter = DOT * (1. - 0.6 * close);
        size = (diameter, diameter);
    }
    let ripple = (t >= SHRINK.1).then(|| {
        let life = progress(t, SHRINK.1, END);
        Ripple {
            diameter: DOT + (RIPPLE_SIZE - DOT) * (1. - (1. - life).powf(2.5)),
            opacity: RIPPLE_OPACITY
                * smoothstep(0.0, 1.0, life / RIPPLE_RISE)
                * (1. - life).powf(1.5),
        }
    });
    let tint = 1. - smoothstep(0.0, 1.0, progress(collapsed, LINE, TINTS_FROM * full));
    Some(Collapse {
        width: size.0,
        height: size.1,
        picture,
        tint,
        glow: tint,
        alpha: 1. - smoothstep(0.0, 1.0, close),
        content: 1. - smoothstep(0.0, 1.0, t / FADE),
        ripple,
    })
}

impl Collapse {
    /// Reduce Motion's switch-off `t` seconds in: the chip as it was, fading out over [`REDUCED`]; no squeeze, no
    /// ripple. `None` once faded.
    pub fn reduced(t: f32, width: f32, height: f32) -> Option<Collapse> {
        let t = if t.is_finite() { t.max(0.) } else { REDUCED };
        if t >= REDUCED {
            return None;
        }
        let alpha = 1. - smoothstep(0.0, 1.0, t / REDUCED);
        Some(Collapse {
            width,
            height,
            picture: 1.,
            tint: 0.,
            glow: 0.,
            alpha,
            content: alpha,
            ripple: None,
        })
    }
}

/// Whether a switch-off `t` seconds in still draws: a host asks for frames only while this holds.
pub fn needs_frame(t: f32, reduce_motion: bool) -> bool {
    t.is_finite() && t < if reduce_motion { REDUCED } else { END }
}

/// Damped spring from 1 at rest toward 0; dips below 0 when it overshoots.
fn spring(t: f32, (omega, zeta): (f32, f32)) -> f32 {
    let damped = omega * (1. - zeta * zeta).sqrt();
    (-zeta * omega * t).exp() * ((damped * t).cos() + zeta * omega / damped * (damped * t).sin())
}

/// How far `x` is from `from` to `to`, within 0..1.
fn progress(x: f32, from: f32, to: f32) -> f32 {
    ((x - from) / (to - from)).clamp(0., 1.)
}

#[cfg(test)]
#[path = "switch_off_tests.rs"]
mod tests;
