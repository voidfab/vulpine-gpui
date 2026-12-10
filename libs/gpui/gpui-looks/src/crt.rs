//! The CRT and display-emulation family's rules: a tube and a feed, as numbers. Pure and library-shaped: no window, no
//! device, nothing of vulpine's; the pass (`passes::crt_pass`) runs the same rules in WGSL (`wgsl/crt_pass.wgsl`) and
//! its tests hold the GPU to these CPU twins.
//!
//! - **The beam** ([`Beam`]): Timothy Lottes's CRT filter (public domain) as WickedEngine carries it (MIT,
//!   `WickedEngine/shaders/crt_screenCS.hlsl:19-161`; the notice is `LICENSE-wickedengine` beside this crate). The
//!   picture is read at an emulated line count (160, 240, 320: [`LINES`]); each output pixel is the nearest three lines
//!   weighted by a Gaussian down the screen ([`Beam::scan`], `hardScan`), each line three or five emulated texels
//!   weighted by a Gaussian across it ([`Beam::across`], `hardPix`), mixed in linear light, then multiplied by a
//!   slanted shadow mask ([`mask`]) or not.
//! - **The classic tube** ([`Classic`]): `effect::Crt`'s flat look (curved glass, split channels, an aperture
//!   grille, scanlines, dark corners) with that look's own numbers, for the side by side inside a surface3d frame.
//! - **The feed** ([`Feed`]): what a broadcast or a tape does to the picture before the tube shows it. Sync drops
//!   are bursts on a fixed schedule ([`Feed::burst_at`], [`Feed::next_burst`]): three ticks a second, a tick drops
//!   with probability [`Feed::sync`], a burst is a bar of snow with the picture torn sideways below it. Between
//!   bursts nothing moves, so a pass asks for no frame until the next one. VHS is still: chroma smeared late, lifted
//!   blacks, a sheared band at the bottom where the head switches.

use crate::color;

/// The emulated line counts the family is judged at.
pub const LINES: [u32; 3] = [160, 240, 320];

/// The fewest and the most lines a beam emulates.
pub const LINES_MIN: f32 = 60.0;
pub const LINES_MAX: f32 = 1080.0;

/// The Lottes beam (crt_screenCS.hlsl:19-39).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    /// Emulated lines down the picture (the source's `res.y`); texels are square.
    pub lines: f32,
    /// The beam's hardness down the screen (`hardScan`: -8 soft, -16 medium).
    pub hard_scan: f32,
    /// The beam's hardness along a line (`hardPix`: -2 soft, -4 hard).
    pub hard_pix: f32,
    /// The slanted shadow mask.
    pub mask: bool,
    /// The mask's dark and light (`maskDark`, `maskLight`).
    pub mask_dark: f32,
    pub mask_light: f32,
    /// Light put back after the beam and the mask took theirs (the source's `1 + params0.x`).
    pub gain: f32,
}

impl Beam {
    /// The source's constants at `lines`, the mask off; the gain makes up the light the gaps between lines take.
    pub const fn new(lines: u32) -> Beam {
        Beam {
            lines: lines as f32,
            hard_scan: -10.0,
            hard_pix: -3.0,
            mask: false,
            mask_dark: 0.5,
            mask_light: 1.5,
            gain: 1.25,
        }
    }

    /// The mask on (with the gain that makes up the light it takes: its mean is 5/6) or off.
    pub const fn mask(self, on: bool) -> Beam {
        Beam {
            mask: on,
            gain: if on { 1.5 } else { 1.25 },
            ..self
        }
    }

    /// The emulated picture for a panel of `size` device pixels: square texels, `lines` down.
    pub fn res(&self, size: (u32, u32)) -> [f32; 2] {
        let lines = self.lines.clamp(LINES_MIN, LINES_MAX);
        let across = (lines * size.0 as f32 / size.1.max(1) as f32).round();
        [across.max(1.0), lines]
    }

    /// The nearest three lines' weights at `dst`, the distance to the nearest line's centre in lines (-0.5..0.5):
    /// the line above, the nearest, the line below (:111-127).
    pub fn scan(&self, dst: f32) -> [f32; 3] {
        [-1.0, 0.0, 1.0].map(|off| gaus(dst + off, self.hard_scan))
    }

    /// The five texels' weights along a line at `dst` (:91-108), not yet normalized.
    pub fn across(&self, dst: f32) -> [f32; 5] {
        [-2.0, -1.0, 0.0, 1.0, 2.0].map(|off| gaus(dst + off, self.hard_pix))
    }

    /// The pixel at (`x`, `y`) of a panel of `size` showing one flat `color` (display values): the lines' weights
    /// (a line off the picture is black), the mask, the gain, in linear light and back. The pass's twin for a flat
    /// source away from the picture's left and right edges.
    pub fn flat(&self, color: [f32; 3], x: u32, y: u32, size: (u32, u32)) -> [f32; 3] {
        let res = self.res(size);
        let at = (y as f32 + 0.5) / size.1 as f32 * res[1];
        let dst = -((at - at.floor()) - 0.5);
        let line = at.floor();
        let weights = self.scan(dst);
        let lit: f32 = [-1.0, 0.0, 1.0]
            .iter()
            .zip(weights)
            .filter(|(off, _)| (0.0..res[1]).contains(&(line + **off)))
            .map(|(_, w)| w)
            .sum();
        let stripes = if self.mask {
            mask(x, y, self.mask_dark, self.mask_light)
        } else {
            [1.0; 3]
        };
        std::array::from_fn(|c| {
            let linear = color::decode(color[c]) * lit * stripes[c] * self.gain;
            to_srgb(linear).clamp(0.0, 1.0)
        })
    }
}

/// The source's Gaussian (:69-72): `2^(scale * pos^2)`, `scale` negative.
pub fn gaus(pos: f32, scale: f32) -> f32 {
    (scale * pos * pos).exp2()
}

/// The source's `ToSrgb` (:48-49; its exponent is 0.41666, not 1/2.4 exactly).
pub fn to_srgb(c: f32) -> f32 {
    if c < 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(0.41666) - 0.055
    }
}

/// The slanted shadow mask at a device pixel (:138-150): stripes two pixels wide, red green blue, each row three
/// pixels along from the row above, the stripe's own channel at `light` and the others at `dark`.
pub fn mask(x: u32, y: u32, dark: f32, light: f32) -> [f32; 3] {
    let stripe = ((x + 3 * y) % 6) / 2;
    std::array::from_fn(|c| if c as u32 == stripe { light } else { dark })
}

/// The classic flat CRT, `effect::Crt`'s numbers (the rolling band is that look's motion and is not here).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Classic {
    pub scanlines: f32,
    pub curvature: f32,
    /// The red and blue channels' offset, points.
    pub aberration: f32,
    pub vignette: f32,
    pub glow: f32,
}

impl Classic {
    /// `effect::Crt::DEFAULT`'s values (a test holds the two together when the `effect` feature is on).
    pub const DEFAULT: Classic = Classic {
        scanlines: 0.28,
        curvature: 0.12,
        aberration: 0.18,
        vignette: 0.16,
        glow: 0.25,
    };
}

/// What shows the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tube {
    /// The picture's own pixels.
    #[default]
    Plain,
    Classic(Classic),
    Beam(Beam),
}

impl Tube {
    /// The tube in words (a caption).
    pub fn word(&self) -> String {
        match self {
            Tube::Plain => "Plain".into(),
            Tube::Classic(_) => "CRT (today's)".into(),
            Tube::Beam(b) => format!(
                "Beam {} lines{}",
                b.lines.round() as u32,
                if b.mask { ", mask" } else { "" }
            ),
        }
    }
}

/// Sync ticks a second: a burst can start only on a tick, so never more than three a second.
pub const TICKS_PER_SECOND: f64 = 3.0;
/// How long a burst plays, seconds (inside its tick).
pub const BURST_SECONDS: f64 = 0.22;
/// The slack, in ticks, a time on a tick's boundary is read with.
const TICK_NUDGE: f64 = 1e-9;
/// How far ahead [`Feed::next_burst`] looks, ticks; past that it answers the horizon and is asked again.
const HORIZON_TICKS: u64 = 64;

/// What a broadcast or a tape does to the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feed {
    /// The share of ticks that drop sync (0: never). Yorishiro's feed drops 0.15 of its ticks at 3 Hz.
    pub sync: f32,
    /// VHS tape (0..1): chroma smeared late, lifted blacks, the head-switch band.
    pub vhs: f32,
    /// Static (0..1): still between bursts, running under one.
    pub noise: f32,
    /// Dark scanlines over the picture (0..1) and how many down it (Yorishiro's 200).
    pub scanlines: f32,
    pub scanline_count: f32,
    /// The schedule's seed: two feeds with one seed drop on the same ticks.
    pub seed: u32,
}

impl Feed {
    /// A broadcast that loses sync now and then: 0.15 of the ticks, light static, 200 scanlines.
    pub const BROADCAST: Feed = Feed {
        sync: 0.15,
        vhs: 0.0,
        noise: 0.06,
        scanlines: 0.22,
        scanline_count: 200.0,
        seed: 7,
    };

    /// A tape: still, no sync drops.
    pub const VHS: Feed = Feed {
        sync: 0.0,
        vhs: 1.0,
        noise: 0.05,
        scanlines: 0.0,
        scanline_count: 200.0,
        seed: 7,
    };

    /// A tape of a broadcast: both.
    pub const TAPED_BROADCAST: Feed = Feed {
        vhs: 1.0,
        ..Feed::BROADCAST
    };

    /// The feeds by a control's word, none first (the registry's `feed` choice).
    pub const WORDS: [(&str, Option<Feed>); 4] = [
        ("none", None),
        ("broadcast", Some(Feed::BROADCAST)),
        ("vhs", Some(Feed::VHS)),
        ("taped", Some(Feed::TAPED_BROADCAST)),
    ];

    /// The feed a word names (`None` for a word that is not one; `Some(None)` for "none").
    pub fn parse(word: &str) -> Option<Option<Feed>> {
        Feed::WORDS
            .iter()
            .find(|(w, _)| *w == word)
            .map(|(_, f)| *f)
    }

    /// Whether this feed ever moves the picture.
    pub fn drops(&self) -> bool {
        self.sync > 0.0
    }

    /// Whether tick `tick` drops sync.
    fn tick_drops(&self, tick: u64) -> bool {
        unit(hash(tick, self.seed)) < f64::from(self.sync.clamp(0.0, 1.0))
    }

    /// The burst playing at `now` (seconds), or none.
    pub fn burst_at(&self, now: f64) -> Option<Burst> {
        if !self.drops() || !now.is_finite() || now < 0.0 {
            return None;
        }
        // A tick's own start may multiply back a hair under its number: the nudge keeps it in its tick.
        let tick = (now * TICKS_PER_SECOND + TICK_NUDGE).floor() as u64;
        let into = (now - tick as f64 / TICKS_PER_SECOND).max(0.0);
        if into >= BURST_SECONDS || !self.tick_drops(tick) {
            return None;
        }
        let roll = |salt: u32| unit(hash(tick, self.seed.wrapping_add(salt))) as f32;
        let side = if roll(3) < 0.5 { -1.0 } else { 1.0 };
        Some(Burst {
            top: 0.08 + 0.7 * roll(1),
            height: 0.05 + 0.09 * roll(2),
            shift: side * (0.04 + 0.1 * roll(4)),
            envelope: (std::f64::consts::PI * into / BURST_SECONDS).sin() as f32,
            seed: (tick % 4096) as f32 + (into * 60.0).floor() as f32 / 64.0,
        })
    }

    /// When the next burst starts at or after `now` (seconds). A pass sets a timer for it and asks for no frame
    /// before it. `None` for a feed that never drops; past the horizon, the horizon (the pass asks again there).
    pub fn next_burst(&self, now: f64) -> Option<f64> {
        if !self.drops() || !now.is_finite() {
            return None;
        }
        let from = (now.max(0.0) * TICKS_PER_SECOND - TICK_NUDGE).ceil() as u64;
        let tick = (from..from + HORIZON_TICKS)
            .find(|t| self.tick_drops(*t))
            .unwrap_or(from + HORIZON_TICKS);
        Some(tick as f64 / TICKS_PER_SECOND)
    }
}

/// One sync drop, as the shader draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    /// The bar's top and height, as shares of the picture's height.
    pub top: f32,
    pub height: f32,
    /// How far the picture below the bar tears sideways at the bar, picture widths.
    pub shift: f32,
    /// 0 at the burst's ends, 1 at its middle.
    pub envelope: f32,
    /// The snow's seed this frame.
    pub seed: f32,
}

/// A 64-bit mix (SplitMix64's finalizer) of a tick and a seed.
fn hash(tick: u64, seed: u32) -> u64 {
    let mut z = tick
        .wrapping_add(u64::from(seed) << 32)
        .wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A hash as a number in 0..1.
fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// One screen: a tube under an optional feed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Screen {
    pub tube: Tube,
    pub feed: Option<Feed>,
}

impl Screen {
    pub const PLAIN: Screen = Screen {
        tube: Tube::Plain,
        feed: None,
    };

    pub const fn tube(tube: Tube) -> Screen {
        Screen { tube, feed: None }
    }

    pub const fn feed(self, feed: Feed) -> Screen {
        Screen {
            feed: Some(feed),
            ..self
        }
    }

    /// Whether the screen is the source's own pixels.
    pub fn is_plain(&self) -> bool {
        self.tube == Tube::Plain && self.feed.is_none()
    }
}

#[cfg(test)]
#[path = "crt_tests.rs"]
mod tests;
