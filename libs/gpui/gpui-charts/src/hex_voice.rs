//! A honeycomb that animates a voice, calm by construction.
//!
//! - **Breathing speed, never flashing.** The level goes through an attack/release envelope (120 ms / 800 ms by
//!   default), and every cell through a slew limiter on its relative luminance (the palette's [`tint::Law`]): up at
//!   most [`Tune::rise_per_s`], down at most [`Tune::fall_per_s`] a second (1.4 and 0.37). A WCAG 2.3.1 flash is a
//!   pair of opposing changes of at least 0.1 in relative luminance, so it takes at least `0.1 / rise + 0.1 / fall`
//!   seconds whatever drives it: [`Backdrop::flash_bound`] is the most flashes a second that allows (2.93). The unit
//!   test feeds the worst levels (square waves from 1 to 30 Hz, noise, phases, the mic and visemes switching) and
//!   counts flashes per cell and over the whole pane. A dim cell has little luminance to lose, so it fades fast.
//! - **Inner-out.** On start the honeycomb grows from the centre outward on a staggered sine ease (1.4 s), and on stop
//!   it recedes inward (1.0 s): the outer cells go first.
//! - **Energy to height.** Columns of the flat-topped grid, centred: a louder level lifts a column's lit cells higher
//!   up the y axis (the centre columns reach highest, a bell across the pane), so quiet speech stays low near the
//!   middle and a strong syllable reaches up. With three bands (low, mid, high) neighbouring columns take one each.
//!   Idle (listening, nothing heard) is a slow breath along the base.
//! - **Selective treatment.** Only the cells at a column's top glow; the rest of the honeycomb stays a faint texture.
//! - **Hexagons or LEDs.** [`Cells::Hex`] is the honeycomb; [`Cells::Dots`] the same motion on a board of round LEDs
//!   (dim when unlit, brighter up each column, the top one blooming), so the two speakers are one component.
//! - **Reduce Motion.** No growth, breath or columns: a level bar along the base, its step 1/8 of the row.
//! - **Trace** ([`trace`]): a third speaker on the same inputs, palettes and pacing: a beam that sweeps an LED board
//!   and writes the voice as a mirrored trace cooling like phosphor.
//!
//! Driven by [`VoiceInput`]: the phase and the two voice signals (the user's input level, the agent's output level),
//! the same signals an orb face reads, so it can sit behind an orb. Time is the caller's ([`Backdrop::step`]); at rest
//! (idle and receded) [`Backdrop::resting`] says no frame is needed, and [`Backdrop::cadence`] how often one is (the
//! settled idle breath at its own pace, [`pace`]).
//!
//! Library-shaped: levels in, cells out; no vulpine type.

use gpui::Rgba;

use crate::chart::fx;
use crate::chart::hex_cells::{HexChart, HexMark, HexPaint, Honeycomb};
use crate::chart::hex_motion::Ease;
use crate::chart::Chart;
use vulpine_gpui_components::hex as cells;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_looks::paint::PaintMode;
use vulpine_gpui_surface::hex::{reveal, Hex, Layout, Orientation};

pub mod flash;
pub mod form;
pub mod mouth;
pub mod pace;
pub mod tint;
pub mod trace;

pub use form::{Form, Rhythm};
pub use mouth::Viseme;
pub use pace::Refresh;
use tint::Law;

/// What the voice is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VoicePhase {
    /// Nothing open: the backdrop recedes and rests.
    #[default]
    Idle,
    /// The user may speak: the input level drives it.
    Listening,
    /// Waiting on a reply: a breath, no columns.
    Thinking,
    /// The agent speaks: the output level drives it (the input too, for a barge-in).
    Speaking,
}

// Whether the viewer asked for reduced motion (`Reduced`: a static level bar instead of the growth, the breath and the
// columns) is the kit's LED type; callers name it at its home, `vulpine_gpui_components::led::MotionPreference`.
use vulpine_gpui_components::led::MotionPreference;

/// Whether the user's mic is on (the orb face's `audio_enabled`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mic {
    #[default]
    On,
    /// Off: the input reads as silence; [`Form::States`] goes dark with the centre dim.
    Off,
}

/// Where the columns stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Anchor {
    /// On a base line low in the pane, rising up (an equalizer).
    #[default]
    Base,
    /// On the pane's middle, mirrored up and down (a waveform behind an orb).
    Middle,
}

/// One frame's voice: the phase and the two signals (0..1), optionally split into three bands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceInput {
    pub phase: VoicePhase,
    /// The user's speech level.
    pub input: f32,
    /// The agent's voice level.
    pub output: f32,
    /// The level as low, mid and high bands, when the caller has them.
    pub bands: Option<[f32; 3]>,
    pub motion: MotionPreference,
    pub mic: Mic,
    /// The lip-sync mouth while speaking, when the caller has one (the avatar's vowel weights or openness).
    pub viseme: Option<Viseme>,
}

impl VoiceInput {
    /// The level that drives the columns: the input while listening, the louder of the two while speaking.
    #[must_use]
    pub fn level(&self) -> f32 {
        let input = if self.mic == Mic::On { self.input } else { 0.0 };
        let v = match self.phase {
            VoicePhase::Listening => input,
            VoicePhase::Speaking => self.output.max(input),
            VoicePhase::Idle | VoicePhase::Thinking => 0.0,
        };
        unit(v)
    }

    /// The three bands' levels (the level in each when the caller has no bands).
    #[must_use]
    pub fn band_levels(&self) -> [f32; 3] {
        let level = self.level();
        match (self.bands, level > 0.0) {
            (Some(b), true) => b.map(unit),
            _ => [level; 3],
        }
    }

    /// Whether the backdrop shows (anything but idle).
    #[must_use]
    pub fn active(&self) -> bool {
        self.phase != VoicePhase::Idle
    }
}

/// An attack/release envelope: a one-pole follower that rises on `attack_s` and falls on `release_s`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Envelope {
    pub attack_s: f32,
    pub release_s: f32,
    value: f32,
}

impl Envelope {
    /// An envelope at 0 with these time constants (ms).
    #[must_use]
    pub fn new(attack_ms: f32, release_ms: f32) -> Envelope {
        Envelope {
            attack_s: attack_ms.max(1.0) / 1000.0,
            release_s: release_ms.max(1.0) / 1000.0,
            value: 0.0,
        }
    }

    /// Follows `target` for `dt` seconds; the new value.
    pub fn step(&mut self, target: f32, dt: f32) -> f32 {
        let target = unit(target);
        let tau = if target > self.value {
            self.attack_s
        } else {
            self.release_s
        };
        self.value += (target - self.value) * (1.0 - (-dt.max(0.0) / tau).exp());
        self.value
    }

    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }
}

/// What the backdrop's cells are (in the LED family).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cells {
    /// A flat-topped honeycomb (straight columns).
    #[default]
    Hex,
    /// A square board of round LEDs, each on whole device pixels; an unlit one stays a dim dot.
    Dots,
}

/// The backdrop's colours by intensity (0..1, evenly spaced stops, OKLab between) and the ground it sits on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntensityRamp {
    pub ground: Rgba,
    pub stops: [Rgba; 5],
}

const fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

impl IntensityRamp {
    /// The hex page's: near-black blue, slate, violet, the fox orange, a warm top (kept under 0.6 relative luminance).
    pub const DEFAULT: IntensityRamp = IntensityRamp {
        ground: rgb(0x05070d),
        stops: [
            rgb(0x05070d),
            rgb(0x1b2333),
            rgb(0x6a4cd8),
            rgb(0xff7a1a),
            rgb(0xffb070),
        ],
    };

    /// The colour at intensity `g`.
    #[must_use]
    pub fn at(&self, g: f32) -> Rgba {
        cells::ramp(&self.stops, g)
    }

    /// The steepest rise of relative luminance per unit of intensity along the ramp (sampled every 1/512).
    #[must_use]
    pub fn max_slope(&self) -> f32 {
        let n = 512;
        let y = |i: usize| flash::luminance(self.at(i as f32 / n as f32), self.ground);
        (0..n)
            .map(|i| (y(i + 1) - y(i)).abs() * n as f32)
            .fold(0.0, f32::max)
    }
}

/// The backdrop's tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    /// A cell's size, px (centre to corner).
    pub cell: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// The most a cell's relative luminance rises and falls in a second.
    pub rise_per_s: f32,
    pub fall_per_s: f32,
    /// The inner-out growth on start and the inward recede on stop, seconds.
    pub grow_s: f32,
    pub recede_s: f32,
    /// One breath, seconds.
    pub breath_s: f32,
    /// The tallest column at full level, as a share of the height above the base.
    pub reach: f32,
    /// The columns' bell across the pane: its width as a share of the pane's width.
    pub spread: f32,
    pub anchor: Anchor,
    /// The base line's place down the pane (0 top, 1 bottom), for [`Anchor::Base`].
    pub base: f32,
    /// Hexagons or LEDs (`cell` is then the LED pitch).
    pub cells: Cells,
    /// How the level lights the cells (rings, columns, arms or a behaviour per phase).
    pub form: Form,
}

impl Tune {
    pub const DEFAULT: Tune = Tune {
        cell: 16.0,
        attack_ms: 120.0,
        release_ms: 800.0,
        rise_per_s: 1.4,
        fall_per_s: 0.37,
        grow_s: 1.4,
        recede_s: 1.0,
        breath_s: 4.8,
        reach: 0.82,
        spread: 0.24,
        anchor: Anchor::Base,
        base: 0.8,
        cells: Cells::Hex,
        form: Form::Radial,
    };

    /// The dot-matrix speaker: the same motion on an 8 px board of 4.4 px LEDs (under the kit's LED size, so each is
    /// locked to the device pixels).
    pub const DOTS: Tune = Tune {
        cell: 8.0,
        cells: Cells::Dots,
        ..Tune::DEFAULT
    };

    /// The speaker as a face on a small square stage `side` points across (a voice assistant's face): its cells sized
    /// to the stage (16 hexagons or 22 LED pitches across, so about the showcase's density at 130 points), in the
    /// per-state form. A side that is not a finite size reads as 130.
    #[must_use]
    pub fn face(cells: Cells, side: f32) -> Tune {
        let side = if side.is_finite() && side > 0.0 {
            side
        } else {
            130.0
        };
        match cells {
            Cells::Hex => Tune {
                cell: (side / 16.0).clamp(4.0, 16.0),
                form: Form::States,
                ..Tune::DEFAULT
            },
            Cells::Dots => Tune {
                cell: (side / 22.0).clamp(3.0, 8.0),
                form: Form::States,
                ..Tune::DOTS
            },
        }
    }
}

/// An LED's radius on the dot-matrix board, as a share of the pitch.
pub const LED_SHARE: f32 = 0.275;

impl Default for Tune {
    fn default() -> Self {
        Tune::DEFAULT
    }
}

/// A cell's centre and its column (whole columns from the pane's left).
type Spot = ((f32, f32), i32);

/// Where a cell sits, measured once per size.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    /// Columns from the centre one.
    column: f32,
    /// Rows above the base (or from the middle, for [`Anchor::Middle`]); negative under the base.
    row: f32,
    /// Its distance from the pane's centre, 0..1 (the growth's order).
    reach: f32,
    /// A small fixed variation per column (0.85..1).
    jitter: f32,
    /// Rings out from the centre cell (hex distance; on the LED board, the distance in pitches).
    ring: f32,
    /// Its angle round the centre, 0..1 clockwise from twelve.
    angle: f32,
    /// The hex axis it lies on (0 straight up, then clockwise every 60 degrees), if any.
    arm: Option<u8>,
    /// Rows from the middle row, up or down (the mouth's).
    mid_row: f32,
}

/// The voice backdrop: its envelopes, its growth and every cell's intensity.
#[derive(Clone, Debug, PartialEq)]
pub struct Backdrop {
    pub tune: Tune,
    pub palette: IntensityRamp,
    size: (f32, f32),
    layout: Layout,
    hexes: Vec<Hex>,
    centers: Vec<(f32, f32)>,
    places: Vec<Place>,
    rows_tall: f32,
    columns_wide: f32,
    /// The rings the full level reaches.
    rings_wide: f32,
    /// The rows a fully open mouth reaches from the middle row, each way.
    rows_mid: f32,
    /// The palette's luminance law (the slew limits run on it) and each behaviour's palette ([`Rhythm::ALL`] order).
    law: Law,
    tints: [IntensityRamp; 6],
    /// The mouth now (the viseme's openness through a quick envelope).
    mouth: Viseme,
    mouth_env: Envelope,
    width_env: Envelope,
    intensity: Vec<f32>,
    bands: [Envelope; 3],
    presence: f32,
    /// Seconds stepped, in f64: an f32 clock stops gaining a 120 Hz step after about three days (its spacing passes
    /// twice the step), and the breath then stands still.
    clock: f64,
    active: bool,
    motion: MotionPreference,
    /// [`Form::States`]: the behaviour now, the one it leaves and the seconds since the change.
    mode: Rhythm,
    from_mode: Rhythm,
    since: f32,
    /// Whether the last step moved anything (a host asks for no frame when it did not).
    moved: bool,
    /// Whether the picture moves with the clock (a breath, the sweep), so it never rests; and whether the last step
    /// left every cell on its target and the growth still (only the clock moves it then).
    clocked: bool,
    settled: bool,
}

impl Backdrop {
    /// A backdrop at rest with `tune` and the default palette.
    #[must_use]
    pub fn new(tune: Tune) -> Backdrop {
        let env = Envelope::new(tune.attack_ms, tune.release_ms);
        Backdrop {
            tune,
            palette: IntensityRamp::DEFAULT,
            size: (0.0, 0.0),
            layout: Layout::new(Orientation::Flat, tune.cell, (0.0, 0.0)),
            hexes: Vec::new(),
            centers: Vec::new(),
            places: Vec::new(),
            rows_tall: 1.0,
            columns_wide: 1.0,
            rings_wide: 1.0,
            rows_mid: 1.0,
            law: Law::of(&IntensityRamp::DEFAULT),
            tints: Rhythm::ALL.map(|m| tint::for_mode(&IntensityRamp::DEFAULT, m)),
            mouth: Viseme::CLOSED,
            mouth_env: Envelope::new(60.0, 160.0),
            // The width morphs (a vowel change reshapes the mouth rather than jumping and leaving a ghost behind).
            width_env: Envelope::new(150.0, 150.0),
            intensity: Vec::new(),
            bands: [env; 3],
            presence: 0.0,
            clock: 0.0,
            active: false,
            motion: MotionPreference::Full,
            mode: Rhythm::Breath,
            from_mode: Rhythm::Breath,
            since: f32::INFINITY,
            moved: false,
            clocked: false,
            settled: true,
        }
    }

    /// The same backdrop in `palette`.
    #[must_use]
    pub fn palette(self, palette: IntensityRamp) -> Backdrop {
        Backdrop {
            law: Law::of(&palette),
            tints: Rhythm::ALL.map(|m| tint::for_mode(&palette, m)),
            palette,
            ..self
        }
    }

    /// The most WCAG flashes a second any cell can make, from the slew limits and the palette's slope (see the module
    /// docs): `1 / (0.1 / (rise * slope) + 0.1 / (fall * slope))`.
    #[must_use]
    pub fn flash_bound(&self) -> f32 {
        1.0 / (flash::STEP / self.tune.rise_per_s + flash::STEP / self.tune.fall_per_s)
    }

    fn resize(&mut self, size: (f32, f32)) {
        if size == self.size {
            return;
        }
        let (w, h) = size;
        let t = self.tune;
        let layout = Layout::new(Orientation::Flat, t.cell, (0.0, 0.0));
        // Each cell: its centre and its column (whole columns from the left).
        let (hexes, cells, pitch, centre): (Vec<Hex>, Vec<Spot>, (f32, f32), i32) = match t.cells {
            Cells::Hex => {
                let hexes = layout.covering((0.0, 0.0, w, h));
                let cells = hexes.iter().map(|&x| (layout.center(x), x.q)).collect();
                let centre = layout.cell_at(w / 2.0, h / 2.0).q;
                (hexes, cells, layout.pitch(), centre)
            }
            Cells::Dots => {
                let p = t.cell.max(2.0);
                let (cols, rows) = ((w / p).floor() as i32, (h / p).floor() as i32);
                let (x0, y0) = (
                    (w - cols as f32 * p + p) / 2.0,
                    (h - rows as f32 * p + p) / 2.0,
                );
                let cells = (0..rows)
                    .flat_map(|r| {
                        (0..cols).map(move |c| ((x0 + c as f32 * p, y0 + r as f32 * p), c))
                    })
                    .collect();
                (Vec::new(), cells, (p, p), cols / 2)
            }
        };
        let (pitch_x, pitch_y) = pitch;
        let (cx, cy) = (w / 2.0, h / 2.0);
        let anchor = if t.form == Form::Mirrored {
            Anchor::Middle
        } else {
            t.anchor
        };
        let mid = layout.cell_at(cx, cy);
        let (ox, oy) = match t.cells {
            Cells::Hex => layout.center(mid),
            Cells::Dots => (cx, cy),
        };
        // A ring's pitch: centre to centre of neighbouring cells.
        let ring_pitch = match t.cells {
            Cells::Hex => layout.pitch().1,
            Cells::Dots => pitch_x,
        };
        let base_y = match anchor {
            Anchor::Base => h * t.base,
            Anchor::Middle => cy,
        };
        let far = (cx * cx + cy * cy).sqrt().max(1.0);
        self.places = cells
            .iter()
            .enumerate()
            .map(|(i, &((x, y), column))| {
                let angle = ((x - ox).atan2(-(y - oy)) / std::f32::consts::TAU).rem_euclid(1.0);
                let (ring, arm) = match hexes.get(i) {
                    Some(hex) => {
                        let (dq, dr) = (hex.q - mid.q, hex.r - mid.r);
                        let on_axis = dq == 0 || dr == 0 || dq == -dr;
                        let ring = hex.distance(mid) as f32;
                        (ring, (on_axis && ring > 0.0).then(|| axis(angle)))
                    }
                    None => {
                        let ring = ((x - ox).powi(2) + (y - oy).powi(2)).sqrt() / ring_pitch;
                        let off =
                            (angle * 6.0 - (angle * 6.0).round()) * std::f32::consts::FRAC_PI_3;
                        let near = ring * off.sin().abs() <= 0.55;
                        (ring, (near && ring > 0.5).then(|| axis(angle)))
                    }
                };
                let row = match anchor {
                    Anchor::Base => (base_y - y) / pitch_y,
                    Anchor::Middle => (y - cy).abs() / pitch_y,
                };
                Place {
                    column: (column - centre) as f32,
                    row,
                    reach: (((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / far).min(1.0),
                    jitter: 0.85
                        + 0.15 * (reveal::hash(Hex::new(column, 0), 11) & 0xff) as f32 / 255.0,
                    ring,
                    angle,
                    arm,
                    mid_row: (y - cy).abs() / pitch_y,
                }
            })
            .collect();
        self.rows_tall = (t.reach * base_y / pitch_y).max(1.0);
        self.columns_wide = (t.spread * w / pitch_x).max(1.0);
        self.rings_wide = (t.reach * w.min(h) / 2.0 / ring_pitch).max(1.0);
        self.rows_mid = (t.reach * cy / pitch_y).max(1.0);
        self.intensity = vec![0.0; cells.len()];
        self.centers = cells.into_iter().map(|(at, _)| at).collect();
        self.hexes = hexes;
        self.layout = layout;
        self.size = size;
    }

    /// Advances `dt` seconds with `input` on a `size` pane (points): the envelopes, the growth and every cell.
    pub fn step(&mut self, input: &VoiceInput, dt: f32, size: (f32, f32)) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        self.resize(size);
        self.clock += f64::from(dt);
        let t = self.tune;
        // The per-state form is always there: idle breathes, the mic off keeps the centre dim.
        self.active = input.active() || t.form == Form::States;
        self.motion = input.motion;
        let mode = Rhythm::of(input);
        if mode != self.mode {
            self.from_mode = self.mode;
            self.mode = mode;
            self.since = 0.0;
        } else {
            self.since += dt;
        }
        for (env, level) in self.bands.iter_mut().zip(input.band_levels()) {
            env.step(level, dt);
        }
        let mouth = input
            .viseme
            .unwrap_or_else(|| Viseme::from_open(input.level()));
        self.mouth = Viseme {
            open: self.mouth_env.step(mouth.open, dt),
            width: self.width_env.step(mouth.width, dt),
        };
        let presence = self.presence;
        self.presence = match (self.motion, self.active) {
            (MotionPreference::Reduced, on) => f32::from(u8::from(on)),
            (MotionPreference::Full, true) => (self.presence + dt / t.grow_s.max(0.01)).min(1.0),
            (MotionPreference::Full, false) => (self.presence - dt / t.recede_s.max(0.01)).max(0.0),
        };
        // The slew runs on luminance: a cell's relative luminance moves at most `rise` up and `fall` down a second.
        let (rise, fall) = (t.rise_per_s * dt, t.fall_per_s * dt);
        let mut moved = self.presence != presence;
        let mut reached = true;
        for i in 0..self.places.len() {
            let target = self.target(i).clamp(0.0, 1.0);
            let g = self.intensity[i];
            let (now, want) = (self.law.y(g), self.law.y(target));
            let next = if (want - now).abs() <= f32::EPSILON {
                target
            } else {
                let y = now + (want - now).clamp(-fall, rise);
                if (y - want).abs() <= f32::EPSILON {
                    target
                } else {
                    self.law.g(y)
                }
            };
            moved |= (next - g).abs() > 1e-6;
            reached &= next == target;
            self.intensity[i] = next;
        }
        self.moved = moved;
        self.settled = reached && self.presence == presence;
        self.clocked = self.clock_driven();
    }

    /// The level now (the bands' envelopes, averaged).
    #[must_use]
    pub fn level(&self) -> f32 {
        self.bands.iter().map(Envelope::value).sum::<f32>() / 3.0
    }

    /// How far grown, 0 (receded) to 1.
    #[must_use]
    pub fn presence(&self) -> f32 {
        self.presence
    }

    /// Whether nothing moves: the last step changed no cell, the growth is still and nothing on the picture follows the
    /// clock (a host stops asking for frames; idle and receded, or settled on a still picture such as the mic-off
    /// centre). A breath or the sweep never rests, however little one step moved it: near the breath's peak a short
    /// step moves no cell by 1e-6, and the LED face stood still after a reshow.
    #[must_use]
    pub fn resting(&self) -> bool {
        !self.moved && !self.clocked
    }

    /// The per-state behaviour now ([`Form::States`]).
    #[must_use]
    pub fn mode(&self) -> Rhythm {
        self.mode
    }

    /// Every cell's intensity now, in the grid's order.
    #[must_use]
    pub fn intensities(&self) -> &[f32] {
        &self.intensity
    }

    /// Every cell's colour now (its intensity on the palette).
    #[must_use]
    pub fn colors(&self) -> Vec<Rgba> {
        let off = match self.tune.cells {
            Cells::Hex => self.palette.ground,
            Cells::Dots => with_alpha(self.palette.stops[1], 0.55),
        };
        self.intensity
            .iter()
            .map(|g| if *g > 0.02 { self.color_at(*g) } else { off })
            .collect()
    }

    /// The colour of intensity `g` now: the speaker's palette, or under [`Form::States`] the behaviour's own,
    /// crossfading from the one before over [`form::COLOR_MS`] (the same luminance, another hue).
    #[must_use]
    pub fn color_at(&self, g: f32) -> Rgba {
        if self.tune.form != Form::States {
            return self.palette.at(g);
        }
        let to = self.tints[self.mode.index()].at(g);
        let t = Ease::InOutSine.at(self.since * 1000.0 / form::COLOR_MS);
        if t >= 1.0 {
            return to;
        }
        cells::mix(self.tints[self.from_mode.index()].at(g), to, t)
    }

    /// The level a column of `place` reaches, in rows.
    fn height(&self, place: &Place) -> f32 {
        let band = place.column.rem_euclid(3.0) as usize;
        let level = self.bands[band.min(2)].value();
        let bell = (-(place.column / self.columns_wide).powi(2)).exp();
        self.rows_tall * level * bell * place.jitter
    }

    /// Cell `i`'s target intensity now, before the slew limit.
    fn target(&self, i: usize) -> f32 {
        let place = &self.places[i];
        if self.motion == MotionPreference::Reduced {
            return self.bar_target(place);
        }
        let grown = Ease::InOutSine.at(cells::stagger(place.reach, self.presence, 0.8));
        if grown <= 0.0 {
            return 0.0;
        }
        if !matches!(self.tune.form, Form::Columns | Form::Mirrored) {
            return grown * self.form_target(i);
        }
        let texture: f32 = 0.1;
        let bell = (-(place.column / (self.columns_wide * 1.6)).powi(2)).exp();
        let breath = if self.active && (0.0..1.2).contains(&place.row) {
            (form::BREATH_MID + form::BREATH_SWING * self.breath_phase()) * bell
        } else {
            0.0
        };
        let column = if place.row >= 0.0 {
            form::lit(self.height(place), place.row, self.rows_tall)
        } else {
            0.0
        };
        grown * texture.max(breath).max(column)
    }

    /// Reduce Motion's level bar: the base row's cells from the centre out to the level, in eighths.
    fn bar_target(&self, place: &Place) -> f32 {
        if !self.active || !(0.0..1.0).contains(&place.row) {
            return 0.0;
        }
        let half = self.columns_wide * 1.6;
        let lit = (self.level() * 8.0).round() / 8.0 * half;
        if place.column.abs() <= lit {
            0.56
        } else if place.column.abs() <= half {
            0.1
        } else {
            0.0
        }
    }

    /// Where every cell's centre is, in the grid's order (points from the pane's top-left).
    #[must_use]
    pub fn centers(&self) -> &[(f32, f32)] {
        &self.centers
    }

    /// The glow a cell of intensity `g` wears: only near the top of the range, so only a column's top cells glow, and
    /// it follows the limited intensity, so it moves no faster than the cell it sits on.
    #[must_use]
    pub fn glow(g: f32) -> f32 {
        ((g - 0.6) / 0.38).clamp(0.0, 1.0)
    }

    /// The backdrop now, paintable in any look (hex cells under the faintest step are left out; every LED is drawn).
    #[must_use]
    pub fn frame(&self) -> BackdropFrame {
        match self.tune.cells {
            Cells::Hex => {
                let marks = self
                    .hexes
                    .iter()
                    .zip(&self.intensity)
                    .filter(|(_, g)| **g > 0.02)
                    .map(|(hex, g)| HexMark {
                        hex: *hex,
                        scale: 1.0,
                        flat: self.color_at(*g),
                        level: *g,
                        ink: self.color_at(g.max(0.55)),
                        glow: Backdrop::glow(*g),
                    })
                    .collect();
                let mut comb = Honeycomb::new(self.layout, marks, self.palette.stops[1]);
                comb.gap = 0.88;
                BackdropFrame::Hex(comb)
            }
            Cells::Dots => {
                let leds = self
                    .centers
                    .iter()
                    .zip(self.colors())
                    .zip(&self.intensity)
                    .map(|((at, color), g)| SpeakerDot {
                        at: *at,
                        color,
                        glow: Backdrop::glow(*g),
                    })
                    .collect();
                BackdropFrame::Dots(Leds {
                    leds,
                    radius: self.tune.cell * LED_SHARE,
                })
            }
        }
    }
}

/// One LED of the dot-matrix speaker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeakerDot {
    pub at: (f32, f32),
    pub color: Rgba,
    pub glow: f32,
}

/// The dot-matrix speaker's board.
#[derive(Clone, Debug, PartialEq)]
pub struct Leds {
    pub leds: Vec<SpeakerDot>,
    pub radius: f32,
}

impl Leds {
    /// The board as shapes: a bloom under each glowing LED (the top of a column), every LED, and in the CRT look the
    /// raster over the box. The board is its own dot-matrix look, so the other looks draw it the same.
    #[must_use]
    pub fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let mut out = Vec::with_capacity(self.leds.len() + 16);
        for led in self.leds.iter().filter(|l| l.glow > 0.0) {
            out.push(Figure::Dot {
                x: led.at.0,
                y: led.at.1,
                r: self.radius * 2.1,
                color: with_alpha(led.color, 0.2 * led.glow),
            });
        }
        out.extend(self.leds.iter().map(|led| Figure::Dot {
            x: led.at.0,
            y: led.at.1,
            r: self.radius,
            color: led.color,
        }));
        if look == PaintMode::Crt {
            out.extend(fx::scanlines(
                0.0,
                0.0,
                w,
                h,
                vulpine_gpui_components::look::SCANLINE,
                0.32,
            ));
        }
        out
    }
}

/// One frame of the backdrop, paintable in any look.
#[derive(Clone, Debug, PartialEq)]
pub enum BackdropFrame {
    Hex(Honeycomb),
    Dots(Leds),
}

impl HexChart for BackdropFrame {
    fn hex_paint(&self, look: PaintMode, w: f32, h: f32) -> HexPaint {
        if !(w > 0.0 && h > 0.0) {
            return HexPaint::default();
        }
        match self {
            BackdropFrame::Hex(comb) => comb.paint(look, w, h),
            BackdropFrame::Dots(leds) => HexPaint {
                shapes: leds.shapes(look, w, h),
                ..HexPaint::default()
            },
        }
    }
}

impl Chart for BackdropFrame {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        self.hex_paint(look, w, h).into_shapes()
    }
}

/// The hex axis nearest `angle` (0..1 clockwise from twelve): 0 straight up, then every sixth of a turn.
fn axis(angle: f32) -> u8 {
    ((angle * 6.0).round() as u8) % 6
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "hex_voice_tests.rs"]
mod tests;
