//! Backdrop metering, after Glasswork (see NOTICE). The host supplies its own
//! photo or palette samples. No framebuffer read, timer or global ink state.

use super::Frost;
use gpui::{hsla, px};

/// Straight, encoded sRGB.
pub type SampleRgb = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContrastInk {
    Black,
    White,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropSample {
    pub color: SampleRgb,
    pub lum: f32,
    pub texture: f32,
    low: f32,
    high: f32,
    darkest_channels: SampleRgb,
}

fn channel(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0., 1.)
    } else {
        0.
    }
}

pub fn luminance(rgb: SampleRgb) -> f32 {
    let [r, g, b] = rgb.map(channel).map(|v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    r * 0.2126 + g * 0.7152 + b * 0.0722
}

/// Discard the two lightest and darkest samples for the material, but not
/// for ink safety: a single specular highlight can still hide a letter.
pub fn trimmed_sample(grid: &[SampleRgb; 15]) -> BackdropSample {
    let mut samples = grid.map(|rgb| (luminance(rgb), rgb.map(channel)));
    samples.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let middle = &samples[2..13];
    let color = std::array::from_fn(|k| middle.iter().map(|s| s.1[k]).sum::<f32>() / 11.);
    let low = samples[0].0;
    let high = samples[14].0;
    BackdropSample {
        color,
        lum: middle.iter().map(|s| s.0).sum::<f32>() / 11.,
        texture: high - low,
        low,
        high,
        darkest_channels: std::array::from_fn(|k| {
            samples.iter().map(|s| s.1[k]).fold(1., f32::min)
        }),
    }
}

pub fn pick_ink(lum: f32, previous: Option<ContrastInk>, threshold: f32, band: f32) -> ContrastInk {
    let edge = match previous {
        Some(ContrastInk::White) => threshold + band.abs(),
        Some(ContrastInk::Black) => threshold - band.abs(),
        None => threshold,
    };
    if lum >= edge {
        ContrastInk::Black
    } else {
        ContrastInk::White
    }
}

/// Minimum straight-alpha black or white backing for 4.5:1. The linear
/// compositor is the brighter case by convexity of sRGB decoding. For
/// encoded blending use a conservative component-wise lower envelope.
pub fn tint_floor(patch: BackdropSample, ink: ContrastInk, tint_level: f32) -> f32 {
    let safe = |a: f32| match ink {
        ContrastInk::White => {
            let peak = patch.high.max(patch.lum + patch.texture * 0.5).min(1.);
            peak * (1. - a) <= 1.05 / 4.5 - 0.05
        }
        ContrastInk::Black => {
            let low = patch.low.min(patch.lum - patch.texture * 0.5).max(0.);
            let encoded = luminance(patch.darkest_channels.map(|c| c * (1. - a) + a));
            encoded.min(low * (1. - a) + a) >= 0.175
        }
    };
    let (mut lo, mut hi) = (channel(tint_level).min(0.9), 0.9);
    if safe(lo) {
        return lo;
    }
    for _ in 0..16 {
        let a = (lo + hi) * 0.5;
        if safe(a) {
            hi = a;
        } else {
            lo = a;
        }
    }
    hi
}

impl BackdropSample {
    fn chroma(self) -> f32 {
        self.color.into_iter().fold(0., f32::max) - self.color.into_iter().fold(1., f32::min)
    }

    pub fn saturation(self) -> f32 {
        (1. - self.chroma()).max(0.45)
    }
}

impl Frost {
    pub fn adapted(self, patch: BackdropSample) -> Self {
        self.for_ink(patch, pick_ink(patch.lum, None, 0.5, 0.05))
    }

    /// Use this form on a moving backdrop, passing the host's hysteretic ink.
    pub fn for_ink(self, patch: BackdropSample, ink: ContrastInk) -> Self {
        let near = 1. - (2. * patch.lum - 1.).abs();
        let density = channel(0.55 * near + 0.7 * patch.texture + 0.3 * patch.chroma());
        let tint = tint_floor(patch, ink, self.tint.a + density * 0.28);
        // Leave room for the darkest/lightest grain pixel and 8-bit quantization.
        let alpha = (tint + self.grain.clamp(0., 0.05) + 1. / 255.).min(0.9);
        Self {
            radius: px((f32::from(self.radius) + density * 3.).clamp(0., 12.5)),
            tint: hsla(
                self.tint.h,
                self.tint.s * patch.saturation(),
                if ink == ContrastInk::Black { 1. } else { 0. },
                alpha,
            ),
            grain: self.grain.clamp(0., 0.05),
        }
    }
}
