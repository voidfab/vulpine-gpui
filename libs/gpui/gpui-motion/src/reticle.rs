//! Reticle: a lock-on mark that puts itself together round a target box. A reticle is a short list of pieces
//! ([`ReticlePiece`], seven at most): corner brackets that close in, a hexagon and a ring frame that turn against
//! each other and snap square, a tick arc that sweeps round, and a stem that reaches out to a label. Each piece has a
//! start offset (how far out it begins), a start turn and a place in the order (its delay), and rides one of the
//! library's springs from where it starts to its home, overshooting and settling; the last piece landing fires one
//! brief flash. Release plays the same schedule backwards, faster, so a reticle comes apart through the very poses it
//! assembled through.
//!
//! [`fit`] lays the reticle out round a target: every piece clears the target's box by a margin, the frames are scaled
//! out whenever their turn would bring an edge across the box, and the stem and its label take the first quadrant
//! that keeps them inside the bounds. [`fit_clear`] takes boxes to keep off as well (the page's own text): the label
//! goes where it covers none of them, else where it covers least, and holds its place until another is plainly
//! better. When a lock's readout must change place it draws back into the ring and out again on the other side, so it
//! never slides across the page. A [`LockOn`] follows a moving target on springs and asks for frames only while
//! a piece or the follow is moving: once the last piece settles on a still target, [`LockOn::needs_frame`] is false.
//!
//! Plain numbers, no toolkit and no colors: boxes are `[x, y, w, h]` in the host's units (y down), angles are
//! radians, times are seconds on the host's clock. [`PiecePose::outline`] gives each piece as polylines a host strokes
//! (1.5 px lines draw thin frames without shimmer as they turn). Our own design.

use std::f32::consts::{PI, TAU};

use crate::easing::smoothstep;
use crate::spring::{Spring, SpringConfig};

#[path = "reticle_fit.rs"]
mod laid;
pub use laid::{fit, fit_clear, ReticleFit};
use laid::{place, seated, squeeze_for, Seat};

/// The most pieces a reticle has: more reads as noise.
pub const MAX_PIECES: usize = 7;

/// How long the landing flash lasts, seconds (5/32: every schedule time is a whole number of 1/1024 s, so a host's
/// `start + secs` lands exactly on it).
pub const FLASH_SECS: f64 = 0.15625;

/// What a piece is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReticleShape {
    /// Four corner brackets round the target, closing in from `spread` px out.
    Brackets,
    /// A hexagon frame: the box round the brackets with a point at each end.
    Hexagon,
    /// A ring frame: the ellipse through the hexagon's corners (a circle round a square target).
    Ring,
    /// A run of short ticks on an arc outside the ring, swept on as it turns home.
    TickArc,
    /// A leader from the ring out to the label; its `reveal` draws the line, then types the label.
    Stem,
}

/// One piece: its shape, when it starts after the lock (its place in the order), how far out it starts (`spread`, px,
/// for the brackets), its start turn (radians, signed, for the frames and the arc) and its spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReticlePiece {
    pub shape: ReticleShape,
    pub delay: f64,
    pub spread: f32,
    pub turn: f32,
    pub spring: SpringConfig,
}

impl ReticlePiece {
    pub const fn new(shape: ReticleShape, delay: f64, spread: f32, turn: f32) -> ReticlePiece {
        ReticlePiece {
            shape,
            delay,
            spread,
            turn,
            spring: SNAP,
        }
    }

    /// The same piece on another spring.
    pub const fn with_spring(mut self, spring: SpringConfig) -> ReticlePiece {
        self.spring = spring;
        self
    }
}

/// The pieces' spring: ζ ≈ 0.55, a visible overshoot that lands in about 0.4 s, at rest within a five-hundredth of
/// the way (so the last step onto home is under a tenth of a pixel).
pub const SNAP: SpringConfig = SpringConfig {
    stiffness: 260.0,
    damping: 18.0,
    mass: 1.0,
    rest_delta: 0.002,
    rest_speed: 0.02,
};

/// The stem's spring: critically damped, so the label types at an even pace and never backs up.
pub const STEM: SpringConfig = SpringConfig {
    stiffness: 90.0,
    damping: 19.0,
    mass: 1.0,
    rest_delta: 0.002,
    rest_speed: 0.02,
};

/// The follow's spring for a moving target: quick, nearly no overshoot, at rest within a twentieth of a pixel.
pub const FOLLOW: SpringConfig = SpringConfig {
    stiffness: 320.0,
    damping: 34.0,
    mass: 1.0,
    rest_delta: 0.05,
    rest_speed: 0.5,
};

/// A reticle's pieces and its layout numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct ReticleSpec {
    pieces: Vec<ReticlePiece>,
    /// How far the brackets stand off the target, px.
    pub margin: f32,
    /// The stroke width a host draws at: the clearance counts half of it.
    pub line: f32,
    /// How many times faster release runs than assembly.
    pub release_speed: f64,
    /// The label's box size, `[w, h]`, as the host measures its text.
    pub label: [f32; 2],
}

impl ReticleSpec {
    /// A spec of `pieces`, or `None` past [`MAX_PIECES`] or with none.
    pub fn new(pieces: Vec<ReticlePiece>) -> Option<ReticleSpec> {
        if pieces.is_empty() || pieces.len() > MAX_PIECES {
            return None;
        }
        Some(ReticleSpec {
            pieces,
            margin: 6.0,
            line: 1.5,
            release_speed: 2.0,
            label: [96.0, 14.0],
        })
    }

    /// The lock-on of the pitch: brackets close in, the hexagon and the ring counter-turn and snap square, the arc
    /// sweeps round, the stem reaches out and its label types.
    pub fn lock_on() -> ReticleSpec {
        let pieces = vec![
            ReticlePiece::new(ReticleShape::Brackets, 0.0, 22.0, 0.0),
            ReticlePiece::new(ReticleShape::Hexagon, 0.06, 0.0, 0.9),
            ReticlePiece::new(ReticleShape::Ring, 0.10, 0.0, -1.1),
            ReticlePiece::new(ReticleShape::TickArc, 0.18, 0.0, -1.6),
            ReticlePiece::new(ReticleShape::Stem, 0.26, 0.0, 0.0).with_spring(STEM),
        ];
        ReticleSpec::new(pieces).expect("five pieces")
    }

    pub fn pieces(&self) -> &[ReticlePiece] {
        &self.pieces
    }

    /// The same spec with a label box of `w` by `h`.
    pub fn with_label(mut self, w: f32, h: f32) -> ReticleSpec {
        self.label = [w.max(0.0), h.max(0.0)];
        self
    }
}

/// The frames' start scale: they arrive a third larger and shrink onto home as they turn square.
const FRAME_SCALE0: f32 = 1.35;
/// The gap from the brackets to the hexagon, px, and from the ring to the tick arc.
const GAP: f32 = 6.0;
/// The tick arc: ticks, their length, the arc's span (radians) and its middle (the bottom left, y down).
const TICKS: usize = 13;
const TICK_LEN: f32 = 5.0;
const ARC_SPAN: f32 = 1.9;
const ARC_MID: f32 = 0.62 * PI;
/// Points round the ring.
const RING_STEPS: usize = 64;

/// One piece at one moment: where it is (its center), how far it is turned and scaled, how far out it stands
/// (`spread`, px), how much of it is drawn (`reveal`, 0 to 1) and how strongly (`opacity`, 0 to 1). At home a piece
/// is at the fit's center, turn 0, scale 1, spread 0, reveal 1, opacity 1, exactly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PiecePose {
    pub shape: ReticleShape,
    pub centre: [f32; 2],
    pub turn: f32,
    pub scale: f32,
    pub spread: f32,
    pub reveal: f32,
    pub opacity: f32,
}

impl PiecePose {
    /// The pose at home.
    pub fn home(shape: ReticleShape, fit: &ReticleFit) -> PiecePose {
        PiecePose {
            shape,
            centre: fit.centre,
            turn: 0.0,
            scale: 1.0,
            spread: 0.0,
            reveal: 1.0,
            opacity: 1.0,
        }
    }

    /// How many of a label's `chars` are typed: the stem draws its line over the first 40 % of its reveal, then
    /// types.
    pub fn typed(&self, chars: usize) -> usize {
        let t = ((self.reveal - 0.4) / 0.6).clamp(0.0, 1.0);
        if t >= 1.0 {
            chars
        } else {
            // a hair over, so a reveal on a character's boundary types it despite f32 rounding
            (t * chars as f32 + 1e-4).floor() as usize
        }
    }

    /// The piece as polylines in the host's units, appended to `out` (a closed one repeats its first point).
    pub fn outline(&self, fit: &ReticleFit, out: &mut Vec<Vec<[f32; 2]>>) {
        let [cx, cy] = self.centre;
        match self.shape {
            ReticleShape::Brackets => {
                let (bx, by) = (fit.brackets[0] + self.spread, fit.brackets[1] + self.spread);
                let arm = fit.arm;
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let corner = [cx + sx * bx, cy + sy * by];
                    out.push(vec![
                        [corner[0], corner[1] - sy * arm],
                        corner,
                        [corner[0] - sx * arm, corner[1]],
                    ]);
                }
            }
            ReticleShape::Hexagon => {
                let pts = hexagon_points(fit);
                let (s, c) = self.turn.sin_cos();
                let mut line: Vec<[f32; 2]> = pts
                    .iter()
                    .map(|p| {
                        let (x, y) = (p[0] * self.scale, p[1] * self.scale);
                        [cx + x * c - y * s, cy + x * s + y * c]
                    })
                    .collect();
                line.push(line[0]);
                out.push(line);
            }
            ReticleShape::Ring => {
                let (s, c) = self.turn.sin_cos();
                let [ra, rb] = [fit.ring[0] * self.scale, fit.ring[1] * self.scale];
                let mut line = Vec::with_capacity(RING_STEPS + 1);
                for i in 0..=RING_STEPS {
                    let phi = i as f32 / RING_STEPS as f32 * TAU;
                    let (x, y) = (ra * phi.cos(), rb * phi.sin());
                    line.push([cx + x * c - y * s, cy + x * s + y * c]);
                }
                out.push(line);
            }
            ReticleShape::TickArc => {
                let shown = (self.reveal.clamp(0.0, 1.0) * TICKS as f32).round() as usize;
                let [ra, rb] = [fit.ring[0] + GAP * 0.5, fit.ring[1] + GAP * 0.5];
                for i in 0..shown {
                    let phi = ARC_MID - ARC_SPAN * 0.5
                        + ARC_SPAN * i as f32 / (TICKS - 1) as f32
                        + self.turn;
                    let (pc, ps) = (phi.cos(), phi.sin());
                    let p = [cx + ra * pc, cy + rb * ps];
                    // the outward normal of the ellipse there, so a tick never leans in over the ring
                    let n = [pc / ra, ps / rb];
                    let len = (n[0] * n[0] + n[1] * n[1]).sqrt().max(f32::EPSILON);
                    let major = i % 4 == 0;
                    let l = if major { TICK_LEN } else { TICK_LEN * 0.55 };
                    out.push(vec![p, [p[0] + n[0] / len * l, p[1] + n[1] / len * l]]);
                }
            }
            ReticleShape::Stem => {
                let draw = (self.reveal / 0.4).clamp(0.0, 1.0);
                if draw <= 0.0 {
                    return;
                }
                let [s0, s1, s2] = fit.stem;
                let d = [
                    self.centre[0] - fit.centre[0],
                    self.centre[1] - fit.centre[1],
                ];
                let mv = |p: [f32; 2]| [p[0] + d[0], p[1] + d[1]];
                let l1 = dist(s0, s1);
                let l2 = dist(s1, s2);
                let along = draw * (l1 + l2);
                let mut line = vec![mv(s0)];
                if along <= l1 {
                    line.push(mv(lerp2(s0, s1, along / l1.max(f32::EPSILON))));
                } else {
                    line.push(mv(s1));
                    line.push(mv(lerp2(
                        s1,
                        s2,
                        ((along - l1) / l2.max(f32::EPSILON)).min(1.0),
                    )));
                }
                out.push(line);
            }
        }
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// The hexagon's six corners about its center, unturned.
fn hexagon_points(fit: &ReticleFit) -> [[f32; 2]; 6] {
    let [a, b] = fit.hexagon;
    let t = fit.tip;
    [
        [a + t, 0.0],
        [a, b],
        [-a, b],
        [-a - t, 0.0],
        [-a, -b],
        [a, -b],
    ]
}

/// How far out `q` (about the center, in the frame's own unturned axes) is against the frame's outline: under 1
/// inside, 1 on it. Both frames are convex and hold the center, so the scale that just holds `q` is this number.
fn gauge(shape: ReticleShape, fit: &ReticleFit, q: [f32; 2]) -> f32 {
    match shape {
        ReticleShape::Ring => ((q[0] / fit.ring[0]).powi(2) + (q[1] / fit.ring[1]).powi(2)).sqrt(),
        _ => {
            let pts = hexagon_points(fit);
            let mut g: f32 = 0.0;
            for i in 0..6 {
                let (p, r) = (pts[i], pts[(i + 1) % 6]);
                // the edge's outward normal (the corners run clockwise on a y-down screen)
                let n = [r[1] - p[1], p[0] - r[0]];
                let d = n[0] * p[0] + n[1] * p[1];
                if d.abs() > f32::EPSILON {
                    g = g.max((n[0] * q[0] + n[1] * q[1]) / d);
                }
            }
            g
        }
    }
}

/// The least scale at which a frame turned by `turn` still holds the target's box (grown by half the line and a
/// hair), so its edge never crosses the target while it turns.
fn holding_scale(shape: ReticleShape, fit: &ReticleFit, line: f32, turn: f32) -> f32 {
    let pad = line * 0.5 + 0.5;
    let (a, b) = (fit.target[2] * 0.5 + pad, fit.target[3] * 0.5 + pad);
    let (s, c) = (-turn).sin_cos();
    let mut need: f32 = 0.0;
    for (x, y) in [(a, b), (-a, b), (a, -b), (-a, -b)] {
        need = need.max(gauge(shape, fit, [x * c - y * s, x * s + y * c]));
    }
    need
}

/// `t` rounded up to a whole number of 1/1024 s (exact in binary, so sums and differences of schedule times are).
fn tick(t: f64) -> f64 {
    (t * 1024.0).ceil() / 1024.0
}

/// One piece's schedule: its spring from 0 to 1, when it starts, when it lands first and when it is at rest.
#[derive(Clone, Copy, Debug)]
struct Track {
    piece: ReticlePiece,
    spring: Spring,
    settles: f64,
    lands: f64,
    /// When it is within 2 % of home for good: a release starts here, so it never idles through the last tremor.
    quiet: f64,
}

impl Track {
    fn new(piece: ReticlePiece) -> Track {
        let spring = Spring::new(0.0, 1.0, 0.0, piece.spring, 0.0);
        // at rest for good from the first moment the spring's energy is under its floor (it only falls): bisect
        let (mut lo, mut hi) = (0.0, 0.5);
        while !spring.is_settled(hi) && hi < 60.0 {
            hi *= 2.0;
        }
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if spring.is_settled(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let settles = hi;
        let loose = Spring::new(0.0, 1.0, 0.0, piece.spring.with_rest(0.02, 0.2), 0.0);
        let mut quiet = 0.0;
        while !loose.is_settled(quiet) && quiet < settles {
            quiet += 0.002;
        }
        // the first reach of home, else the rest (a spring that never overshoots lands as it settles)
        let mut lands = settles;
        let mut t = 0.0;
        while t < settles {
            if spring.position(t) >= 1.0 {
                lands = t;
                break;
            }
            t += 0.002;
        }
        let delay = piece.delay.max(0.0);
        Track {
            piece,
            spring,
            settles: tick(delay + settles),
            lands: tick(delay + lands),
            quiet: tick(delay + quiet.min(settles)),
        }
    }

    /// The piece's progress at assembly time `t`: 0 before its delay, exactly 1 once at rest.
    fn progress(&self, t: f64) -> f32 {
        if t >= self.settles {
            return 1.0;
        }
        let local = t - self.piece.delay.max(0.0);
        if local <= 0.0 {
            return 0.0;
        }
        self.spring.position(local) as f32
    }
}

/// The poses of every piece at one moment, and the landing flash (0 to 1).
#[derive(Clone, Debug, PartialEq)]
pub struct ReticlePose {
    pub fit: ReticleFit,
    pub pieces: Vec<PiecePose>,
    pub flash: f32,
}

impl ReticlePose {
    /// Every piece's polylines, appended to `out`, with the piece's index beside each.
    pub fn outlines(&self, out: &mut Vec<(usize, Vec<[f32; 2]>)>) {
        let mut lines = Vec::new();
        for (i, p) in self.pieces.iter().enumerate() {
            lines.clear();
            p.outline(&self.fit, &mut lines);
            out.extend(lines.drain(..).map(|l| (i, l)));
        }
    }
}

/// How long the readout takes to draw back into the ring, and out again at its new place, seconds.
const RESEAT_OUT: f64 = 0.125;
const RESEAT_IN: f64 = 0.25;
/// The fastest a target carries the reticle with it, px a second: what goes faster has jumped, and is sprung after.
const RIDE_MAX: f32 = 900.0;
/// The longest a ride carries on from one sighting to the next, seconds.
const RIDE_GAP: f64 = 0.1;
/// The least a target slips from where its speed put it, px: less is the rounding of its box.
const SLIP_MIN: f64 = 1e-3;

/// The readout changing place: drawn back since `start`, `turned` once it is on its new side.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reseat {
    start: f64,
    turned: bool,
}

impl Reseat {
    /// How much of the readout is out: 1 to 0 as it draws back, then to 1 again.
    fn out(&self, now: f64) -> f32 {
        let t = now - self.start;
        if t < RESEAT_OUT {
            1.0 - smoothstep(0.0, 1.0, (t / RESEAT_OUT) as f32)
        } else {
            smoothstep(0.0, 1.0, ((t - RESEAT_OUT) / RESEAT_IN) as f32)
        }
    }
}

/// Where the reticle is in its life.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Idle,
    Assemble {
        start: f64,
    },
    /// Coming apart from assembly time `from`, since `start`.
    Release {
        from: f64,
        start: f64,
    },
}

/// A reticle on a target: lock, follow, release, and the poses at any time.
#[derive(Clone, Debug)]
pub struct LockOn {
    spec: ReticleSpec,
    tracks: Vec<Track>,
    /// When the assembly is over: every piece at rest and the flash spent.
    end: f64,
    /// When the last piece first lands (the flash).
    flash_at: f64,
    /// When every piece is within 2 % of home for good, and the flash is spent: a release from later starts here.
    quiet: f64,
    phase: Phase,
    bounds: [f32; 4],
    /// How far the reticle's box is off the target's: x, y, w, h each on a spring to nothing.
    follow: [Spring; 4],
    /// The box the follow heads for, and when it was last seen there.
    target: [f32; 4],
    seen: f64,
    /// The boxes the readout keeps off.
    avoid: Vec<[f32; 4]>,
    /// Where the readout stands, once laid out, and its move to another place.
    seat: Option<Seat>,
    reseat: Option<Reseat>,
    /// The next target, assembled as soon as the release in progress ends.
    pending: Option<[f32; 4]>,
}

impl LockOn {
    /// A reticle of `spec` inside `bounds` (`[x, y, w, h]`), not yet locked.
    pub fn new(spec: ReticleSpec, bounds: [f32; 4]) -> LockOn {
        let tracks: Vec<Track> = spec.pieces.iter().map(|p| Track::new(*p)).collect();
        let last = tracks
            .iter()
            .max_by(|a, b| a.piece.delay.total_cmp(&b.piece.delay))
            .expect("a spec has a piece");
        let flash_at = last.lands;
        let end = tracks
            .iter()
            .map(|t| t.settles)
            .fold(flash_at + FLASH_SECS, f64::max);
        let quiet = tracks
            .iter()
            .map(|t| t.quiet)
            .fold(flash_at + FLASH_SECS, f64::max)
            .min(end);
        LockOn {
            spec,
            tracks,
            end,
            flash_at,
            quiet,
            phase: Phase::Idle,
            bounds,
            follow: [Spring::new(0.0, 0.0, 0.0, FOLLOW, 0.0); 4],
            target: [0.0; 4],
            seen: 0.0,
            avoid: Vec::new(),
            seat: None,
            reseat: None,
            pending: None,
        }
    }

    pub fn spec(&self) -> &ReticleSpec {
        &self.spec
    }

    /// How long a full assembly takes, seconds (every piece at rest, the flash spent).
    pub fn assemble_secs(&self) -> f64 {
        self.end
    }

    /// When every piece is within 2 % of home for good (and the flash spent), seconds into the assembly: a release
    /// from any later moment starts from this pose, so it moves at once.
    pub fn quiet_secs(&self) -> f64 {
        self.quiet
    }

    /// How long a release from fully assembled takes, seconds.
    pub fn release_secs(&self) -> f64 {
        self.quiet / self.spec.release_speed.max(f64::EPSILON)
    }

    pub fn set_bounds(&mut self, bounds: [f32; 4]) {
        self.bounds = bounds;
    }

    /// The label's box size, `[w, h]`, as the host measures its text (the next pose lays the stem out for it).
    pub fn set_label(&mut self, w: f32, h: f32) {
        self.spec.label = [w.max(0.0), h.max(0.0)];
    }

    /// The boxes the readout keeps off, `[x, y, w, h]` each (see [`fit_clear`]): the next pose lays it out clear of
    /// them, drawing it back and out again if it has to change sides.
    pub fn set_avoid(&mut self, boxes: &[[f32; 4]]) {
        self.avoid.clear();
        self.avoid.extend_from_slice(boxes);
    }

    /// The target the reticle is on or heading for, if locked.
    pub fn target(&self, now: f64) -> Option<[f32; 4]> {
        let mut me = self.clone();
        me.advance(now);
        match me.phase {
            Phase::Assemble { .. } => Some(me.target),
            _ => None,
        }
    }

    /// Locks on `target` at `now`. Idle: assembles there. Already on another target: lets go and re-forms there once
    /// the release ends. On the same target: nothing (a second click holds the lock).
    pub fn lock(&mut self, target: [f32; 4], now: f64) {
        self.advance(now);
        match self.phase {
            Phase::Idle => self.start(target, now),
            Phase::Assemble { .. } if self.target == target => {}
            Phase::Assemble { .. } => {
                self.release(now);
                self.pending = Some(target);
                self.advance(now);
            }
            Phase::Release { .. } => self.pending = Some(target),
        }
    }

    /// Comes apart at `now`: assembly played backwards, `release_speed` times faster, from wherever it has got to (from
    /// the quiet point once past it, see [`LockOn::quiet_secs`]).
    pub fn release(&mut self, now: f64) {
        self.advance(now);
        self.pending = None;
        if let Phase::Assemble { start } = self.phase {
            let from = (now - start).clamp(0.0, self.quiet);
            self.phase = Phase::Release { from, start: now };
        }
    }

    /// The target moved (a lock on a tracked thing): the reticle follows it on a spring.
    pub fn follow(&mut self, target: [f32; 4], now: f64) {
        self.ride(target, [0.0; 2], now);
    }

    /// [`LockOn::follow`] for a target known to be moving at `velocity`, units a second. The target carries the reticle
    /// with it, round a sharp corner too, and only a move its speed does not explain (a jump, the first sighting) is
    /// sprung. Once the target stops the reticle rests on it exactly.
    pub fn ride(&mut self, target: [f32; 4], velocity: [f32; 2], now: f64) {
        self.advance(now);
        if matches!(self.phase, Phase::Idle) {
            return;
        }
        let speed = velocity[0].hypot(velocity[1]);
        let cut = if speed > RIDE_MAX {
            RIDE_MAX / speed
        } else {
            1.0
        };
        let dt = (now - self.seen).clamp(0.0, RIDE_GAP);
        let carried = velocity.map(|v| f64::from(v * cut) * dt);
        for (i, s) in self.follow.iter_mut().enumerate() {
            let step = f64::from(target[i]) - f64::from(self.target[i]);
            let slip = step - carried.get(i).copied().unwrap_or(0.0);
            // what rounding leaves of a steady ride is no move
            if slip.abs() > SLIP_MIN {
                *s = Spring::new(s.position(now) - slip, 0.0, s.velocity(now), FOLLOW, now);
            }
        }
        self.target = target;
        self.seen = now;
    }

    /// The target is at `target` at `now` and the reticle with it, exactly: for a host that already has the target's
    /// place every frame (a thing in a video, drawn on its own frame), where a spring would trail behind the picture.
    /// Asks for no frame of its own. While it lets one target go for another, the place is the other's.
    pub fn carry(&mut self, target: [f32; 4], now: f64) {
        self.advance(now);
        if matches!(self.phase, Phase::Idle) {
            return;
        }
        if self.pending.is_some() {
            self.pending = Some(target);
            return;
        }
        self.target = target;
        self.seen = now;
        self.follow = [Spring::new(0.0, 0.0, 0.0, FOLLOW, now); 4];
    }

    fn start(&mut self, target: [f32; 4], now: f64) {
        self.target = target;
        self.seen = now;
        self.follow = [Spring::new(0.0, 0.0, 0.0, FOLLOW, now); 4];
        self.phase = Phase::Assemble { start: now };
        self.seat = None;
        self.reseat = None;
    }

    /// Moves a finished release on: to idle, or to the pending target's assembly, which starts the moment the
    /// release ends (so the pose stays a pure function of time).
    fn advance(&mut self, now: f64) {
        if let Phase::Release { from, start } = self.phase {
            let ends = start + from / self.spec.release_speed.max(f64::EPSILON);
            if now >= ends {
                self.phase = Phase::Idle;
                if let Some(t) = self.pending.take() {
                    self.start(t, ends);
                }
            }
        }
    }

    /// The assembly time the pose at `now` shows, if anything shows.
    fn clock(&self, now: f64) -> Option<(f64, bool)> {
        match self.phase {
            Phase::Idle => None,
            Phase::Assemble { start } => Some(((now - start).max(0.0), true)),
            Phase::Release { from, start } => {
                let t = from - (now - start).max(0.0) * self.spec.release_speed;
                (t > 0.0).then_some((t, false))
            }
        }
    }

    /// The followed box at `now`, exactly the target once the follow is at rest.
    fn followed(&self, now: f64) -> [f32; 4] {
        let mut b = self.target;
        for (v, s) in b.iter_mut().zip(&self.follow) {
            if !s.is_settled(now) {
                *v += s.position(now) as f32;
            }
        }
        b
    }

    /// Every piece's pose at `now`, or `None` with nothing showing.
    pub fn pose(&mut self, now: f64) -> Option<ReticlePose> {
        self.advance(now);
        let (t, assembling) = self.clock(now)?;
        let target = self.followed(now);
        let fit = self.settle_seat(target, t, assembling, now);
        let mut pose = self.pose_at(t, fit);
        if let Some(r) = self.reseat {
            let out = r.out(now);
            for p in &mut pose.pieces {
                if p.shape == ReticleShape::Stem {
                    p.reveal *= out;
                }
            }
        }
        if !assembling {
            pose.flash = 0.0;
        }
        Some(pose)
    }

    /// The fit round `target` at `now` (assembly time `t`), the readout at its place: a new lock takes the best one, and
    /// one already drawn changes place only out of sight, between drawing back and coming out again.
    fn settle_seat(&mut self, target: [f32; 4], t: f64, assembling: bool, now: f64) -> ReticleFit {
        let pick = |held| {
            let f = place(target, self.bounds, &self.spec, &self.avoid, held);
            (f.side, f.reach)
        };
        let mut seat = self.seat.unwrap_or_else(|| pick(None));
        if let Some(r) = self.reseat.as_mut() {
            let since = now - r.start;
            if since >= RESEAT_OUT && !r.turned {
                seat = pick(Some(seat));
                r.turned = true;
            }
            if since >= RESEAT_OUT + RESEAT_IN {
                self.reseat = None;
            }
        }
        if assembling && self.reseat.is_none() {
            let next = pick(Some(seat));
            if next != seat {
                let unseen = self
                    .tracks
                    .iter()
                    .all(|tr| tr.piece.shape != ReticleShape::Stem || tr.progress(t) <= 0.0);
                if unseen {
                    seat = next;
                } else {
                    self.reseat = Some(Reseat {
                        start: now,
                        turned: false,
                    });
                }
            }
        }
        self.seat = Some(seat);
        let squeeze = squeeze_for(target, self.bounds, &self.spec);
        seated(target, self.bounds, &self.spec, &self.avoid, squeeze, seat).1
    }

    /// The poses at assembly time `t` round `fit` (release shows the same poses at mirrored times).
    pub fn pose_at(&self, t: f64, fit: ReticleFit) -> ReticlePose {
        let line = self.spec.line;
        let pieces = self
            .tracks
            .iter()
            .map(|tr| {
                let p = tr.progress(t);
                if p >= 1.0 && t >= tr.settles {
                    return PiecePose::home(tr.piece.shape, &fit);
                }
                let back = 1.0 - p;
                let opacity = smoothstep(0.0, 0.4, p);
                let mut pose = PiecePose {
                    shape: tr.piece.shape,
                    centre: fit.centre,
                    turn: tr.piece.turn * back,
                    scale: 1.0,
                    spread: 0.0,
                    reveal: p.clamp(0.0, 1.0),
                    opacity,
                };
                match tr.piece.shape {
                    // an overshoot carries the brackets in past home, never more than half the margin
                    ReticleShape::Brackets => {
                        pose.spread = (tr.piece.spread * back)
                            .max(-0.5 * (fit.brackets[0] - fit.target[2] * 0.5));
                    }
                    ReticleShape::Hexagon | ReticleShape::Ring => {
                        let lerp = 1.0 + (FRAME_SCALE0 - 1.0) * back;
                        pose.scale = lerp.max(holding_scale(tr.piece.shape, &fit, line, pose.turn));
                    }
                    ReticleShape::TickArc | ReticleShape::Stem => {}
                }
                pose
            })
            .collect();
        let flash = if t >= self.flash_at && t < self.flash_at + FLASH_SECS {
            let u = ((t - self.flash_at) / FLASH_SECS) as f32;
            1.0 - smoothstep(0.0, 1.0, u)
        } else {
            0.0
        };
        ReticlePose { fit, pieces, flash }
    }

    /// Whether anything moves at `now`: an assembly not yet at rest, a release not yet over, or the follow. False at
    /// rest, so a host asks for no frame.
    pub fn needs_frame(&self, now: f64) -> bool {
        let mut me = self.clone();
        me.advance(now);
        let following =
            !matches!(me.phase, Phase::Idle) && me.follow.iter().any(|s| !s.is_settled(now));
        match me.phase {
            Phase::Idle => false,
            Phase::Assemble { start } => now - start < me.end || following || me.reseat.is_some(),
            Phase::Release { .. } => true,
        }
    }

    /// Whether the reticle shows anything at `now`.
    pub fn showing(&self, now: f64) -> bool {
        let mut me = self.clone();
        me.advance(now);
        me.clock(now).is_some()
    }
}

#[cfg(test)]
#[path = "reticle_tests.rs"]
mod tests;
