//! The speaker as a mouth. While speaking, mirrored columns follow the lip-sync signal instead of the raw level: the
//! mouth's openness is the columns' height up and down from the middle row, its width how many columns light. "oo" is
//! narrow and tall, "ee" wide and short, "aa" wide and tall; silence closes it to a dim line.
//!
//! The signal is the one the avatars already take: five vowel weights in the VRM 1.0 lip-sync order aa, ih, ou, ee, oh
//! (the avatar contract's lips track, `vulpine_gpui_scene3d_gltf_vrm::avatar::Lips`, fed by the word-timed mouth
//! shapes), or one openness (Live2D's `LipSync` parameter, or the output level). Plain numbers: no avatar type.

use super::form::lit;
use super::Backdrop;

/// A mouth: how open (0 closed, 1 wide open) and how wide (0 a rounded "oo", 1 a spread "ee"), both 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viseme {
    pub open: f32,
    pub width: f32,
}

/// Each vowel's mouth, in the lip-sync order aa, ih, ou, ee, oh: (openness, width).
pub const VOWELS: [(f32, f32); 5] = [
    (1.0, 0.8),
    (0.45, 0.75),
    (0.8, 0.2),
    (0.32, 1.0),
    (0.75, 0.45),
];

impl Viseme {
    /// Closed.
    pub const CLOSED: Viseme = Viseme {
        open: 0.0,
        width: 0.0,
    };

    /// The mouth five vowel weights make (aa, ih, ou, ee, oh, each 0..1; the kit's avatar `Lips`): the openness the
    /// weights add up to, the width their weighted mean.
    #[must_use]
    pub fn from_vowels(weights: [f32; 5]) -> Viseme {
        let w = weights.map(|v| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        });
        let total: f32 = w.iter().sum();
        if total <= 0.0 {
            return Viseme::CLOSED;
        }
        let open: f32 = w.iter().zip(VOWELS).map(|(v, (o, _))| v * o).sum();
        let width = w.iter().zip(VOWELS).map(|(v, (_, x))| v * x).sum::<f32>() / total;
        Viseme {
            open: open.min(1.0),
            width,
        }
    }

    /// A mouth from one openness (a Live2D `LipSync` value, or the output level), at a middling width.
    #[must_use]
    pub fn from_open(open: f32) -> Viseme {
        Viseme {
            open: if open.is_finite() {
                open.clamp(0.0, 1.0)
            } else {
                0.0
            },
            width: 0.6,
        }
    }
}

impl Backdrop {
    /// Cell `i`'s target as a mouth (the mirrored columns): its column within the width lit up and down from the
    /// middle row to the openness; closed, a dim line along the middle row.
    pub(super) fn mouth_target(&self, i: usize) -> f32 {
        let place = &self.places[i];
        let mouth = self.mouth;
        // From a two-column slit to most of the bell's width.
        let half = 1.0 + mouth.width * self.columns_wide * 1.4;
        let profile = (-(place.column / half).powi(4)).exp();
        if mouth.open < 0.03 {
            return if place.mid_row < 0.6 && profile > 0.5 {
                0.2
            } else {
                0.0
            };
        }
        let h = self.rows_mid * mouth.open * profile;
        0.1f32.max(lit(h, place.mid_row, self.rows_mid))
    }
}
