//! Brighter than UI white (the HDR / EDR family): the math that fits a glow into the screen's live EDR headroom. Pure
//! and library-shaped: no device, nothing of vulpine's; `passes::edr_pass` runs the same rules in WGSL and its tests
//! hold the GPU to these CPU twins.
//!
//! - **Units.** Linear light in multiples of SDR reference white: `1.0` is the white a UI draws, `2.0` is twice as
//!   bright. On macOS an EDR layer shows values up to the screen's headroom ([`Headroom::current`]) brighter than that
//!   white; the headroom moves with the panel's brightness, so it is read live, not once.
//! - **The roll-off** ([`RollOff::Bt2390`]): ITU-R BT.2390's EETF (the Hermite knee in the PQ domain), re-derived
//!   from the report's equations: values well under the target pass unchanged, the top of the source range bends
//!   into the target's peak, nothing clips. It is applied to a pixel's largest channel and the pixel scaled by the
//!   same ratio, so the hue and the saturation hold while it brightens. damascene's `image.wgsl` was the technique
//!   reference; nothing is copied from it.
//! - **Keep white** ([`RollOff::KeepWhite`]): everything at or under UI white passes unchanged and only the light past
//!   it bends into the headroom left ([`keep_white`]), so an SDR screen keeps UI white at exactly 1.0 (BT.2390 into a
//!   1.0 target takes it to about 0.81) and a glow beside UI text never greys the text's white.
//! - **The clip** ([`RollOff::Clip`]): each channel cut at the headroom, the comparison the roll-off is judged against
//!   (a hot orange core clipped per channel drifts to yellow, then white).
//! - **PQ** ([`pq_encode`], [`pq_decode`]): SMPTE ST 2084's curve, from its published constants.

/// Nits of SDR reference white the roll-off's PQ math assumes (ITU-R BT.2408's HDR reference white). It sets the
/// knee's curvature only; the screen's own white is wherever macOS puts `1.0`.
pub const WHITE_NITS: f32 = 203.0;

/// ST 2084's constants.
const M1: f32 = 2610.0 / 16384.0;
const M2: f32 = 2523.0 / 4096.0 * 128.0;
const C1: f32 = 3424.0 / 4096.0;
const C2: f32 = 2413.0 / 4096.0 * 32.0;
const C3: f32 = 2392.0 / 4096.0 * 32.0;
/// PQ's absolute range, nits.
const PQ_PEAK_NITS: f32 = 10_000.0;

/// Luminance in nits to the PQ signal (0..1).
pub fn pq_encode(nits: f32) -> f32 {
    let y = (nits / PQ_PEAK_NITS).clamp(0.0, 1.0).powf(M1);
    ((C1 + C2 * y) / (1.0 + C3 * y)).powf(M2)
}

/// The PQ signal (0..1) to luminance in nits.
pub fn pq_decode(signal: f32) -> f32 {
    let p = signal.clamp(0.0, 1.0).powf(1.0 / M2);
    let y = ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1);
    y * PQ_PEAK_NITS
}

/// How values past the target are brought in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RollOff {
    /// Every channel cut at the target.
    Clip,
    /// BT.2390's EETF on the largest channel, hue kept.
    #[default]
    Bt2390,
    /// UI white and everything under it unchanged; only the light past white bent into the headroom, hue kept.
    KeepWhite,
}

impl RollOff {
    pub const ALL: [RollOff; 3] = [RollOff::Clip, RollOff::Bt2390, RollOff::KeepWhite];

    /// The roll-off in words (a control's label).
    pub fn word(self) -> &'static str {
        match self {
            RollOff::Clip => "Clip",
            RollOff::Bt2390 => "BT.2390 roll-off",
            RollOff::KeepWhite => "Keep white",
        }
    }

    /// The code the pass's uniform block carries.
    pub fn code(self) -> u32 {
        match self {
            RollOff::Clip => 0,
            RollOff::Bt2390 => 1,
            // 2 is the pass's split.
            RollOff::KeepWhite => 3,
        }
    }
}

/// What a screen can show past SDR white, as multiples of it (AppKit's three EDR values).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Headroom {
    /// What the screen shows now (`maximumExtendedDynamicRangeColorComponentValue`): 1.0 until a layer asks for EDR,
    /// then up to `potential`, lower as the panel's brightness rises.
    pub current: f32,
    /// The most the panel could ever show (`maximumPotential...`): 1.0 on an SDR screen.
    pub potential: f32,
    /// The headroom of a reference preset when one is set (`maximumReference...`).
    pub reference: Option<f32>,
}

impl Headroom {
    /// An SDR screen: nothing past white.
    pub const SDR: Headroom = Headroom {
        current: 1.0,
        potential: 1.0,
        reference: None,
    };

    /// Whether the screen can ever show past SDR white (an XDR or other EDR panel).
    pub fn can_edr(&self) -> bool {
        self.potential > 1.0 + 1e-3
    }

    /// The peak a frame is fitted to: the current headroom, never under SDR white.
    pub fn target(&self) -> f32 {
        if self.current.is_finite() {
            self.current.max(1.0)
        } else {
            1.0
        }
    }
}

impl Default for Headroom {
    fn default() -> Self {
        Headroom::SDR
    }
}

/// BT.2390's EETF for one source range into one target peak, its PQ terms worked out once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eetf {
    /// The source's peak and the target's, in multiples of SDR white.
    pub source_peak: f32,
    pub target_peak: f32,
    /// PQ of the source's black (0 nits) and peak.
    pub pq_black: f32,
    pub pq_peak: f32,
    /// The target's peak on the normalized source scale, and where the knee starts.
    pub max_lum: f32,
    pub knee: f32,
}

impl Eetf {
    /// The EETF from `0..source_peak` into `0..target_peak` (both multiples of SDR white, at [`WHITE_NITS`]).
    pub fn new(source_peak: f32, target_peak: f32) -> Eetf {
        let source_peak = source_peak.max(1e-3);
        let target_peak = target_peak.max(1e-3);
        let pq_black = pq_encode(0.0);
        let pq_peak = pq_encode(source_peak * WHITE_NITS);
        let span = (pq_peak - pq_black).max(1e-6);
        let max_lum = (pq_encode(target_peak * WHITE_NITS) - pq_black) / span;
        Eetf {
            source_peak,
            target_peak,
            pq_black,
            pq_peak,
            max_lum,
            knee: (1.5 * max_lum - 0.5).max(0.0),
        }
    }

    /// Whether the target holds the whole source: the curve is the identity.
    pub fn is_identity(&self) -> bool {
        self.max_lum >= 1.0
    }

    /// One value (multiples of SDR white, `>= 0`) through the curve. Values past the source's peak come out at the
    /// target's peak.
    pub fn map(&self, value: f32) -> f32 {
        if self.is_identity() || value <= 0.0 {
            return value.max(0.0);
        }
        let span = self.pq_peak - self.pq_black;
        let e1 = ((pq_encode(value * WHITE_NITS) - self.pq_black) / span).clamp(0.0, 1.0);
        let e2 = if e1 < self.knee {
            e1
        } else {
            let t = (e1 - self.knee) / (1.0 - self.knee);
            let (t2, t3) = (t * t, t * t * t);
            (2.0 * t3 - 3.0 * t2 + 1.0) * self.knee
                + (t3 - 2.0 * t2 + t) * (1.0 - self.knee)
                + (-2.0 * t3 + 3.0 * t2) * self.max_lum
        };
        (pq_decode(e2 * span + self.pq_black) / WHITE_NITS).min(self.target_peak)
    }
}

/// [`RollOff::KeepWhite`] on one value (multiples of SDR white): the identity up to white; past it the excess
/// `e = v - 1` of a source whose excess runs to `E = source_peak - 1` is fitted into the target's `T = target - 1`.
/// Linear to a knee `k = max(0, 2T - E)`, then the rational shoulder `k + w * a x / (1 + (a - 1) x)` (`w = T - k`,
/// `a = (E - k) / w`, `x` the excess past the knee over `E - k`): slope one at the knee, monotonic, exactly `T` at
/// `E`. A target that holds the source changes nothing; a target at white cuts every excess to white.
pub fn keep_white(value: f32, source_peak: f32, target: f32) -> f32 {
    if value <= 1.0 {
        return value.max(0.0);
    }
    let (e, big_e, t) = (value - 1.0, source_peak - 1.0, (target - 1.0).max(0.0));
    if big_e <= t {
        return value.min(target.max(1.0));
    }
    if t <= 0.0 {
        return 1.0;
    }
    let knee = (2.0 * t - big_e).max(0.0);
    if e <= knee {
        return value;
    }
    let w = t - knee;
    let a = (big_e - knee) / w;
    let x = ((e - knee) / (big_e - knee)).min(1.0);
    1.0 + knee + w * a * x / (1.0 + (a - 1.0) * x)
}

/// One linear RGB pixel (multiples of SDR white) fitted to `target` by `roll`, the source's peak `source_peak`.
pub fn fit(rgb: [f32; 3], roll: RollOff, source_peak: f32, target: f32) -> [f32; 3] {
    match roll {
        RollOff::Clip => rgb.map(|c| c.min(target)),
        RollOff::Bt2390 => {
            let top = rgb[0].max(rgb[1]).max(rgb[2]);
            if top <= 0.0 {
                return rgb;
            }
            let scale = Eetf::new(source_peak, target).map(top) / top;
            rgb.map(|c| c * scale)
        }
        RollOff::KeepWhite => {
            let top = rgb[0].max(rgb[1]).max(rgb[2]);
            if top <= 1.0 {
                return rgb;
            }
            let scale = keep_white(top, source_peak, target) / top;
            rgb.map(|c| c * scale)
        }
    }
}

/// The sRGB transfer, extended by symmetry past 0..1 (what an extended-sRGB surface takes).
pub fn encode_srgb(linear: f32) -> f32 {
    let a = linear.abs();
    let v = if a <= 0.003_130_8 {
        a * 12.92
    } else {
        1.055 * a.powf(1.0 / 2.4) - 0.055
    };
    v.copysign(linear)
}

/// Drawable memory of a view, bytes: the layer's three drawables at `bytes_per_pixel`, plus the pass's own source
/// texture (8 bytes a pixel) when it draws through one.
pub fn view_bytes(size: (u32, u32), bytes_per_pixel: u32, source: bool) -> u64 {
    let px = u64::from(size.0) * u64::from(size.1);
    3 * px * u64::from(bytes_per_pixel) + if source { 8 * px } else { 0 }
}

#[cfg(test)]
#[path = "edr_tests.rs"]
mod tests;
