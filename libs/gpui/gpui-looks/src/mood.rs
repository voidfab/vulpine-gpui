//! One grade for a whole scene. Presets and analytic wave adapted from
//! koi-no-yume's moods.js and water.js (MIT; see LICENSE-koi-no-yume).

use gpui::{Hsla, Rgba};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterGrade {
    pub sky: [Hsla; 2],
    pub sky_amt: f32,
    pub mist: f32,
    pub glint: f32,
    pub bloom: f32,
    pub desat: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub warm: [f32; 3],
    pub vignette: f32,
}

const fn sky(h: f32, s: f32, l: f32) -> Hsla {
    Hsla { h, s, l, a: 1. }
}

impl WaterGrade {
    pub const SUNNY: Self = Self {
        sky: [sky(0., 0., 1.); 2],
        sky_amt: 0.,
        mist: 0.,
        glint: 0.10,
        bloom: 1.,
        desat: 0.,
        exposure: 1.,
        contrast: 1.04,
        warm: [1., 0.995, 0.972],
        vignette: 0.10,
    };
    pub const CLEAR: Self = Self {
        sky: [sky(0.575521, 1., 0.874510), sky(0.565217, 1., 0.954902)],
        sky_amt: 0.22,
        glint: 0.14,
        bloom: 1.10,
        exposure: 1.02,
        contrast: 1.06,
        warm: [0.98, 1., 1.03],
        vignette: 0.08,
        ..Self::SUNNY
    };
    pub const MIST: Self = Self {
        sky: [
            sky(0.433333, 0.185185, 0.894118),
            sky(0.416667, 0.214286, 0.945098),
        ],
        sky_amt: 0.34,
        mist: 0.42,
        glint: 0.11,
        bloom: 0.70,
        desat: 0.07,
        exposure: 0.99,
        contrast: 1.02,
        warm: [0.96, 0.99, 0.99],
        vignette: 0.10,
    };
    pub const SUNSET: Self = Self {
        sky: [
            sky(0.074405, 1., 0.670588),
            sky(0.722222, 0.240642, 0.633333),
        ],
        sky_amt: 0.86,
        mist: 0.08,
        glint: 1.42,
        bloom: 1.25,
        desat: 0.06,
        exposure: 1.05,
        contrast: 1.16,
        warm: [1.19, 0.94, 0.79],
        vignette: 0.16,
    };
    pub const MOONLIGHT: Self = Self {
        sky: [
            sky(0.609195, 1., 0.943137),
            sky(0.620690, 0.243697, 0.466667),
        ],
        sky_amt: 0.86,
        mist: 0.10,
        glint: 1.15,
        bloom: 1.40,
        desat: 0.28,
        exposure: 0.86,
        contrast: 1.12,
        warm: [0.92, 0.98, 1.12],
        vignette: 0.17,
    };
    pub const RAIN: Self = Self {
        sky: [
            sky(0.606481, 1., 0.929412),
            sky(0.614035, 0.270142, 0.413725),
        ],
        sky_amt: 0.86,
        mist: 0.14,
        glint: 1.10,
        bloom: 1.12,
        desat: 0.24,
        exposure: 0.96,
        contrast: 1.09,
        warm: [0.92, 0.98, 1.10],
        vignette: 0.16,
    };
    pub const ALL: [Self; 6] = [
        Self::SUNNY,
        Self::CLEAR,
        Self::MIST,
        Self::SUNSET,
        Self::MOONLIGHT,
        Self::RAIN,
    ];

    /// Interpolate the sky in display RGB, not hue: no trip through
    /// green when the evening warms from violet to tangerine.
    pub fn lerp(self, next: Self, t: f32) -> Self {
        if t <= 0. || t.is_nan() || self == next {
            return self;
        }
        if t >= 1. {
            return next;
        }
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            sky: std::array::from_fn(|i| {
                let (a, b) = (Rgba::from(self.sky[i]), Rgba::from(next.sky[i]));
                Rgba {
                    r: mix(a.r, b.r),
                    g: mix(a.g, b.g),
                    b: mix(a.b, b.b),
                    a: mix(a.a, b.a),
                }
                .into()
            }),
            sky_amt: mix(self.sky_amt, next.sky_amt),
            mist: mix(self.mist, next.mist),
            glint: mix(self.glint, next.glint),
            bloom: mix(self.bloom, next.bloom),
            desat: mix(self.desat, next.desat),
            exposure: mix(self.exposure, next.exposure),
            contrast: mix(self.contrast, next.contrast),
            warm: std::array::from_fn(|i| mix(self.warm[i], next.warm[i])),
            vignette: mix(self.vignette, next.vignette),
        }
    }
}

/// An outward-only crest at `progress` of its final radius. Unlike a
/// disturbance of the height field it can never reflect from the bank.
pub fn ring_band(distance: f32, progress: f32, sharpness: f32) -> f32 {
    if !(0.0..1.0).contains(&progress) {
        return 0.;
    }
    (-(distance - progress).abs() * sharpness.max(0.)).exp() * (1. - progress).powi(2)
}
