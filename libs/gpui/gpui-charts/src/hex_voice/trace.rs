//! The LED speaker that writes the voice the way a scope's beam writes a signal. A beam sweeps left to right across a
//! dot-matrix board and, column by column, writes the level it hears as a trace mirrored about the middle row (a line
//! at the level, a Bayer-dithered body inside it). What it wrote stays lit behind it and cools like phosphor through
//! the palette's own ramp (the fox orange cools to violet, then slate, then the dark board), so the last couple of
//! seconds of the conversation read across the face. Each column keeps the hue of the state that wrote it (the
//! per-state palettes of [`super::tint`]): your words in the listening cyan, the thinking squiggle in magenta and the
//! reply in the speaker's orange, side by side in one trail.
//!
//! - **Idle**: the beam drifts across at the breath's pace ([`TraceTune::idle_sweep_s`]), writing a dim flat line and,
//!   once a sweep, a small resting pulse at the middle column; paced at the [`BREATH_FPS_MIN`] (15 frames a second).
//! - **Listening**: the input level at the voice's pace; paced at [`QUIET_FPS`] while nothing is heard.
//! - **Speaking**: the output level, or the lip-sync mouth's openness when the caller has one; every frame.
//! - **Thinking**: no level: the beam writes a slow sine whose phase drifts from sweep to sweep; paced at
//!   [`QUIET_FPS`].
//! - **The mic off**: the beam stops where it is and the trail cools quickly to the dark board; then nothing moves and
//!   no frame is asked ([`Refresh::Rest`]). The host's mic-off shutter covers it.
//! - **Settling**: when a voice stops the beam keeps writing (a flat line now) and eases down to the idle pace
//!   ([`TraceTune::accel`]), so the last words cool behind it and the face exhales into its resting line.
//! - **Reduce Motion**: no beam and no cooling. Each state is one still trace (a flat line, a voice-shaped bell, the
//!   thinking sine, the dark board), landed at once; it does not follow the level, so it asks no frame until the state
//!   changes.
//!
//! Calm by construction: a column is written only while the beam is on it, and there its LEDs only rise (the column
//! holds the loudest stroke it was given); once the beam leaves they only cool. So an LED makes at most one rise and
//! one fall a sweep whatever the level does, and after the mic comes back the beam writes nothing until it enters its
//! next column. The property test feeds `hex_voice`'s worst cases (square waves to 30 Hz, noise, phases and the mic
//! flipping at 4 Hz, visemes).
//!
//! Library-shaped: levels in, LEDs out ([`BackdropFrame::Dots`], painted by the kit's `hex_chart`); no vulpine type.

use super::form::Rhythm;
use super::pace::{Refresh, BREATH_FPS_MIN};
use super::{
    tint, Backdrop, BackdropFrame, Envelope, IntensityRamp, Leds, MotionPreference, SpeakerDot,
    VoiceInput,
};
use super::{Viseme, LED_SHARE};
use vulpine_gpui_components::look::with_alpha;

/// The paced frames a second of a quiet beam (thinking, or listening while nothing is heard): the beam steps about six
/// columns a second, so 30 frames show each column's arrival within a frame and the trail's cooling smoothly.
pub const QUIET_FPS: f32 = 30.0;
/// Under this level a listening beam is quiet.
pub const QUIET_LEVEL: f32 = 0.02;
/// The LEDs down a side of the face's square board: odd, so the trace has a middle row.
pub const FACE_ROWS: usize = 19;
/// An LED cooler than this is dark (an 8-bit code value's worth of intensity).
const DARK: f32 = 1.0 / 255.0;
/// The share of a stroke's peak its dithered body is drawn at.
const BODY: f32 = 0.45;

/// The tracer's tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceTune {
    /// The LED pitch, points.
    pub pitch: f32,
    /// One sweep across the board, seconds: while a voice is written, while thinking, and idle.
    pub voice_sweep_s: f32,
    pub think_sweep_s: f32,
    pub idle_sweep_s: f32,
    /// How fast the beam changes pace, sweeps a second per second (the exhale when a voice stops).
    pub accel: f32,
    /// The phosphor's cooling time constant, seconds; and with the mic off (the trail clears before the shutter rests).
    pub persistence_s: f32,
    pub muted_persistence_s: f32,
    /// The level's envelope, ms (quick: the trace shows syllables, not a breath).
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl TraceTune {
    pub const DEFAULT: TraceTune = TraceTune {
        pitch: 8.0,
        voice_sweep_s: 2.4,
        think_sweep_s: 3.2,
        idle_sweep_s: 4.8,
        accel: 0.25,
        persistence_s: 2.0,
        muted_persistence_s: 0.25,
        attack_ms: 30.0,
        release_ms: 160.0,
    };

    /// The tracer as a face on a square stage `side` points across: [`FACE_ROWS`] LEDs a side. A side that is not a
    /// finite size reads as 130.
    #[must_use]
    pub fn face(side: f32) -> TraceTune {
        let side = if side.is_finite() && side > 0.0 {
            side
        } else {
            130.0
        };
        TraceTune {
            pitch: (side / FACE_ROWS as f32).clamp(3.0, 16.0),
            ..TraceTune::DEFAULT
        }
    }
}

impl Default for TraceTune {
    fn default() -> Self {
        TraceTune::DEFAULT
    }
}

/// What the beam writes down one column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    /// The level (0..1) mirrored about the middle row: the line at the level, a dithered body inside it.
    Mirror { level: f32, peak: f32 },
    /// A single line `offset` (-1..1) of the half-height above the middle row, a dithered halo beside it.
    Line { offset: f32, peak: f32 },
    /// Nothing (the mic off).
    Blank,
}

impl Stroke {
    /// The intensity this stroke writes at row `r` (0 at the top) of a column `rows` tall, its Bayer `threshold`.
    #[must_use]
    pub fn at(self, r: usize, rows: usize, threshold: f32) -> f32 {
        let half = rows.saturating_sub(1) / 2;
        let d = r.abs_diff(half);
        match self {
            Stroke::Blank => 0.0,
            Stroke::Mirror { level, peak } => {
                let level = unit(level);
                let k = ((level * half as f32).round() as usize).min(half);
                if d == k {
                    // A silent column is the resting line at two thirds of the peak; a voiced one's edge is brighter.
                    peak * (0.65 + 0.35 * (level * 3.0).min(1.0))
                } else if d == 0 {
                    // The spine: the middle row stays lit through a voiced column.
                    peak * BODY
                } else if d < k {
                    let density = 0.12 + 0.6 * d as f32 / k as f32;
                    if density > threshold {
                        peak * BODY
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            }
            Stroke::Line { offset, peak } => {
                let off = offset.clamp(-1.0, 1.0);
                let row = half as f32 - (off * half as f32 * 0.5).round();
                let gap = (r as f32 - row).abs();
                if gap < 0.5 {
                    peak
                } else if gap < 1.5 && threshold < 0.5 {
                    peak * BODY
                } else {
                    0.0
                }
            }
        }
    }
}

/// The trace speaker: its board, every LED's light and the hue each column was written in, the beam and its pace.
#[derive(Clone, Debug, PartialEq)]
pub struct Tracer {
    pub tune: TraceTune,
    pub palette: IntensityRamp,
    tints: [IntensityRamp; 6],
    size: (f32, f32),
    cols: usize,
    rows: usize,
    centers: Vec<(f32, f32)>,
    /// Every LED's light (0..1), row by row.
    lit: Vec<f32>,
    /// The behaviour each column was last written in (its hue).
    hue: Vec<Rhythm>,
    /// The beam, in columns from the left (0..cols).
    head: f64,
    /// Whether the beam writes its column (false until it enters one after a start or the mic coming back).
    armed: bool,
    /// The stroke the beam's column holds, and the light it has written down that column.
    stroke: Stroke,
    dwell: Vec<f32>,
    /// The beam's pace now, sweeps a second.
    pace: f32,
    level: Envelope,
    clock: f64,
    mode: Rhythm,
    motion: MotionPreference,
    moved: bool,
}

impl Tracer {
    /// A tracer at rest with `tune` and the speakers' default palette.
    #[must_use]
    pub fn new(tune: TraceTune) -> Tracer {
        Tracer {
            tune,
            palette: IntensityRamp::DEFAULT,
            tints: Rhythm::ALL.map(|m| tint::for_mode(&IntensityRamp::DEFAULT, m)),
            size: (0.0, 0.0),
            cols: 0,
            rows: 0,
            centers: Vec::new(),
            lit: Vec::new(),
            hue: Vec::new(),
            head: 0.0,
            armed: false,
            stroke: Stroke::Blank,
            dwell: Vec::new(),
            pace: 0.0,
            level: Envelope::new(tune.attack_ms, tune.release_ms),
            clock: 0.0,
            mode: Rhythm::Breath,
            motion: MotionPreference::Full,
            moved: false,
        }
    }

    fn resize(&mut self, size: (f32, f32)) {
        if size == self.size {
            return;
        }
        let (w, h) = size;
        let p = self.tune.pitch.max(2.0);
        let count = |side: f32| {
            if side.is_finite() && side > 0.0 {
                (side / p + 1e-3).floor() as usize
            } else {
                0
            }
        };
        let cols = count(w);
        // An odd row count, so the trace has a middle row.
        let rows = count(h);
        let rows = if rows.is_multiple_of(2) {
            rows.saturating_sub(1)
        } else {
            rows
        };
        let (x0, y0) = (
            (w - cols as f32 * p + p) / 2.0,
            (h - rows as f32 * p + p) / 2.0,
        );
        self.centers = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (x0 + c as f32 * p, y0 + r as f32 * p)))
            .collect();
        self.cols = cols;
        self.rows = rows;
        self.lit = vec![0.0; cols * rows];
        self.hue = vec![self.mode; cols];
        self.dwell = vec![0.0; rows];
        self.head = 0.0;
        self.armed = false;
        self.size = size;
    }

    /// The board's columns and rows (after a step has sized it).
    #[must_use]
    pub fn grid(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// Every LED's light now, row by row.
    #[must_use]
    pub fn lights(&self) -> &[f32] {
        &self.lit
    }

    /// The column the beam is on.
    #[must_use]
    pub fn beam(&self) -> usize {
        if self.cols == 0 {
            0
        } else {
            (self.head.floor() as usize).min(self.cols - 1)
        }
    }

    /// The behaviour column `c` was last written in.
    #[must_use]
    pub fn hue_of(&self, c: usize) -> Option<Rhythm> {
        self.hue.get(c).copied()
    }

    /// The behaviour now.
    #[must_use]
    pub fn mode(&self) -> Rhythm {
        self.mode
    }

    /// The beam's pace now, sweeps a second.
    #[must_use]
    pub fn pace(&self) -> f32 {
        self.pace
    }

    /// The pace the behaviour asks for, sweeps a second.
    #[must_use]
    pub fn target_pace(&self) -> f32 {
        let t = self.tune;
        let sweep = match self.mode {
            Rhythm::Inward | Rhythm::Outward | Rhythm::Mouth => t.voice_sweep_s,
            Rhythm::Sweep => t.think_sweep_s,
            Rhythm::Breath => t.idle_sweep_s,
            Rhythm::Muted => return 0.0,
        };
        1.0 / sweep.max(0.1)
    }

    /// The brightest a behaviour writes: the reply brightest (its edge blooms), the thinking and idle lines dim.
    #[must_use]
    pub fn peak(mode: Rhythm) -> f32 {
        match mode {
            Rhythm::Outward | Rhythm::Mouth => 0.92,
            Rhythm::Inward => 0.8,
            Rhythm::Sweep => 0.62,
            Rhythm::Breath => 0.7,
            Rhythm::Muted => 0.0,
        }
    }

    /// The level a behaviour writes: the mouth's openness while it speaks with a lip-sync, the input level while
    /// listening, the louder of the two while speaking, nothing else.
    fn voice(input: &VoiceInput, mode: Rhythm) -> f32 {
        match (mode, input.viseme) {
            (Rhythm::Mouth, Some(Viseme { open, .. })) => unit(open),
            _ => input.level(),
        }
    }

    /// The stroke the beam starts on column `c` with the level `level` now.
    fn stroke_for(&self, c: usize, level: f32) -> Stroke {
        let peak = Tracer::peak(self.mode);
        let half = (self.rows.saturating_sub(1) / 2).max(1) as f32;
        match self.mode {
            Rhythm::Muted => Stroke::Blank,
            Rhythm::Breath => {
                // Once a sweep a small resting pulse at the middle column: two rows, then one.
                let mid = self.cols / 2;
                let rows = match c {
                    _ if c == mid => 2.0,
                    _ if c == mid + 1 => 1.0,
                    _ => 0.0,
                };
                Stroke::Mirror {
                    level: rows / half,
                    peak,
                }
            }
            Rhythm::Sweep => Stroke::Line {
                offset: self.thinking_offset(c),
                peak,
            },
            Rhythm::Inward | Rhythm::Outward | Rhythm::Mouth => Stroke::Mirror { level, peak },
        }
    }

    /// The thinking sine at column `c` now: a turn and a half across the board, its phase drifting with the clock.
    fn thinking_offset(&self, c: usize) -> f32 {
        let x = c as f64 / self.cols.max(1) as f64 * 1.5 + self.clock / 7.0;
        (x * std::f64::consts::TAU).sin() as f32
    }

    /// The Bayer 4x4 threshold of LED (`c`, `r`), in (0, 1).
    fn threshold(c: usize, r: usize) -> f32 {
        (vulpine_gpui_looks::dither::bayer(2, c as u32, r as u32) as f32 + 0.5) / 16.0
    }

    /// Advances `dt` seconds with `input` on a `size` board (points).
    pub fn step(&mut self, input: &VoiceInput, dt: f32, size: (f32, f32)) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        self.resize(size);
        self.clock += f64::from(dt);
        let mode = Rhythm::of(input);
        self.mode = mode;
        self.motion = input.motion;
        let level = self.level.step(Tracer::voice(input, mode), dt);
        if self.cols == 0 || self.rows == 0 {
            self.moved = false;
            return;
        }
        if self.motion == MotionPreference::Reduced {
            self.land();
            return;
        }
        self.sweep(level, dt);
    }

    /// Reduce Motion: the behaviour's still trace, at once (a voice is a fixed bell, not the level).
    fn land(&mut self) {
        let before = std::mem::take(&mut self.lit);
        let (cols, rows) = (self.cols, self.rows);
        let peak = Tracer::peak(self.mode);
        let mut lit = vec![0.0; cols * rows];
        for c in 0..cols {
            let stroke = match self.mode {
                Rhythm::Muted => Stroke::Blank,
                Rhythm::Breath => Stroke::Mirror { level: 0.0, peak },
                Rhythm::Sweep => Stroke::Line {
                    offset: (c as f32 / cols as f32 * 1.5 * std::f32::consts::TAU).sin(),
                    peak,
                },
                Rhythm::Inward | Rhythm::Outward | Rhythm::Mouth => {
                    let x = (c as f32 - (cols as f32 - 1.0) / 2.0) / (cols as f32 * 0.28);
                    Stroke::Mirror {
                        level: 0.6 * (-x * x).exp(),
                        peak,
                    }
                }
            };
            for r in 0..rows {
                lit[r * cols + c] = stroke.at(r, rows, Tracer::threshold(c, r));
            }
        }
        self.moved = lit != before;
        self.lit = lit;
        self.hue.fill(self.mode);
        self.pace = 0.0;
        self.armed = false;
    }

    /// The beam: ease its pace, cool the trail, move across the columns it passes and write the one it is on.
    fn sweep(&mut self, level: f32, dt: f32) {
        let (cols, rows) = (self.cols, self.rows);
        let muted = self.mode == Rhythm::Muted;
        if muted {
            // The beam stops where it is; its column cools with the rest, and nothing is written until the beam
            // enters its next column after the mic comes back (so a flipping mic cannot make a column flash).
            self.pace = 0.0;
            self.armed = false;
        } else {
            let step = self.tune.accel.max(0.01) * dt;
            self.pace += (self.target_pace() - self.pace).clamp(-step, step);
        }
        let tau = if muted {
            self.tune.muted_persistence_s
        } else {
            self.tune.persistence_s
        };
        let keep = (-dt / tau.max(0.01)).exp();
        let beam = self.beam();
        for (i, v) in self.lit.iter_mut().enumerate() {
            let held = if self.armed && i % cols == beam {
                self.dwell[i / cols]
            } else {
                0.0
            };
            let cooled = *v * keep;
            *v = if cooled < DARK { 0.0 } else { cooled }.max(held);
        }
        let from = self.head.floor() as i64;
        self.head += f64::from(self.pace) * cols as f64 * f64::from(dt);
        let entered = (self.head.floor() as i64 - from).clamp(0, cols as i64) as usize;
        self.head = self.head.rem_euclid(cols as f64);
        for k in 1..=entered {
            let c = (from as usize + k) % cols;
            self.stroke = self.stroke_for(c, level);
            self.dwell.fill(0.0);
            self.hue[c] = self.mode;
            self.armed = true;
            self.write(c, rows);
        }
        // A column is written in the behaviour the beam entered it in: a change of state on it starts on the next
        // column (within a column's dwell), so the column the state changed on keeps one hue.
        let c = self.beam();
        if self.armed && !muted && self.hue[c] == self.mode {
            let now = self.stroke_for(c, level);
            // The column holds the loudest stroke it was given (the light only rises while the beam is on it).
            if let (Stroke::Mirror { level: a, peak }, Stroke::Mirror { level: b, .. }) =
                (self.stroke, now)
            {
                self.stroke = Stroke::Mirror {
                    level: a.max(b),
                    peak,
                };
            }
            self.write(c, rows);
        }
        self.moved = self.pace > 0.0 || self.lit.iter().any(|v| *v > 0.0);
    }

    /// Writes the held stroke down column `c`: each LED keeps the brighter of its light and the stroke's.
    fn write(&mut self, c: usize, rows: usize) {
        for r in 0..rows {
            let w = self.stroke.at(r, rows, Tracer::threshold(c, r));
            self.dwell[r] = self.dwell[r].max(w);
            let i = r * self.cols + c;
            self.lit[i] = self.lit[i].max(self.dwell[r]);
        }
    }

    /// Whether nothing moves (no frame is needed until the input changes).
    #[must_use]
    pub fn resting(&self) -> bool {
        !self.moved
    }

    /// How often the tracer wants its next frame, after the last [`Tracer::step`]: none at rest or under Reduce Motion;
    /// every frame while the beam changes pace, writes a voice or the trail cools under the mic-off shutter; the idle
    /// beam at the breath's pace ([`BREATH_FPS_MIN`]); the thinking beam and a listening one that hears nothing at
    /// [`QUIET_FPS`].
    #[must_use]
    pub fn cadence(&self) -> Refresh {
        if self.motion == MotionPreference::Reduced || !self.moved {
            return Refresh::Rest;
        }
        if (self.pace - self.target_pace()).abs() > f32::EPSILON {
            return Refresh::EveryFrame;
        }
        let paced = |fps: f32| Refresh::Every { seconds: 1.0 / fps };
        match self.mode {
            Rhythm::Breath => paced(BREATH_FPS_MIN),
            Rhythm::Sweep => paced(QUIET_FPS),
            Rhythm::Inward if self.level.value() < QUIET_LEVEL => paced(QUIET_FPS),
            Rhythm::Inward | Rhythm::Outward | Rhythm::Mouth | Rhythm::Muted => Refresh::EveryFrame,
        }
    }

    /// LED `i`'s colour now: its light on the palette of the behaviour that wrote its column, or the dim unlit dot.
    fn color(&self, i: usize) -> gpui::Rgba {
        let g = self.lit[i];
        if g <= 0.02 {
            return with_alpha(self.palette.stops[1], 0.55);
        }
        let mode = self.hue[i % self.cols.max(1)];
        self.tints[mode.index()].at(g)
    }

    /// The board now, paintable in any look: every LED, the beam's lit LEDs blooming, the trail's brightest too.
    #[must_use]
    pub fn frame(&self) -> BackdropFrame {
        let beam = self.beam();
        let armed = self.armed && self.motion == MotionPreference::Full;
        let leds = self
            .centers
            .iter()
            .enumerate()
            .map(|(i, at)| {
                let g = self.lit[i];
                let glow = if armed && i % self.cols == beam && g > 0.1 {
                    1.0
                } else {
                    Backdrop::glow(g)
                };
                SpeakerDot {
                    at: *at,
                    color: self.color(i),
                    glow,
                }
            })
            .collect();
        BackdropFrame::Dots(Leds {
            leds,
            radius: self.tune.pitch * LED_SHARE,
        })
    }
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "trace_tests.rs"]
mod tests;
