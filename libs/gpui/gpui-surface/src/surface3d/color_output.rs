//! Display-referred output, not a lighting working space. One value owns both the attachment format and its Core
//! Animation tag. Wide gamut does not mean HDR: in the two SDR modes white remains 1, EDR is disabled, and a scene owns
//! its lighting/exposure/tone map before encoding. [`OutputColor::EdrLinear`] is the one mode that asks for EDR: linear
//! values past 1 glow brighter than UI white, up to the screen's headroom. No mode applies a second transfer function.

use super::wgpu;

/// A scene writes **sRGB-encoded, D65 sRGB-primary** RGB, premultiplied by alpha on transparent surfaces.
/// Linear-light renderers must encode once before this boundary; P3 coordinates must be converted, not retagged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutputColor {
    /// Compatibility: byte sRGB, with attachment-store clipping to 0..1.
    #[default]
    Srgb,
    /// SDR wide gamut: signed extended-sRGB values in half floats. Callers convert P3/oklch
    /// colors explicitly. Values outside 0..1 can represent ordinary SDR P3 colors; they do not request brighter whites.
    /// On an SDR/sRGB display Core Animation color-matches these to that display. If the surface cannot take
    /// half floats, opening resolves to `Srgb` before either scene builder runs.
    ExtendedSrgb,
    /// HDR: **linear** extended sRGB (scRGB) in half floats on a layer that wants EDR content: 1.0 is SDR reference
    /// white and values past it show brighter, up to the screen's live headroom (headroom supplied by the caller); past
    /// the headroom the display clips, so fit the frame first. This mode alone is linear; a surface that cannot take it
    /// resolves to `Srgb`.
    EdrLinear,
}

impl OutputColor {
    pub const fn format(self) -> wgpu::TextureFormat {
        match self {
            Self::Srgb => wgpu::TextureFormat::Bgra8Unorm,
            Self::ExtendedSrgb | Self::EdrLinear => wgpu::TextureFormat::Rgba16Float,
        }
    }

    /// Whether the layer asks Core Animation for EDR (values past 1 brighter than SDR white).
    pub const fn wants_edr(self) -> bool {
        matches!(self, Self::EdrLinear)
    }

    /// Whether a scene writes linear light (`EdrLinear`) rather than sRGB-encoded values.
    pub const fn is_linear(self) -> bool {
        matches!(self, Self::EdrLinear)
    }

    /// What a surface opened with this request draws in, read from the format its builder was handed: the request
    /// when the format is its own, else the sRGB fallback (`resolve`'s only other answer).
    pub fn matching(self, format: wgpu::TextureFormat) -> Self {
        if format == self.format() {
            self
        } else {
            Self::Srgb
        }
    }

    pub(crate) const fn surface_space(self) -> wgpu::SurfaceColorSpace {
        match self {
            Self::Srgb => wgpu::SurfaceColorSpace::Srgb,
            Self::ExtendedSrgb => wgpu::SurfaceColorSpace::ExtendedSrgb,
            Self::EdrLinear => wgpu::SurfaceColorSpace::ExtendedSrgbLinear,
        }
    }

    pub(crate) fn supported(self, caps: &wgpu::SurfaceCapabilities) -> bool {
        let space = match self {
            Self::Srgb => wgpu::SurfaceColorSpaces::SRGB,
            Self::ExtendedSrgb => wgpu::SurfaceColorSpaces::EXTENDED_SRGB,
            Self::EdrLinear => wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR,
        };
        caps.color_spaces(self.format()).contains(space)
    }

    /// Capability fallback, never a tag/format mismatch. A scene sees the resolved format, not the request.
    pub fn resolve(self, caps: &wgpu::SurfaceCapabilities) -> Option<Self> {
        if self.supported(caps) {
            Some(self)
        } else if Self::Srgb.supported(caps) {
            Some(Self::Srgb)
        } else {
            None
        }
    }

    /// Bytes a pixel of this output's drawable holds.
    pub const fn bytes_per_pixel(self) -> u32 {
        match self {
            Self::Srgb => 4,
            Self::ExtendedSrgb | Self::EdrLinear => 8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_is_opt_in_and_capability_fallback_is_resolved_before_build() {
        let sdr = OutputColor::Srgb;
        let wide = OutputColor::ExtendedSrgb;
        let caps = |entries: &[(wgpu::TextureFormat, wgpu::SurfaceColorSpaces)]| {
            wgpu::SurfaceCapabilities {
                format_capabilities: entries
                    .iter()
                    .map(|&(format, color_spaces)| wgpu::SurfaceFormatCapabilities {
                        format,
                        color_spaces,
                    })
                    .collect(),
                ..Default::default()
            }
        };
        let only_sdr = caps(&[(sdr.format(), wgpu::SurfaceColorSpaces::SRGB)]);
        let both = caps(&[
            (sdr.format(), wgpu::SurfaceColorSpaces::SRGB),
            (wide.format(), wgpu::SurfaceColorSpaces::EXTENDED_SRGB),
        ]);
        assert_eq!(OutputColor::default(), sdr);
        assert_eq!(wide.resolve(&only_sdr), Some(sdr));
        assert_eq!(wide.resolve(&both), Some(wide));
        assert_eq!(
            sdr.resolve(&caps(&[(
                wide.format(),
                wgpu::SurfaceColorSpaces::EXTENDED_SRGB
            )])),
            None
        );
        assert_eq!(wide.resolve(&caps(&[])), None);
        // A float format with only linear encoding is NOT the requested encoded contract.
        assert_eq!(
            wide.resolve(&caps(&[(
                wide.format(),
                wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR
            )])),
            None
        );
        assert_eq!(wide.bytes_per_pixel(), 2 * sdr.bytes_per_pixel());
        assert!(
            !wide.format().is_srgb(),
            "encoding is the scene's, not the store's"
        );
    }

    #[test]
    fn edr_is_linear_asks_for_edr_and_falls_back_to_bytes() {
        let edr = OutputColor::EdrLinear;
        let caps = |entries: &[(wgpu::TextureFormat, wgpu::SurfaceColorSpaces)]| {
            wgpu::SurfaceCapabilities {
                format_capabilities: entries
                    .iter()
                    .map(|&(format, color_spaces)| wgpu::SurfaceFormatCapabilities {
                        format,
                        color_spaces,
                    })
                    .collect(),
                ..Default::default()
            }
        };
        let metal = caps(&[
            (OutputColor::Srgb.format(), wgpu::SurfaceColorSpaces::SRGB),
            (
                edr.format(),
                wgpu::SurfaceColorSpaces::EXTENDED_SRGB
                    | wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR,
            ),
        ]);
        assert_eq!(edr.resolve(&metal), Some(edr));
        assert_eq!(
            edr.surface_space(),
            wgpu::SurfaceColorSpace::ExtendedSrgbLinear
        );
        assert!(edr.surface_space().is_hdr());
        // An encoded-only float surface is not the linear contract.
        let encoded = caps(&[
            (OutputColor::Srgb.format(), wgpu::SurfaceColorSpaces::SRGB),
            (edr.format(), wgpu::SurfaceColorSpaces::EXTENDED_SRGB),
        ]);
        assert_eq!(edr.resolve(&encoded), Some(OutputColor::Srgb));
        assert!(edr.wants_edr() && edr.is_linear());
        assert!(!OutputColor::ExtendedSrgb.wants_edr() && !OutputColor::ExtendedSrgb.is_linear());
        assert_eq!(edr.matching(edr.format()), edr);
        assert_eq!(edr.matching(OutputColor::Srgb.format()), OutputColor::Srgb);
        assert_eq!(edr.bytes_per_pixel(), 8);
    }
}
