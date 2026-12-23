//! Interchangeable optical layers for a round orb. The underlying style, voice
//! driver, shutter and host's frame schedule don't depend on the chosen layer.
//! Based on orbkit's WRAPPER_SPECS (MIT, Copyright (c) 2026 zzzzshawn,
//! LICENSE-orbkit). The nine choices include the unwrapped stage.
use crate::{FaceInputs, Phase};

#[cfg(feature = "wgpu")]
mod pass;
#[cfg(feature = "wgpu")]
pub use pass::{OpticsPaint, OpticsPass};

/// Indices are the cases in `wrap.wgsl`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Wrapper {
    #[default]
    Bare,
    Glass,
    Ring,
    Dotted,
    Ticks,
    Reticle,
    Grid,
    Halftone,
    Scanlines,
}

impl Wrapper {
    pub const ALL: [Self; 9] = [
        Self::Bare,
        Self::Glass,
        Self::Ring,
        Self::Dotted,
        Self::Ticks,
        Self::Reticle,
        Self::Grid,
        Self::Halftone,
        Self::Scanlines,
    ];

    pub fn id(self) -> &'static str {
        [
            "none",
            "glass",
            "ring",
            "dotted",
            "ticks",
            "reticle",
            "grid",
            "halftone",
            "scanlines",
        ][self as usize]
    }
    pub fn label(self) -> &'static str {
        [
            "Bare",
            "Glass",
            "Ring",
            "Dots",
            "Ticks",
            "Reticle",
            "Grid",
            "Halftone",
            "Scanlines",
        ][self as usize]
    }
    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.id() == id)
    }
}

/// All opt-in. A default stage draws straight to the host's texture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpticsSettings {
    pub wrapper: Wrapper,
    pub theme_tint: bool,
    pub economical: bool,
}

/// Isolated speaking pass on Apple M4, 256 px, timestamp-query median
/// of 61 draws. Only styles over 1 ms are eligible for a lower rung.
/// Reproduce with `style_cost --timestamp --frames 1 --batches 61 --size 128`.
pub fn heavy_ms(id: &str) -> Option<f32> {
    match id {
        "cloud" => Some(1.4012),
        "web" => Some(1.1121),
        "meridian" => Some(1.0657),
        _ => None,
    }
}

impl OpticsSettings {
    /// Keep large orbs, stills and sub-64px imagery at full resolution.
    /// Only the expensive moving shader is reduced; the frame stays sharp.
    pub fn resolution(self, inputs: &FaceInputs, size: (u32, u32)) -> (u32, u32) {
        if self.economical
            && inputs.small
            && inputs.audio_enabled
            && !inputs.reduced_motion
            && inputs.phase != Phase::Idle
            && size.0.min(size.1) >= 128
            && heavy_ms(inputs.style.id).is_some()
        {
            (size.0.div_ceil(2), size.1.div_ceil(2))
        } else {
            size
        }
    }
}

/// Only advance from one moving draw to another. No wall-clock catch-up
/// after idle, occlusion, a change of lens or a dropped frame.
#[derive(Default)]
pub struct OpticsClock {
    previous: Option<f64>,
    seconds: f64,
    wrapper: Wrapper,
}

impl OpticsClock {
    pub fn sample(&mut self, look: Wrapper, inputs: &FaceInputs, visible: bool, now: f64) -> f32 {
        if self.wrapper != look || inputs.reduced_motion {
            self.wrapper = look;
            self.seconds = 0.;
            self.previous = None;
        }
        let runs = matches!(look, Wrapper::Dotted | Wrapper::Scanlines)
            && inputs.audio_enabled
            && visible
            && !inputs.reduced_motion
            && inputs.phase != Phase::Idle;
        let last = std::mem::replace(&mut self.previous, runs.then_some(now));
        if runs && let Some(start) = last {
            self.seconds += (now - start).clamp(0., 0.1);
        }
        self.seconds as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optics_half_resolution_is_an_opt_in_for_small_moving_heavy_faces_only() {
        let settings = OpticsSettings {
            economical: true,
            ..Default::default()
        };
        let i = FaceInputs {
            style: crate::current("cloud"),
            small: true,
            audio_enabled: true,
            phase: Phase::Speaking,
            ..Default::default()
        };
        let size = (193, 188);
        assert_eq!(settings.resolution(&i, size), (97, 94));
        assert_eq!(OpticsSettings::default().resolution(&i, size), size);
        for input in [
            FaceInputs {
                phase: Phase::Idle,
                ..i
            },
            FaceInputs { small: false, ..i },
            FaceInputs {
                audio_enabled: false,
                ..i
            },
            FaceInputs {
                reduced_motion: true,
                ..i
            },
            FaceInputs {
                style: crate::current("signal"),
                ..i
            },
        ] {
            assert_eq!(settings.resolution(&input, size), size);
        }
        assert_eq!(settings.resolution(&i, (64, 64)), (64, 64));
        assert_eq!(heavy_ms("shdr-24"), None);
    }

    #[test]
    fn optics_only_the_moving_lenses_run_and_only_in_a_visible_turn() {
        for (index, w) in Wrapper::ALL.into_iter().enumerate() {
            assert_eq!(index, w as usize);
            assert_eq!(Wrapper::named(w.id()), Some(w));
            let mut clock = OpticsClock::default();
            let mut input = FaceInputs {
                audio_enabled: true,
                phase: Phase::Thinking,
                ..Default::default()
            };
            clock.sample(w, &input, true, 0.);
            let t = clock.sample(w, &input, true, 0.04);
            assert_eq!(t > 0., matches!(w, Wrapper::Dotted | Wrapper::Scanlines));
            assert_eq!(clock.sample(w, &input, false, 2.), t);
            assert_eq!(clock.sample(w, &input, true, 92.), t);
            input.phase = Phase::Idle;
            assert_eq!(clock.sample(w, &input, true, 200.), t);
            input.phase = Phase::Speaking;
            input.reduced_motion = true;
            assert_eq!(clock.sample(w, &input, true, 201.), 0.);
        }
    }
}
