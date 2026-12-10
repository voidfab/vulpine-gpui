//! voice_env: a voice-envelope follower: a loudness (and five bands, when the source reads them) in, one frame of a
//! listening glow out, at any frame rate and with no toolkit in it.
//!
//! Ported line for line from audio-borealis' pure driver (`src/driver.ts`, `src/math.ts`, `src/config.ts`,
//! `src/curves.ts`; Zero-Clause BSD, Copyright (c) 2026 Mathieu Jouhet). Its numbers are shared exactly with
//! Libraries.dev's voice-glow driver (`packages/voice-glow/src/voiceDriver.ts`, `src/styles.ts`; MIT License, Copyright
//! (c) 2026 Jakub Antalik), so both notices are carried. The test vectors are borealis' own `borealis.test.ts`, with
//! frames computed from its driver (`voice_env_tests.rs`).
//!
//! - **Shape.** The loudness is gained (`BASE_GAIN` x `sensitivity`), gated (nothing at or under `threshold`) and
//!   rounded off (`1 - e^(-3t)`, scaled to end at 1), so a shout saturates instead of clipping ([`shape`]).
//! - **Auto-gain.** Each level is scaled to its own running peak (floor 0.3, a 4 s release), so a quiet voice fills
//!   the glow as a loud one does.
//! - **Follow.** A one-pole follower, fast up (`attack` 0.05 s) and slow down (`release` 0.2 s; the bands' release a
//!   little slower) ([`follow`]).
//! - **Out.** The rise (`level ^ curve`) scales everything else: the glow's height, width and lift, and the seven
//!   lobes slide sideways in proportion to it ([`AuraFrame`]); [`AuraFrame::curves`] gives borealis' five hills.
//! - **Rest is exact.** borealis' follower only nears 0; here a level falling toward silence snaps to 0 once it is
//!   under [`REST`] (1e-4, about 0.004 of rise, invisible), so silence returns exact zeros, [`Driver::at_rest`] is
//!   true and a host asks for no frame (0 frames at rest). Nothing else differs from borealis.
//! - **Noise floor**: [`NoiseFloor`], voice-ring's adaptive floor (Libraries.dev
//!   `packages/voice-ring/src/voice.ts:141-156`, MIT, Copyright (c) 2026 Jakub Antalik, `LICENSE-voice-ring`): a host
//!   passes each reading through one per slot before the driver, so a fan or a hum reads as silence.
//! - **A spectrum's five bands**: [`group_bands`] folds a band tap's bins (each 0..1, with their centres in Hz) into
//!   the five lobe bands at [`BAND_SPLIT_HZ`], so a host that reads a real spectrum hands the driver [`Levels::bands`]
//!   and the lobes follow it (the lows' centre lobe, the vowels' middle pair, the hiss's outer pair) instead of the
//!   wobble shaped out of the loudness.

use std::f32::consts::TAU;

/// The bands of the voice, low to high (five, as borealis' meter splits them).
pub const BAND_COUNT: usize = 5;
/// The gain on the loudness under `sensitivity`.
pub const BASE_GAIN: f32 = 5.0;
/// A falling level under this snaps to 0, so silence is exact.
pub const REST: f32 = 1e-4;

/// A lobe: where it sits from the glow's middle and how big it is (points at the reference size, about 350 wide),
/// and the band that drives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lobe {
    pub x: f32,
    pub w: f32,
    pub h: f32,
    pub band: usize,
}

/// Seven lobes: the centre on the lows, its neighbours on the mids, the outer pair on the highs and the far pair on
/// the low mids (borealis `LOBES`; voice-glow's `voiceLobes` at the same x, w and h).
pub const LOBES: [Lobe; 7] = [
    Lobe {
        x: 0.0,
        w: 74.0,
        h: 46.0,
        band: 0,
    },
    Lobe {
        x: -36.0,
        w: 54.0,
        h: 40.0,
        band: 2,
    },
    Lobe {
        x: 36.0,
        w: 54.0,
        h: 40.0,
        band: 2,
    },
    Lobe {
        x: -72.0,
        w: 48.0,
        h: 32.0,
        band: 4,
    },
    Lobe {
        x: 72.0,
        w: 48.0,
        h: 32.0,
        band: 4,
    },
    Lobe {
        x: -108.0,
        w: 42.0,
        h: 26.0,
        band: 1,
    },
    Lobe {
        x: 108.0,
        w: 42.0,
        h: 26.0,
        band: 1,
    },
];

/// The width the lobes wrap over at a spacing of 1: one full turn of the flow.
pub const LOBE_SPAN: f32 = 36.0 * LOBES.len() as f32;

/// Every knob the driver and the hills read, at borealis' defaults ([`Config::default`]). The painter's own knobs
/// (colours, opacity) belong to the look that draws the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// Gain on the loudness before anything else reads it.
    pub sensitivity: f32,
    /// The noise gate, on the gained loudness.
    pub threshold: f32,
    /// The rise's curve: under 1 the glow comes up fast and then eases.
    pub curve: f32,
    /// Scale every level to its own running peak.
    pub auto_gain: bool,
    /// The lowest the running peak may fall, so silence is not amplified into a shout.
    pub auto_gain_floor: f32,
    /// Seconds for the running peak to decay.
    pub auto_gain_release: f32,
    /// Seconds for a level to rise toward a louder target.
    pub attack: f32,
    /// Seconds for a level to fall toward a quieter one.
    pub release: f32,
    /// How much the glow breathes on its own in silence, 0 for none (0: silence is exact rest).
    pub idle: f32,
    /// Seconds per breath, when `idle` is above 0.
    pub breathe_duration: f32,
    /// How tall the glow reaches at full level, as a factor.
    pub reach: f32,
    /// How much wider the glow gets at full level, as a factor.
    pub spread: f32,
    /// How fast the lobes slide sideways while a voice is heard, lobe units a second.
    pub flow: f32,
    /// How far apart the lobes sit, 1 for the reference spacing.
    pub lobe_spacing: f32,
    /// How far the hue drifts either side, degrees; 0 holds it still.
    pub hue_range: f32,
    /// Seconds for the hue to drift out and back.
    pub hue_duration: f32,
    /// How far the glow is lifted at full level, points at the reference size.
    pub bend: f32,
    /// How many hills stand over the lobes (borealis' optional layer).
    pub curve_count: f32,
    /// How high the hills stand against the lobes' height.
    pub curve_position: f32,
    /// The most of the box's height a hill may take, 0..1.
    pub curve_ceiling: f32,
    /// How much the hills' base lifts with the glow.
    pub curve_base: f32,
    /// Where the hills' base sits against the bottom edge, points (below it when negative).
    pub curve_offset: f32,
    /// The hills' profile: 2 is a bell, higher is flatter on top.
    pub curve_shape: f32,
    /// How wide each hill's bell is over its half width.
    pub curve_spread: f32,
    /// How far from the centre the outermost hills rest, a share of the width.
    pub curve_span: f32,
    /// A centre hill's half width, a share of the width.
    pub curve_width_centre: f32,
    /// An outermost hill's half width, a share of the width.
    pub curve_width_edge: f32,
    /// How far the hills wander sideways as the lobes flow, a share of the width.
    pub curve_wander: f32,
}

impl Config {
    /// Whether a loudness gets past the gate at all (`loudness x BASE_GAIN x sensitivity` over `threshold`): under
    /// it the driver reads silence, so a host can read it as silence too (room noise asks for no frame).
    pub fn audible(&self, loudness: f32) -> bool {
        loudness * BASE_GAIN * self.sensitivity > self.threshold
    }
}

impl Default for Config {
    /// borealis' `defaults()` (the Subtitles app's own numbers).
    fn default() -> Config {
        Config {
            sensitivity: 3.0,
            threshold: 0.06,
            curve: 0.6,
            auto_gain: true,
            auto_gain_floor: 0.3,
            auto_gain_release: 4.0,
            attack: 0.05,
            release: 0.2,
            idle: 0.0,
            breathe_duration: 5.2,
            reach: 1.7,
            spread: 1.05,
            flow: 60.0,
            lobe_spacing: 0.85,
            hue_range: 24.0,
            hue_duration: 12.0,
            bend: 60.0,
            curve_count: 5.0,
            curve_position: 0.25,
            curve_ceiling: 0.55,
            curve_base: 0.0,
            curve_offset: -1.5,
            curve_shape: 1.75,
            curve_spread: 0.87,
            curve_span: 0.5,
            curve_width_centre: 0.55,
            curve_width_edge: 0.32,
            curve_wander: 0.084,
        }
    }
}

/// What a source reads off the sound: a loudness (an RMS, about 0.03 to 0.2 for a voice at speaking distance) and,
/// when it reads them, the five bands low to high, each 0..1. Without bands the driver shapes five of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels {
    pub loudness: f32,
    pub bands: Option<[f32; BAND_COUNT]>,
}

impl Levels {
    /// Silence.
    pub const SILENCE: Levels = Levels {
        loudness: 0.0,
        bands: None,
    };

    /// A loudness alone.
    pub const fn loudness(loudness: f32) -> Levels {
        Levels {
            loudness,
            bands: None,
        }
    }
}

/// Where the five lobe bands split, Hz: the lows (a voice's fundamental) under the first, the low mids, the mids (a
/// vowel's first formant), the high mids (its second) and the highs (sibilance) over the last.
pub const BAND_SPLIT_HZ: [f32; BAND_COUNT - 1] = [225.0, 500.0, 1_300.0, 2_900.0];

/// The lobe band a frequency falls in (`BAND_SPLIT_HZ`).
pub fn band_of_hz(hz: f32) -> usize {
    BAND_SPLIT_HZ.iter().filter(|split| hz >= **split).count()
}

/// A spectrum's bins (each 0..1, centred at `centres_hz`, low to high) as the five lobe bands, each the power mean
/// (root mean square) of the bins it holds, so one bright bin lights its band and a band with no bin reads 0. A bin
/// with no centre is left out.
pub fn group_bands(bins: &[f32], centres_hz: &[f32]) -> [f32; BAND_COUNT] {
    let mut power = [0.0f32; BAND_COUNT];
    let mut count = [0u32; BAND_COUNT];
    for (value, hz) in bins.iter().zip(centres_hz) {
        let band = band_of_hz(*hz);
        let v = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        power[band] += v * v;
        count[band] += 1;
    }
    std::array::from_fn(|b| {
        if count[b] == 0 {
            0.0
        } else {
            (power[b] / count[b] as f32).sqrt()
        }
    })
}

/// voice-ring's adaptive noise floor (Libraries.dev `packages/voice-ring/src/voice.ts:141-156`; MIT License, Copyright
/// (c) 2026 Jakub Antalik, `LICENSE-voice-ring` beside this crate): one slot's reading over the quietest it has been
/// lately. The floor drops to a quieter reading at once and creeps up toward a louder one over [`NoiseFloor::CREEP`]
/// seconds, so a steady sound (a fan, a hum) is taken out while a voice, which comes and goes, is not. A host keeps one
/// per slot it reads (the loudness, each band) and passes each reading through it before the driver.
///
/// Two changes from upstream (of, finding 4):
/// - **Seeding.** For its first [`NoiseFloor::SEED`] seconds of readings the floor only falls (to the quietest of
///   them), so a window that opens mid-word does not creep its floor up under the voice.
/// - **A held reading.** While a reading stays well above the floor (over 1.5 times it plus 0.002), its first
///   [`NoiseFloor::HOLD`] seconds creep at [`NoiseFloor::CREEP_HELD`]: a quiet vowel held over a fan keeps its height,
///   and a fan that starts mid-listen is still taken out, [`NoiseFloor::HOLD`] seconds later than upstream would.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseFloor {
    floor: f32,
    /// Seconds of readings so far (to [`NoiseFloor::SEED`]).
    seen: f32,
    /// Seconds the reading has stayed well above the floor.
    held: f32,
}

impl Default for NoiseFloor {
    /// No floor yet: the first reading sets it (upstream starts every slot at 1).
    fn default() -> NoiseFloor {
        NoiseFloor {
            floor: 1.0,
            seen: 0.0,
            held: 0.0,
        }
    }
}

impl NoiseFloor {
    /// Seconds for the floor to creep up toward a louder reading (time constant).
    pub const CREEP: f32 = 8.0;
    /// The creep's time constant while a reading is held well above the floor, for its first [`NoiseFloor::HOLD`]
    /// seconds.
    pub const CREEP_HELD: f32 = 30.0;
    /// How long a reading held well above the floor creeps at [`NoiseFloor::CREEP_HELD`], seconds.
    pub const HOLD: f32 = 3.0;
    /// The seeding: the first this many seconds of readings only lower the floor.
    pub const SEED: f32 = 0.5;
    /// A step longer than this (a gap between readings) counts as this toward the seeding and the hold.
    const MAX_STEP: f32 = 0.25;

    /// The floor now.
    pub fn floor(&self) -> f32 {
        self.floor
    }

    /// One reading `value`, `dt` seconds after the last: the reading over the floor, rescaled so a full-scale
    /// reading stays full (`(value - floor) / max(0.05, 1 - floor)`, never under 0).
    pub fn read(&mut self, value: f32, dt: f32) -> f32 {
        let value = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let step = dt.min(NoiseFloor::MAX_STEP);
        let f = self.floor;
        let seeding = self.seen < NoiseFloor::SEED;
        self.seen = (self.seen + step).min(NoiseFloor::SEED);
        let well_above = value > f * 1.5 + 0.002;
        self.held = if well_above { self.held + step } else { 0.0 };
        self.floor = if value < f {
            value
        } else if seeding {
            f
        } else {
            let tau = if well_above && self.held < NoiseFloor::HOLD {
                NoiseFloor::CREEP_HELD
            } else {
                NoiseFloor::CREEP
            };
            f + (value - f) * (1.0 - (-dt / tau).exp())
        };
        (value - self.floor).max(0.0) / (1.0 - self.floor).max(0.05)
    }
}

/// What the driver carries from one step to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub level: f32,
    pub bands: [f32; BAND_COUNT],
    pub level_peak: f32,
    pub band_peak: f32,
    pub phase: f32,
    pub time: f32,
}

/// One frame of the glow, from the driver, for a painter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuraFrame {
    /// The knobs the frame was made with (the hills read them).
    pub config: Config,
    /// The followed level, 0..1.
    pub level: f32,
    /// The followed level of each band, 0..1.
    pub bands: [f32; BAND_COUNT],
    /// The rise, 0..1: how much of the glow shows. 0 is nothing to paint.
    pub glow: f32,
    /// The glow's height factor, `reach` at full rise.
    pub height: f32,
    /// The glow's width factor, `0.85 + spread` at full rise.
    pub width: f32,
    /// The hue drift this frame, degrees.
    pub hue: f32,
    /// How far the glow is lifted, points at the reference size.
    pub lift: f32,
    /// The lift as a share of `bend`, 0..1.
    pub bend: f32,
    /// Where the lobes are in their slide, 0..1 of a full wrap.
    pub flow: f32,
    /// Each lobe's centre, points at the reference size from the glow's middle.
    pub lobe_x: [f32; LOBES.len()],
    /// Each lobe's height factor this frame.
    pub lobe_amplitude: [f32; LOBES.len()],
}

/// One lobe of a frame, for a painter: its place and size (points at the reference size) and its height factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameLobe {
    pub x: f32,
    pub w: f32,
    pub h: f32,
    pub amplitude: f32,
    pub band: usize,
}

impl AuraFrame {
    /// Nothing to paint (borealis' `isBlank`).
    pub fn is_blank(&self) -> bool {
        self.glow <= 0.0
    }

    /// The seven lobes as this frame places them.
    pub fn lobes(&self) -> [FrameLobe; LOBES.len()] {
        std::array::from_fn(|i| FrameLobe {
            x: self.lobe_x[i],
            w: LOBES[i].w,
            h: LOBES[i].h,
            amplitude: self.lobe_amplitude[i],
            band: LOBES[i].band,
        })
    }

    /// borealis' hills over a box `width` by `height` px, `scale_x` and `scale_y` the painter's scales, each
    /// sampled at `samples` steps across the width: points `[x, y]`, x from the left edge and y the height above the
    /// bottom edge.
    pub fn curves(
        &self,
        width: f32,
        height: f32,
        scale_x: f32,
        scale_y: f32,
        samples: usize,
    ) -> Vec<Vec<[f32; 2]>> {
        let _ = scale_x;
        let c = &self.config;
        let ceiling = (height * c.curve_ceiling)
            .min((CEILING_HEIGHT * self.height + self.lift) * c.curve_position * scale_y);
        let base = (c.curve_offset + c.curve_base * self.bend) * scale_y;
        let steps = samples.max(1);
        let count = c.curve_count.floor().max(0.0) as usize;
        (0..count)
            .map(|k| {
                let b = curve_band(k, count).min(BAND_COUNT - 1);
                let apex = ceiling * (0.15 + 0.85 * self.bands[b]);
                let offset = curve_offset(k, count, c.curve_span);
                let wander = c.curve_wander * (TAU * self.flow + k as f32 * 1.7).sin();
                let center = width * (0.5 + offset + wander);
                let share = if c.curve_span > 0.0 {
                    (offset.abs() / c.curve_span).min(1.0)
                } else {
                    0.0
                };
                let half = (width
                    * (c.curve_width_centre + (c.curve_width_edge - c.curve_width_centre) * share))
                    .max(1.0);
                (0..=steps)
                    .map(|i| {
                        let x = width * i as f32 / steps as f32;
                        let t = ((x - center) / half).clamp(-1.0, 1.0);
                        [x, base + apex * bell(t, c.curve_shape, c.curve_spread, 0.0)]
                    })
                    .collect()
            })
            .collect()
    }
}

/// The half width of the ceiling the hills stand under, points at the reference size (borealis `CEILING_HALF_WIDTH`).
pub const CEILING_HALF_WIDTH: f32 = 170.0;
/// The height of that ceiling, points at the reference size.
pub const CEILING_HEIGHT: f32 = 64.0;

/// Of `count` hills, where the `index`th rests: the centre-most first, the rest alternating outward, the outermost at
/// `span`.
pub fn curve_offset(index: usize, count: usize, span: f32) -> f32 {
    if count < 2 {
        return 0.0;
    }
    let mut slots: Vec<f32> = (0..count)
        .map(|i| -span + 2.0 * span * i as f32 / (count - 1) as f32)
        .collect();
    slots.sort_by(|a, b| a.abs().total_cmp(&b.abs()).then(a.total_cmp(b)));
    slots[index.min(count - 1)]
}

/// The band the `index`th of `count` hills stands on, low to high across them.
pub fn curve_band(index: usize, count: usize) -> usize {
    if count < 2 {
        return 0;
    }
    ((index * (BAND_COUNT - 1)) as f32 / (count - 1) as f32).round() as usize
}

/// The driver: a loudness in, a frame out.
#[derive(Clone, Debug, PartialEq)]
pub struct Driver {
    /// The knobs; change them in place.
    pub config: Config,
    state: State,
}

impl Default for Driver {
    fn default() -> Driver {
        Driver::new(Config::default())
    }
}

impl Driver {
    pub fn new(config: Config) -> Driver {
        Driver {
            config,
            state: State::default(),
        }
    }

    /// The followed levels and the clocks, for a readout.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Back to silence: every level and clock at 0.
    pub fn reset(&mut self) {
        self.state = State::default();
    }

    /// Silence held and nothing breathing: the next silent step paints nothing, so a host asks for no frame.
    pub fn at_rest(&self) -> bool {
        self.state.level == 0.0
            && self.state.bands.iter().all(|b| *b == 0.0)
            && self.config.idle <= 0.0
    }

    /// One step of `dt` seconds on what the source read.
    pub fn step(&mut self, dt: f32, levels: Levels) -> AuraFrame {
        let c = self.config;
        let s = &mut self.state;
        s.time += dt;
        let raw_level = levels.loudness * BASE_GAIN * c.sensitivity;

        // The bands as read, or, without a reading, five shaped out of the loudness with a wobble each.
        let raw_bands: [f32; BAND_COUNT] = match levels.bands {
            Some(bands) => bands,
            None => {
                let raw = clamp01(raw_level);
                std::array::from_fn(|b| {
                    let b_f = b as f32;
                    let wobble = (s.time * (7.3 + 3.1 * b_f) + b_f * 1.9).sin();
                    raw * (0.55 + 0.45 * wobble) * (1.0 - 0.12 * b_f)
                })
            }
        };

        let mut target = shape(raw_level, c.threshold);
        let gate = c.threshold * 0.6;
        let mut targets: [f32; BAND_COUNT] =
            std::array::from_fn(|b| clamp01((raw_bands[b] - gate) / (1.0 - gate).max(0.001)));

        if c.auto_gain {
            let decay = (-dt / c.auto_gain_release.max(0.05)).exp();
            let floor = c.auto_gain_floor.clamp(0.01, 1.0);
            s.level_peak = target.max(s.level_peak * decay).max(floor);
            target = (target / s.level_peak).min(1.0);
            let loudest = targets.iter().copied().fold(0.0_f32, f32::max);
            s.band_peak = loudest.max(s.band_peak * decay).max(floor);
            for t in &mut targets {
                *t = (*t / s.band_peak).min(1.0);
            }
        }

        s.level = settle(follow(s.level, target, dt, c.attack, c.release), target);
        for (band, t) in s.bands.iter_mut().zip(targets) {
            *band = settle(follow(*band, t, dt, c.attack, c.release * 1.15), t);
        }

        let breathe = 0.5 + 0.5 * (TAU * s.time / c.breathe_duration).sin();
        let effective = s.level + (1.0 - s.level) * c.idle * breathe;
        let rise = clamp01(effective).powf(c.curve.max(0.1));

        let span = LOBE_SPAN * c.lobe_spacing;
        if c.flow != 0.0 {
            s.phase = wrap(s.phase + c.flow * rise * dt, span);
        }
        let mut lobe_x = [0.0; LOBES.len()];
        let mut lobe_amplitude = [0.0; LOBES.len()];
        for (i, lobe) in LOBES.iter().enumerate() {
            let x = wrap_x(lobe.x * c.lobe_spacing + s.phase, span);
            lobe_x[i] = x;
            let band = s.bands[lobe.band.min(BAND_COUNT - 1)];
            lobe_amplitude[i] = (0.6 + 0.7 * band) * edge_envelope(x, span);
        }

        let hue = if c.hue_range == 0.0 {
            0.0
        } else {
            -c.hue_range + 2.0 * c.hue_range * ping_pong(s.time / c.hue_duration)
        };
        let lift = (c.bend * rise).max(0.0);
        AuraFrame {
            config: c,
            level: s.level,
            bands: s.bands,
            glow: rise,
            height: c.reach * rise,
            width: 0.85 + c.spread * rise,
            hue,
            lift,
            bend: if c.bend > 0.0 {
                (lift / c.bend).min(1.0)
            } else {
                0.0
            },
            flow: s.phase / span.max(1.0),
            lobe_x,
            lobe_amplitude,
        }
    }
}

/// A level falling toward silence snaps to 0 under [`REST`] (the one change from borealis: exact rest).
fn settle(value: f32, target: f32) -> f32 {
    if target <= 0.0 && value < REST {
        0.0
    } else {
        value
    }
}

/// `value` clamped to 0..1.
pub fn clamp01(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

/// `value` folded into `0..span`, negative values included.
pub fn wrap(value: f32, span: f32) -> f32 {
    let m = value % span;
    if m < 0.0 {
        m + span
    } else {
        m
    }
}

/// `x` folded into `-span/2..span/2`.
pub fn wrap_x(x: f32, span: f32) -> f32 {
    wrap(x + span / 2.0, span) - span / 2.0
}

/// A lobe's height near the wrap: 1 in the middle of the span and 0 at either edge and beyond, so a lobe leaving
/// one side is gone before it comes back on the other.
pub fn edge_envelope(x: f32, span: f32) -> f32 {
    let t = x / (span / 2.0 + 4.0);
    (1.0 - t * t).max(0.0)
}

/// 0 at a whole phase, 1 at a half, and back: a cosine, not a triangle.
pub fn ping_pong(phase: f32) -> f32 {
    (1.0 - (TAU * phase).cos()) / 2.0
}

/// A noise gate then a soft saturation: nothing at or under `threshold`, and above it `1 - e^(-3t)` scaled to end
/// at 1.
pub fn shape(raw: f32, threshold: f32) -> f32 {
    if raw <= threshold {
        return 0.0;
    }
    let t = (raw - threshold) / (1.0 - threshold).max(0.001);
    clamp01((1.0 - (-3.0 * t).exp()) / (1.0 - (-3.0_f32).exp()))
}

/// A one-pole follower: fast up on `attack`, slow down on `release`, both seconds, over a step of `dt` seconds.
pub fn follow(previous: f32, target: f32, dt: f32, attack: f32, release: f32) -> f32 {
    let tau = if target > previous { attack } else { release };
    previous + (target - previous) * (1.0 - (-dt / tau.max(0.001)).exp())
}

/// A hill over `t` in -1..1: 1 at the centre and exactly 0 at both ends, its profile `p` (2 a Gaussian bell, higher
/// flatter on top), its width `sigma`, and `skew` leaning it to one side.
pub fn bell(t: f32, p: f32, sigma: f32, skew: f32) -> f32 {
    let side = if t < 0.0 { 1.0 - skew } else { 1.0 + skew };
    let s = (sigma * side).max(0.05);
    let v = (-(t.abs() / s).powf(p)).exp();
    let tail = (-(1.0 / s).powf(p)).exp();
    ((v - tail) / (1.0 - tail)).max(0.0)
}

/// A number in 0..1 from two integers, the same every time: no state.
pub fn hash(n: f32, k: f32) -> f32 {
    let x = (n * 127.1 + k * 311.7).sin() * 43_758.545;
    x - x.floor()
}

#[cfg(test)]
#[path = "voice_env_tests.rs"]
mod tests;
