//! A palette per state at the same luminance, and the luminance law the slew limits run on.
//!
//! - [`IntensityRamp::tinted`] turns the speaker's palette to one hue stop by stop, each stop solved for the same relative
//!   luminance as the original's (its chroma eased down where the hue cannot reach it inside sRGB). A state change
//!   then swaps hue at once while the brightness is untouched, and a hue change at constant luminance is no WCAG flash
//!   (the flash test counts luminance, and cycles the states at 4 Hz).
//! - [`Law`]: the palette's relative luminance by intensity, made monotone, with its inverse. The backdrop limits each
//!   cell's luminance itself (up and down per second), so the flash bound needs no slope factor, and a dim cell
//!   (little luminance to lose) fades as fast as the bound allows.

use gpui::Rgba;

use super::flash;
use super::form::Rhythm;
use super::IntensityRamp;
use vulpine_gpui_looks::color::{self, Oklab};

/// Samples of the luminance law across intensity 0..1.
const SAMPLES: usize = 256;

/// A palette's relative luminance by intensity (composited over its ground), monotone, and its inverse.
#[derive(Clone, Debug, PartialEq)]
pub struct Law {
    y: Vec<f32>,
}

impl Law {
    /// `palette`'s law.
    #[must_use]
    pub fn of(palette: &IntensityRamp) -> Law {
        let mut top = 0.0f32;
        let y = (0..=SAMPLES)
            .map(|i| {
                top = top.max(flash::luminance(
                    palette.at(i as f32 / SAMPLES as f32),
                    palette.ground,
                ));
                top
            })
            .collect();
        Law { y }
    }

    /// The luminance at intensity `g`.
    #[must_use]
    pub fn y(&self, g: f32) -> f32 {
        let x = g.clamp(0.0, 1.0) * SAMPLES as f32;
        let i = (x.floor() as usize).min(SAMPLES - 1);
        self.y[i] + (self.y[i + 1] - self.y[i]) * (x - i as f32)
    }

    /// The lowest intensity whose luminance is `y` (clamped to the law's range).
    #[must_use]
    pub fn g(&self, y: f32) -> f32 {
        let y = y.clamp(self.y[0], self.y[SAMPLES]);
        let i = self.y.partition_point(|v| *v < y).clamp(1, SAMPLES);
        let (a, b) = (self.y[i - 1], self.y[i]);
        let f = if b > a { (y - a) / (b - a) } else { 0.0 };
        (i as f32 - 1.0 + f) / SAMPLES as f32
    }
}

/// `c` in OKLab at hue `hue` (degrees) and `chroma`, its lightness solved for luminance `y` over `ground`; clipped to
/// sRGB. `None` when no lightness reaches `y` at that chroma.
fn at_luminance(y: f32, hue: f32, chroma: f32, ground: Rgba) -> Option<Rgba> {
    let (a, b) = (
        chroma * hue.to_radians().cos(),
        chroma * hue.to_radians().sin(),
    );
    let make = |l: f32| color::clipped_srgb(color::oklab(l, a, b, 1.0));
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..32 {
        let mid = (lo + hi) / 2.0;
        if flash::luminance(make(mid), ground) < y {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let c = make((lo + hi) / 2.0);
    ((flash::luminance(c, ground) - y).abs() < 0.004).then_some(c)
}

fn chroma(c: Oklab) -> f32 {
    (c.a * c.a + c.b * c.b).sqrt()
}

impl IntensityRamp {
    /// The palette turned to `hue` (OKLab degrees) at `scale` of each stop's chroma, every stop at its own luminance
    /// (the ground stop kept).
    #[must_use]
    pub fn tinted(&self, hue: f32, scale: f32) -> IntensityRamp {
        let mut out = *self;
        for (i, stop) in self.stops.iter().enumerate().skip(1) {
            let y = flash::luminance(*stop, self.ground);
            let c0 = chroma(color::rgba_to_oklab(*stop)) * scale.max(0.0);
            // Ease the chroma down until the hue reaches the luminance inside sRGB.
            out.stops[i] = (0..=10)
                .map(|k| c0 * (1.0 - k as f32 / 10.0))
                .find_map(|c| at_luminance(y, hue, c, self.ground))
                .unwrap_or(*stop);
        }
        out
    }
}

/// The palette a per-state behaviour wears, from the speaker's own: speaking keeps it (violet into the fox orange),
/// listening turns cyan, thinking magenta, idle a quiet blue, the mic off grey.
#[must_use]
pub fn for_mode(base: &IntensityRamp, mode: Rhythm) -> IntensityRamp {
    match mode {
        Rhythm::Outward | Rhythm::Mouth => *base,
        Rhythm::Inward => base.tinted(205.0, 0.9),
        Rhythm::Sweep => base.tinted(330.0, 0.9),
        Rhythm::Breath => base.tinted(255.0, 0.45),
        Rhythm::Muted => base.tinted(0.0, 0.0),
    }
}
