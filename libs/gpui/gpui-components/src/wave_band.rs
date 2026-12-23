//! wave_band: a layered activity wave along the foot of a bar, for "something is happening": three translucent layers
//! of summed sines, each filled with a left-to-right gradient mixed in OkLab, rising out of the foot on a spring when
//! the host says active and sinking back when it says not. A pattern after RitKraken's toolbar activity wave
//! (Apache-2.0), written fresh: no code of it is here.
//!
//! - **A stepped 30 Hz tick, not vsync.** While the band rests up, its phase moves on a 30 Hz clock
//!   ([`TICK_HZ`], `vulpine_gpui_motion::Tick`): a draw schedules one timer to the next tick and nothing else, so a moving
//!   band costs 30 draws a second whatever the display's rate ([`WaveBand::ticks_asked`] counts them).
//! - **The slide on a spring.** Rising and sinking ride `vulpine_gpui_motion::Spring`; only then does the band ask for
//!   animation frames ([`WaveBand::frames_asked`]), so the slide is smooth and the waving is cheap.
//! - **0 frames at rest.** Inactive and sunk, the band draws nothing and asks for nothing.
//! - **The voice in it.** [`WaveBand::set_level`] lifts the layers with a level (0..1) through
//!   `vulpine_gpui_motion::ballistics` (an instant rise, a steady fall), read at each tick.
//! - **OkLab, with an sRGB fallback.** [`band_fill`] is the one place a layer's gradient is made: OkLab where the
//!   renderer interpolates it (Metal), plain sRGB otherwise ([`GradientSpace`]).
//! - **Reduce Motion** (its own switch, `App::reduce_motion`, or a native gate's `presence::land_at_once`): the band
//!   snaps up or down and holds a still wave.
//!
//! Colours and level in, no app types. Drawing only: it publishes no accessibility node (the host's status line says
//! what is happening in words).

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, px, Background, Bounds, ColorSpace,
    Context, IntoElement, ParentElement, PathBuilder, Pixels, Render, Rgba, Styled, Window,
};
use vulpine_gpui_motion::ballistics::Ballistics;
use vulpine_gpui_motion::{Spring, SpringConfig, Tick};

/// The waving's rate: ticks a second.
pub const TICK_HZ: u64 = 30;
/// How tall the band stands (px) at full level; a resting voice stands at [`QUIET`] of it.
pub const BAND_HEIGHT: f32 = 26.0;
/// The share of the band's height the waves keep with no voice.
pub const QUIET: f32 = 0.7;
/// How far the waves sink below the foot when the band is down (px).
const SLIDE_TRAVEL: f32 = 26.0;

/// One layer: its height at rest (a share of the band), and three sines (amplitude as a share of the band,
/// wavelength in px, speed in radians a second).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub base: f32,
    pub sines: [(f32, f32, f32); 3],
    pub phase: f32,
}

/// The three layers, back to front: tallest and slowest behind, shortest and quickest in front.
pub const LAYERS: [Layer; 3] = [
    Layer {
        base: 0.62,
        sines: [(0.2, 410.0, 1.3), (0.12, 240.0, -0.9), (0.06, 140.0, 2.1)],
        phase: 0.0,
    },
    Layer {
        base: 0.46,
        sines: [(0.17, 330.0, -1.6), (0.1, 200.0, 1.2), (0.05, 115.0, -2.4)],
        phase: 1.9,
    },
    Layer {
        base: 0.3,
        sines: [(0.13, 260.0, 2.0), (0.08, 160.0, -1.5), (0.04, 96.0, 2.8)],
        phase: 4.1,
    },
];

/// A layer's height (px, from the foot) at `x` px along, at `t` seconds, with the band `level` (0..1 of
/// [`BAND_HEIGHT`]) up and slid `slide` (0 down, 1 up). Never negative, never over the band.
pub fn height(layer: &Layer, x: f32, t: f32, level: f32, slide: f32) -> f32 {
    let mut h = layer.base;
    for (k, &(amp, wavelength, speed)) in layer.sines.iter().enumerate() {
        h += amp * (x * TAU / wavelength - t * speed + layer.phase * (k as f32 + 1.0)).sin();
    }
    let tall = BAND_HEIGHT * (QUIET + (1.0 - QUIET) * level.clamp(0.0, 1.0));
    let sunk = (1.0 - slide.clamp(0.0, 1.0)) * SLIDE_TRAVEL;
    (h.max(0.02) * tall - sunk).clamp(0.0, BAND_HEIGHT)
}

/// [`height`] for a band drawn `scale` times as large: the same picture enlarged, so the waves keep their shape on a
/// tall band (a stage, a hero bar) where the 26 px band's wavelengths would read as noise. `scale` 1 is [`height`]
/// exactly; the answer is never over `BAND_HEIGHT * scale`.
pub fn height_scaled(layer: &Layer, x: f32, t: f32, level: f32, slide: f32, scale: f32) -> f32 {
    let scale = scale.max(0.01);
    height(layer, x / scale, t, level, slide) * scale
}

/// The waving's clock at `seconds`: held on the last 30 Hz tick, so the picture changes only on ticks.
pub fn ticked(seconds: f64) -> f32 {
    let ms = (seconds.max(0.0) * 1000.0) as u64;
    let tick = Tick::fps(TICK_HZ);
    (tick.start_ms(tick.frame_at_ms(ms)) as f64 / 1000.0) as f32
}

/// Milliseconds from `seconds` to the next 30 Hz tick (at least 1).
pub fn next_tick_ms(seconds: f64) -> u64 {
    let ms = (seconds.max(0.0) * 1000.0) as u64;
    Tick::fps(TICK_HZ)
        .next_boundary_ms(ms)
        .saturating_sub(ms)
        .max(1)
}

/// Where a layer's gradient is mixed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradientSpace {
    /// OkLab: the middle of two colours keeps their lightness and stays vivid (the Metal renderer mixes it).
    #[default]
    Oklab,
    /// Plain sRGB, for a renderer that does not mix OkLab.
    Srgb,
}

/// A layer's fill: `left` to `right` across the band at `alpha`, mixed in `space`.
pub fn band_fill(left: Rgba, right: Rgba, alpha: f32, space: GradientSpace) -> Background {
    let fade = |c: Rgba| Rgba {
        a: c.a * alpha.clamp(0.0, 1.0),
        ..c
    };
    let fill = linear_gradient(
        90.0,
        linear_color_stop(fade(left), 0.0),
        linear_color_stop(fade(right), 1.0),
    );
    match space {
        GradientSpace::Oklab => fill.color_space(ColorSpace::Oklab),
        GradientSpace::Srgb => fill,
    }
}

/// OkLab's mix of two colours at `t` (0 is `a`), on the CPU: the colour [`band_fill`]'s OkLab gradient passes
/// through, for a host that draws its own stops.
pub fn oklab_mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let to_lin = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let to_srgb = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let lab = |c: Rgba| {
        let (r, g, b) = (to_lin(c.r), to_lin(c.g), to_lin(c.b));
        let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_99 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        [
            0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        ]
    };
    let (p, q) = (lab(a), lab(b));
    let t = t.clamp(0.0, 1.0);
    let [ll, aa, bb] = std::array::from_fn(|k| p[k] + (q[k] - p[k]) * t);
    let l = (ll + 0.396_337_78 * aa + 0.215_803_76 * bb).powi(3);
    let m = (ll - 0.105_561_346 * aa - 0.063_854_17 * bb).powi(3);
    let s = (ll - 0.089_484_18 * aa - 1.291_485_5 * bb).powi(3);
    Rgba {
        r: to_srgb(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
        g: to_srgb(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s),
        b: to_srgb(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
        a: a.a + (b.a - a.a) * t,
    }
}

/// Each layer's (left, right) colours, back to front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandPalette {
    pub layers: [(Rgba, Rgba); 3],
}

impl BandPalette {
    /// A palette from three hues: the back layer `a` to `b`, the middle `b` to `c`, the front `c` to `a`, each a
    /// little more opaque than the one behind.
    pub fn from_hues(a: Rgba, b: Rgba, c: Rgba) -> BandPalette {
        let at = |x: Rgba, alpha: f32| Rgba { a: alpha, ..x };
        BandPalette {
            layers: [
                (at(a, 0.45), at(b, 0.45)),
                (at(b, 0.6), at(c, 0.6)),
                (at(c, 0.8), at(a, 0.8)),
            ],
        }
    }
}

impl Default for BandPalette {
    /// Teal to violet to fox orange.
    fn default() -> Self {
        let rgb = |hex: u32| Rgba {
            r: ((hex >> 16) & 0xff) as f32 / 255.0,
            g: ((hex >> 8) & 0xff) as f32 / 255.0,
            b: (hex & 0xff) as f32 / 255.0,
            a: 1.0,
        };
        BandPalette::from_hues(rgb(0x005e_c8c0), rgb(0x00a7_8bff), rgb(0x00ff_7a3d))
    }
}

/// Where a [`WaveBand`]'s time comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Clock {
    /// The wall clock, from the band's first draw.
    Live(Option<Instant>),
    /// Only [`WaveBand::advance`] moves it (tests, captures).
    Manual(f64),
}

/// The band: active or not, a level, a palette.
pub struct WaveBand {
    active: bool,
    slide: Spring,
    meter: Ballistics,
    level: f32,
    palette: BandPalette,
    crests: bool,
    space: GradientSpace,
    clock: Clock,
    reduced: bool,
    /// How many times the 26 px band this one is drawn ([`WaveBand::with_scale`]).
    scale: f32,
    ticking: bool,
    /// When the meter last stepped (the band's clock), so its fall follows real time, not the draw rate.
    meter_at: Option<f64>,
    frames_asked: usize,
    ticks_asked: usize,
}

impl Default for WaveBand {
    fn default() -> Self {
        WaveBand::new()
    }
}

impl WaveBand {
    /// Down, quiet, the default palette.
    pub fn new() -> WaveBand {
        WaveBand {
            active: false,
            slide: Spring::new(0.0, 0.0, 0.0, SpringConfig::GENTLE, 0.0),
            meter: Ballistics::new(0.4, 0.0),
            level: 0.0,
            palette: BandPalette::default(),
            crests: false,
            space: GradientSpace::default(),
            clock: Clock::Live(None),
            reduced: false,
            scale: 1.0,
            ticking: false,
            meter_at: None,
            frames_asked: 0,
            ticks_asked: 0,
        }
    }

    pub fn with_palette(mut self, palette: BandPalette) -> Self {
        self.palette = palette;
        self
    }

    /// Trace each wave with light proportional to the current voice level.
    /// Uses the band's existing geometry and tick, not a second animation.
    pub fn with_crests(mut self) -> Self {
        self.crests = true;
        self
    }

    pub fn with_space(mut self, space: GradientSpace) -> Self {
        self.space = space;
        self
    }

    /// [`WaveBand::with_scale`] on a live view (a stage that was resized); a change draws once.
    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        let scale = scale.max(0.01);
        if (scale - self.scale).abs() > f32::EPSILON {
            self.scale = scale;
            cx.notify();
        }
    }

    /// Reduce Motion on, whatever the app says.
    pub fn with_reduced_motion(mut self, on: bool) -> Self {
        self.reduced = on;
        self
    }

    /// The band drawn `scale` times as large ([`height_scaled`]): `BAND_HEIGHT * scale` tall at full level, its
    /// wavelengths and its slide's travel scaled with it. The default 1 is the toolbar's band.
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale.max(0.01);
        self
    }

    /// Time moves only through [`WaveBand::advance`].
    pub fn with_manual_clock(mut self) -> Self {
        self.clock = Clock::Manual(0.0);
        self
    }

    fn now(&mut self) -> f64 {
        match &mut self.clock {
            Clock::Manual(t) => *t,
            Clock::Live(start) => start
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_secs_f64(),
        }
    }

    /// Up (something is happening) or down.
    pub fn set_active(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.active {
            self.active = on;
            let now = self.now();
            self.slide.retarget(if on { 1.0 } else { 0.0 }, now);
            cx.notify();
        }
    }

    /// The voice's level now (0..1): the waves stand taller with it, falling back steadily. It asks for no draw of its
    /// own: the next tick (or slide frame) reads it, so a host pushing levels at its feed's rate adds no draws.
    pub fn set_level(&mut self, level: f32, _cx: &mut Context<Self>) {
        self.level = level;
    }

    /// `dt` seconds on (a manual clock's only time).
    pub fn advance(&mut self, dt: f64, cx: &mut Context<Self>) {
        if let Clock::Manual(t) = &mut self.clock {
            *t += dt.max(0.0);
        }
        cx.notify();
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Whether the slide still moves at `t`.
    fn sliding(&self, t: f64) -> bool {
        !self.slide.is_settled(t)
    }

    /// The level the waves stand at now, after the meter's rise and fall.
    pub fn level_shown(&self) -> f32 {
        self.meter.bars().first().copied().unwrap_or(0.0)
    }

    /// Animation frames asked (only while sliding).
    pub fn frames_asked(&self) -> usize {
        self.frames_asked
    }

    /// 30 Hz tick timers asked (only while up and waving).
    pub fn ticks_asked(&self) -> usize {
        self.ticks_asked
    }

    /// The band down and still: nothing drawn, nothing asked.
    pub fn at_rest(&mut self) -> bool {
        let t = self.now();
        !self.active && !self.sliding(t)
    }
}

impl Render for WaveBand {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // a gate holds a live band still; a manual clock is driven by its host (a test, a capture), which a gate does not hold
        let gate_holds =
            matches!(self.clock, Clock::Live(_)) && crate::presence::gate_lands_at_once();
        let reduced = self.reduced || cx.reduce_motion() || gate_holds;
        let t = self.now();
        let mut slide = self.slide.position(t) as f32;
        if reduced {
            slide = if self.active { 1.0 } else { 0.0 };
        }
        let moving_slide = !reduced && self.sliding(t);
        let up = self.active || slide > 0.001;
        if moving_slide {
            self.frames_asked += 1;
            window.request_animation_frame();
        } else if self.active && !reduced && !self.ticking {
            // up and settled: one timer to the next 30 Hz tick, never a frame loop
            self.ticking = true;
            self.ticks_asked += 1;
            let wait = next_tick_ms(t);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                this.update(cx, |band, cx| {
                    band.ticking = false;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let phase = if reduced { 0.0 } else { ticked(t) };
        // the level through the meter's ballistics, stepped by the time since its last step (draws come at 30 Hz while
        // waving, at the display's rate while sliding): the fall is the same in real time
        let dt = self.meter_at.map_or(0.0, |at| (t - at).max(0.0)) as f32;
        self.meter_at = if up { Some(t) } else { None };
        self.meter.step(&[self.level], dt);
        let level = self.meter.bars().first().copied().unwrap_or(0.0);
        let palette = self.palette;
        let space = self.space;
        let scale = self.scale;
        let crests = self.crests.then_some(if reduced { 0. } else { level });
        div().size_full().children(up.then(|| {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    paint_band(
                        window, bounds, phase, level, slide, &palette, space, scale, crests,
                    );
                },
            )
            .size_full()
        }))
    }
}

/// The three layers into `bounds`, their foot on its bottom edge.
pub fn paint(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    t: f32,
    level: f32,
    slide: f32,
    palette: &BandPalette,
    space: GradientSpace,
) {
    paint_scaled(window, bounds, t, level, slide, palette, space, 1.0);
}

/// [`paint`] for a band `scale` times as large ([`height_scaled`]).
#[allow(clippy::too_many_arguments)]
pub fn paint_scaled(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    t: f32,
    level: f32,
    slide: f32,
    palette: &BandPalette,
    space: GradientSpace,
    scale: f32,
) {
    paint_band(window, bounds, t, level, slide, palette, space, scale, None);
}

#[allow(clippy::too_many_arguments)]
fn paint_band(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    t: f32,
    level: f32,
    slide: f32,
    palette: &BandPalette,
    space: GradientSpace,
    scale: f32,
    crests: Option<f32>,
) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let left = f32::from(bounds.left());
    let foot = f32::from(bounds.bottom());
    let steps = (w / 8.0).ceil().clamp(24.0, 240.0) as usize;
    let mut ridge = crests.map(|_| Vec::with_capacity(steps + 1));
    for (layer, (from, to)) in LAYERS.iter().zip(palette.layers) {
        if let Some(ridge) = &mut ridge {
            ridge.clear();
        }
        let mut path = PathBuilder::fill();
        path.move_to(point(px(left), px(foot)));
        let mut any = false;
        for k in 0..=steps {
            let x = w * k as f32 / steps as f32;
            let y = height_scaled(layer, x, t, level, slide, scale).min(h);
            any |= y > 0.0;
            let p = point(px(left + x), px(foot - y));
            path.line_to(p);
            if let Some(ridge) = &mut ridge {
                ridge.push(p);
            }
        }
        if !any {
            continue;
        }
        path.line_to(point(px(left + w), px(foot)));
        path.close();
        if let Ok(path) = path.build() {
            let density = if crests.is_some() { 0.58 } else { 1. };
            window.paint_path(
                path,
                band_fill(from, to, density * (0.4 + 0.6 * slide), space),
            );
        }
        if let (Some(points), Some(energy)) = (&ridge, crests) {
            // Inset ribbons share every vertex with the surface. Clamping to
            // the foot prevents a bright seam when the layer sinks away.
            let energy = energy.clamp(0., 1.);
            for (width, white, opacity) in [
                (4.6, 0., 0.12),
                (2.0, 0.18, 0.28),
                (0.46, 0.45 + 0.49 * energy, 0.94),
            ] {
                let mut edge = PathBuilder::fill();
                edge.move_to(points[0]);
                for &p in &points[1..] {
                    edge.line_to(p);
                }
                let depth = px(width * scale * (0.85 + 0.55 * energy));
                for &p in points.iter().rev() {
                    edge.line_to(point(p.x, (p.y + depth).min(px(foot))));
                }
                edge.close();
                let shine = |c: Rgba| Rgba {
                    r: c.r + (1. - c.r) * white,
                    g: c.g + (1. - c.g) * white,
                    b: c.b + (1. - c.b) * white,
                    a: opacity * slide.clamp(0., 1.),
                };
                if let Ok(edge) = edge.build() {
                    window.paint_path(edge, band_fill(shine(from), shine(to), 1., space));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "wave_band_tests.rs"]
mod tests;
