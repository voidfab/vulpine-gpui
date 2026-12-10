//! aura: the listening glow, a look that rises from the bottom edge of a box with a voice: seven soft colour lobes, an
//! edge ring and a bloom masked to an ellipse that grows with the level, and a band of light along its crest with a red
//! fringe above and a blue one below that split further as the voice rises.
//!
//! The paint is ported from Libraries.dev's voice-glow (`packages/voice-glow`, MIT License, Copyright (c) 2026 Jakub
//! Antalik): its layer shader (`ports/ios/VoiceGlowKit/Sources/VoiceGlowKit/VoiceGlowShaders.metal:25-132`) nearly line
//! for line in [`MSL`], the layers' inputs (`VoiceGlowLayers.swift`), the band and its fringes (`VoiceGlowBand`, after
//! `src/voiceDriver.ts:374-645`), the bend, the corner arcs and the gather (`VoiceGlowEngine.swift`), the theme
//! presets, palettes and geometry presets (`VoiceGlowStyle.swift`) and the CSS filter matrix
//! (`VoiceMoodPalette.swift`). The driver that feeds it is `vulpine_gpui_motion::voice_env` (audio-borealis,
//! Zero-Clause BSD, Copyright (c) 2026 Mathieu Jouhet), whose numbers voice-glow shares.
//!
//! - **One pass.** [`Aura::new`] turns a voice frame ([`Voice`]), a motion ([`BeamPose`]) and a style ([`Dress`]) into
//!   one snapshot of uniforms (21 lobes, three masks, the band's 57 points); the in-frame painter draws it with
//!   [`MSL`]'s one fragment over the strip it can reach ([`Aura::reach`]), clipped to the box's rounded rect.
//!   [`Aura::shade`] is its CPU twin, which the tests and the stills read.
//! - **Blurs in closed form.** voice-glow blurs its bloom (10 pt) and strokes its band through blurred layers; here
//!   the band's strokes are box profiles under a Gaussian (`erf`, as `light` does), so no pass reads the frame back,
//!   and the bloom keeps its soft lobes without the extra blur (its masks are wide and linear already).
//! - **The gather.** [`BeamPose`] pulls the lobes into one beam that rides the box's corner arcs; [`Sweep`] is the
//!   thinking motion that sweeps it across the range (re-derived: voice-glow's processing state is not in the
//!   package).
//! - **Exact rest.** A voice at rest and no motion is [`Aura::is_dark`]: nothing painted, no frame asked for.
//! - **Colours.** A palette (or two mixed in OKLab, [`Dress::mix`]), then the theme's hue-rotate, brightness and
//!   saturate as one 3 x 3 matrix, as the browser runs the CSS filter chain.
//!
//! No vulpine type; the inputs are plain numbers.

use std::f32::consts::TAU;
use vulpine_gpui_motion::easing::smoothstep;

/// The glow through a dot screen.
pub mod dots;
mod shade;
mod style;

pub use shade::shade;
pub use style::{apply, band_colors, filter_matrix, mix_oklab, Colorway, Geometry, Kind, Tuning};

/// The layer shader (`aura_vertex`, `aura_glow`), compiled from source on the window's device.
pub const MSL: &str = include_str!("msl/aura.metal");

/// The seven lobes' size at the reference box (points, voice-glow's `voiceLobes`; x comes from the driver).
pub const LOBE_SIZE: [[f32; 2]; 7] = [
    [74.0, 46.0],
    [54.0, 40.0],
    [54.0, 40.0],
    [48.0, 32.0],
    [48.0, 32.0],
    [42.0, 26.0],
    [42.0, 26.0],
];
/// Resting distance between neighbouring lobes, points; the ring the lobes travel is seven of them.
pub const LOBE_SPACING: f32 = 36.0;
/// The ceiling the glow is masked to (points at a multiplier of 1).
pub const CEILING_HALF_WIDTH: f32 = 170.0;
pub const CEILING_HEIGHT: f32 = 64.0;
/// The edge ring's width, points.
pub const BORDER_WIDTH: f32 = 1.0;
/// The band's samples across its run (voice-glow's 56 steps).
pub const BAND_SAMPLES: usize = 56;

/// The glow's large-scale motion for one frame (voice-glow's `VoiceGlowMotion`): how far the lobes are gathered into
/// one compact beam, where it sits (half widths of the lobe ring), how much wider it runs while moving, the level it
/// is held at, and how much it rides the box's corner arcs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BeamPose {
    pub gather: f32,
    pub offset: f32,
    pub stretch: f32,
    pub held_level: f32,
    pub corner_follow: f32,
}

impl BeamPose {
    /// The voice glow, not gathered.
    pub const REST: BeamPose = BeamPose {
        gather: 0.0,
        offset: 0.0,
        stretch: 0.0,
        held_level: 0.0,
        corner_follow: 0.0,
    };

    pub fn at_rest(&self) -> bool {
        self.gather <= 0.0
    }
}

/// The thinking motion: the lobes gather into one beam that sweeps the range side to side while something is
/// worked on, eased in and out, riding the corners at the ends (re-derived for this look; voice-glow's processing
/// state is a separate product).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sweep {
    on: bool,
    gather: f32,
    phase: f32,
    /// Sweeps made since it was last asked to gather.
    swept: f32,
    reduced: bool,
}

impl Sweep {
    /// Seconds for the beam to gather (time constant) and to let go.
    pub const GATHER: f32 = 0.35;
    pub const RELEASE: f32 = 0.45;
    /// Seconds for one sweep out and back.
    pub const PERIOD: f32 = 3.2;
    /// How far the beam travels, half widths of the ring.
    pub const TRAVEL: f32 = 0.8;
    /// The level the beam is held at, so it has colour.
    pub const HELD: f32 = 0.45;
    /// Sweeps before the beam settles at the centre and holds still (a long tool run asks for no frame).
    pub const SWEEPS: f32 = 2.0;
    /// Under this the gather snaps to 0 (exact rest), and over 1 minus it to 1 (a held beam).
    const REST: f32 = 1e-3;

    pub fn new(reduced: bool) -> Sweep {
        Sweep {
            reduced,
            ..Sweep::default()
        }
    }

    pub fn set_on(&mut self, on: bool) {
        if on && !self.on {
            self.swept = 0.0;
        }
        self.on = on;
        if self.reduced {
            self.gather = if on { 1.0 } else { 0.0 };
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn set_reduced(&mut self, reduced: bool) {
        self.reduced = reduced;
        if reduced {
            self.set_on(self.on);
        }
    }

    /// Gathered nowhere and not asked to: nothing moves.
    pub fn at_rest(&self) -> bool {
        !self.on && self.gather == 0.0
    }

    /// Gathered, swept its [`Sweep::SWEEPS`] and standing still at the centre.
    pub fn held(&self) -> bool {
        self.on && self.gather >= 1.0 && self.swept >= Sweep::SWEEPS
    }

    /// Still moving: the host asks for another frame (never under Reduce Motion, where the beam stands still, nor
    /// once the beam holds).
    pub fn moving(&self) -> bool {
        !self.reduced && !self.at_rest() && !self.held()
    }

    /// One step of `dt` seconds; the motion to draw.
    pub fn step(&mut self, dt: f32) -> BeamPose {
        if !self.reduced {
            let target = if self.on { 1.0 } else { 0.0 };
            let tau = if self.on {
                Sweep::GATHER
            } else {
                Sweep::RELEASE
            };
            self.gather += (target - self.gather) * (1.0 - (-dt / tau).exp());
            if !self.on && self.gather < Sweep::REST {
                self.gather = 0.0;
            }
            if self.on && self.gather > 1.0 - Sweep::REST {
                self.gather = 1.0;
            }
            if self.gather <= 0.0 {
                self.phase = 0.0;
            } else if self.on && self.swept >= Sweep::SWEEPS {
                // the sweeps are done: the beam stands at the centre (a whole sweep ends there)
                self.phase = 0.0;
            } else {
                let next = self.swept + dt / Sweep::PERIOD;
                if self.on && next >= Sweep::SWEEPS {
                    self.swept = Sweep::SWEEPS;
                    self.phase = 0.0;
                } else {
                    self.swept = next;
                    self.phase = (self.phase + dt / Sweep::PERIOD).fract();
                }
            }
        }
        self.motion()
    }

    /// The motion now, without stepping.
    pub fn motion(&self) -> BeamPose {
        if self.gather <= 0.0 {
            return BeamPose::REST;
        }
        let eased = self.gather * self.gather * (3.0 - 2.0 * self.gather);
        let (offset, speed) = if self.reduced {
            (0.0, 0.0)
        } else {
            let a = TAU * self.phase;
            (a.sin() * Sweep::TRAVEL * eased, a.cos().abs())
        };
        BeamPose {
            gather: eased,
            offset,
            stretch: speed,
            held_level: Sweep::HELD,
            corner_follow: 1.0,
        }
    }
}

/// One voice frame for the look (`vulpine_gpui_motion::voice_env::AuraFrame`'s fields the paint reads, as plain numbers).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voice {
    /// The followed level, 0..1 (the band thickens and splits with it).
    pub level: f32,
    /// The rise, 0..1 (0: nothing shows).
    pub rise: f32,
    /// The hue drift, degrees.
    pub hue: f32,
    /// Each lobe's centre along the ring, points at the reference size from the middle.
    pub lobe_x: [f32; 7],
    /// Each lobe's height factor.
    pub lobe_amplitude: [f32; 7],
}

impl Voice {
    /// Silence: the lobes at their resting places.
    pub fn silent() -> Voice {
        let rest = [0.0, -36.0, 36.0, -72.0, 72.0, -108.0, 108.0].map(|x| x * 0.85);
        Voice {
            lobe_x: rest,
            lobe_amplitude: [1.0; 7],
            ..Voice::default()
        }
    }
}

/// How the look is dressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dress {
    pub kind: Kind,
    pub dark: bool,
    /// The palette, and a second one mixed in OKLab by `mix` (0: the first alone).
    pub palette: Colorway,
    pub second: Colorway,
    pub mix: f32,
    /// The whole effect's strength, 0..1 (`None`: the theme's).
    pub strength: Option<f32>,
    /// The box's corner radius, points.
    pub corner_radius: f32,
    /// The palette hook: seven lobe colours of the host's own (sRGB 0..255) in place of `palette`'s, and four band
    /// colours (core, above, mid, below) in place of voice-glow's white core and fringes. `None` keeps voice-glow's. A
    /// spectrum palette made elsewhere (the Opal, once it lands) is offered through these.
    pub lobe_colors: Option<[[f32; 3]; 7]>,
    pub band_colors: Option<[[f32; 3]; 4]>,
}

impl Default for Dress {
    fn default() -> Dress {
        Dress {
            kind: Kind::Standard,
            dark: true,
            palette: Colorway::Colorful,
            second: Colorway::Colorful,
            mix: 0.0,
            strength: None,
            corner_radius: 14.0,
            lobe_colors: None,
            band_colors: None,
        }
    }
}

/// The uniforms, in the order and alignment [`MSL`]'s `AuraParams` declares.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Params {
    /// The painted strip's origin, device px in the target, and its size, px.
    pub origin: [f32; 2],
    pub size: [f32; 2],
    /// The box (the host) the glow rises in, px.
    pub host: [f32; 2],
    /// The strip's top inside the box, px; device px per px.
    pub top: f32,
    pub scale: f32,
    /// The element's opacity; rounded clip groups; band samples.
    pub opacity: f32,
    pub clips: u32,
    pub band_n: u32,
    pub _pad: u32,
    /// The layers' opacities: inner light, edge stroke, bloom, band.
    pub layers: [f32; 4],
    /// Corner radius, border width, the lobes' fade stop, the bloom's fade stop.
    pub geom: [f32; 4],
    /// The inner light's corner fade and inset blur, px; 0, 0.
    pub inner: [f32; 4],
    /// The inset shadow: rgb, alpha.
    pub shadow: [f32; 4],
    /// The inner and stroke mask (cx, cy, rx, ry) and (mid, inner tail, stroke tail, 0).
    pub mask: [f32; 4],
    pub mask_shape: [f32; 4],
    /// The bloom's mask, and (mid, tail, 0, 0).
    pub bloom_mask: [f32; 4],
    pub bloom_shape: [f32; 4],
    /// The hot core over the stroke: (cx, cy, rx, ry), (rgb, a0), (p1, a1, p2, 0).
    pub highlight: [f32; 4],
    pub highlight_color: [f32; 4],
    pub highlight_stops: [f32; 4],
    /// The band: (x0, x1, base alpha, blur), (thickness, dx, dy, fade stop).
    pub band: [f32; 4],
    pub band_shape: [f32; 4],
    /// The band's colours (rgb, alpha share): core, above, mid, below.
    pub band_colors: [[f32; 4]; 4],
}

/// One lobe on the GPU: (cx, cy, rx, ry) px in the box and (rgb, alpha).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuLobe {
    pub geo: [f32; 4],
    pub color: [f32; 4],
}

/// How far from the band's centre line its strokes can light a pixel, px: the halo's half width and three of its blurs,
/// plus the fringes' offsets (past it every stroke is under a 255th).
pub fn band_reach(p: &Params) -> f32 {
    p.band_shape[0] * 1.1 + 9.0 * p.band[3] + p.band_shape[1].abs() + p.band_shape[2].abs() + 2.0
}

/// The ridge strokes' width and alpha ramp (voice-glow's stacked strokes, a linear ramp across the ridge).
pub const RAMP: [(f32, f32); 4] = [(1.0, 0.16), (0.72, 0.2), (0.46, 0.26), (0.22, 0.34)];

/// One frame of the look: what the painter draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Aura {
    pub params: Params,
    /// Inner light, edge stroke, bloom: seven lobes each.
    pub lobes: [GpuLobe; 21],
    /// The band's y (px in the box) at `BAND_SAMPLES + 1` even steps from x0 to x1.
    pub band: Vec<f32>,
}

/// The radius the host paints, clamped to half its box.
pub fn painted_radius(radius: f32, w: f32, h: f32) -> f32 {
    radius.min(w / 2.0).min(h / 2.0).max(0.0)
}

/// How far above the bottom edge the box's outline sits at `x`, with an `influence` reach inward.
pub fn corner_lift(x: f32, w: f32, radius: f32, influence: f32) -> f32 {
    if radius <= 0.0 {
        return 0.0;
    }
    let d = x.min(w - x) - influence;
    if d >= radius {
        return 0.0;
    }
    if d <= 0.0 {
        return radius;
    }
    let dx = radius - d;
    radius - (radius * radius - dx * dx).max(0.0).sqrt()
}

/// voice-glow's band bell: 1 at the centre and exactly 0 at the ends.
fn bell(t: f32, p: f32, sigma: f32, skew: f32) -> f32 {
    let side = if t < 0.0 { 1.0 - skew } else { 1.0 + skew };
    let s = (sigma * side).max(0.05);
    let v = (-(t.abs() / s).powf(p)).exp();
    let tail = (-(1.0 / s).powf(p)).exp();
    ((v - tail) / (1.0 - tail)).max(0.0)
}

/// The band's ends rising again toward the corners.
fn tail_lift(dist: f32, edge: f32, lift: f32, position: f32, curve: f32) -> f32 {
    if lift <= 0.0 || edge <= 0.0 {
        return 0.0;
    }
    let start = edge * position.clamp(0.0, 0.98);
    if dist <= start {
        return 0.0;
    }
    let u = ((dist - start) / (edge - start).max(1.0)).min(1.0);
    lift * u.powf(curve.max(0.5))
}

impl Aura {
    /// The look for one frame over a box `host` px (width, height).
    pub fn new(voice: &Voice, motion: &BeamPose, style: &Dress, host: [f32; 2]) -> Aura {
        let [cw, ch] = host;
        let g = Geometry::of(style.kind, style.dark);
        let theme = Tuning::of(style.dark);
        let strength = style
            .strength
            .or(g.strength)
            .unwrap_or(theme.strength)
            .clamp(0.0, 1.0);
        let brightness = g.brightness.unwrap_or(theme.brightness);
        let saturation = g.saturation.unwrap_or(theme.saturation);
        let mono = if style.palette == Colorway::Mono && style.mix <= 0.0 {
            0.6
        } else {
            1.0
        };

        // the motion: the lobes gathered into one beam, and where it sits
        let span = LOBE_SPACING * 7.0 * g.lobe_spacing;
        let morph = motion.gather.clamp(0.0, 1.0);
        let cx = motion.offset * span / 2.0;
        let gather = 1.0 - morph * 0.6;
        let mask_width = 1.0 - morph * 0.45;
        let pass_width = 1.0 + morph * 0.3 * motion.stretch.clamp(0.0, 1.0);
        let held_t = ((morph - 0.25) / 0.75).clamp(0.0, 1.0);
        let held = held_t * held_t * (3.0 - 2.0 * held_t);
        let eff = voice.rise.clamp(0.0, 1.0).max(motion.held_level * held);

        // presence: the whole effect fades in from nothing, so silence is exact zero
        let presence = smoothstep(0.0, 1.0, eff / 0.12);
        let glow = 0.15 + 0.85 * eff;
        let fh = 0.5 + g.reach * eff;
        let fw = (0.85 + g.spread * eff) * pass_width;
        let lift = g.bend.max(0.0) * eff;
        let bend_a = if g.bend > 0.0 {
            (lift / g.bend).min(1.0)
        } else {
            0.0
        };

        // the corner arcs while gathered
        let arc = painted_radius(style.corner_radius, cw, ch);
        let corner = morph * motion.corner_follow;
        let lobe_reach = 30.0 * g.scale * fw;
        let beam_x = cw / 2.0 + cx * fw;
        let fcy = -corner_lift(beam_x, cw, arc, lobe_reach * 1.4) * corner;

        // colours: the palette (or two mixed), then the filter chain
        let matrix = filter_matrix(theme.hue_base + voice.hue, brightness, saturation);
        let (pa, pb) = (
            style
                .lobe_colors
                .unwrap_or_else(|| style.palette.colors(style.dark)),
            style.second.colors(style.dark),
        );
        let colors: [[f32; 3]; 7] =
            std::array::from_fn(|i| apply(&matrix, mix_oklab(pa[i], pb[i], style.mix)));

        let base = presence * glow * strength;
        let fade = (70.0 * g.softness).round().clamp(40.0, 95.0) / 100.0;
        let bloom_fade = (fade * 100.0 + 2.0).min(95.0) / 100.0;

        let mut lobes = [GpuLobe::default(); 21];
        let layer = |alpha: f32, sw: f32, sh: f32, y: f32, out: &mut [GpuLobe]| {
            for i in 0..7 {
                let [w, h] = LOBE_SIZE[i];
                let rx = (w * sw).round() * fw;
                let ry = (h * sh).round() * fh * voice.lobe_amplitude[i];
                let lx = voice.lobe_x[i] * g.lobe_spacing / 0.85 * gather;
                let lcx = cw / 2.0 + (cx + lx) * fw;
                let lcy = ch + y - corner_lift(lcx, cw, arc, lobe_reach) * corner;
                let [r, gg, b] = colors[i];
                out[i] = GpuLobe {
                    geo: [lcx, lcy, rx, ry],
                    color: [r, gg, b, alpha],
                };
            }
        };
        layer(
            0.46,
            g.glow_width * 0.9 * g.inner_scale,
            g.glow_height * 0.9 * g.inner_scale * g.inner_height,
            0.0,
            &mut lobes[0..7],
        );
        layer(
            1.0,
            g.glow_width * g.stroke_scale,
            g.glow_height * g.stroke_scale,
            2.0,
            &mut lobes[7..14],
        );
        layer(
            if style.dark { 0.9 } else { 0.7 },
            g.glow_width * 1.15 * g.bloom_scale,
            g.glow_height * 1.5 * g.bloom_scale * g.bloom_height,
            0.0,
            &mut lobes[14..21],
        );

        let edge_mask = |w: f32, h: f32| {
            [
                beam_x,
                ch + fcy,
                w * g.range_width * fw * mask_width,
                h * g.range_height * fh + lift,
            ]
        };
        let white = apply(&matrix, if style.dark { [255.0; 3] } else { [0.0; 3] });
        let (hrx, a0, p1, a1, p2) = if style.dark {
            (30.0, 0.45, 0.30, 0.14, 0.65)
        } else {
            (40.0, 0.55, 0.35, 0.22, 0.70)
        };
        let shadow = apply(&matrix, theme.inner_shadow.0);

        let band = Self::band_points(
            voice,
            &g,
            [cw, ch],
            fw,
            fh,
            lift,
            morph,
            cx,
            arc,
            mask_width,
        );
        let bands = style
            .band_colors
            .unwrap_or_else(|| band_colors(style.dark))
            .map(|c| apply(&matrix, c));
        let band_alpha = (0.6 * g.band_strength * bend_a).min(1.0);
        let bw = g.band_width * (1.0 + 0.35 * voice.level);
        let split = g.band_aberration * (0.35 + 0.65 * voice.level);
        let dy = (4.0 + 12.0 * split) * g.scale;
        let dx = 4.0 * split * g.scale;
        let band_base = if band_alpha >= 0.005 && g.band_width > 0.0 {
            (if style.dark { 0.42 } else { 0.4 }) * band_alpha
        } else {
            0.0
        };
        let (x0, x1) = band.0;
        let params = Params {
            origin: [0.0; 2],
            size: [cw, ch],
            host: [cw, ch],
            top: 0.0,
            scale: 1.0,
            opacity: 1.0,
            clips: 0,
            band_n: BAND_SAMPLES as u32,
            _pad: 0,
            layers: [
                (base * theme.inner_opacity * mono * g.inner_opacity).min(1.0),
                (base * theme.stroke_opacity * mono * g.stroke_opacity).min(1.0),
                (base * theme.bloom_opacity * mono * g.bloom_opacity).min(1.0),
                presence * strength,
            ],
            geom: [style.corner_radius, BORDER_WIDTH, fade, bloom_fade],
            inner: [28.0 * g.scale, 9.0 * g.scale, 0.0, 0.0],
            shadow: [shadow[0], shadow[1], shadow[2], theme.inner_shadow.1],
            mask: edge_mask(CEILING_HALF_WIDTH, CEILING_HEIGHT),
            mask_shape: [0.45, 0.3, -1.0, 0.0],
            bloom_mask: edge_mask(200.0, 130.0),
            bloom_shape: [0.35, -1.0, 0.0, 0.0],
            highlight: [
                beam_x,
                ch + 2.0 + fcy,
                hrx * g.core_size * fw,
                30.0 * g.core_size * fh,
            ],
            highlight_color: [white[0], white[1], white[2], a0],
            highlight_stops: [p1, a1, p2, 0.0],
            band: [x0, x1, band_base, 3.5 * g.band_width / 2.0],
            band_shape: [
                14.0 * bw,
                dx,
                dy,
                if g.band_tail > 0.0 { 0.015 } else { 0.18 },
            ],
            band_colors: [
                [bands[0][0], bands[0][1], bands[0][2], 0.9],
                [bands[1][0], bands[1][1], bands[1][2], 1.0],
                [bands[2][0], bands[2][1], bands[2][2], 0.55],
                [bands[3][0], bands[3][1], bands[3][2], 1.0],
            ],
        };
        Aura {
            params,
            lobes,
            band: band.1,
        }
    }

    /// The band's run (x0, x1) and its y at `BAND_SAMPLES + 1` even steps (voice-glow's `points`).
    #[allow(clippy::too_many_arguments)]
    fn band_points(
        voice: &Voice,
        g: &Geometry,
        host: [f32; 2],
        fw: f32,
        fh: f32,
        lift: f32,
        morph: f32,
        cx: f32,
        radius: f32,
        mask_width: f32,
    ) -> ((f32, f32), Vec<f32>) {
        let _ = voice;
        let [cw, ch] = host;
        let centre = cw / 2.0 + cx * fw;
        let half = CEILING_HALF_WIDTH * g.range_width * fw * mask_width;
        let apex_cap = ch * 0.82 * g.scale.min(1.0);
        let apex = apex_cap.min((CEILING_HEIGHT * g.range_height * fh + lift) * g.band_position);
        let base = ch - g.band_offset;
        let tail_t = (morph * 4.0).min(1.0);
        let tail = g.band_tail * (1.0 - tail_t * tail_t * (3.0 - 2.0 * tail_t));
        let with_tail = tail > 0.001;
        let over = if with_tail { g.band_tail_overflow } else { 0.0 };
        let (x0, x1) = if with_tail {
            (-over, cw + over)
        } else {
            (centre - half, centre + half)
        };
        let ys = (0..=BAND_SAMPLES)
            .map(|i| {
                let x = x0 + (x1 - x0) * i as f32 / BAND_SAMPLES as f32;
                let t = ((x - centre) / half.max(1.0)).clamp(-1.0, 1.0);
                let edge = (if x < centre { centre } else { cw - centre }) + over;
                let y = bell(t, g.band_curve, g.band_spread, g.band_skew)
                    + tail_lift(
                        (x - centre).abs(),
                        edge,
                        tail,
                        g.band_tail_position,
                        g.band_tail_curve,
                    );
                let arc = if morph > 0.0 {
                    corner_lift(x, cw, radius, 0.0) * morph
                } else {
                    0.0
                };
                base - apex * y - arc
            })
            .collect();
        ((x0, x1), ys)
    }

    /// Nothing to paint: every layer at 0.
    pub fn is_dark(&self) -> bool {
        self.params.layers.iter().all(|o| *o <= 0.0)
    }

    /// How far above the box's bottom edge the glow can paint, px (the painted strip's height), at most the box: each
    /// layer reaches only where both its mask and its lobes do, and the band its strokes' blur.
    pub fn reach(&self) -> f32 {
        let p = &self.params;
        let [_, ch] = p.host;
        let lobes_top = |range: std::ops::Range<usize>, fade: f32| {
            self.lobes[range]
                .iter()
                .map(|l| l.geo[1] - l.geo[3] * fade)
                .fold(ch, f32::min)
        };
        let mask_top = |m: [f32; 4]| m[1] - m[3];
        let mut top = ch;
        if p.layers[0] > 0.0 || p.layers[1] > 0.0 {
            // the inner light's inset shadow lights the box's edges wherever its mask does
            let lobes = if p.layers[0] > 0.0 && p.shadow[3] > 0.0 {
                f32::NEG_INFINITY
            } else {
                lobes_top(0..14, p.geom[2])
            };
            top = top.min(mask_top(p.mask).max(lobes));
        }
        if p.layers[2] > 0.0 {
            top = top.min(mask_top(p.bloom_mask).max(lobes_top(14..21, p.geom[3])));
        }
        if p.layers[3] > 0.0 && p.band[2] > 0.0 {
            let pad = band_reach(p);
            for y in &self.band {
                top = top.min(y - pad);
            }
        }
        (ch - top).clamp(0.0, ch).ceil()
    }

    /// How far across the box the glow can paint, px (`[left, right]`, inside the box; `[0, 0]` when dark): each layer
    /// lights only inside its own reach across: the inner light and the edge stroke their ellipse mask, the bloom its
    /// wider one, the band its run.
    pub fn span(&self) -> [f32; 2] {
        let p = &self.params;
        let w = p.host[0];
        let across = |m: [f32; 4]| (m[2] > 0.0 && m[3] > 0.0).then_some([m[0] - m[2], m[0] + m[2]]);
        let runs = [
            (p.layers[0] > 0.0 || p.layers[1] > 0.0)
                .then(|| across(p.mask))
                .flatten(),
            (p.layers[2] > 0.0).then(|| across(p.bloom_mask)).flatten(),
            (p.layers[3] > 0.0 && p.band[2] > 0.0).then_some([p.band[0], p.band[1]]),
        ];
        let (lo, hi) = runs
            .into_iter()
            .flatten()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), [a, b]| {
                (lo.min(a), hi.max(b))
            });
        if lo > hi {
            return [0.0, 0.0];
        }
        [lo.clamp(0.0, w), hi.clamp(0.0, w)]
    }

    /// The uniforms for the strip drawn at `origin` (device px) at `scale`, `top` px down the box, with the element's
    /// `opacity` inside `clips` rounded clip groups.
    pub fn placed(
        &self,
        origin: [f32; 2],
        top: f32,
        scale: f32,
        opacity: f32,
        clips: u32,
    ) -> Params {
        let mut p = self.params;
        p.origin = origin;
        p.top = top;
        p.size = [p.host[0], p.host[1] - top];
        p.scale = scale;
        p.opacity = opacity;
        p.clips = clips;
        p
    }

    /// The CPU twin of `aura_glow`: the premultiplied colour at `q` (px in the box).
    pub fn shade(&self, q: [f32; 2]) -> [f32; 4] {
        shade(&self.params, &self.lobes, &self.band, q)
    }

    /// The whole box as premultiplied RGBA8 (`scale` device px per px): a still.
    pub fn render(&self, scale: f32) -> (u32, u32, Vec<u8>) {
        let [w, h] = self.params.host;
        let (pw, ph) = ((w * scale).round() as u32, (h * scale).round() as u32);
        let mut out = Vec::with_capacity((pw * ph * 4) as usize);
        for y in 0..ph {
            for x in 0..pw {
                let q = [(x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale];
                let c = self.shade(q);
                out.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            }
        }
        (pw, ph, out)
    }
}

#[cfg(test)]
#[path = "aura_tests.rs"]
mod tests;
