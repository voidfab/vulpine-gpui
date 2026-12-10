//! [`Pending`]: a repeating shimmer over text that is still arriving, beside [`Decode`] and [`Typewriter`]. A soft band
//! of light crosses the line left to right every period; each letter's level is a raised cosine of its distance from
//! the band, drawn by mixing the ghost ink toward the ink in OKLab ([`DecodeState::Shimmer`]). It stops (no more
//! frames) the moment the text is no longer pending, and Reduce Motion holds one dim frame. Technique after
//! gpui-glint's shimmer text, re-derived (the zip's license was not read as a port).

use super::{DecodeState, TextRuns};

/// A shimmer over pending text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pending {
    /// One pass of the band across the line, ms.
    pub period_ms: f64,
    /// The band's half-width as a fraction of the line (0.05 to 1).
    pub band: f32,
    /// Hold one dim still frame (Reduce Motion): no frames are asked for.
    pub still: bool,
    /// No new word for this long and the shimmer rests ([`Pending::live`]), ms.
    pub stall_ms: f64,
}

/// The shimmer steps at most this often a second: a tick is no shorter than a thirtieth of a second.
pub const MAX_HZ: f64 = 30.0;

impl Default for Pending {
    /// A pass every 1.6 s, the band a fifth of the line each side.
    fn default() -> Self {
        Pending {
            period_ms: 1600.0,
            band: 0.2,
            still: false,
            stall_ms: 8_000.0,
        }
    }
}

impl Pending {
    /// One step of the shimmer, ms: a 48th of a pass, never shorter than 1/[`MAX_HZ`] s.
    pub fn tick_ms(&self) -> f64 {
        (self.period_ms.max(1.0) / 48.0).max(1000.0 / MAX_HZ)
    }

    /// How long until the next step after `now` ms (always within one tick).
    pub fn next_tick_ms(&self, now: f64) -> f64 {
        let tick = self.tick_ms();
        tick - now.rem_euclid(tick)
    }

    /// Where in its pass the band is at `now` ms (0..1), periodic in `period_ms`, in whole steps.
    pub fn phase(&self, now: f64) -> f32 {
        let tick = self.tick_ms();
        let steps = (self.period_ms.max(1.0) / tick).round().max(1.0);
        let step = (now / tick + 1e-6).floor().rem_euclid(steps);
        (step / steps) as f32
    }

    /// Whether a stream whose last word arrived at `last_ms` is still worth shimmering at `now` ms.
    pub fn live(&self, now: f64, last_ms: f64) -> bool {
        let quiet = now - last_ms;
        (0.0..self.stall_ms).contains(&quiet)
    }

    /// The line at `now` ms; `pending` is whether more of it is still on its way. A line no longer pending is plain
    /// ink and asks for no frames.
    pub fn frame(&self, text: &str, now: f64, pending: bool) -> TextRuns {
        let mut frame = TextRuns::default();
        if text.is_empty() {
            return frame;
        }
        if !pending {
            frame.push(text, DecodeState::Settled);
            return frame;
        }
        if self.still {
            frame.push(text, DecodeState::Ghost);
            return frame;
        }
        frame.moving = true;
        let band = self.band.clamp(0.05, 1.0);
        // the band's center runs from one band-width before the line to one after it, so each pass enters and leaves
        let center = -band + self.phase(now) * (1.0 + 2.0 * band);
        let count = text.chars().count().max(1) as f32;
        for (i, c) in text.chars().enumerate() {
            let at = (i as f32 + 0.5) / count;
            let d = ((at - center).abs() / band).min(1.0);
            let level = 0.5 * (1.0 + (std::f32::consts::PI * d).cos());
            frame.push_char(c, DecodeState::Shimmer((level * 8.0).round() / 8.0));
        }
        frame
    }
}

#[cfg(test)]
#[path = "text_fx_pending_tests.rs"]
mod tests;
