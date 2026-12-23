//! Swarm: a fixed set of dots that stands in one shape and flows into another. No dot is ever lost: every shape holds
//! a place for each of them.
//!
//! - [`SwarmShape`]: a shape as a list of places (a grid, a ring, a ball in perspective, the lit cells of a dot font,
//!   the edge of a picture).
//! - [`pair`]: which dot goes to which place. A dot already standing on one of the new shape's places stays; the rest
//!   are matched in the order that keeps their paths short, so neighbors travel together and few paths cross.
//! - [`DotSwarm`]: the dots on one clock. [`DotSwarm::form`] sends them into a shape from a point: the library's
//!   [`wavefront`](crate::wavefront) ring (as [`arm`](crate::arm) times it) leaves the point, and each dot sets off as
//!   the ring reaches it, on its own critically damped [`Spring`], with a small divergence-free drift on the way.
//!   A press mid-flight hands every dot's place and speed over, so nothing jumps. Once every dot has landed they stand
//!   exactly on their places and [`DotSwarm::needs_frame`] is false.
//!
//! A pure function of its seed, its presses and their times: the frame rate does not change a path. Numbers only, no
//! color and no toolkit; an original design.

use crate::arm::Arm;
use crate::wavefront::Rect;
use crate::{Spring, SpringConfig};

#[path = "swarm_shape.rs"]
mod shape;
pub use shape::{SwarmShape, SwarmTarget, SWARM_CAP};

/// How a swarm moves. Lengths are the shapes' own units, times seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwarmSpec {
    /// Each dot's spring, as a period (it is critically damped).
    pub response: f64,
    /// The front's mean speed from the press, units a second.
    pub sweep: f64,
    /// How far a dot drifts off its path on the way.
    pub drift: f32,
    /// The most a dot waits after the front has reached it.
    pub stagger: f64,
    /// No travel: a press puts every dot on its new place at once.
    pub still: bool,
}

impl SwarmSpec {
    pub const DEFAULT: SwarmSpec = SwarmSpec {
        response: 0.8,
        sweep: 900.0,
        drift: 7.0,
        stagger: 0.07,
        still: false,
    };
}

/// A dot as it shows: where, how near (its target's `shade`, carried across on the same spring), and how quick (0 at
/// rest, toward 1 in full flight), so a host can light the ones on their way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwarmDot {
    pub x: f32,
    pub y: f32,
    pub shade: f32,
    pub quick: f32,
}

impl SwarmDot {
    fn at(t: &SwarmTarget) -> SwarmDot {
        SwarmDot {
            x: t.x,
            y: t.y,
            shade: t.shade,
            quick: 0.0,
        }
    }
}

/// The speed at which a dot is half as quick as one can be, units a second.
const HALF_QUICK: f32 = 160.0;
/// The way at which a dot rides half the drift, units: a short hop hardly stirs.
const HALF_WAY: f64 = 60.0;
/// The drift's own spring, seconds, and how long a dot rides it, as a share of the flight's response.
const STIR: f64 = 0.35;
const RIDE: f64 = 0.35;
/// The front's arrival is read once at this many clocks and looked up a dot.
const READS: usize = 96;

/// When a dot at rest came to rest, on any host's clock.
const LONG_AGO: f64 = -1.0e9;

/// One dot's flight.
#[derive(Clone, Debug)]
struct Rider {
    x: Spring,
    y: Spring,
    shade: Spring,
    /// How much of the drift it rides: a spring of its own, so no change of course puts a kink in the path.
    stir: Spring,
    /// When the drift lets it go.
    calm: Option<f64>,
    /// Where it stands or is going.
    aim: SwarmTarget,
    /// Where it goes once the front reaches it, and when.
    next: Option<(f64, SwarmTarget)>,
    landed: bool,
}

impl Rider {
    fn on(at: SwarmTarget, config: SpringConfig) -> Rider {
        let still = |v: f32, config| Spring::new(f64::from(v), f64::from(v), 0.0, config, LONG_AGO);
        Rider {
            x: still(at.x, config),
            y: still(at.y, config),
            shade: still(at.shade, config.with_rest(0.004, 0.04)),
            stir: still(
                0.0,
                SpringConfig::from_response(STIR, 1.0).with_rest(0.004, 0.04),
            ),
            calm: None,
            aim: at,
            next: None,
            landed: true,
        }
    }

    /// Lets the drift go if its time has come by `now`: at that time, not the frame's.
    fn let_go(&mut self, now: f64) {
        if let Some(at) = self.calm.filter(|at| *at <= now) {
            self.stir.retarget(0.0, at);
            self.calm = None;
        }
    }

    fn head_for(&mut self, aim: SwarmTarget, at: f64, response: f64) {
        self.let_go(at);
        let (x, y) = (self.x.position(at), self.y.position(at));
        let way = (f64::from(aim.x) - x).hypot(f64::from(aim.y) - y);
        self.stir.retarget(way / (way + HALF_WAY), at);
        self.calm = Some(at + RIDE * response);
        self.x.retarget(f64::from(aim.x), at);
        self.y.retarget(f64::from(aim.y), at);
        self.shade.retarget(f64::from(aim.shade), at);
        self.aim = aim;
        self.next = None;
        self.landed = false;
    }
}

/// The dots, their flights and where they show now.
#[derive(Clone, Debug)]
pub struct DotSwarm {
    spec: SwarmSpec,
    config: SpringConfig,
    /// The drift's three waves: a direction, a phase and a rate each.
    waves: [[f32; 4]; 3],
    seed: u32,
    riders: Vec<Rider>,
    dots: Vec<SwarmDot>,
    aloft: usize,
    now: f64,
}

impl DotSwarm {
    /// At rest in `shape`.
    pub fn new(shape: &SwarmShape, seed: u32, spec: SwarmSpec) -> DotSwarm {
        let config = SpringConfig::from_response(spec.response, 1.0).with_rest(0.05, 0.5);
        let mut n = seed;
        let mut next = || {
            n = n.wrapping_add(1);
            hash(n)
        };
        // three waves about 70 to 130 units long
        let waves = std::array::from_fn(|_| {
            let (a, k) = (
                next() * std::f32::consts::TAU,
                std::f32::consts::TAU / (70.0 + 60.0 * next()),
            );
            [
                a.cos() * k,
                a.sin() * k,
                next() * std::f32::consts::TAU,
                1.0 + next(),
            ]
        });
        DotSwarm {
            spec,
            config,
            waves,
            seed,
            riders: shape
                .targets()
                .iter()
                .map(|t| Rider::on(*t, config))
                .collect(),
            dots: shape.targets().iter().map(SwarmDot::at).collect(),
            aloft: 0,
            now: f64::MIN,
        }
    }

    pub fn len(&self) -> usize {
        self.riders.len()
    }

    /// Never: a shape holds at least one place.
    pub fn is_empty(&self) -> bool {
        self.riders.is_empty()
    }

    /// The dots as [`DotSwarm::step`] last left them, always in the same order.
    pub fn dots(&self) -> &[SwarmDot] {
        &self.dots
    }

    /// How many dots are in flight or waiting for the front.
    pub fn aloft(&self) -> usize {
        self.aloft
    }

    /// Whether any dot still has a way to go. False once they all stand on their places.
    pub fn needs_frame(&self) -> bool {
        self.aloft > 0
    }

    /// Every dot on `shape`'s places at once, at rest. False (and nothing moves) when the shape holds another number of
    /// dots.
    pub fn place(&mut self, shape: &SwarmShape) -> bool {
        if shape.len() != self.len() {
            return false;
        }
        for ((r, d), t) in self
            .riders
            .iter_mut()
            .zip(&mut self.dots)
            .zip(shape.targets())
        {
            *r = Rider::on(*t, self.config);
            *d = SwarmDot::at(t);
        }
        self.aloft = 0;
        true
    }

    /// Sends the dots into `shape` at `now`, the front leaving `from`. False (and nothing changes) when the shape holds
    /// another number of dots.
    pub fn form(&mut self, shape: &SwarmShape, from: (f32, f32), now: f64) -> bool {
        if shape.len() != self.len() {
            return false;
        }
        if self.spec.still {
            return self.place(shape);
        }
        self.step(now);
        let now = self.now;
        let aims: Vec<SwarmTarget> = self.riders.iter().map(|r| r.aim).collect();
        let at: Vec<(f32, f32)> = self.dots.iter().map(|d| (d.x, d.y)).collect();
        let to = pair(&at, &aims, shape.targets());
        let front = Arrivals::new(from, &self.dots, self.spec.sweep);
        for (i, r) in self.riders.iter_mut().enumerate() {
            let t = shape.targets()[to[i] as usize];
            if t == r.aim {
                r.next = None;
                continue;
            }
            let d = &self.dots[i];
            let wait = front.at((d.x - from.0).hypot(d.y - from.1))
                + self.spec.stagger * f64::from(hash(self.seed ^ (i as u32).rotate_left(16)));
            r.next = Some((now + wait, t));
        }
        self.aloft = self
            .riders
            .iter()
            .filter(|r| !r.landed || r.next.is_some())
            .count();
        true
    }

    /// Moves every dot to `now` (a clock that never runs back) and says whether any still has a way to go.
    pub fn step(&mut self, now: f64) -> bool {
        if now.is_finite() {
            self.now = self.now.max(now);
        }
        if self.aloft == 0 {
            return false;
        }
        let now = self.now;
        let mut aloft = 0;
        for (r, d) in self.riders.iter_mut().zip(&mut self.dots) {
            if let Some((at, t)) = r.next {
                // at the front's own time, not the frame's, so the path is the same at any frame rate
                if now >= at {
                    r.head_for(t, at, self.spec.response);
                }
            }
            r.let_go(now);
            if !r.landed {
                r.landed = r.calm.is_none()
                    && r.x.is_settled(now)
                    && r.y.is_settled(now)
                    && r.shade.is_settled(now)
                    && r.stir.is_settled(now);
                if r.landed {
                    *r = Rider {
                        next: r.next,
                        ..Rider::on(r.aim, self.config)
                    };
                    *d = SwarmDot::at(&r.aim);
                } else {
                    let (x, y) = (r.x.position(now) as f32, r.y.position(now) as f32);
                    let speed = (r.x.velocity(now) as f32).hypot(r.y.velocity(now) as f32);
                    let share = speed * speed / (speed * speed + HALF_QUICK * HALF_QUICK);
                    let (dx, dy) = curl(&self.waves, x, y, now);
                    let k = self.spec.drift * r.stir.position(now) as f32;
                    *d = SwarmDot {
                        x: x + dx * k,
                        y: y + dy * k,
                        shade: (r.shade.position(now) as f32).clamp(0.0, 1.0),
                        quick: share,
                    };
                }
            }
            aloft += usize::from(!r.landed || r.next.is_some());
        }
        self.aloft = aloft;
        aloft > 0
    }
}

/// When the front reaches a distance: [`Arm`]'s ring from a point, read once and looked up.
struct Arrivals {
    secs: f64,
    radii: Vec<f64>,
}

impl Arrivals {
    fn new(from: (f32, f32), dots: &[SwarmDot], speed: f64) -> Arrivals {
        let reach = dots
            .iter()
            .map(|d| (d.x - from.0).hypot(d.y - from.1))
            .fold(1.0, f32::max);
        // a pane whose farthest corner is the farthest dot
        let source = Rect::new(0.0, 0.0, 0.0, 0.0);
        let arm = Arm::new(source, (f64::from(reach), 0.0), speed, &[]);
        let secs = arm.style().travel;
        Arrivals {
            secs,
            radii: (0..READS)
                .map(|i| arm.front_radius(secs * i as f64 / (READS - 1) as f64))
                .collect(),
        }
    }

    fn at(&self, d: f32) -> f64 {
        let d = f64::from(d);
        let i = self.radii.partition_point(|r| *r < d);
        if i == 0 {
            return 0.0;
        }
        let step = self.secs / (READS - 1) as f64;
        let Some(r1) = self.radii.get(i) else {
            return self.secs;
        };
        let r0 = self.radii[i - 1];
        step * ((i - 1) as f64 + (d - r0) / (r1 - r0).max(1e-9))
    }
}

/// The drift at a place and time: three waves, each pushing across its own way, so it stirs and never gathers.
fn curl(waves: &[[f32; 4]; 3], x: f32, y: f32, now: f64) -> (f32, f32) {
    let t = (now % 1_000.0) as f32;
    let mut out = (0.0, 0.0);
    for [kx, ky, phase, rate] in waves {
        let c = (kx * x + ky * y + phase + rate * t).cos() / kx.hypot(*ky);
        out.0 += ky * c;
        out.1 -= kx * c;
    }
    (out.0 * 0.5, out.1 * 0.5)
}

/// A seeded number in 0..1.
fn hash(n: u32) -> f32 {
    let mut v = n.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    v = (v ^ (v >> 15)).wrapping_mul(0x85EB_CA6B);
    v = (v ^ (v >> 13)).wrapping_mul(0xC2B2_AE35);
    ((v ^ (v >> 16)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Which of `to`'s places each dot goes to: `at` where the dots are, `aims` the places they stand on or head for. As
/// many of each; every place is taken once.
///
/// A dot whose aim is one of the new places keeps it. The rest are put in order and matched place by place, in three
/// orders (columns, rows, round the middle), and the one with the shortest paths is taken.
pub fn pair(at: &[(f32, f32)], aims: &[SwarmTarget], to: &[SwarmTarget]) -> Vec<u32> {
    let n = at.len().min(aims.len()).min(to.len());
    let key = |t: &SwarmTarget| (t.x.to_bits(), t.y.to_bits(), t.shade.to_bits());
    let mut known: Vec<u32> = (0..n as u32).collect();
    known.sort_by_key(|i| (key(&to[*i as usize]), *i));
    const NONE: u32 = u32::MAX;
    let mut out = vec![NONE; n];
    let mut taken = vec![false; n];
    for i in 0..n {
        let k = key(&aims[i]);
        let first = known.partition_point(|j| key(&to[*j as usize]) < k);
        let same = known[first..]
            .iter()
            .take_while(|j| key(&to[**j as usize]) == k)
            .find(|j| !taken[**j as usize]);
        if let Some(j) = same {
            out[i] = *j;
            taken[*j as usize] = true;
        }
    }
    let from: Vec<u32> = (0..n as u32).filter(|i| out[*i as usize] == NONE).collect();
    let free: Vec<u32> = (0..n as u32).filter(|j| !taken[*j as usize]).collect();
    let mut best: Option<(f32, Vec<u32>, Vec<u32>)> = None;
    let places: Vec<(f32, f32)> = to.iter().map(|t| (t.x, t.y)).collect();
    for order in [columns, rows, round] {
        let (a, b) = (order(at, &from), order(&places, &free));
        let cost: f32 = a
            .iter()
            .zip(&b)
            .map(|(i, j)| {
                let (p, q) = (at[*i as usize], places[*j as usize]);
                (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)
            })
            .sum();
        if best.as_ref().is_none_or(|(least, _, _)| cost < *least) {
            best = Some((cost, a, b));
        }
    }
    if let Some((_, a, b)) = best {
        for (i, j) in a.iter().zip(&b) {
            out[*i as usize] = *j;
        }
    }
    out
}

/// `which` sorted by `first` and cut into about as many strips as each holds, each strip sorted by `then` (a stable
/// order: ties keep the list's).
fn strips(
    which: &[u32],
    first: impl Fn(u32) -> f32,
    then: impl Fn(u32) -> f32,
    each: usize,
) -> Vec<u32> {
    let mut v = which.to_vec();
    v.sort_by(|a, b| first(*a).total_cmp(&first(*b)));
    for s in v.chunks_mut(each.max(1)) {
        s.sort_by(|a, b| then(*a).total_cmp(&then(*b)));
    }
    v
}

fn side(n: usize) -> usize {
    (n as f32).sqrt().ceil() as usize
}

fn columns(p: &[(f32, f32)], which: &[u32]) -> Vec<u32> {
    let (x, y) = (|i: u32| p[i as usize].0, |i: u32| p[i as usize].1);
    strips(which, x, y, side(which.len()))
}

fn rows(p: &[(f32, f32)], which: &[u32]) -> Vec<u32> {
    let (x, y) = (|i: u32| p[i as usize].0, |i: u32| p[i as usize].1);
    strips(which, y, x, side(which.len()))
}

fn round(p: &[(f32, f32)], which: &[u32]) -> Vec<u32> {
    let n = which.len().max(1) as f32;
    let (sx, sy) = which.iter().fold((0.0, 0.0), |s, i| {
        (s.0 + p[*i as usize].0, s.1 + p[*i as usize].1)
    });
    let (cx, cy) = (sx / n, sy / n);
    let angle = |i: u32| (p[i as usize].1 - cy).atan2(p[i as usize].0 - cx);
    let out = |i: u32| (p[i as usize].0 - cx).hypot(p[i as usize].1 - cy);
    strips(which, angle, out, side(which.len()))
}

#[cfg(test)]
#[path = "swarm_tests.rs"]
mod tests;
