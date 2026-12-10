//! The VRM's lips: a track of lip cues on the VRM 1.0 lip-sync presets aa, ih, ou, ee and oh.
//!
//! The cues come from the mouth shapes (a host's viseme track: a word's letters on a 110 ms tick, a pause closing
//! the mouth, the last cue the rest), each shape given as five lip weights there (`Mouth::vrm_lips`), timed from the
//! segment-anchored words when the gateway sends them and from the syllable estimate otherwise (`Track::lip_cues`). The
//! kit takes the cues as plain numbers, so it needs no word of the fox's.
//!
//! [`LipTrack::at`] eases each cue in from the one before over [`EASE_MS`] (smoothstep, the 70 ms: a jaw and lips
//! blend, never cut), and the track has settled [`EASE_MS`] after its last cue, when the scene may rest.

/// The five lip presets' weights, in [`Expression::VOWELS`](super::Expression::VOWELS) order: aa, ih, ou, ee, oh.
pub type Lips = [f32; 5];

/// How long a cue takes to blend in from the one before, ms (the `EASE_MS`).
pub const EASE_MS: f64 = 70.0;

/// Lip cues on a clock in ms from the track's start: `(at, lips)`, in time order, the last one normally the rest (all
/// 0).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LipTrack {
    cues: Vec<(u64, Lips)>,
}

impl LipTrack {
    /// A track of `cues`: sorted by time, each weight clamped to `0..=1` (a NaN is 0), and a rest cue added one ease
    /// after the last when the last is not one, so a track always ends with the lips closed.
    pub fn new(cues: impl IntoIterator<Item = (u64, Lips)>) -> LipTrack {
        let mut cues: Vec<(u64, Lips)> = cues
            .into_iter()
            .map(|(at, lips)| {
                (
                    at,
                    lips.map(|w| if w.is_nan() { 0.0 } else { w.clamp(0.0, 1.0) }),
                )
            })
            .collect();
        cues.sort_by_key(|(at, _)| *at);
        if let Some((at, lips)) = cues.last().copied()
            && lips != [0.0; 5]
        {
            cues.push((at + EASE_MS as u64, [0.0; 5]));
        }
        LipTrack { cues }
    }

    /// The cues.
    pub fn cues(&self) -> &[(u64, Lips)] {
        &self.cues
    }

    /// The lips at `t_ms`: the cue under way, eased in from the one before over [`EASE_MS`]. All 0 before the first
    /// cue.
    pub fn at(&self, t_ms: f64) -> Lips {
        let i = self
            .cues
            .iter()
            .take_while(|(at, _)| *at as f64 <= t_ms)
            .count();
        if i == 0 {
            return [0.0; 5];
        }
        let (at, now) = self.cues[i - 1];
        let before = if i >= 2 { self.cues[i - 2].1 } else { [0.0; 5] };
        let x = ((t_ms - at as f64) / EASE_MS).clamp(0.0, 1.0) as f32;
        let k = x * x * (3.0 - 2.0 * x);
        std::array::from_fn(|v| before[v] + (now[v] - before[v]) * k)
    }

    /// When the track has settled, ms: its last cue's ease done (0 for an empty track).
    pub fn settled_at(&self) -> f64 {
        self.cues.last().map_or(0.0, |(at, _)| *at as f64 + EASE_MS)
    }
}
