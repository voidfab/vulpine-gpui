//! A point feed: a source that turns time into new 3D points, the way a spinning range sensor paints a scene, and the
//! aging buffer a host draws them from. Pure numbers: no GPU, no window, no file and no device; the host draws the
//! points (as three-rs points, quads, anything) and picks the palette.
//!
//! - [`PointSource`]: the one trait a host meets: time in, new points out, and whether more will come. A real sensor
//!   (a user-supplied hardpoint) would implement it the same way; this module ships only a synthetic one.
//! - [`SpinSweep`]: a model of a spinning sensor over any range function ([`RangeField`]): `beams` beams fanned in
//!   elevation, `steps` azimuth steps a turn, a small bounded range noise and a drop-out drawn from a seed, so the same
//!   seed at the same time gives the same points. The beam moves on a beat ([`BEAT_HZ`] a second): each beat covers
//!   the next slice of a turn's steps, every step exactly once a turn. Paused, it makes nothing and asks for nothing.
//!   With `interleave` above 1 the fan's elevations and the azimuth grid shift a little each turn, so a still scene
//!   fills in turn by turn instead of repeating one pattern.
//! - [`ScanCloud`]: the aging ring buffer: a fixed cap, the oldest points go first, and [`ScanCloud::alpha`] dims a point
//!   by its age on the sensor's clock (which stops when the sweep is paused, so the cloud holds).
//! - [`PointTint`] and [`level`]: a point's range or height as 0..1 within the host's bands; [`colour`] maps that through
//!   any ramp (a library colormap's `at`, a LUT row), so the palette stays the caller's.
//! - [`scene`]: the seeded test scene, made of numbers only: a ground with ridges, a few boxes and posts.

use std::f32::consts::TAU;

#[path = "point_feed_scene.rs"]
pub mod scene;

/// The beat the beam moves on, per second.
pub const BEAT_HZ: f64 = 30.0;

/// One return: where it landed (world units, y up), how far from the sensor, the sensor time of the beat that made
/// it, and which beam, azimuth step and turn it came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScanPoint {
    pub at: [f32; 3],
    pub range: f32,
    pub born: f64,
    pub beam: u16,
    pub step: u32,
    pub turn: u32,
}

/// A source of points on a clock.
pub trait PointSource {
    /// Moves the source to `now` (seconds on the host's clock), appends the points made since the last call to `out`
    /// and says how many.
    fn advance(&mut self, now: f64, out: &mut Vec<ScanPoint>) -> usize;
    /// Whether the source makes more points as time goes on (a host asks frames only while this holds).
    fn needs_frame(&self, now: f64) -> bool;
}

/// A range function: the distance along the unit direction `dir` from `origin` to the first surface, if one lies
/// within `max`.
pub trait RangeField {
    fn cast(&self, origin: [f32; 3], dir: [f32; 3], max: f32) -> Option<f32>;
}

impl<F: Fn([f32; 3], [f32; 3], f32) -> Option<f32>> RangeField for F {
    fn cast(&self, origin: [f32; 3], dir: [f32; 3], max: f32) -> Option<f32> {
        self(origin, dir, max)
    }
}

/// The sensor: where it sits and how it scans.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepSpec {
    /// The sensor's place, world units (y up).
    pub origin: [f32; 3],
    /// Beams in the vertical fan, and azimuth steps in one turn.
    pub beams: u16,
    pub steps: u32,
    /// One turn's length, seconds.
    pub turn_secs: f64,
    /// The lowest and highest beam's elevation, radians (negative looks down).
    pub elevation: (f32, f32),
    /// The farthest return, world units.
    pub max_range: f32,
    /// Range noise: each return lands within plus or minus this of the true range.
    pub noise: f32,
    /// The chance a return is lost, 0..1.
    pub dropout: f32,
    /// Turns before the fan's offsets repeat (1: every turn alike).
    pub interleave: u16,
    pub seed: u64,
}

impl Default for SweepSpec {
    fn default() -> SweepSpec {
        SweepSpec {
            origin: [0.0, 1.6, 0.0],
            beams: 24,
            steps: 720,
            turn_secs: 2.0,
            elevation: (-0.5, 0.1),
            max_range: 14.0,
            noise: 0.02,
            dropout: 0.04,
            interleave: 4,
            seed: 1,
        }
    }
}

impl SweepSpec {
    /// Beats in one turn (at least one).
    pub fn beats_per_turn(&self) -> u64 {
        (self.turn_secs * BEAT_HZ).round().max(1.0) as u64
    }

    /// The azimuth steps beat `k` of a turn covers: the turn's steps cut into equal slices, each step in exactly one.
    pub fn slice(&self, k: u64) -> std::ops::Range<u32> {
        let bpt = self.beats_per_turn();
        let k = k % bpt;
        let s = u64::from(self.steps);
        (k * s / bpt) as u32..((k + 1) * s / bpt) as u32
    }

    /// Beam `beam`'s elevation on turn `turn`, radians.
    pub fn elevation_of(&self, beam: u16, turn: u32) -> f32 {
        let (lo, hi) = self.elevation;
        let n = f32::from(self.beams.max(1));
        let il = u32::from(self.interleave.max(1));
        let phase = (turn % il) as f32 / il as f32;
        lo + (hi - lo) * (f32::from(beam) + phase) / n
    }

    /// Azimuth step `step`'s bearing on turn `turn`, radians from +z toward +x.
    pub fn azimuth_of(&self, step: u32, turn: u32) -> f32 {
        let shift = if self.interleave > 1 {
            // the golden ratio's fraction: each turn's grid falls between the last ones'
            (turn as f32 * 0.618_034).fract()
        } else {
            0.0
        };
        TAU * (step as f32 + shift) / self.steps.max(1) as f32
    }
}

/// A unit direction from elevation and azimuth (y up, azimuth from +z toward +x).
pub fn direction(elevation: f32, azimuth: f32) -> [f32; 3] {
    let c = elevation.cos();
    [c * azimuth.sin(), elevation.sin(), c * azimuth.cos()]
}

/// splitmix64: a stateless hash of (seed, beat column, beam), so a return's noise and drop-out are the same whenever
/// it is made.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// The spinning sensor over a range field (see the module).
#[derive(Clone, Debug)]
pub struct SpinSweep<R> {
    pub spec: SweepSpec,
    pub field: R,
    /// The host time the sensor's clock started, and the time it has spent paused.
    start: Option<f64>,
    paused_for: f64,
    /// When the current pause began, if paused.
    paused_at: Option<f64>,
    /// Beats made so far.
    beats: u64,
}

impl<R: RangeField> SpinSweep<R> {
    pub fn new(spec: SweepSpec, field: R) -> SpinSweep<R> {
        SpinSweep {
            spec,
            field,
            start: None,
            paused_for: 0.0,
            paused_at: None,
            beats: 0,
        }
    }

    /// Starts the sensor's clock at host time `now` (a second call does nothing).
    pub fn start(&mut self, now: f64) {
        if self.start.is_none() {
            self.start = Some(now);
        }
    }

    pub fn started(&self) -> bool {
        self.start.is_some()
    }

    /// Pauses or runs the sensor at host time `now`: paused, its clock stops, no beat comes and nothing is asked.
    pub fn set_running(&mut self, now: f64, on: bool) {
        match (on, self.paused_at) {
            (true, Some(at)) => {
                self.paused_for += (now - at).max(0.0);
                self.paused_at = None;
            }
            (false, None) => self.paused_at = Some(now),
            _ => {}
        }
    }

    pub fn running(&self) -> bool {
        self.start.is_some() && self.paused_at.is_none()
    }

    /// The sensor's clock at host time `now`: seconds run since the start, not counting pauses.
    pub fn clock(&self, now: f64) -> f64 {
        let Some(start) = self.start else { return 0.0 };
        let held = self.paused_at.map_or(now, |at| at.min(now));
        (held - start - self.paused_for).max(0.0)
    }

    /// Beats made so far.
    pub fn beats(&self) -> u64 {
        self.beats
    }

    /// The beam's bearing now (radians, the step the last beat reached).
    pub fn head(&self) -> f32 {
        let bpt = self.spec.beats_per_turn();
        let Some(last) = self.beats.checked_sub(1) else {
            return 0.0;
        };
        let turn = (last / bpt) as u32;
        let end = self.spec.slice(last).end;
        self.spec.azimuth_of(end, turn)
    }

    /// Beat `n`'s returns (a pure function of the spec, the field and `n`), appended to `out`.
    pub fn beat(&self, n: u64, out: &mut Vec<ScanPoint>) {
        let spec = &self.spec;
        let bpt = spec.beats_per_turn();
        let turn = (n / bpt) as u32;
        let born = n as f64 / BEAT_HZ;
        for step in spec.slice(n) {
            let az = spec.azimuth_of(step, turn);
            let column = u64::from(turn) * u64::from(spec.steps) + u64::from(step);
            for beam in 0..spec.beams {
                let h = mix(spec.seed ^ mix(column.wrapping_mul(0x1_0000) ^ u64::from(beam)));
                if unit(h) < spec.dropout {
                    continue;
                }
                let dir = direction(spec.elevation_of(beam, turn), az);
                let Some(r) = self.field.cast(spec.origin, dir, spec.max_range) else {
                    continue;
                };
                let r = (r + spec.noise * (2.0 * unit(mix(h)) - 1.0)).max(0.0);
                out.push(ScanPoint {
                    at: [
                        spec.origin[0] + dir[0] * r,
                        spec.origin[1] + dir[1] * r,
                        spec.origin[2] + dir[2] * r,
                    ],
                    range: r,
                    born,
                    beam,
                    step,
                    turn,
                });
            }
        }
    }
}

impl<R: RangeField> PointSource for SpinSweep<R> {
    /// Makes every beat due by `now` on the sensor's clock (at most one turn's worth: older beats would have aged
    /// out of any cloud a turn deep anyway, so a long stall skips them rather than stalling the host).
    fn advance(&mut self, now: f64, out: &mut Vec<ScanPoint>) -> usize {
        if !self.running() {
            return 0;
        }
        let due = (self.clock(now) * BEAT_HZ).floor() as u64 + 1;
        let first = self
            .beats
            .max(due.saturating_sub(self.spec.beats_per_turn()));
        let before = out.len();
        for n in first..due {
            self.beat(n, out);
        }
        self.beats = self.beats.max(due);
        out.len() - before
    }

    fn needs_frame(&self, _now: f64) -> bool {
        self.running()
    }
}

/// The aging ring buffer (see the module).
#[derive(Clone, Debug)]
pub struct ScanCloud {
    points: Vec<ScanPoint>,
    /// Where the next point goes once the buffer is full (the oldest point's slot).
    next: usize,
    cap: usize,
    /// Seconds (sensor clock) a point takes to fade out.
    pub fade: f64,
}

impl ScanCloud {
    pub fn new(cap: usize, fade: f64) -> ScanCloud {
        ScanCloud {
            points: Vec::with_capacity(cap.min(1 << 20)),
            next: 0,
            cap: cap.max(1),
            fade,
        }
    }

    pub fn cap(&self) -> usize {
        self.cap
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn clear(&mut self) {
        self.points.clear();
        self.next = 0;
    }

    /// Adds `p`; when full, it takes the oldest point's place.
    pub fn push(&mut self, p: ScanPoint) {
        if self.points.len() < self.cap {
            self.points.push(p);
        } else {
            self.points[self.next] = p;
            self.next = (self.next + 1) % self.cap;
        }
    }

    pub fn extend(&mut self, ps: impl IntoIterator<Item = ScanPoint>) {
        for p in ps {
            self.push(p);
        }
    }

    /// The points, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &ScanPoint> {
        let (newer, older) = self.points.split_at(self.next.min(self.points.len()));
        older.iter().chain(newer.iter())
    }

    /// A point's light at sensor time `clock`: 1 when just made, falling to 0 over [`ScanCloud::fade`] seconds.
    pub fn alpha(&self, p: &ScanPoint, clock: f64) -> f32 {
        if self.fade <= 0.0 {
            return 1.0;
        }
        (1.0 - (clock - p.born).max(0.0) / self.fade).clamp(0.0, 1.0) as f32
    }
}

/// What a point's color says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointTint {
    /// Its distance from the sensor.
    #[default]
    Range,
    /// Its height.
    Height,
}

impl PointTint {
    pub fn word(self) -> &'static str {
        match self {
            PointTint::Range => "range",
            PointTint::Height => "height",
        }
    }

    pub fn other(self) -> PointTint {
        match self {
            PointTint::Range => PointTint::Height,
            PointTint::Height => PointTint::Range,
        }
    }
}

/// The spans a point's range and height are read against: (near, far) and (low, high), world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bands {
    pub range: (f32, f32),
    pub height: (f32, f32),
}

/// `p`'s range or height as 0..1 within `bands` (clamped).
pub fn level(p: &ScanPoint, tint: PointTint, bands: &Bands) -> f32 {
    let (v, (a, b)) = match tint {
        PointTint::Range => (p.range, bands.range),
        PointTint::Height => (p.at[1], bands.height),
    };
    if (b - a).abs() < f32::EPSILON {
        return 0.0;
    }
    ((v - a) / (b - a)).clamp(0.0, 1.0)
}

/// `p`'s color: its [`level`] through `ramp` (a colormap's `at`, a LUT row's sampler).
pub fn colour(
    p: &ScanPoint,
    tint: PointTint,
    bands: &Bands,
    ramp: impl Fn(f32) -> [f32; 3],
) -> [f32; 3] {
    ramp(level(p, tint, bands))
}

#[cfg(test)]
#[path = "point_feed_tests.rs"]
mod tests;
