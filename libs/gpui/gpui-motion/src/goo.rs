//! goo: the motion behind a merging-blob layer: a body that trails a moved element as liquid rubber with a droplet tail
//! ([`Trail`]), a body that changes shape like jelly, its mass leading and its corners running droplet-round to the
//! target's ([`Evolve`]), and a droplet that splits off an anchor and is taken back ([`Drip`]). Pure steps: rounded
//! boxes and discs out, in px, for a painter that merges them (the components layer's `goo`, one smooth-union pass)
//! under crisp content.
//!
//! - **Wall-clock time, substepped.** [`Trail::step`] and [`Evolve::step`] take the real time since the last frame and
//!   integrate it in substeps of at most [`SUBSTEP`] (1/60 s), so a stall resumes where the wall clock says and a
//!   long frame stays stable: one step of 1 s is sixty steps of 1/60 s, bit for bit.
//! - **Exact rest.** Once every spring is within its rest bounds the body snaps to its target, every droplet sits on
//!   the body at radius 0, and [`Trail::is_settled`] answers true: a host asks no frame after it.
//! - **Reduce Motion.** [`Trail::land`], [`Evolve::land`] and a [`Drip`] never started: the shape is where it ends,
//!   at once, with no droplet.
//!
//! After liquid-gooey (packages/liquid-gooey/src/observer.ts: `MoveOptions` and `MOVE_DEFAULTS`, `EvolveOptions` and
//! `EVOLVE_DEFAULTS`, `springSteps`, the move item's lag, velocity stretch and trailing droplet with its two tapering
//! mid-droplets at 45 % and 75 %, and the evolve item's centre lead, size and corner springs; MIT, Copyright (c) 2026
//! Jakub Antalik; the notice is `libs/gpui/gpui-motion/LICENSE-liquid-gooey`). Re-shaped here: the substep loop runs the
//! whole step (the droplet's growth and wobble too) so a step's length never changes its result, the stretch is split
//! onto the two axes (a painter of axis-aligned boxes), and [`Drip`] is new, on the analytic [`crate::Spring`].
//! Plain numbers: no GPUI, no app types.

use crate::{Easing, Spring, SpringConfig};

/// The longest integration step, seconds: a frame longer than this is cut into equal substeps no longer.
pub const SUBSTEP: f64 = 1.0 / 60.0;
/// The most substeps one call integrates (ten seconds); a longer gap lands the motion at rest.
pub const MAX_SUBSTEPS: u32 = 600;
/// A droplet smaller than this (px) is not drawn: [`Trail::drops`] answers radius 0.
pub const DROP_MIN: f32 = 0.3;

/// A rounded box by its centre, px: what a body is drawn as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blob {
    pub center: [f32; 2],
    pub size: [f32; 2],
    /// The corners' radius, px (a pill when it is half the shorter side).
    pub radius: f32,
}

impl Blob {
    /// The box at (`x`, `y`) (its top left), `w` by `h`, corners of `radius` (kept within its sides).
    pub fn rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Blob {
        let (w, h) = (w.max(0.0), h.max(0.0));
        Blob {
            center: [x + w / 2.0, y + h / 2.0],
            size: [w, h],
            radius: radius.clamp(0.0, w.min(h) / 2.0),
        }
    }

    /// The box's top left.
    pub fn origin(&self) -> [f32; 2] {
        [
            self.center[0] - self.size[0] / 2.0,
            self.center[1] - self.size[1] / 2.0,
        ]
    }
}

/// A round droplet, px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drop {
    pub center: [f32; 2],
    pub radius: f32,
}

/// `dt` seconds as equal substeps of at most [`SUBSTEP`]: their count (at most [`MAX_SUBSTEPS`]) and their length.
/// No time, or no finite time, is no step.
pub fn substeps(dt: f64) -> (u32, f64) {
    if !dt.is_finite() || dt <= 0.0 {
        return (0, 0.0);
    }
    // The small bias keeps a step of exactly n/60 s at n substeps where the division rounds a hair over.
    let n = ((dt / SUBSTEP) - 1e-9).ceil().max(1.0);
    if n > f64::from(MAX_SUBSTEPS) {
        return (MAX_SUBSTEPS, SUBSTEP);
    }
    let n = n as u32;
    (n, dt / f64::from(n))
}

/// One semi-implicit Euler step of a unit-mass spring (stiffness `k`, damping `c`) toward `target`.
fn euler(p: f64, v: f64, target: f64, k: f64, c: f64, h: f64) -> (f64, f64) {
    let a = k * (target - p) - c * v;
    let v = v + a * h;
    (p + v * h, v)
}

/// At rest within this (px) and under this (px/s).
const REST_DELTA: f64 = 0.01;
const REST_SPEED: f64 = 0.1;

// ------------------------------------------------------------------------------------------------ Trail

/// How a [`Trail`] chases its element (liquid-gooey's `MoveOptions`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rubber {
    /// The spring pulling the body after the element.
    pub stiffness: f64,
    pub damping: f64,
    /// The most the body stretches along its motion at speed (0: rigid).
    pub stretch: f64,
    /// The trailing droplet's size, a share of the trailing side's half extent (0: no tail).
    pub tail: f64,
    /// How far past the trailing edge the droplet may lag before it is dragged along (0..1).
    pub force: f64,
}

impl Rubber {
    /// liquid-gooey's tuned look (`MOVE_DEFAULTS`).
    pub const DEFAULT: Rubber = Rubber {
        stiffness: 380.0,
        damping: 18.0,
        stretch: 0.18,
        tail: 0.46,
        force: 0.5,
    };
}

impl Default for Rubber {
    fn default() -> Self {
        Rubber::DEFAULT
    }
}

/// The droplet's spring: laggier than the body, so it strings out behind it.
const TAIL_SPRING: (f64, f64) = (170.0, 22.0);

/// A body trailing a moved element: a lagging spring, a velocity stretch, a trailing droplet and two tapering
/// mid-droplets between them (liquid-gooey's move effect).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trail {
    config: Rubber,
    target: Blob,
    pos: [f64; 2],
    vel: [f64; 2],
    tail: [f64; 2],
    tail_vel: [f64; 2],
    tail_r: f64,
    /// The mid-droplets' wobble, advanced by distance travelled (it freezes when the drag pauses).
    phase: f64,
    settled: bool,
}

impl Trail {
    /// At rest on `at`.
    pub fn new(at: Blob) -> Trail {
        let c = [f64::from(at.center[0]), f64::from(at.center[1])];
        Trail {
            config: Rubber::DEFAULT,
            target: at,
            pos: c,
            vel: [0.0; 2],
            tail: c,
            tail_vel: [0.0; 2],
            tail_r: 0.0,
            phase: 0.0,
            settled: true,
        }
    }

    pub fn with_config(mut self, config: Rubber) -> Trail {
        self.config = config;
        self
    }

    pub fn config(&self) -> Rubber {
        self.config
    }

    /// Where the element is.
    pub fn target(&self) -> Blob {
        self.target
    }

    /// The element is now at `to` (its size and corners are taken at once; its place is chased).
    pub fn set_target(&mut self, to: Blob) {
        if to != self.target {
            self.target = to;
            self.settled = false;
        }
    }

    /// At rest on `at` at once (Reduce Motion, a jump the eye should not follow).
    pub fn land(&mut self, at: Blob) {
        *self = Trail::new(at).with_config(self.config);
    }

    /// `dt` seconds of wall-clock time, in substeps of at most [`SUBSTEP`].
    pub fn step(&mut self, dt: f64) {
        if self.settled {
            return;
        }
        let (n, h) = substeps(dt);
        for _ in 0..n {
            self.substep(h);
            if self.rest() {
                return;
            }
        }
        if dt / SUBSTEP > f64::from(MAX_SUBSTEPS) {
            self.land(self.target);
        }
    }

    fn substep(&mut self, h: f64) {
        let Rubber {
            stiffness: k,
            damping: c,
            tail,
            force,
            ..
        } = self.config;
        let t = [
            f64::from(self.target.center[0]),
            f64::from(self.target.center[1]),
        ];
        for (i, &ti) in t.iter().enumerate() {
            (self.pos[i], self.vel[i]) = euler(self.pos[i], self.vel[i], ti, k, c, h);
            (self.tail[i], self.tail_vel[i]) = euler(
                self.tail[i],
                self.tail_vel[i],
                self.pos[i],
                TAIL_SPRING.0,
                TAIL_SPRING.1,
                h,
            );
        }
        let speed = self.vel[0].hypot(self.vel[1]);
        let (ux, uy) = unit(self.vel, speed);
        let (w, hh) = (
            f64::from(self.target.size[0]),
            f64::from(self.target.size[1]),
        );
        // The side the droplet trails from sets its size; its lag clears the body's half extent along the motion.
        let perp = (ux.abs() * hh + uy.abs() * w).max(4.0);
        let half_along = (ux.abs() * w + uy.abs() * hh) / 2.0;
        let base = perp / 2.0;
        let lag = [self.tail[0] - self.pos[0], self.tail[1] - self.pos[1]];
        let len = lag[0].hypot(lag[1]);
        let max_lag = half_along + base * (0.2 + force * 1.6);
        if len > max_lag {
            self.tail = [
                self.pos[0] + lag[0] / len * max_lag,
                self.pos[1] + lag[1] / len * max_lag,
            ];
        }
        // Full size once the drag is really moving; the onset only keeps it from popping in on a jitter.
        let onset = ((speed - 20.0) / 120.0).clamp(0.0, 1.0);
        let target_r = base * tail * onset;
        self.tail_r += (target_r - self.tail_r) * (h * 10.0).min(1.0);
        self.phase += speed * h * 0.045;
    }

    /// Snaps to rest when every part is within its bounds; answers whether it did.
    fn rest(&mut self) -> bool {
        let t = [
            f64::from(self.target.center[0]),
            f64::from(self.target.center[1]),
        ];
        let still = (0..2).all(|i| {
            (self.pos[i] - t[i]).abs() < REST_DELTA
                && self.vel[i].abs() < REST_SPEED
                && (self.tail[i] - t[i]).abs() < REST_DELTA
                && self.tail_vel[i].abs() < REST_SPEED
        });
        if still && self.tail_r < f64::from(DROP_MIN) / 10.0 {
            self.land(self.target);
            return true;
        }
        false
    }

    /// Whether everything is at rest (a host asks a frame only while it is not).
    pub fn is_settled(&self) -> bool {
        self.settled
    }

    /// The body now: at its chased place, stretched along its motion (split onto the axes), its corners kept within
    /// its sides. At rest: the target exactly.
    pub fn body(&self) -> Blob {
        if self.settled {
            return self.target;
        }
        let speed = self.vel[0].hypot(self.vel[1]);
        let [mut w, mut h] = self.target.size;
        if speed > 2.0 {
            let st = self.config.stretch.min(speed * 0.0006);
            let (along, across) = (1.0 + st, 1.0 / (1.0 + st * 0.65));
            let (ux, uy) = unit(self.vel, speed);
            let (ux2, uy2) = (ux * ux, uy * uy);
            w *= (ux2 * along + uy2 * across) as f32;
            h *= (uy2 * along + ux2 * across) as f32;
        }
        Blob {
            center: [self.pos[0] as f32, self.pos[1] as f32],
            size: [w, h],
            radius: self.target.radius.min(w.min(h) / 2.0),
        }
    }

    /// The trailing droplet, then the mid-droplets at 45 % and 75 % of the way out (0.62 and 0.4 of its size),
    /// nudged off the axis in opposite directions. All on the body's centre at radius 0 while there is no tail.
    pub fn drops(&self) -> [Drop; 3] {
        if self.settled || self.tail_r < f64::from(DROP_MIN) {
            return [Drop {
                center: self.body().center,
                radius: 0.0,
            }; 3];
        }
        let speed = self.vel[0].hypot(self.vel[1]);
        let (ux, uy) = unit(self.vel, speed);
        let lag = [self.tail[0] - self.pos[0], self.tail[1] - self.pos[1]];
        let wob = self.tail_r * 0.16;
        let (px, py) = (-uy, ux);
        let w1 = self.phase.sin() * wob;
        let w2 = (self.phase + 2.4).sin() * -wob;
        let at = |share: f64, w: f64| {
            [
                (self.pos[0] + lag[0] * share + px * w) as f32,
                (self.pos[1] + lag[1] * share + py * w) as f32,
            ]
        };
        [
            Drop {
                center: [self.tail[0] as f32, self.tail[1] as f32],
                radius: self.tail_r as f32,
            },
            Drop {
                center: at(0.45, w1),
                radius: (self.tail_r * 0.62) as f32,
            },
            Drop {
                center: at(0.75, w2),
                radius: (self.tail_r * 0.4) as f32,
            },
        ]
    }

    /// The body's speed now, px/s.
    pub fn speed(&self) -> f32 {
        self.vel[0].hypot(self.vel[1]) as f32
    }
}

/// The direction of `v` (its length `len`), or +x when it barely moves.
fn unit(v: [f64; 2], len: f64) -> (f64, f64) {
    if len > 1e-3 {
        (v[0] / len, v[1] / len)
    } else {
        (1.0, 0.0)
    }
}

// ------------------------------------------------------------------------------------------------ Evolve

/// How an [`Evolve`] changes shape (liquid-gooey's `EvolveOptions`; times in seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jelly {
    /// The spring of the mass's centre (stiffness, damping).
    pub mass: (f64, f64),
    /// The spring of the width and height.
    pub size: (f64, f64),
    /// The spring of the corner radius (stiff and overdamped: the corner timeline shows through).
    pub radius: (f64, f64),
    /// 0..1: how round the body runs while it morphs.
    pub roundness: f64,
    /// The corner timeline: droplet-round to the target's corners over this long, on this curve.
    pub corner: f64,
    pub corner_ease: Easing,
    /// How long the travel lead takes to ramp in.
    pub anticipation: f64,
    /// How far (px) the centre leads toward a moving target before the size catches up.
    pub travel: f64,
}

impl Jelly {
    /// liquid-gooey's tuned look (`EVOLVE_DEFAULTS`).
    pub const DEFAULT: Jelly = Jelly {
        mass: (320.0, 17.0),
        size: (170.0, 11.5),
        radius: (900.0, 60.0),
        roundness: 1.0,
        corner: 0.46,
        corner_ease: Easing::CubicBezier(0.3, 1.05, 0.4, 1.0),
        anticipation: 0.09,
        travel: 32.0,
    };

    /// The same jelly `speed` times as fast (2: twice the tempo, the same character).
    pub fn speed(mut self, speed: f64) -> Jelly {
        let s = if speed.is_finite() && speed > 0.0 {
            speed
        } else {
            1.0
        };
        let scale = |(k, c): (f64, f64)| (k * s * s, c * s);
        self.mass = scale(self.mass);
        self.size = scale(self.size);
        self.radius = scale(self.radius);
        self.corner /= s;
        self.anticipation /= s;
        self
    }
}

impl Default for Jelly {
    fn default() -> Self {
        Jelly::DEFAULT
    }
}

/// A body that changes shape: its mass's centre leads toward the new place, the size follows on its own spring and
/// the corners run droplet-round to the target's on a timeline (liquid-gooey's evolve).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Evolve {
    config: Jelly,
    target: Blob,
    /// Centre x, y, width, height, radius, and their speeds.
    pos: [f64; 5],
    vel: [f64; 5],
    /// The target's centre at the last step and its smoothed speed.
    prev: [f64; 2],
    tvel: [f64; 2],
    lead: f64,
    /// Seconds into the corner timeline (from the start of the morph).
    corner_t: f64,
    morphing: bool,
    settled: bool,
}

fn numbers(b: &Blob) -> [f64; 5] {
    [
        f64::from(b.center[0]),
        f64::from(b.center[1]),
        f64::from(b.size[0]),
        f64::from(b.size[1]),
        f64::from(b.radius),
    ]
}

impl Evolve {
    /// At rest as `at`.
    pub fn new(at: Blob) -> Evolve {
        let pos = numbers(&at);
        Evolve {
            config: Jelly::DEFAULT,
            target: at,
            pos,
            vel: [0.0; 5],
            prev: [pos[0], pos[1]],
            tvel: [0.0; 2],
            lead: 0.0,
            corner_t: 0.0,
            morphing: false,
            settled: true,
        }
    }

    pub fn with_config(mut self, config: Jelly) -> Evolve {
        self.config = config;
        self
    }

    pub fn target(&self) -> Blob {
        self.target
    }

    /// Head for `to`. A change of size starts the corner timeline (once a morph: a target that keeps moving does not
    /// restart it).
    pub fn set_target(&mut self, to: Blob) {
        if to == self.target {
            return;
        }
        let resized = (to.size[0] - self.target.size[0]).abs() > 0.5
            || (to.size[1] - self.target.size[1]).abs() > 0.5;
        if resized && !self.morphing {
            self.morphing = true;
            self.corner_t = 0.0;
        }
        self.target = to;
        self.settled = false;
    }

    /// At rest as `at` at once (Reduce Motion).
    pub fn land(&mut self, at: Blob) {
        *self = Evolve::new(at).with_config(self.config);
    }

    /// `dt` seconds of wall-clock time, in substeps of at most [`SUBSTEP`].
    pub fn step(&mut self, dt: f64) {
        if self.settled {
            return;
        }
        let (n, h) = substeps(dt);
        if n == 0 {
            return;
        }
        let t = numbers(&self.target);
        // The target's speed is read once a call (it holds still inside one), smoothed as the source smooths it.
        let raw = [(t[0] - self.prev[0]) / dt, (t[1] - self.prev[1]) / dt];
        self.tvel = [
            self.tvel[0] * 0.7 + raw[0] * 0.3,
            self.tvel[1] * 0.7 + raw[1] * 0.3,
        ];
        self.prev = [t[0], t[1]];
        for _ in 0..n {
            self.substep(h, &t);
            if self.rest() {
                return;
            }
        }
        if dt / SUBSTEP > f64::from(MAX_SUBSTEPS) {
            self.land(self.target);
        }
    }

    fn substep(&mut self, h: f64, t: &[f64; 5]) {
        let Jelly {
            mass,
            size,
            radius,
            anticipation,
            travel,
            ..
        } = self.config;
        let rem = [t[0] - self.pos[0], t[1] - self.pos[1]];
        let rem_len = rem[0].hypot(rem[1]);
        let v_len = self.tvel[0].hypot(self.tvel[1]);
        let dir = if v_len > 1e-3 {
            [self.tvel[0] / v_len, self.tvel[1] / v_len]
        } else if rem_len > 1e-3 {
            [rem[0] / rem_len, rem[1] / rem_len]
        } else {
            [0.0, 0.0]
        };
        let k = if anticipation > 0.0 {
            1.0 - (-h / anticipation).exp()
        } else {
            1.0
        };
        let want = if rem_len > 0.5 { 1.0 } else { 0.0 };
        self.lead += (want - self.lead) * k;
        // The reach never pulls the aim past the destination as it arrives.
        let reach = (travel.max(0.0) * self.lead).min(rem_len);
        let aim = [t[0] + dir[0] * reach, t[1] + dir[1] * reach];
        for (i, &a) in aim.iter().enumerate() {
            (self.pos[i], self.vel[i]) = euler(self.pos[i], self.vel[i], a, mass.0, mass.1, h);
        }
        for (i, &ti) in t.iter().enumerate().take(4).skip(2) {
            (self.pos[i], self.vel[i]) = euler(self.pos[i], self.vel[i], ti, size.0, size.1, h);
        }
        (self.pos[4], self.vel[4]) = euler(self.pos[4], self.vel[4], t[4], radius.0, radius.1, h);
        if self.morphing {
            self.corner_t += h;
        }
    }

    fn rest(&mut self) -> bool {
        let t = numbers(&self.target);
        let still = (0..5)
            .all(|i| (self.pos[i] - t[i]).abs() < REST_DELTA && self.vel[i].abs() < REST_SPEED);
        let corners_done = !self.morphing || self.corner_t >= self.config.corner;
        if still && corners_done {
            self.land(self.target);
            return true;
        }
        false
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    /// How far along the corner timeline is, 0..1 (1 at rest).
    pub fn corner_progress(&self) -> f32 {
        if !self.morphing || self.config.corner <= 0.0 {
            return 1.0;
        }
        (self.corner_t / self.config.corner).clamp(0.0, 1.0) as f32
    }

    /// How much the body is morphing now, 0..1 (0 at rest): the share of the size still to cover, for content
    /// that eases while the liquid moves (a fade, a blur).
    pub fn motion(&self) -> f32 {
        if self.settled {
            return 0.0;
        }
        let t = numbers(&self.target);
        let left = (2..4)
            .map(|i| (self.pos[i] - t[i]).abs() / t[i].abs().max(1.0))
            .fold(0.0, f64::max);
        left.clamp(0.0, 1.0) as f32
    }

    /// The body now; the target exactly at rest.
    pub fn blob(&self) -> Blob {
        if self.settled {
            return self.target;
        }
        let (w, h) = (self.pos[2].max(0.0) as f32, self.pos[3].max(0.0) as f32);
        let droplet = w.min(h) / 2.0;
        let r = self.pos[4].max(0.0) as f32;
        let p = self
            .config
            .corner_ease
            .apply(f64::from(self.corner_progress())) as f32;
        let round = (self.config.roundness as f32).clamp(0.0, 1.0) * (1.0 - p).clamp(0.0, 1.0);
        Blob {
            center: [self.pos[0] as f32, self.pos[1] as f32],
            size: [w, h],
            radius: (r + (droplet - r) * round).clamp(0.0, droplet),
        }
    }
}

// ------------------------------------------------------------------------------------------------ Drip

/// A droplet that splits off an anchor (an end of a shape), falls `reach` px, holds, and is taken back: a pure
/// function of time on two analytic springs. A droplet never started is never drawn (Reduce Motion: do not start it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drip {
    /// px the droplet's centre falls below the anchor at full fall.
    pub reach: f32,
    /// Its radius at full fall, px.
    pub radius: f32,
    /// Seconds it holds out before it is taken back.
    pub hold: f64,
    /// The way it falls (a unit vector; down by default).
    pub toward: [f32; 2],
    start: Option<f64>,
}

impl Drip {
    pub fn new(reach: f32, radius: f32, hold: f64) -> Drip {
        Drip {
            reach,
            radius: radius.max(0.0),
            hold: hold.max(0.0),
            toward: [0.0, 1.0],
            start: None,
        }
    }

    /// The same drip falling along `(dx, dy)` (normalised; a zero vector keeps it falling down).
    pub fn toward(mut self, dx: f32, dy: f32) -> Drip {
        let len = dx.hypot(dy);
        if len > 1e-6 {
            self.toward = [dx / len, dy / len];
        }
        self
    }

    /// The split's spring: quick, a little bounce as it lets go.
    pub fn config() -> SpringConfig {
        SpringConfig::from_response(0.42, 0.62).with_rest(0.002, 0.02)
    }

    /// Split off at `now` (seconds on the host's clock).
    pub fn start(&mut self, now: f64) {
        self.start = Some(now);
    }

    /// Gone at once (Reduce Motion, a host that closes).
    pub fn stop(&mut self) {
        self.start = None;
    }

    fn out(start: f64) -> Spring {
        Spring::new(0.0, 1.0, 0.0, Drip::config(), start)
    }

    fn back(&self, start: f64) -> Spring {
        let out = Drip::out(start);
        let at = start + self.hold;
        Spring::new(out.position(at), 0.0, out.velocity(at), Drip::config(), at)
    }

    /// The fall's share at `now` (0 on the anchor, about 1 at full fall).
    pub fn share(&self, now: f64) -> f32 {
        let Some(start) = self.start else {
            return 0.0;
        };
        if now < start + self.hold {
            Drip::out(start).position(now) as f32
        } else {
            self.back(start).position(now) as f32
        }
    }

    /// Whether the droplet still moves at `now`.
    pub fn needs_frame(&self, now: f64) -> bool {
        match self.start {
            None => false,
            Some(start) => now < start + self.hold || !self.back(start).is_settled(now),
        }
    }

    /// The droplet below `anchor` at `now`, or none (never started, or taken back).
    pub fn drop_at(&self, anchor: [f32; 2], now: f64) -> Option<Drop> {
        if !self.needs_frame(now) {
            return None;
        }
        let s = self.share(now);
        // It swells as it lets go and is swallowed as it returns: no radius on the anchor.
        let swell = (s * 1.6).clamp(0.0, 1.0);
        Some(Drop {
            center: [
                anchor[0] + self.toward[0] * self.reach * s,
                anchor[1] + self.toward[1] * self.reach * s,
            ],
            radius: self.radius * swell,
        })
    }
}

#[cfg(test)]
#[path = "goo_tests.rs"]
mod tests;
