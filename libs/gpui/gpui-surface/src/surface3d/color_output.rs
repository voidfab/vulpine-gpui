//! Display-referred output, not a lighting working space. One value owns both the attachment format and its Core
//! Animation tag. Wide gamut does not mean HDR: in the two SDR modes white remains 1, EDR is disabled, and a scene owns
//! its lighting/exposure/tone map before encoding. The two EDR modes ask Core Animation for EDR, so values past 1 show
//! brighter than UI white, up to the screen's headroom: [`OutputColor::EdrLinear`] for linear light,
//! [`OutputColor::EdrEncoded`] for sRGB-encoded values. No mode applies a second transfer function.
//!
//! Which to pick:
//!
//! | The scene writes | Values past 1 | Mode |
//! | --- | --- | --- |
//! | encoded sRGB in 0..1 | none | [`OutputColor::Srgb`] (bytes) |
//! | encoded sRGB, P3 colors as signed extended sRGB | gamut only, white stays 1 | [`OutputColor::ExtendedSrgb`] |
//! | linear light (scRGB), fitted to the headroom | brighter than UI white | [`OutputColor::EdrLinear`] |
//! | encoded extended sRGB (an HDR float canvas) | brighter than UI white | [`OutputColor::EdrEncoded`] |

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
    /// HDR, encoded: **sRGB-encoded** extended sRGB in half floats on a layer that wants EDR content. The same values
    /// as [`Self::ExtendedSrgb`] (encoded, sRGB primaries, 1.0 is SDR white), but values past 1.0 show brighter than
    /// UI white, up to the screen's live headroom, rather than being clipped there. What a page with an encoded
    /// extended-sRGB float canvas wants (WebGPU's `toneMapping: "extended"`, three's `HalfFloatType` output): the
    /// scene draws as for `ExtendedSrgb` and keeps what it writes past 1. Headroom is linear: an encoded value `v`
    /// past 1 is `((v + 0.055) / 1.055)^2.4` times SDR white, so encoded 2.0 asks for about 5.3x and the display clips
    /// what is past its headroom. On an SDR screen (headroom 1) Core Animation clips at white, as `ExtendedSrgb` does;
    /// a surface that cannot take extended sRGB half floats resolves to `Srgb`, which clamps to 0..1 in the store.
    EdrEncoded,
}

impl OutputColor {
    pub const fn format(self) -> wgpu::TextureFormat {
        match self {
            Self::Srgb => wgpu::TextureFormat::Bgra8Unorm,
            Self::ExtendedSrgb | Self::EdrLinear | Self::EdrEncoded => {
                wgpu::TextureFormat::Rgba16Float
            }
        }
    }

    /// Whether the layer asks Core Animation for EDR (values past 1 brighter than SDR white): the two EDR modes.
    pub const fn wants_edr(self) -> bool {
        matches!(self, Self::EdrLinear | Self::EdrEncoded)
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
            Self::ExtendedSrgb | Self::EdrEncoded => wgpu::SurfaceColorSpace::ExtendedSrgb,
            Self::EdrLinear => wgpu::SurfaceColorSpace::ExtendedSrgbLinear,
        }
    }

    pub(crate) fn supported(self, caps: &wgpu::SurfaceCapabilities) -> bool {
        let space = match self {
            Self::Srgb => wgpu::SurfaceColorSpaces::SRGB,
            Self::ExtendedSrgb | Self::EdrEncoded => wgpu::SurfaceColorSpaces::EXTENDED_SRGB,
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
            Self::ExtendedSrgb | Self::EdrLinear | Self::EdrEncoded => 8,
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

    #[test]
    fn edr_encoded_is_extended_srgb_with_edr_and_falls_back_to_bytes() {
        let edr = OutputColor::EdrEncoded;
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
        // the same store and tag as the SDR wide mode; only the EDR request differs
        assert_eq!(edr.format(), wide.format());
        assert_eq!(edr.surface_space(), wgpu::SurfaceColorSpace::ExtendedSrgb);
        assert!(edr.wants_edr(), "values past 1 show brighter than UI white");
        assert!(!edr.is_linear(), "the scene writes sRGB-encoded values");
        assert_eq!(edr.bytes_per_pixel(), 8);
        let encoded = caps(&[
            (OutputColor::Srgb.format(), wgpu::SurfaceColorSpaces::SRGB),
            (edr.format(), wgpu::SurfaceColorSpaces::EXTENDED_SRGB),
        ]);
        assert_eq!(edr.resolve(&encoded), Some(edr));
        // a linear-only float surface is not the encoded contract: bytes, which clamp at white
        let linear_only = caps(&[
            (OutputColor::Srgb.format(), wgpu::SurfaceColorSpaces::SRGB),
            (edr.format(), wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR),
        ]);
        assert_eq!(edr.resolve(&linear_only), Some(OutputColor::Srgb));
        assert_eq!(edr.matching(edr.format()), edr);
        assert_eq!(edr.matching(OutputColor::Srgb.format()), OutputColor::Srgb);
    }
}
