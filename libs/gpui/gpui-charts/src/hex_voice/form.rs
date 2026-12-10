//! The speaker's forms. Every form runs through the same envelope, the same per-cell slew and so the same flash bound;
//! only the cells' targets differ.
//!
//! - [`Form::Radial`] (the default): energy lights rings outward from the centre cell, equally on all six sides (hex
//!   distance; Euclidean distance on the LED board); the outermost lit ring glows, the inner rings settle dimmer.
//! - [`Form::Columns`]: the first form, columns rising from a base line, the centre highest.
//! - [`Form::Mirrored`]: the columns up and down from the middle row.
//! - [`Form::Arms`]: six arms along the hex axes from the centre (straight up and down and the four diagonals), each
//!   as long as its band's level (opposite arms share a band).
//! - [`Form::States`]: one behaviour per phase: listening draws the input level inward (rings converging on the
//!   centre), speaking blooms the output outward (radial), thinking sweeps slowly round the centre (no level), idle
//!   breathes on the centre cells only, the mic off is dark with the centre dim. A change of behaviour crossfades the
//!   targets over [`MODE_MS`] on in-out-sine (the cells still follow at the slew's pace).

use super::{Backdrop, Mic, VoiceInput, VoicePhase};
use crate::chart::hex_motion::Ease;

/// The speaker's form (named `Form`: `Shape` is the chart's painted shape).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Form {
    /// Rings outward from the centre cell, on all six sides.
    #[default]
    Radial,
    /// Columns rising from a base line.
    Columns,
    /// Columns up and down from the middle row.
    Mirrored,
    /// Six arms along the hex axes from the centre.
    Arms,
    /// A behaviour per phase: inward listening, outward speaking, a thinking sweep, an idle breath, mic off dark.
    States,
}

impl Form {
    pub const ALL: [Form; 5] = [
        Form::Radial,
        Form::Columns,
        Form::Mirrored,
        Form::Arms,
        Form::States,
    ];

    /// The form's key, for a capture's name.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Form::Radial => "radial",
            Form::Columns => "columns",
            Form::Mirrored => "mirrored",
            Form::Arms => "arms",
            Form::States => "states",
        }
    }

    /// The form's name in words.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Form::Radial => "Radial",
            Form::Columns => "Columns",
            Form::Mirrored => "Mirrored columns",
            Form::Arms => "Six arms",
            Form::States => "Per-state",
        }
    }
}

/// A behaviour change's crossfade, ms (inside the 200 to 400 ms a state change reads as motion, not lag).
pub const MODE_MS: f32 = 300.0;
/// A behaviour change's colour crossfade, ms: the hue turns at once (the brightness follows the slew).
pub const COLOR_MS: f32 = 160.0;
/// One turn of the thinking sweep, seconds.
pub const SWEEP_S: f32 = 2.8;
/// The idle breath on the centre cells: its mean intensity and its swing either side.
pub const BREATH_MID: f32 = 0.17;
pub const BREATH_SWING: f32 = 0.06;

/// What [`Form::States`] does in a phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rhythm {
    /// Idle: a breath on the centre cells.
    #[default]
    Breath,
    /// Listening: the input level drawn inward from the edge.
    Inward,
    /// Speaking: the output level blooming outward.
    Outward,
    /// Thinking: a slow sweep round the centre.
    Sweep,
    /// The mic off: dark, the centre cell dim.
    Muted,
    /// Speaking with a lip-sync signal: mirrored columns as a mouth ([`super::Viseme`]).
    Mouth,
}

impl Rhythm {
    /// Every behaviour, in the order the backdrop keeps their palettes.
    pub const ALL: [Rhythm; 6] = [
        Rhythm::Breath,
        Rhythm::Inward,
        Rhythm::Outward,
        Rhythm::Sweep,
        Rhythm::Muted,
        Rhythm::Mouth,
    ];

    /// Its place in [`Rhythm::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        Rhythm::ALL.iter().position(|m| *m == self).unwrap_or(0)
    }

    /// The brightest a cell gets in this behaviour: listening and thinking stay below the glow and speaking just above
    /// it, so a change has little luminance to shed under the fall's limit (the receipt has the times).
    #[must_use]
    pub fn peak(self) -> f32 {
        match self {
            Rhythm::Inward | Rhythm::Sweep => 0.56,
            Rhythm::Breath | Rhythm::Muted => 0.3,
            // Speaking keeps a faint glowing rim (the glow starts at 0.6) and no brighter: its fall is the slowest
            // change. 0.72 -> 0.62, so a change out of speaking settles in 0.6 s (0.78).
            Rhythm::Outward | Rhythm::Mouth => 0.62,
        }
    }
}

impl Rhythm {
    /// The behaviour for `input`.
    #[must_use]
    pub fn of(input: &VoiceInput) -> Rhythm {
        match (input.mic, input.phase) {
            (Mic::Off, _) => Rhythm::Muted,
            (Mic::On, VoicePhase::Idle) => Rhythm::Breath,
            (Mic::On, VoicePhase::Listening) => Rhythm::Inward,
            (Mic::On, VoicePhase::Thinking) => Rhythm::Sweep,
            (Mic::On, VoicePhase::Speaking) if input.viseme.is_some() => Rhythm::Mouth,
            (Mic::On, VoicePhase::Speaking) => Rhythm::Outward,
        }
    }
}

/// A run lit `h` long seen from a cell `at` along it (rows up a column, rings out from the centre), its full length
/// `span`: 0 past the run, the cell's share at its end; inner cells a dim body brightening outward, the cell just
/// filled glowing most.
#[must_use]
pub fn lit(h: f32, at: f32, span: f32) -> f32 {
    if at < 0.0 || h <= 0.0 {
        return 0.0;
    }
    let fill = (h - at).clamp(0.0, 1.0);
    let body = 0.32 + 0.22 * (at / span.max(1.0)).min(1.0);
    let top = (1.0 - (h - at - 1.0).abs()).clamp(0.0, 1.0) * (h / 1.5).min(1.0);
    fill * (body + (0.98 - body) * top)
}

/// The faint honeycomb every form keeps.
const TEXTURE: f32 = 0.1;

impl Backdrop {
    /// Where the breath is now, -1..1 (its sine), from the f64 clock.
    pub(super) fn breath_phase(&self) -> f32 {
        let period = f64::from(self.tune.breath_s.max(1e-3));
        (self.clock / period * std::f64::consts::TAU).sin() as f32
    }

    /// The breath on the centre cells (rings within `radius`), when active.
    fn centre_breath(&self, ring: f32, radius: f32) -> f32 {
        if !self.active || ring >= radius {
            return 0.0;
        }
        BREATH_MID + BREATH_SWING * self.breath_phase()
    }

    /// The centre's size in rings (a cell on the honeycomb, a few LEDs on the board).
    fn centre_rings(&self) -> f32 {
        (0.08 * self.rings_wide).max(1.2)
    }

    /// Cell `i`'s target under the radial, arms and per-state forms (the grown factor not applied).
    pub(super) fn form_target(&self, i: usize) -> f32 {
        let place = &self.places[i];
        match self.tune.form {
            Form::Radial => self.radial(i),
            Form::Arms => {
                let arm = match place.arm {
                    Some(a) => {
                        let level = self.bands[usize::from(a % 3)].value();
                        lit(self.rings_wide * level, place.ring, self.rings_wide)
                    }
                    // The hub: lit by the strongest band.
                    None if place.ring < 0.5 => lit(
                        self.rings_wide * self.bands.iter().map(|b| b.value()).fold(0.0, f32::max),
                        0.0,
                        self.rings_wide,
                    ),
                    None => 0.0,
                };
                TEXTURE
                    .max(self.centre_breath(place.ring, self.centre_rings()))
                    .max(arm)
            }
            Form::States => {
                let t = Ease::InOutSine.at(self.since * 1000.0 / MODE_MS);
                let (a, b) = (
                    self.mode_target(i, self.from_mode),
                    self.mode_target(i, self.mode),
                );
                a + (b - a) * t
            }
            Form::Columns | Form::Mirrored => 0.0,
        }
    }

    fn radial(&self, i: usize) -> f32 {
        let place = &self.places[i];
        let r = lit(self.rings_wide * self.level(), place.ring, self.rings_wide);
        TEXTURE
            .max(self.centre_breath(place.ring, self.centre_rings()))
            .max(r)
    }

    /// Cell `i`'s target in one per-state behaviour, held under the behaviour's peak.
    fn mode_target(&self, i: usize, mode: Rhythm) -> f32 {
        self.mode_shape(i, mode).min(mode.peak())
    }

    fn mode_shape(&self, i: usize, mode: Rhythm) -> f32 {
        let place = &self.places[i];
        let centre = self.centre_rings();
        match mode {
            Rhythm::Breath => TEXTURE.max(self.centre_breath(place.ring, centre)),
            Rhythm::Outward => self.radial(i),
            Rhythm::Inward => {
                let edge = self.rings_wide;
                let from_edge = edge - place.ring;
                // Scaled to the behaviour's peak so the ring keeps its gradient, not clipped flat.
                TEXTURE.max(lit(edge * self.level(), from_edge, edge) * Rhythm::Inward.peak())
            }
            Rhythm::Sweep => {
                let band = (0.6 * centre, 2.2 * centre);
                if place.ring < band.0 {
                    0.3
                } else if place.ring < band.1 {
                    // A comet: the head at the sweep's angle, a tail fading behind it, clockwise.
                    let turn = (self.clock / f64::from(SWEEP_S)).fract() as f32;
                    let behind = (turn - place.angle).rem_euclid(1.0);
                    TEXTURE.max(0.12 + 0.44 * (-behind / 0.14).exp())
                } else {
                    TEXTURE
                }
            }
            Rhythm::Mouth => self.mouth_target(i),
            Rhythm::Muted => {
                if place.ring < 0.5 * centre {
                    0.2
                } else {
                    0.0
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "form_tests.rs"]
mod tests;
