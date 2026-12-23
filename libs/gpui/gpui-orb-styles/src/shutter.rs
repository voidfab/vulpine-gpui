//! The hex iris shutter: a wake and sleep transition an orb's host composes over any style. On wake hexagonal blades
//! open ring by ring from the centre with a twist, the bezel ring of cells lights with the orb's light and fades; on
//! sleep they close from the outside in and a dim bezel stays. The experiment 2 (the showcase's hex page, `shutter`) is
//! the design; this is it made a reusable pass at the orb's own size, drawn on the orb's GPU target.
//!
//! Where it sits: a renderer-layer piece beside the styles (this crate; vulpine-gpui-motion below it, nothing of a
//! toolkit or of vulpine's). The timeline here is pure ([`HexShutter`]: no GPU, so a test checks it); the fragment is
//! `shutter.wgsl` and [`crate::render::ShutterPass`] draws it over whatever the style drew. A style never knows about
//! it: the host steps the face and the shutter side by side, draws the style, then the shutter, and tells the face when
//! the shutter's last ring opens ([`crate::OrbFace::wake`]), so the Iris's pupil settles after the last ring. The hex
//! grid is the engine's math (pointy axial coordinates and cube rounding, `vulpine_gpui_surface::hex`, after Red Blob
//! Games' hexagon guide), written again in WGSL because a fragment cannot call the engine.
//!
//! Nothing animates by itself: a host asks for frames while [`ShutterFrame::settled`] is false. Wide open at rest the
//! pass is not drawn at all ([`ShutterFrame::draw`]), so an awake orb pays nothing for it; shut at rest it is one still
//! frame. Under Reduce Motion a wake or a sleep lands at once.

use crate::{hex_rgb, OrbState, OrbStyle};

/// A face sleeps behind the shutter while the mic is off (its blades shut, plain metal) and wakes through it when the
/// mic comes on; the Iris's pupil takes its reflex after the last ring. Every style, not only the Iris (the first cut):
/// the shutter is the host's transition, not the style's, so the classic disc and the registry's orbs sleep and wake
/// through it too. Every host (the Glyph's overlay orb, the face sheet) asks this one rule, so a later style that draws
/// its own sleep opts out here. Signal does (its mic off is no signal, a still grey ordered dither, the web look's
/// own), so it never sleeps behind the blades, which would hide it.
pub fn sleeps_behind_shutter(style: &OrbStyle) -> bool {
    // A face (`crate::faces`) says how it sleeps; the SVG faces draw their own, as their page faces do.
    match crate::faces::of(style) {
        Some(face) => face.sleep == crate::faces::Sleep::Shutter,
        None => style.id != "signal",
    }
}

/// The shutter's uniform block in floats (`ShutterUniforms` in `shutter.wgsl`).
pub const SHUTTER_FLOATS: usize = 24;

/// How long the shutter takes to open, seconds: the rings over the first 80 %, the bezel's fade over the rest.
pub const OPEN_S: f64 = 0.76;
/// How long it takes to close: the bezel's fade-in over the first 20 %, the rings over the rest.
pub const CLOSE_S: f64 = 0.6;
/// The share of an opening the rings take (the pupil's reflex starts there).
pub const RINGS_END: f64 = 0.8;
/// How much of the rings' move the stagger takes up (the 0.55: each ring takes the last 45 %).
pub const SPREAD: f32 = 0.55;
/// The blades' twist as they shrink, radians (a hexagon looks the same every 60 degrees: half of that).
pub const TWIST: f32 = 0.52;

/// The narrowest seam between two shut blades, pixels. The blades kept 94 % of their cell, a seam of 1.6 px at the
/// Glyph's 260 px stage and under one pixel at 128, lost to antialiasing.
pub const SEAM_PX: f32 = 2.0;

/// The share of a cell a shut blade gives up to its seams, for a cell of corner radius `cell` where one pixel is `px`
/// (both in `orb_uv` units): the 6 %, more where that leaves a seam under [`SEAM_PX`]. The fragment's `sh_seam`.
pub fn seam_share(cell: f32, px: f32) -> f32 {
    (SEAM_PX * px / (3f32.sqrt() * cell)).max(0.06)
}

/// The lit seam's colour before the orb's hue tints it (30 %, brought back to the grey's lightness, so a style whose
/// first colour is dark, Storm's deep indigo, gets seams as bright as the Iris's) and it dims toward the rim (22 %): a
/// warm grey, the fragment's `sh_seam_color`. The blades and the plate under them stay dark.
pub const SEAM_LIGHT: [f32; 3] = [0.64, 0.62, 0.58];

/// `easeInOutCubic` as its polynomial (the fragment computes the same): the blades' curve.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// The `t` at which [`ease_in_out_cubic`] reaches `y` (its inverse, by bisection; it is monotone).
fn ease_inverse(y: f32) -> f32 {
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..32 {
        let mid = 0.5 * (lo + hi);
        if ease_in_out_cubic(mid) < y {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// How long a turned-back play eases its light from where it was: the blades' rim light differs between an opening and
/// a closing at the same place, so it blends rather than jumps.
pub const LIGHT_BLEND_S: f64 = 0.15;

/// Where a cell is in a staggered move (the kit's `hex::stagger`): 0 before its turn, 1 after.
pub fn stagger(delay: f32, t: f32, spread: f32) -> f32 {
    let spread = spread.clamp(0.0, 0.99);
    ((t - delay.clamp(0.0, 1.0) * spread) / (1.0 - spread)).clamp(0.0, 1.0)
}

/// How far ring `ring` (of `rings`, hex distance from the centre) has gone (0 shut, 1 gone) at `progress` of the
/// rings' move, opening (the centre first) or closing (the outside first). The fragment computes the same.
pub fn ring_gone(ring: u32, rings: u32, progress: f32, closing: bool) -> f32 {
    let at = ring as f32 / rings.max(1) as f32;
    if closing {
        1.0 - ease_in_out_cubic(stagger(1.0 - at, progress, SPREAD))
    } else {
        ease_in_out_cubic(stagger(at, progress, SPREAD))
    }
}

/// Where the shutter sits on an orb: the blades' circle and the bezel's outer edge, in the orb's `orb_uv` units (1 is
/// half the target's shorter side), and how many rings the blades have.
///
/// The clip is a rounded square of half side `radius` whose corners have the radius `corner`; `corner` as large as
/// `radius` is the circle every orb style wears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShutterLayout {
    pub radius: f32,
    pub outer: f32,
    pub rings: u32,
    pub corner: f32,
}

impl ShutterLayout {
    /// One mic-off treatment for every style. The blades fill the orb's clip, the stage's circle (the frame's inscribed
    /// circle, less a hair for the edge's antialiasing), with no bezel band; shut, a backing plate under them hides the
    /// face, so no style's own rim shows round the shutter and nothing is drawn outside the clip. The per-style rings
    /// (the Iris's lens circle, the classic rim, 0.78 / 0.88 for the rest) left the face showing round the bezel.
    pub const CLIP: ShutterLayout = ShutterLayout {
        radius: 0.995,
        outer: 0.995,
        rings: 5,
        corner: 0.995,
    };

    /// The shutter on a rounded-square stage, the LED faces' (the Glyph's `.scanner-face`, a 24 % corner; the Bar's
    /// `.scanner-led`, 7 %). `corner_share` is the stage's corner radius as a share of its side (CSS's `border-radius`
    /// per cent over 100); 0.5 or more is the round stage, [`Self::CLIP`].
    pub fn rounded_square(corner_share: f32) -> ShutterLayout {
        let share = if corner_share.is_finite() {
            corner_share.clamp(0.0, 0.5)
        } else {
            0.5
        };
        ShutterLayout {
            corner: 2.0 * share * Self::CLIP.radius,
            ..Self::CLIP
        }
    }

    /// Whether the clip is the round stage (its corners as round as it is wide).
    pub fn round(&self) -> bool {
        self.corner >= self.radius
    }

    /// How far the clip reaches from the centre, `orb_uv` units: the circle's radius, or a rounded square's corner.
    pub fn reach(&self) -> f32 {
        if self.round() {
            self.radius
        } else {
            (self.radius - self.corner) * std::f32::consts::SQRT_2 + self.corner
        }
    }

    /// The layout for a style: the shared [`ShutterLayout::CLIP`] for every orb (the style no longer changes it), and
    /// for a face (`crate::faces`) its own stage, so the blades fill what the face fills.
    pub fn for_style(style: &OrbStyle) -> ShutterLayout {
        match crate::faces::stage(style) {
            crate::faces::Stage::Round => ShutterLayout::CLIP,
            crate::faces::Stage::RoundedSquare(share) => ShutterLayout::rounded_square(share),
        }
    }

    /// A cell's size (centre to corner), so that `rings` rings of pointy hexagons span the blades' circle.
    pub fn cell(&self) -> f32 {
        self.radius / (1.5 * self.rings as f32 + 1.0)
    }

    /// The farthest ring a blade cell can be on (its centre within a cell of the clip: the circle, or a rounded
    /// square's corner).
    pub fn rings_max(&self) -> u32 {
        ((self.reach() + self.cell()) / (1.5 * self.cell())).ceil() as u32
    }
}

/// The shutter's colours: the blades' metal and the light that catches their edges and the bezel (straight sRGB).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShutterColors {
    pub plate: [f32; 3],
    pub light: [f32; 3],
}

impl ShutterColors {
    /// The dark plate, lit by `light` (straight sRGB): a host whose face is not a registry style (the LED faces) passes
    /// its own accent, as [`Self::for_style`] passes a style's first colour.
    pub fn lit_by(light: [f32; 3]) -> ShutterColors {
        ShutterColors {
            plate: [0.085, 0.075, 0.07],
            light,
        }
    }

    /// A dark plate and the style's own first colour as the light (white for a style with none).
    pub fn for_style(style: &OrbStyle) -> ShutterColors {
        let light = style
            .colors
            .first()
            .and_then(|c| style.color_target(OrbState::Idle, c.key))
            .and_then(hex_rgb)
            .unwrap_or([1.0, 0.96, 0.9]);
        ShutterColors {
            plate: [0.085, 0.075, 0.07],
            light,
        }
    }
}

/// One frame's shutter block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShutterUniforms(pub [f32; SHUTTER_FLOATS]);

impl ShutterUniforms {
    /// The block as the GPU reads it (little-endian f32s).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// The rings' progress, whether it closes, the bezel's alpha and its light (for a test or a caption).
    pub fn motion(&self) -> [f32; 4] {
        [self.0[9], self.0[10], self.0[13], self.0[14]]
    }
}

/// One frame of the shutter: its block, whether to draw it at all, whether it is at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShutterFrame {
    pub uniforms: ShutterUniforms,
    /// False wide open at rest: the host skips the pass.
    pub draw: bool,
    pub settled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Play {
    start: f64,
    opening: bool,
    /// How far into its own timeline the play began, seconds: 0 from shut (or open), more when it turned back a play
    /// in flight from the mirrored place (an opening at rings `r` looks like a closing at `1 - r`).
    skip: f64,
    /// The light the play turned back from, and how long it blends into the play's own: [`LIGHT_BLEND_S`], or what is
    /// left of the play when that is less (so the blend ends with it).
    light_from: Option<(f32, f64)>,
}

impl Play {
    /// The light at `now`: the play's own, blended from the light it turned back from.
    fn light(&self, now: f64) -> f32 {
        let own = moment(self.opening, now - self.start + self.skip).2;
        self.light_from.map_or(own, |(from, blend)| {
            let k = ease_in_out_cubic(((now - self.start) / blend).clamp(0.0, 1.0) as f32);
            from + (own - from) * k
        })
    }
}

/// One moment of a play: the rings' progress, the bezel's alpha and its light.
fn moment(opening: bool, elapsed: f64) -> (f32, f32, f32) {
    if opening {
        let p = (elapsed / OPEN_S).clamp(0.0, 1.0);
        let rings = (p / RINGS_END).min(1.0) as f32;
        let fade = ((p - RINGS_END) / (1.0 - RINGS_END)).clamp(0.0, 1.0) as f32;
        (
            rings,
            1.0 - ease_in_out_cubic(fade),
            1.0 - (1.0 - rings).powi(3),
        )
    } else {
        let p = (elapsed / CLOSE_S).clamp(0.0, 1.0);
        let fade = (p / 0.2).min(1.0) as f32;
        let rings = ((p - 0.2) / 0.8).clamp(0.0, 1.0) as f32;
        (rings, ease_in_out_cubic(fade), 1.0 - 0.85 * rings)
    }
}

/// Where a play that turns back a play at `(rings, bezel)` begins in its own timeline, seconds: the rings at the
/// mirrored place, or, between the rings and the bezel's fade, the bezel where it is.
fn mirrored(opening: bool, rings: f32, bezel: f32) -> f64 {
    if opening {
        // Turning back a closing whose rings are `rings` shut: the opening's rings at `1 - rings` open.
        if rings > 0.0 {
            OPEN_S * RINGS_END * f64::from(1.0 - rings)
        } else {
            let fade = ease_inverse(1.0 - bezel);
            OPEN_S * (RINGS_END + (1.0 - RINGS_END) * f64::from(fade))
        }
    } else if rings < 1.0 {
        CLOSE_S * (0.2 + 0.8 * f64::from(1.0 - rings))
    } else {
        CLOSE_S * 0.2 * f64::from(ease_inverse(bezel))
    }
}

/// The covering on a sleeping face. This is paint, never microphone state.
/// The numeric values occupy the previously constant plate alpha in the GPU block.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MicOffFinish {
    #[default]
    Hex = 1,
    Hush = 2,
    Eclipse = 3,
}

impl MicOffFinish {
    pub const ALL: [Self; 3] = [Self::Hex, Self::Hush, Self::Eclipse];

    pub fn id(self) -> &'static str {
        match self {
            Self::Hex => "hex",
            Self::Hush => "hush",
            Self::Eclipse => "eclipse",
        }
    }

    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.id() == id)
    }
}

/// The shutter's timeline: awake (open) or asleep (shut), and the play between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HexShutter {
    layout: ShutterLayout,
    colors: ShutterColors,
    finish: MicOffFinish,
    awake: bool,
    play: Option<Play>,
}

impl HexShutter {
    /// A shutter at rest, open when `awake`.
    pub fn new(layout: ShutterLayout, colors: ShutterColors, awake: bool) -> HexShutter {
        HexShutter {
            layout,
            colors,
            finish: MicOffFinish::default(),
            awake,
            play: None,
        }
    }

    /// A shutter for a style, at rest.
    pub fn for_style(style: &OrbStyle, awake: bool) -> HexShutter {
        HexShutter::new(
            ShutterLayout::for_style(style),
            ShutterColors::for_style(style),
            awake,
        )
    }

    pub fn awake(&self) -> bool {
        self.awake
    }

    /// Change only the material, without restarting an interrupted close.
    pub fn set_finish(&mut self, finish: MicOffFinish) {
        self.finish = finish;
    }

    pub fn layout(&self) -> ShutterLayout {
        self.layout
    }

    /// Follows a new style's lens and light (the play goes on).
    pub fn set_style(&mut self, style: &OrbStyle) {
        self.layout = ShutterLayout::for_style(style);
        self.colors = ShutterColors::for_style(style);
    }

    /// Follows a host's own clip and light (an LED face: its rounded square, its accent); the play goes on.
    pub fn set_look(&mut self, layout: ShutterLayout, colors: ShutterColors) {
        self.layout = layout;
        self.colors = colors;
    }

    /// Wake (open) or sleep (close) from `now`; a no-op when it is already so. Under Reduce Motion it lands at once. A
    /// play still in flight turns back from where it is (the rings from the mirrored place, the light blended), never
    /// from shut or open. True when a wake started a play (the host then calls
    /// `OrbFace::wake(now, shutter.reflex_delay())`).
    pub fn set_awake(&mut self, awake: bool, now: f64, reduced_motion: bool) -> bool {
        if reduced_motion {
            self.play = None;
            self.awake = awake;
            return false;
        }
        if awake == self.awake {
            return false;
        }
        let turned = self.play.and_then(|play| {
            let elapsed = now - play.start + play.skip;
            let end = if play.opening { OPEN_S } else { CLOSE_S };
            (elapsed < end).then(|| {
                let (rings, bezel, _) = moment(play.opening, elapsed);
                (mirrored(awake, rings, bezel), play.light(now))
            })
        });
        // A wake from shut at rest starts from the dim bezel's light, not from dark.
        let (skip, light) = turned.unwrap_or((0.0, if self.awake { 1.0 } else { 0.15 }));
        let end = if awake { OPEN_S } else { CLOSE_S };
        self.awake = awake;
        self.play = Some(Play {
            start: now,
            opening: awake,
            skip,
            light_from: Some((light, LIGHT_BLEND_S.min(end - skip).max(1e-3))),
        });
        awake
    }

    /// How long after a wake the last ring opens: the pupil holds wide until then (less when the wake turned back a
    /// closing part way).
    pub fn reflex_delay(&self) -> f64 {
        let skip = self.play.filter(|p| p.opening).map_or(0.0, |p| p.skip);
        (OPEN_S * RINGS_END - skip).max(0.0)
    }

    /// The shutter at `now` on a `res`-pixel target, centred.
    pub fn frame(&mut self, now: f64, res: [f32; 2]) -> ShutterFrame {
        if let Some(play) = self.play
            && now - play.start + play.skip >= if play.opening { OPEN_S } else { CLOSE_S } - 1e-9
        {
            self.play = None;
        }
        let (progress, closing, bezel_a, bezel_light) = match self.play {
            Some(play) => {
                let (rings, bezel, _) = moment(play.opening, now - play.start + play.skip);
                let light = play.light(now);
                (rings, !play.opening, bezel, light)
            }
            None if self.awake => (1.0, false, 0.0, 1.0),
            None => (1.0, true, 1.0, 0.15),
        };
        let l = self.layout;
        let c = self.colors;
        // The stage's antialias inset is at most one *device* pixel. A
        // proportional inset alone uncovers the LED corners at Retina sizes.
        // Keep the blade lattice fixed; extend only the final clipping mask.
        let extension = if l.radius == ShutterLayout::CLIP.radius && l.outer == l.radius {
            (1.0 - 2.0 / res[0].min(res[1]).max(1.0) - l.radius).max(0.0)
        } else {
            0.0
        };
        let mut u = [0.0; SHUTTER_FLOATS];
        u[..16].copy_from_slice(&[
            res[0],
            res[1],
            0.0,
            0.0,
            l.radius + extension,
            l.outer + extension,
            l.cell(),
            l.rings_max() as f32,
            l.rings as f32,
            progress,
            if closing { 1.0 } else { 0.0 },
            SPREAD,
            TWIST,
            bezel_a,
            bezel_light,
            // The clip's squareness, its half side less its corner radius (0 for the round stage). The slot
            // is not a pad; the shut blades stay plain metal.
            (l.radius - l.corner).max(0.0) * (1.0 + extension / ShutterLayout::CLIP.radius),
        ]);
        u[16..19].copy_from_slice(&c.plate);
        u[19] = self.finish as u8 as f32;
        u[20..23].copy_from_slice(&c.light);
        u[23] = 1.0;
        ShutterFrame {
            uniforms: ShutterUniforms(u),
            draw: self.play.is_some() || !self.awake,
            settled: self.play.is_none(),
        }
    }
}

/// The shutter's fragment (its own uniform block and vertex stage; it draws over what the style drew).
pub const SHUTTER_WGSL: &str = include_str!("shutter.wgsl");

#[cfg(test)]
#[path = "shutter_tests.rs"]
mod tests;
