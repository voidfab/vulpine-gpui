//! The wave's front: one screen carried into the next by a single front, after Libraries.dev distortion-waves
//! (MIT, Copyright (c) 2026 Jakub Antalik; `LICENSE-distortion-waves` beside this crate): its `WaveFront.swift`,
//! `WaveParticles.swift`, `WaveRim.swift` and the style's tuned numbers, ported to Rust.
//!
//! Everything the wave does is read from ONE signed distance to its front ([`field`]): the swell that lifts the
//! content, the blur gathering on the front and clearing behind it, and the colour riding it can never drift apart,
//! because none of them has a position of its own.
//!
//! - `d > 0`: the wave has not got here yet (the page left still shows);
//! - `d = 0`: the front;
//! - `d < 0`: the wave has passed (the page come to shows).
//!
//! The front starts as the source's own outline (a pill: a button, a pane's edge) and opens into an arc as it travels:
//! the pill's straight spine shrinks to nothing while its radius grows. A [`Way::Center`] wave is a ring spreading from
//! a round source's centre instead.
//!
//! **A pure function of progress.** [`Front::at`] holds no state: the same progress, source, size and style give the
//! same frame bit for bit, so a host can scrub it, run it backwards (going back is the forward wave at `1 - p`) and
//! freeze it for a still. Progress 0 and 1 are the identity frames ([`Front::is_identity`]): at 0 the page left is drawn
//! untouched, at 1 the page come to. Between them the life is upstream's: everything is pulled toward the source for a
//! moment ([`Style::anticipation`]), the front launches and crosses on [`Style::easing`], its swell, blur and colour
//! die away as it settles past the far side, and the colour it left on the edges is wiped by a second, later front.
//!
//! The sparks ([`sparks`]) and the rim's lumps ([`lumps`]) follow from the front alone too. Numbers only: no window,
//! no GPU. The painter that draws it (a host's) reads [`Front::packed`], the field's nineteen floats in upstream's order.

use crate::Easing;

/// Half the zone over which the two pages crossfade, pt (upstream's `coverZone`).
pub const COVER_ZONE: f64 = 60.0;
/// The most an arc's x axis is ever squashed; a ring's never is.
const ARC_SQUASH: f64 = 1.4;
/// Seconds gravity takes to let go after the launch.
const RELEASE: f64 = 0.22;
/// How strong the colour gathering around the source gets before the launch.
const GATHERED_GLOW: f64 = 0.5;
/// How far past the point of having crossed the pane the front settles, pt.
const OVERSHOOT: f64 = 100.0;
/// How far the wave turns, at full orientation, when touched at the end of the source: about 26 degrees.
const MAX_TILT: f64 = 0.45;
/// The part of the travel over which the swell, the blur and the colour die away.
const SETTLE: (f64, f64) = (0.2, 0.55);
/// The floats [`Front::packed`] gives.
pub const PACKED: usize = 19;
/// The rim's lumps (centre, length, depth each).
pub const LUMPS: usize = 7;

/// Which way the wave travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    /// Up from a wide source at the bottom (a button), into an arc bowed so it crosses a tall pane as a curve.
    Vertical,
    /// Right from a tall source at the left (an edge, a tab): the vertical wave on its side.
    Horizontal,
    /// A ring spreading evenly from a round source's centre (an avatar), which it leaves alone.
    Center,
}

/// A rectangle, pt, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn mid(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// The colours of a wave (sRGB, 0 to 255): several flowing along the front and round the edges, a fringe riding ahead
/// of the front and one trailing behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct WaveColors {
    pub colors: Vec<[f64; 3]>,
    pub ahead: [f64; 3],
    pub behind: [f64; 3],
}

impl WaveColors {
    pub fn new(colors: Vec<[f64; 3]>, ahead: [f64; 3], behind: [f64; 3]) -> WaveColors {
        let colors = if colors.is_empty() {
            vec![ahead]
        } else {
            colors
        };
        WaveColors {
            colors,
            ahead,
            behind,
        }
    }

    /// Upstream's colourful palette (voice-glow's), a pink fringe ahead and a blue one behind.
    pub fn colorful() -> WaveColors {
        WaveColors::new(
            vec![
                [255.0, 201.0, 21.0],
                [126.0, 196.0, 255.0],
                [180.0, 40.0, 230.0],
                [235.0, 100.0, 160.0],
                [255.0, 176.0, 122.0],
                [154.0, 160.0, 255.0],
                [127.0, 217.0, 238.0],
            ],
            [255.0, 122.0, 182.0],
            [90.0, 190.0, 255.0],
        )
    }

    /// Greens only.
    pub fn green() -> WaveColors {
        WaveColors::new(
            vec![
                [53.0, 186.0, 0.0],
                [140.0, 235.0, 90.0],
                [0.0, 196.0, 110.0],
                [190.0, 250.0, 130.0],
                [40.0, 160.0, 60.0],
                [110.0, 225.0, 160.0],
                [90.0, 210.0, 40.0],
            ],
            [196.0, 255.0, 120.0],
            [0.0, 150.0, 70.0],
        )
    }

    /// Blues and teals.
    pub fn ocean() -> WaveColors {
        WaveColors::new(
            vec![
                [40.0, 120.0, 255.0],
                [90.0, 200.0, 255.0],
                [20.0, 80.0, 200.0],
                [120.0, 230.0, 240.0],
                [60.0, 150.0, 255.0],
                [150.0, 180.0, 255.0],
                [0.0, 180.0, 220.0],
            ],
            [150.0, 230.0, 255.0],
            [30.0, 70.0, 220.0],
        )
    }

    /// Oranges, pinks and magentas.
    pub fn sunset() -> WaveColors {
        WaveColors::new(
            vec![
                [255.0, 140.0, 60.0],
                [255.0, 90.0, 120.0],
                [255.0, 200.0, 80.0],
                [240.0, 70.0, 90.0],
                [255.0, 170.0, 120.0],
                [220.0, 90.0, 200.0],
                [255.0, 120.0, 80.0],
            ],
            [255.0, 220.0, 120.0],
            [200.0, 60.0, 160.0],
        )
    }

    /// Whites and silvers.
    pub fn mono() -> WaveColors {
        WaveColors::new(
            vec![
                [240.0, 240.0, 245.0],
                [200.0, 205.0, 215.0],
                [255.0, 255.0, 255.0],
                [170.0, 175.0, 190.0],
                [225.0, 228.0, 235.0],
                [190.0, 195.0, 205.0],
                [245.0, 245.0, 250.0],
            ],
            [255.0, 255.0, 255.0],
            [160.0, 165.0, 180.0],
        )
    }

    /// Opal (the spectrum, voice-ring's aura.ts SPECTRUM: gold, coral, pink, violet, blue, azure, lilac, rose), its
    /// fringes voice-ring's light painter's (mint outside, indigo inside). The wave in the Opal the beam wears.
    pub fn opal() -> WaveColors {
        WaveColors::new(
            vec![
                [255.0, 150.0, 90.0],
                [255.0, 110.0, 120.0],
                [255.0, 80.0, 170.0],
                [190.0, 80.0, 255.0],
                [90.0, 92.0, 255.0],
                [60.0, 132.0, 255.0],
                [170.0, 90.0, 255.0],
                [240.0, 104.0, 165.0],
            ],
            [120.0, 232.0, 214.0],
            [64.0, 72.0, 255.0],
        )
    }

    /// One colour, lighter ahead of the front and deeper behind it.
    pub fn single(color: [f64; 3]) -> WaveColors {
        let mixed = |other: f64, amount: f64| color.map(|c| c + (other - c) * amount);
        WaveColors::new(
            vec![color, mixed(255.0, 0.25), color, mixed(0.0, 0.15)],
            mixed(255.0, 0.45),
            mixed(0.0, 0.3),
        )
    }

    /// OKLab triplets for a painter: the colours, then the two fringes.
    pub fn packed(&self) -> Vec<f32> {
        self.colors
            .iter()
            .chain([&self.ahead, &self.behind])
            .flat_map(|c| oklab(*c).map(|v| v as f32))
            .collect()
    }
}

/// An sRGB colour (0 to 255 a channel) in OKLab.
pub fn oklab(rgb: [f64; 3]) -> [f64; 3] {
    let linear = |v: f64| {
        let c = v / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (linear(rgb[0]), linear(rgb[1]), linear(rgb[2]));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}

/// How a wave looks and moves. Start from a way's tuned defaults ([`Style::new`]) or the quicker [`Style::pane`], and
/// change what you need. Lengths are pt, times seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub way: Way,
    /// Seconds everything is pulled toward the source before the wave leaves it.
    pub anticipation: f64,
    /// Seconds from the wave leaving the source to its front having settled.
    pub travel: f64,
    /// How far out from the source's outline the front starts.
    pub launch_gap: f64,
    /// Seconds after the launch that the colour on the edges starts to be wiped (below 0: before).
    pub linger: f64,
    /// Seconds the colour on the edges takes to be wiped.
    pub rim_fade: f64,
    pub rim_easing: Easing,
    /// How much faster the wave collapses back than it opened (a host's choice of clock for a reverse).
    pub return_speed: f64,
    /// How the front covers its way over `travel`: off the source at full speed, settling softly.
    pub easing: Easing,
    /// How far the anticipation pulls content toward the source.
    pub pull: f64,
    /// How far out the ring of colour that falls onto the source starts.
    pub inhale: f64,
    /// How strong the colour is through the anticipation, 0 to 2.
    pub gather_glow: f64,
    /// How visible the sparks hopping toward the source in the anticipation are, 0 to 1.
    pub gather_dots: f64,
    /// How far the swell lifts content as it passes.
    pub amplitude: f64,
    /// Width of the swell.
    pub lens_width: f64,
    /// How far red and blue part, as a share of how far the content moved.
    pub aberration: f64,
    /// How far the front bends along its length.
    pub swell: f64,
    /// Blur radius on the front, and the distances it gathers over ahead and clears over behind.
    pub blur: f64,
    pub blur_ahead: f64,
    pub blur_behind: f64,
    /// The colour on the front: how far it feathers ahead, how long it trails, its peak opacity.
    pub lead: f64,
    pub tail: f64,
    pub strength: f64,
    /// The colour on the edges: how far in it reaches, how uneven (0 to 2), its peak opacity, how softly it is wiped.
    pub rim_width: f64,
    pub rim_unevenness: f64,
    pub rim_strength: f64,
    pub rim_softness: f64,
    /// The corner radius of the pane the wave fills, which the edges' colour and hairline follow.
    pub corner_radius: f64,
    /// How alive the edges' colour is, 0 to 1.
    pub rim_pulse: f64,
    /// A hairline right on the edge: width (0: none), opacity, whitening, and how long it outlasts the colour.
    pub hairline_width: f64,
    pub hairline_opacity: f64,
    pub hairline_white: f64,
    pub hairline_linger: f64,
    pub hairline_fade: f64,
    /// How much the wave leans toward where the source was touched, 0 to 1 (a ring never leans).
    pub orientation: f64,
    /// The sparks: how many, the largest's diameter, how far above the source they are born, one hop's length, how
    /// close to the source they fade, the seconds after the launch the last has faded, how far they are thrown (0-1).
    pub particle_count: usize,
    pub particle_size: f64,
    pub particle_reach: f64,
    pub particle_flight: f64,
    pub particle_gap: f64,
    pub particle_life: f64,
    pub particle_spread: f64,
    pub palette: WaveColors,
}

impl Style {
    /// Upstream's tuned defaults for `way`: a full screen opened from a button (vertical, horizontal), or a sheet about
    /// 500 pt tall opened from an avatar (center: slower, softer, in greens, no chromatic aberration).
    pub fn new(way: Way) -> Style {
        let mut s = Style {
            way,
            anticipation: 0.5,
            travel: 2.28,
            launch_gap: 0.0,
            linger: -0.35,
            rim_fade: 3.03,
            rim_easing: Easing::CubicBezier(0.42, 0.0, 0.58, 1.0),
            return_speed: 1.45,
            easing: Easing::CubicBezier(0.22, 1.0, 0.36, 1.0),
            pull: 24.0,
            inhale: 56.0,
            gather_glow: 0.33,
            gather_dots: 1.0,
            amplitude: 34.0,
            lens_width: 150.0,
            aberration: 0.78,
            swell: 22.0,
            blur: 18.0,
            blur_ahead: 90.0,
            blur_behind: 240.0,
            lead: 130.0,
            tail: 300.0,
            strength: 0.92,
            rim_width: 14.0,
            rim_unevenness: 1.0,
            rim_strength: 0.82,
            rim_softness: 343.0,
            corner_radius: 62.0,
            rim_pulse: 0.6,
            hairline_width: 1.5,
            hairline_opacity: 0.9,
            hairline_white: 0.95,
            hairline_linger: 0.47,
            hairline_fade: 3.0,
            orientation: 0.5,
            particle_count: 64,
            particle_size: 1.8,
            particle_reach: 150.0,
            particle_flight: 30.0,
            particle_gap: 24.0,
            particle_life: 2.19,
            particle_spread: 1.0,
            palette: WaveColors::colorful(),
        };
        if way == Way::Center {
            s.anticipation = 0.25;
            s.travel = 3.43;
            s.rim_fade = 2.51;
            s.hairline_linger = 0.96;
            s.strength = 0.6;
            s.rim_strength = 0.6;
            s.aberration = 0.0;
            s.gather_glow = 0.0;
            s.gather_dots = 0.0;
            s.particle_count = 89;
            s.particle_life = 3.93;
            s.particle_spread = 0.64;
            s.palette = WaveColors::green();
            s.corner_radius = 48.0;
            s.scale_lengths(0.6);
        }
        s
    }

    /// A pane inside a window (a page change beside a sidebar, about 700 pt across): the same wave, its lengths at 0.7
    /// and its clock about a third of upstream's full screen, so the whole of it is over in about 1.3 s and the page
    /// come to is under the pointer from the launch (a quarter second in). The tuning; upstream has no such preset.
    pub fn pane(way: Way) -> Style {
        let mut s = Style::new(way);
        s.anticipation = 0.22;
        s.travel = 1.25;
        s.linger = -0.25;
        s.rim_fade = 0.95;
        s.hairline_linger = 0.15;
        s.hairline_fade = 0.9;
        s.particle_life = 1.0;
        s.corner_radius = 12.0;
        s.particle_count = 48;
        s.scale_lengths(0.7);
        s
    }

    /// Every length scaled (a smaller pane carries a smaller wave).
    fn scale_lengths(&mut self, k: f64) {
        for v in [
            &mut self.pull,
            &mut self.inhale,
            &mut self.amplitude,
            &mut self.lens_width,
            &mut self.swell,
            &mut self.blur,
            &mut self.blur_ahead,
            &mut self.blur_behind,
            &mut self.lead,
            &mut self.tail,
            &mut self.rim_softness,
            &mut self.particle_reach,
            &mut self.particle_flight,
            &mut self.particle_gap,
        ] {
            *v *= k;
        }
    }

    /// Seconds for the whole of it: by then the swell has settled, the edges have cleared and the last spark has faded.
    pub fn duration(&self) -> f64 {
        self.anticipation
            + (self.travel * 0.6)
                .max(self.linger + self.rim_fade)
                .max(self.linger + self.hairline_linger + self.hairline_fade)
                .max(self.particle_life)
    }

    /// The progress at which the front leaves the source.
    pub fn launch(&self) -> f64 {
        self.anticipation / self.duration()
    }
}

/// What a frame shows of the two pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// Only the page left (before the launch: the page come to is not drawn at all).
    Left,
    /// Both, either side of the front.
    Both,
    /// Only the page come to (the front has crossed the whole pane).
    Come,
}

/// Where the wave is at one moment of its life. Every field is upstream's `WaveFront`'s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Front {
    pub origin: (f64, f64),
    /// How far the wave's frame is turned, radians: positive leans it right.
    pub tilt: f64,
    /// Half-length of the straight part of the pill the front is an offset of.
    pub spine: f64,
    /// Distance of the front from that spine.
    pub radius: f64,
    /// How far the front is along its way, 0 to 1.
    pub moved: f64,
    /// Scale of the x axis in the field: above 1 the front bows.
    pub squash: f64,
    /// Seconds into the wave's life.
    pub time: f64,
    /// How strongly the swell and the blur act, 0 to 1 (0 at either end of their part).
    pub energy: f64,
    pub swell: f64,
    pub size: (f64, f64),
    /// How far content is pulled toward the source, pt.
    pub gravity: f64,
    /// How strong the colour on the front is, 0 to 1.
    pub glow: f64,
    /// Distance of the later front that wipes the colour off the edges, and of the one that wipes the hairline.
    pub clear_radius: f64,
    pub hair_clear_radius: f64,
    /// Opacity of the colour on the edges, 0 to 1.
    pub rim: f64,
    /// How far the sparks have fallen into the source and faded in, 0 to 1.
    pub fallen: f64,
    pub sparkle: f64,
    /// Seconds since the front left the source (0 before).
    pub flying: f64,
    pub launched: bool,
    /// The front has crossed the whole pane: nothing of the page left can show any more.
    pub has_cleared: bool,
    pub ring: bool,
    pub sideways: bool,
    /// Radius of the source the wave leaves alone (a ring's; 0 for an arc).
    pub hold: f64,
}

/// Hermite smoothstep.
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Front {
    /// The front at `progress` (clamped into 0..1) of a wave from `source` across a pane of `size`, leaning toward
    /// `focus` (where the source was touched) when given.
    pub fn at(
        progress: f64,
        source: Rect,
        size: (f64, f64),
        style: &Style,
        focus: Option<(f64, f64)>,
    ) -> Front {
        let p = if progress.is_nan() {
            0.0
        } else {
            progress.clamp(0.0, 1.0)
        };
        let duration = style.duration();
        let t = p * duration;
        let since_launch = t - style.anticipation;
        // Eased at both ends: a snap into the pull would read as a jolt.
        let gathered = smooth(0.0, style.anticipation.max(0.001), t);
        let x = (since_launch / style.travel).clamp(0.0, 1.0);
        let moved = style.easing.apply(x);

        let ring = style.way == Way::Center;
        let sideways = style.way == Way::Horizontal;
        let full_squash = if ring { 1.0 } else { ARC_SQUASH };
        let (mid_x, mid_y) = source.mid();
        let start_radius = source.w.min(source.h) / 2.0;
        let length = if sideways { source.h } else { source.w };
        let start_spine = if ring {
            0.0
        } else {
            (length / 2.0 - start_radius).max(0.0)
        };
        let turned = if sideways {
            std::f64::consts::FRAC_PI_2
        } else {
            0.0
        };
        let axis = (turned.cos(), turned.sin());

        let lean = if ring {
            0.0
        } else {
            focus.map_or(0.0, |(fx, fy)| {
                let off = if sideways { fy - mid_y } else { fx - mid_x };
                (off / (length / 2.0).max(1.0)).clamp(-1.0, 1.0)
            })
        };
        let full_shift = lean * length / 2.0 * style.orientation;
        let full_lean = lean * style.orientation * MAX_TILT;
        let full_tilt = turned + full_lean;
        let opening = smooth(0.0, 0.45, moved);

        // The radius at which the front has left the pane's farthest corner, in its frame once it has finished leaning.
        let (cs, sn) = (full_tilt.cos(), full_tilt.sin());
        let mut reach: f64 = 0.0;
        for (cx, cy) in [(0.0, 0.0), (size.0, 0.0), (0.0, size.1), (size.0, size.1)] {
            let dx = cx - mid_x - full_shift * axis.0;
            let dy = cy - mid_y - full_shift * axis.1;
            reach = reach.max(((cs * dx + sn * dy) * full_squash).hypot(-sn * dx + cs * dy));
        }
        // ...and has taken the page left with it. The field divides by its gradient, at most full_squash.
        let crossed = reach + (style.swell + COVER_ZONE) * full_squash;
        let settling = 1.0 - smooth(SETTLE.0, SETTLE.1, x);

        // The lean toward the touch is in place over the first tenth of the move.
        let facing = smooth(0.0, 0.1, moved);
        let launch_radius = start_radius + style.launch_gap.max(0.0);
        let radius = if since_launch < 0.0 {
            launch_radius + style.inhale * (1.0 - gathered)
        } else {
            launch_radius + (crossed + OVERSHOOT - launch_radius) * moved
        };
        let gathered_glow = (GATHERED_GLOW * style.gather_glow.max(0.0)).min(1.0);
        let glow = if since_launch < 0.0 {
            gathered_glow * gathered
        } else {
            (gathered_glow + (1.0 - gathered_glow) * smooth(0.0, 0.07, x)) * settling
        };
        let clear_start = start_radius - style.rim_softness;
        let clear_end = reach + (style.rim_softness + style.swell) * full_squash;
        let wipe = |delay: f64, fade: f64| {
            clear_start
                + (clear_end - clear_start)
                    * style
                        .rim_easing
                        .apply((since_launch - delay) / fade.max(0.01))
        };
        let falling = (t / style.anticipation.max(0.001)).min(1.0);
        Front {
            origin: (
                mid_x + full_shift * facing * axis.0,
                mid_y + full_shift * facing * axis.1,
            ),
            tilt: turned + full_lean * facing,
            spine: start_spine * (1.0 - opening),
            radius,
            moved,
            squash: 1.0 + (full_squash - 1.0) * smooth(0.0, 0.5, moved),
            time: t,
            energy: smooth(0.0, 0.05, x) * settling,
            swell: style.swell * smooth(0.0, 0.3, moved),
            size,
            gravity: style.pull * gathered * (1.0 - smooth(0.0, RELEASE, since_launch)),
            glow,
            clear_radius: wipe(style.linger, style.rim_fade),
            hair_clear_radius: wipe(style.linger + style.hairline_linger, style.hairline_fade),
            rim: style.rim_strength * smooth(0.0, 0.1, x) * (1.0 - smooth(0.9, 1.0, t / duration)),
            fallen: falling * falling,
            sparkle: smooth(0.0, style.anticipation.max(0.001) * 0.35, t),
            flying: since_launch.max(0.0),
            launched: since_launch > 0.0,
            has_cleared: radius > crossed,
            ring,
            sideways,
            hold: if ring { start_radius } else { 0.0 },
        }
    }

    /// The field as a painter reads it, upstream's order: origin x, y, spine, radius, squash, time, energy, swell,
    /// width, height, gravity, glow, clear radius, rim, tilt, ring, hold, launched, hairline clear radius.
    pub fn packed(&self) -> [f32; PACKED] {
        [
            self.origin.0 as f32,
            self.origin.1 as f32,
            self.spine as f32,
            self.radius as f32,
            self.squash as f32,
            self.time as f32,
            self.energy as f32,
            self.swell as f32,
            self.size.0 as f32,
            self.size.1 as f32,
            self.gravity as f32,
            self.glow as f32,
            self.clear_radius as f32,
            self.rim as f32,
            self.tilt as f32,
            if self.ring { 1.0 } else { 0.0 },
            self.hold as f32,
            if self.launched { 1.0 } else { 0.0 },
            self.hair_clear_radius as f32,
        ]
    }

    /// What this frame shows of the two pages.
    pub fn shows(&self) -> Shows {
        if !self.launched {
            Shows::Left
        } else if self.has_cleared {
            Shows::Come
        } else {
            Shows::Both
        }
    }

    /// Nothing of the wave is drawn: no pull, no swell, no colour, and only one page shows. Progress 0 and 1 are.
    pub fn is_identity(&self) -> bool {
        self.shows() != Shows::Both
            && self.energy == 0.0
            && self.gravity == 0.0
            && self.glow == 0.0
            && self.rim == 0.0
    }
}

/// The field at a point, as the painter works it out (upstream's `fieldAt`, a CPU twin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    /// The signed distance to the front: above 0 not reached yet, below 0 passed.
    pub d: f32,
    /// Points away from the source, on screen.
    pub n: (f32, f32),
    /// The point relative to the origin, in the wave's frame and on screen.
    pub q: (f32, f32),
    pub raw: (f32, f32),
    /// How fast the raw distance grows (`d` has been divided by it).
    pub g: f32,
}

/// The field at `(x, y)` (pt, the pane's own frame) of a packed front.
pub fn field(x: f32, y: f32, f: &[f32; PACKED]) -> Field {
    let raw = (x - f[0], y - f[1]);
    let (cs, sn) = (f[14].cos(), f[14].sin());
    let q = (cs * raw.0 + sn * raw.1, -sn * raw.0 + cs * raw.1);
    let (spine, radius, squash, time, swell) = (f[2], f[3], f[4], f[5], f[7]);
    let mx = q.0 * squash;
    let v = ((mx.abs() - spine).max(0.0), q.1);
    let l = v.0.hypot(v.1).max(1e-3);
    let sign = if q.0 > 0.0 {
        1.0
    } else if q.0 < 0.0 {
        -1.0
    } else {
        0.0
    };
    let grad = (v.0 * sign * squash / l, v.1 / l);
    let g = grad.0.hypot(grad.1).max(1e-3);
    // A slow bend along the front, so the wave never looks drawn with a compass.
    let bend = if f[15] > 0.5 {
        let a = q.1.atan2(q.0);
        0.62 * (2.0 * a + time * 1.1).sin() + 0.38 * (3.0 * a - time * 1.5 + 1.7).sin()
    } else {
        let s = mx * 0.0058;
        0.62 * (s + time * 1.1).sin() + 0.38 * (s * 2.1 - time * 1.5 + 1.7).sin()
    };
    let n = (grad.0 / g, grad.1 / g);
    Field {
        d: (l - radius) / g + swell * bend,
        n: (cs * n.0 - sn * n.1, sn * n.0 + cs * n.1),
        q,
        raw,
        g,
    }
}

fn fract(x: f64) -> f64 {
    x - x.floor()
}

/// The lumps that make the colour on the edges uneven (upstream's `WaveRim`): seven, each its centre along the
/// perimeter (pt, clockwise from the top centre), its length (pt) and its depth (a share of the rim's width), flattened;
/// drifting with `time` and breathing deeper with `pulse` (0 to 1). Fixed per lump, so every run is the same.
pub fn lumps(time: f64, size: (f64, f64), corner: f64, pulse: f64) -> Vec<f32> {
    let hash = |i: f64, a: f64, b: f64| fract((i * a + b).sin() * 43_758.545_3);
    let ex = (size.0 / 2.0 - corner).max(0.0);
    let ey = (size.1 / 2.0 - corner).max(0.0);
    let perimeter = 4.0 * (ex + ey + 0.5 * std::f64::consts::PI * corner);
    let n = LUMPS as f64;
    let mut out = Vec::with_capacity(LUMPS * 3);
    for i in 0..LUMPS {
        let fi = i as f64;
        let (a, b, c) = (
            hash(fi, 12.9898, 1.3),
            hash(fi, 78.233, 4.1),
            hash(fi, 39.425, 2.7),
        );
        let centre =
            perimeter * (fi + 0.35 * a) / n + time * (-22.0 + 44.0 * b) * (1.0 + 2.0 * pulse);
        let length = perimeter / n * (0.2 + 0.25 * c);
        let breath =
            (0.25 + 0.3 * pulse) * (time * (1.1 + 1.2 * a) * (1.0 + pulse) + fi * 2.4).sin();
        let depth = (0.2 + 2.6 * b) * (1.0 + breath);
        out.extend([centre as f32, length as f32, depth as f32]);
    }
    out
}

/// One spark of a frame: its centre (pt), diameter (pt) and opacity (0 to 1). Flat white, nothing around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spark {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub opacity: f64,
}

/// How much wider than the source the quickest sparks end up, and how much lower they fly at its ends.
const FAN: f64 = 0.22;
const BOW: f64 = 0.3;

fn spark_hash(i: f64, n: f64, salt: f64) -> f64 {
    fract((i * 12.9898 + n * 78.233 + salt * 37.719).sin() * 43_758.545_3)
}

/// The sparks of a frame (upstream's `WaveParticle`): in the anticipation short hops toward the source, faster and
/// faster, each fading well short of it; from the launch thrown out with the front, the quickest riding it, swaying and
/// twinkling until they fade. Where each is follows from the front alone, so they scrub and reverse with the rest.
pub fn sparks<'a>(
    front: &'a Front,
    source: Rect,
    style: &'a Style,
) -> impl Iterator<Item = Spark> + 'a {
    (0..style.particle_count).map(move |index| spark(index, front, source, style))
}

fn spark(index: usize, front: &Front, source: Rect, style: &Style) -> Spark {
    let i = (index + 1) as f64;
    let scatter = |step: f64| fract(i * step);
    let column = (scatter(0.754_877_666_2) * 2.0 - 1.0) * 0.92;
    let heading = scatter(0.754_877_666_2) * std::f64::consts::TAU;
    let pace = 0.35 + 0.72 * scatter(0.819_172_513_4).sqrt();
    let drift = 15.0 + 50.0 * scatter(0.671_043_606_7);
    let sway = 3.0 + 11.0 * scatter(0.414_213_562_4);
    let sway_rate = 2.5 + 3.5 * scatter(0.732_050_807_6);
    let twinkle_rate = 8.0 + 12.0 * scatter(0.236_067_977_5);
    let phase = scatter(0.618_033_988_7) * std::f64::consts::TAU;
    let life = style.particle_life * (0.4 + 0.6 * scatter(0.645_751_311_1));
    let small = scatter(0.549_700_477_9);
    let size = style.particle_size * (0.55 + 0.45 * small * small);
    let brightness = 0.3 + 0.7 * scatter(0.605_551_275_5);
    let hop = 0.16 + 0.14 * scatter(0.123_105_625_6);
    let hop_offset = scatter(0.472_135_955_0);
    let spread = style.particle_spread.clamp(0.0, 1.0);

    let hops = front.time / hop + hop_offset;
    let (count, along) = (hops.floor(), hops - hops.floor());
    let twinkle = 0.5 + 0.5 * (front.time * twinkle_rate + phase).sin();
    let glint = brightness * (0.7 + 0.3 * twinkle);
    let opacity = if front.launched {
        (1.0 - smooth(life * 0.55, life, front.flying)) * glint
    } else {
        let hopping = smooth(0.0, 0.25, along) * (1.0 - smooth(0.55, 1.0, along));
        let ending = 1.0 - smooth(style.anticipation * 0.75, style.anticipation, front.time);
        front.sparkle * hopping * ending * glint * style.gather_dots
    };

    let (mid_x, mid_y) = source.mid();
    let on_source = |along: f64, out: f64| {
        if front.sideways {
            (mid_x + out, mid_y + along)
        } else {
            (mid_x + along, mid_y - out)
        }
    };
    let swaying = sway * (sway_rate * front.flying + phase).sin() * (front.flying / 0.25).min(1.0);
    let (x, y) = match (front.ring, front.launched) {
        (false, false) => {
            let half = if front.sideways { source.h } else { source.w } / 2.0;
            let face = if front.sideways { source.w } else { source.h } / 2.0;
            let x = (spark_hash(i, count, 1.0) * 2.0 - 1.0) * (half + 24.0);
            let nearest = style.particle_gap + style.particle_flight;
            let away =
                nearest + (style.particle_reach - nearest).max(0.0) * spark_hash(i, count, 2.0);
            let start = on_source(x, face + away);
            let corner = source.w.min(source.h) / 2.0;
            let target = on_source(
                x.clamp(-half + corner, (half - corner).max(-half + corner)),
                face,
            );
            let (dx, dy) = (target.0 - start.0, target.1 - start.1);
            let len = dx.hypot(dy).max(1.0);
            let travelled = style.particle_flight * along * along;
            (
                start.0 + dx / len * travelled,
                start.1 + dy / len * travelled,
            )
        }
        (false, true) => {
            let start = source.w.min(source.h) / 2.0;
            let widening = 1.0 + FAN * front.moved * pace * spread;
            let length = if front.sideways { source.h } else { source.w };
            let x = column * length / 2.0 * widening + swaying;
            let height = (start + (front.radius - start) * pace * spread)
                * (1.0 - BOW * column * column)
                + drift * front.flying * spread;
            let (cs, sn) = (front.tilt.cos(), front.tilt.sin());
            (
                front.origin.0 + cs * x + sn * height,
                front.origin.1 + sn * x - cs * height,
            )
        }
        (true, false) => {
            let angle = spark_hash(i, count, 1.0) * std::f64::consts::TAU;
            let nearest = source.w.min(source.h) / 2.0 + style.particle_gap + style.particle_flight;
            let away =
                nearest + (style.particle_reach - nearest).max(0.0) * spark_hash(i, count, 2.0);
            let distance = away - style.particle_flight * along * along;
            (
                mid_x + angle.cos() * distance,
                mid_y + angle.sin() * distance,
            )
        }
        (true, true) => {
            let edge = source.w.min(source.h) / 2.0;
            let distance = edge + ((front.radius - edge) * pace + drift * front.flying) * spread;
            let (dx, dy) = (heading.cos(), heading.sin());
            (
                front.origin.0 + dx * distance - dy * swaying,
                front.origin.1 + dy * distance + dx * swaying,
            )
        }
    };
    Spark {
        x,
        y,
        size,
        opacity,
    }
}

#[cfg(test)]
#[path = "wavefront_tests.rs"]
mod tests;
