//! The hue-preserving glow resolve: strands summed additively into a float target, then tone-mapped so a dense bundle
//! brightens and keeps its own hue instead of washing out to white.
//!
//! Ported from gpui-maps 0.8.0 (`src/render/arcs.rs:130-143`, `glow_tonemap`, and `src/render/arc_glow.wgsl:31-43`;
//! Copyright (c) 2026 SWAT Mobility Pte. Ltd., MIT OR Apache-2.0, taken under MIT). The WGSL is
//! [`crate::wgsl::GLOW_FN`]; this is its CPU twin, which the tests hold.
//!
//! - **The curve.** `t(x) = 1 - exp(-k x)`. The sum is scaled by `t(m) / m`, `m` its brightest channel, so the
//!   ratio of its channels (its hue) is kept exactly; then a share `d` of the per-channel curve `t(sum)` is mixed in,
//!   so the densest cores drift pale only where every channel is fed. `d = 1` is the plain per-channel curve (the
//!   signal filaments' SDR tone at `k = 2.4`), `d = 0` keeps the hue to the end.
//! - **A lone strand is unchanged to first order**: for a faint sum `E`, `t(m) / m = k (1 - k m / 2 + ...)`, so the
//!   resolve is `k E` (at `k = 1`, the strand itself).
//! - **Premultiplied.** Coverage (the summed alpha) takes `t` too, and `rgb <= a` keeps the result valid "over".
//! - The glow is the default everywhere it is offered; [`Resolve::Clip`], what an 8-bit target holds after the same sum
//!   (each channel cut at 1, the look before the change), stays a choice.
//!
//! Where it draws: `passes::glow` (macOS, feature `passes`) resolves any additive scene's float target; a one-pass
//! shader that sums its own strands (an orb style's trace, the signal filaments' tone) calls `glow_hue` in place of
//! its clamp.

/// The resolve's two numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlowResolve {
    /// The tone curve's gain `k`: higher saturates sooner.
    pub exposure: f32,
    /// How far the densest cores drift toward the per-channel curve (paler), `0..=1`; 0 keeps the hue exactly.
    pub desaturate: f32,
}

impl GlowResolve {
    /// gpui-maps' defaults (`ArcStyle::default`, arcs.rs:122): exposure 1, desaturation 0.35.
    pub const MAPS: GlowResolve = GlowResolve::new(1.0, 0.35);

    pub const fn new(exposure: f32, desaturate: f32) -> GlowResolve {
        GlowResolve {
            exposure,
            desaturate,
        }
    }

    /// The plain per-channel curve `1 - exp(-k sum)` (desaturation 1): the look a per-channel tone already draws.
    pub const fn per_channel(exposure: f32) -> GlowResolve {
        GlowResolve::new(exposure, 1.0)
    }

    /// The sum's colour after the resolve (premultiplied light, no coverage).
    pub fn tonemap(self, sum: [f32; 3]) -> [f32; 3] {
        glow_tonemap(sum, self.exposure, self.desaturate)
    }

    /// A summed premultiplied pixel (rgb light, a coverage) resolved: the shader's `glow_resolve`.
    pub fn resolve(self, sum: [f32; 4]) -> [f32; 4] {
        let rgb = self.tonemap([sum[0], sum[1], sum[2]]);
        let a = curve(sum[3], self.exposure);
        [rgb[0].min(a), rgb[1].min(a), rgb[2].min(a), a]
    }

    /// The WGSL expression that resolves the `vec3f` named `sum` with these numbers (after [`crate::wgsl::GLOW_FN`]).
    pub fn wgsl_call(self, sum: &str) -> String {
        format!(
            "glow_hue({sum}, {:.4}, {:.4})",
            self.exposure, self.desaturate
        )
    }
}

impl Default for GlowResolve {
    fn default() -> GlowResolve {
        GlowResolve::MAPS
    }
}

fn curve(x: f32, exposure: f32) -> f32 {
    1.0 - (-exposure * x.max(0.0)).exp()
}

/// The tone map on a summed premultiplied colour: hue-preserving by the brightest channel, then `desaturate` of the
/// per-channel curve mixed in (gpui-maps' `glow_tonemap`, arcs.rs:134-143).
pub fn glow_tonemap(sum: [f32; 3], exposure: f32, desaturate: f32) -> [f32; 3] {
    let m = sum[0].max(sum[1]).max(sum[2]).max(0.0);
    let d = desaturate.clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        let hue = if m > 1e-6 {
            sum[i].max(0.0) * curve(m, exposure) / m
        } else {
            0.0
        };
        hue + (curve(sum[i], exposure) - hue) * d
    })
}

/// How an additive sum becomes a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resolve {
    /// Each channel cut at 1: the look before the change (an 8-bit target after the same sum). Dense strands go white.
    Clip,
    /// The hue-preserving resolve.
    Glow(GlowResolve),
}

impl Default for Resolve {
    /// The hue-kept glow at gpui-maps' numbers.
    fn default() -> Resolve {
        Resolve::Glow(GlowResolve::MAPS)
    }
}

impl Resolve {
    /// The choices a picker offers, the default first.
    pub const ALL: [Resolve; 2] = [Resolve::Glow(GlowResolve::MAPS), Resolve::Clip];

    pub fn id(self) -> &'static str {
        match self {
            Resolve::Clip => "clip",
            Resolve::Glow(_) => "glow",
        }
    }

    /// The resolve in words (a control's label).
    pub fn word(self) -> &'static str {
        match self {
            Resolve::Clip => "Cut at white",
            Resolve::Glow(_) => "Hue-kept glow",
        }
    }

    /// The choice by its id (the glow at gpui-maps' numbers).
    pub fn parse(word: &str) -> Option<Resolve> {
        Resolve::ALL.into_iter().find(|r| r.id() == word)
    }

    /// One summed premultiplied pixel resolved: the pass's `fs_resolve`.
    pub fn apply(self, sum: [f32; 4]) -> [f32; 4] {
        match self {
            Resolve::Clip => sum.map(|c| c.clamp(0.0, 1.0)),
            Resolve::Glow(g) => g.resolve(sum),
        }
    }

    /// The pass's uniform block: mode (0 clip, 1 glow), exposure, desaturation, unused.
    pub fn uniforms(self) -> [f32; 4] {
        match self {
            Resolve::Clip => [0.0, 1.0, 0.0, 0.0],
            Resolve::Glow(g) => [1.0, g.exposure, g.desaturate, 0.0],
        }
    }
}

#[cfg(test)]
#[path = "glow_tests.rs"]
mod tests;
