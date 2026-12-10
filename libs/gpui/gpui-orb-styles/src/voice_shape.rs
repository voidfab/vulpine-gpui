//! The voice's shape: the bands, the slow phrase level and a short spectrum a look reads beside the two levels, pinned
//! by the face into a style that declares them. After voice-ring's follower (Libraries.dev,
//! packages/voice-ring/src/voice.ts; MIT, Copyright (c) 2026 Jakub Antalik; the notice is `LICENSE-voice-ring`).
//!
//! - **The bands** (`voice_lo`, `voice_mid`, `voice_hi`: chest, vowels, sibilance): the host's band tap folded to three
//!   ([`crate::bands`]: 80-300 Hz, 300-2000 Hz, 2000-5000 Hz) while the agent speaks and the host has one; otherwise
//!   upstream's life for a plain level (`readLevel`): the lows the level itself, the mids and highs on slow out-of-phase
//!   drifts of it. Each follows on a one-pole envelope, fast up and slower down.
//! - **The soft envelopes** (`voice_soft`, `voice_soft_lo`, `voice_soft_mid`): the voice's level and the two lower bands through
//!   upstream's slow follower (0.35 s up, 0.9 s down), for shape and amplitude, which read as mechanical when they pump
//!   with every syllable; the fast values stay for what should flicker.
//! - **The spectrum** (`voice_s0` .. `voice_s7`, low to high): the tap's sixteen bands in pairs, or upstream's two formant humps
//!   wandering a plain level's spectrum, on the fast envelope.
//!
//! Rest is exact: a value falling toward silence snaps to 0 under [`REST`], and every envelope comes home in about two
//! seconds once the state rests, so an idle face asks for no frame. Under Reduce Motion every value is 0 (the still).

use crate::bands::BANDS;

/// The param a style declares to read the voice's level on the slow envelope.
pub const SOFT: &str = "voice_soft";
/// The params a style declares to read the three bands (fast), low first.
pub const BAND_KEYS: [&str; 3] = ["voice_lo", "voice_mid", "voice_hi"];
/// The params a style declares to read the two lower bands on the slow envelope.
pub const SOFT_BAND_KEYS: [&str; 2] = ["voice_soft_lo", "voice_soft_mid"];
/// How many slots the spectrum holds, and the params that read them, low first.
pub const SPECTRUM_SLOTS: usize = 8;
pub const SPECTRUM_KEYS: [&str; SPECTRUM_SLOTS] = [
    "voice_s0", "voice_s1", "voice_s2", "voice_s3", "voice_s4", "voice_s5", "voice_s6", "voice_s7",
];

/// A value falling toward silence snaps to 0 under this.
pub const REST: f32 = 1e-3;
/// The fast envelope, seconds (upstream's default attack and release; the bands release a little slower).
const ATTACK: f64 = 0.06;
const RELEASE: f64 = 0.32;
/// The slow envelope (upstream's SOFT_ATTACK and SOFT_RELEASE).
const SOFT_ATTACK: f64 = 0.35;
const SOFT_RELEASE: f64 = 0.9;
/// Once the state rests, every envelope releases at least this fast, so the face comes to rest with the driver's own
/// springs instead of drifting down for seconds.
const REST_RELEASE: f64 = 0.25;
/// The tap's bands that make each of the three (80-300 Hz, 300-2000 Hz, 2000-5000 Hz on [`crate::bands::edge_hz`]).
const FOLD: [(usize, usize); 3] = [(0, 5), (5, 12), (12, BANDS)];

/// What the face hears this frame: the voice's level (the mic while the user speaks, the reply while the agent does)
/// and the played reply's bands when the host has a tap.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heard {
    pub level: f64,
    pub tap: Option<[f32; BANDS]>,
}

/// The follower (see the module docs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceShape {
    bands: [f32; 3],
    soft: f32,
    soft_bands: [f32; 2],
    spectrum: [f32; SPECTRUM_SLOTS],
    settled: bool,
}

/// One-pole follower: fast up (`attack`), slow down (`release`); snapped to the target once within a hair of it, and to
/// 0 under [`REST`] on the way down.
fn follow(prev: f32, target: f32, dt: f64, attack: f64, release: f64) -> f32 {
    let tau = if target > prev { attack } else { release };
    let k = 1.0 - (-dt / tau.max(1e-3)).exp();
    let next = prev + (target - prev) * k as f32;
    if (next - target).abs() < 1e-4 || (target <= 0.0 && next < REST) {
        target
    } else {
        next
    }
}

/// Upstream's raw readings for a plain level at `clock` seconds (`readLevel`): the three bands and the sixteen-slot
/// spectrum, the slots then paired into [`SPECTRUM_SLOTS`].
pub fn plain_level(level: f64, clock: f64) -> ([f32; 3], [f32; SPECTRUM_SLOTS]) {
    let raw = level.clamp(0.0, 1.0);
    let t = clock;
    let bands = [
        raw,
        raw * (0.72 + 0.28 * (t * 2.3).sin()),
        raw * (0.6 + 0.4 * (t * 3.7 + 2.0).sin()),
    ];
    let c1 = 0.28 + 0.1 * (t * 2.3).sin() + 0.05 * (t * 5.1).sin();
    let c2 = 0.64 + 0.1 * (t * 1.7 + 1.0).sin();
    let slot = |k: usize| {
        let f = k as f64 / 15.0;
        let hump = (-(f - c1).powi(2) / 0.012).exp() + 0.6 * (-(f - c2).powi(2) / 0.008).exp();
        raw * (0.25 + 0.75 * hump) * (1.0 - 0.4 * f)
    };
    let spectrum =
        std::array::from_fn(|k| (0.5 * (slot(2 * k) + slot(2 * k + 1))).clamp(0.0, 1.0) as f32);
    (bands.map(|b| b.clamp(0.0, 1.0) as f32), spectrum)
}

/// A tap's sixteen bands folded: the three voice bands (each its bands' mean) and the paired spectrum.
pub fn fold_tap(tap: &[f32; BANDS]) -> ([f32; 3], [f32; SPECTRUM_SLOTS]) {
    let mean = |a: usize, b: usize| tap[a..b].iter().sum::<f32>() / (b - a) as f32;
    let bands = FOLD.map(|(a, b)| mean(a, b).clamp(0.0, 1.0));
    let spectrum = std::array::from_fn(|k| mean(2 * k, 2 * k + 2).clamp(0.0, 1.0));
    (bands, spectrum)
}

impl VoiceShape {
    /// Advances the envelopes by `dt` seconds toward what is `heard` (`None`: nothing, the thinking and idle states)
    /// at `clock` seconds; `rests` when the face's state rests (its envelopes come home fast), `reduced` under Reduce
    /// Motion (every value 0 at once).
    pub fn step(&mut self, dt: f64, heard: Option<Heard>, clock: f64, rests: bool, reduced: bool) {
        let before = self.clone();
        if reduced {
            *self = VoiceShape {
                settled: true,
                ..VoiceShape::default()
            };
            return;
        }
        let (bands, spectrum) = match heard {
            Some(Heard { tap: Some(tap), .. }) => fold_tap(&tap),
            Some(Heard { level, tap: None }) if level > 0.0 => plain_level(level, clock),
            _ => ([0.0; 3], [0.0; SPECTRUM_SLOTS]),
        };
        let level = heard.map_or(0.0, |h| h.level.clamp(0.0, 1.0) as f32);
        let cap = |r: f64| if rests { r.min(REST_RELEASE) } else { r };
        for (v, t) in self.bands.iter_mut().zip(bands) {
            *v = follow(*v, t, dt, ATTACK, cap(RELEASE * 1.15));
        }
        for (v, t) in self.spectrum.iter_mut().zip(spectrum) {
            *v = follow(*v, t, dt, ATTACK, cap(RELEASE));
        }
        self.soft = follow(self.soft, level, dt, SOFT_ATTACK, cap(SOFT_RELEASE));
        for (k, v) in self.soft_bands.iter_mut().enumerate() {
            *v = follow(*v, self.bands[k], dt, SOFT_ATTACK, cap(SOFT_RELEASE));
        }
        self.settled = VoiceShape {
            settled: before.settled,
            ..self.clone()
        } == before;
    }

    /// Whether the last step changed nothing (the face may rest).
    pub fn at_rest(&self) -> bool {
        self.settled
    }

    /// Every value with the key a style declares to read it.
    pub fn pins(&self) -> impl Iterator<Item = (&'static str, f32)> + '_ {
        BAND_KEYS
            .into_iter()
            .zip(self.bands)
            .chain(std::iter::once((SOFT, self.soft)))
            .chain(SOFT_BAND_KEYS.into_iter().zip(self.soft_bands))
            .chain(SPECTRUM_KEYS.into_iter().zip(self.spectrum))
    }
}

/// Whether `key` is one this follower pins (the face's signal, not a look's knob: it follows the voice, so the tests'
/// per-frame bounds on a look's params leave it out, as they leave out the onsets' kick and the trail's ledger). The
/// keys carry `voice_` so no look's own knob (radar's `lo`, Aura's `soft`) is ever pinned.
pub fn is_shape(key: &str) -> bool {
    BAND_KEYS
        .iter()
        .chain(&SOFT_BAND_KEYS)
        .chain(&SPECTRUM_KEYS)
        .chain(std::iter::once(&SOFT))
        .any(|k| *k == key)
}

/// Whether a style declares any of the keys this follower pins.
pub fn declared(style: &crate::OrbStyle) -> bool {
    BAND_KEYS
        .iter()
        .chain(&SOFT_BAND_KEYS)
        .chain(&SPECTRUM_KEYS)
        .chain(std::iter::once(&SOFT))
        .any(|k| style.param_index(k).is_some())
}

#[cfg(test)]
#[path = "voice_shape_tests.rs"]
mod tests;
