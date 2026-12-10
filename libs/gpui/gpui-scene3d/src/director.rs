//! The camera director (a port of threers-animation's `camera/{pose,shake,framing,shot,animator}.rs`, MIT, Eugene
//! Hauptmann, re-based on plain arrays: the crate takes no dependency): a camera that is filmed rather than placed. The
//! caller binds its own events to cues (a barge-in kicks the camera, thinking is a slow orbit, a tool's answer cuts to
//! a close-up and blends back); no app type crosses it.
//!
//! - [`Pose`]: where the camera is, as an orbit about a target (azimuth, elevation, radius) with a roll and a lens.
//! - [`Shake`]: two sine layers and an impulse kick that decays by `exp(-decay * t)`. An inactive shake is exact
//!   identity ([`Shake::offset`] is zero), so a resting camera rebuilds nothing.
//! - [`Shot`]: a [`Source`] (held, flown to, along a path, an orbit) for a time, entered by a [`ShotEntry`] (a cut,
//!   or a blend from wherever the camera was).
//! - [`Director`]: the shots in turn ([`Director::cut`], [`Director::queue`], [`Director::fly_to`]),
//!   [`Director::poll`] each frame: `Some(pose)` while the camera moves, `None` at rest, so the host draws nothing
//!   once a held shot has settled; [`Director::next_change_in`] says when a held shot ends (a timer, not a frame loop).
//! - [`frame`]: the pose that frames a subject's box at a fill of the view from an elevation and an azimuth.

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

/// A point or a direction in the caller's world.
pub type V3 = [f32; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn length(a: V3) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The camera as an orbit about `target`: `azimuth` (radians about the up axis, 0 on +z, a quarter turn on +x),
/// `elevation` (radians above the horizontal), `radius` (from the target), `roll` (radians about the view axis) and
/// `fov` (the vertical field, radians). Y is up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub target: V3,
    pub azimuth: f32,
    pub elevation: f32,
    pub radius: f32,
    pub roll: f32,
    pub fov: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            target: [0.0; 3],
            azimuth: 0.0,
            elevation: 0.0,
            radius: 5.0,
            roll: 0.0,
            fov: 30.0_f32.to_radians(),
        }
    }
}

impl Pose {
    /// Where the eye stands.
    pub fn eye(&self) -> V3 {
        let (s, c) = self.elevation.sin_cos();
        add(
            self.target,
            scale(
                [c * self.azimuth.sin(), s, c * self.azimuth.cos()],
                self.radius,
            ),
        )
    }

    /// The pose `t` (0..1) of the way from `self` to `to`: the azimuth the short way round, the radius
    /// geometrically (a dolly in reads even), the rest straight.
    pub fn lerp(&self, to: &Pose, t: f32) -> Pose {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        // the ends exactly (a blend lands on its shot, bit for bit)
        if t <= 0.0 {
            return *self;
        }
        if t >= 1.0 {
            return *to;
        }
        let turn = (to.azimuth - self.azimuth + PI).rem_euclid(TAU) - PI;
        let radius = if self.radius > 0.0 && to.radius > 0.0 {
            self.radius * (to.radius / self.radius).powf(t)
        } else {
            mix(self.radius, to.radius, t)
        };
        Pose {
            target: [
                mix(self.target[0], to.target[0], t),
                mix(self.target[1], to.target[1], t),
                mix(self.target[2], to.target[2], t),
            ],
            azimuth: self.azimuth + turn * t,
            elevation: mix(self.elevation, to.elevation, t),
            radius,
            roll: mix(self.roll, to.roll, t),
            fov: mix(self.fov, to.fov, t),
        }
    }

    /// The pose moved by a shake's offset (the eye and the target together, and the roll).
    pub fn shaken(&self, (moved, roll): (V3, f32)) -> Pose {
        Pose {
            target: add(self.target, moved),
            roll: self.roll + roll,
            ..*self
        }
    }
}

/// How a move eases from its start to its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ease {
    Linear,
    /// Slow in and slow out (smoothstep).
    #[default]
    InOut,
    /// Fast out, slow in (a cubic).
    Out,
}

impl Ease {
    /// `t` (0..1) eased.
    pub fn at(self, t: f32) -> f32 {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        match self {
            Ease::Linear => t,
            Ease::InOut => t * t * (3.0 - 2.0 * t),
            Ease::Out => 1.0 - (1.0 - t).powi(3),
        }
    }
}

/// A camera shake: two sine layers (`amplitude` world units at `frequency` Hz, `roughness` 0..1 the share of a
/// faster second layer) and an impulse kick that decays by `exp(-impulse_decay * t)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shake {
    pub amplitude: f32,
    pub frequency: f32,
    pub roughness: f32,
    pub impulse_decay: f32,
    kick: V3,
    t: f32,
}

/// A kick under this length is over.
const KICK_EPS: f32 = 1e-4;

impl Default for Shake {
    fn default() -> Self {
        Shake::new(0.0, 1.0, 0.5, 6.0)
    }
}

impl Shake {
    pub fn new(amplitude: f32, frequency: f32, roughness: f32, impulse_decay: f32) -> Shake {
        Shake {
            amplitude: amplitude.max(0.0),
            frequency,
            roughness: roughness.clamp(0.0, 1.0),
            impulse_decay: impulse_decay.max(0.0),
            kick: [0.0; 3],
            t: 0.0,
        }
    }

    /// A kick along `direction` of strength `k` (world units), added to one under way.
    pub fn impulse(&mut self, direction: V3, k: f32) {
        let n = length(direction);
        if n > 0.0 && k.is_finite() {
            self.kick = add(self.kick, scale(direction, k / n));
        }
    }

    /// Moves the shake on by `dt` seconds: the layers' clock runs, the kick decays (and ends under a tenth of a
    /// millimetre of a unit).
    pub fn update(&mut self, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.t += dt;
        self.kick = scale(self.kick, (-self.impulse_decay * dt).exp());
        if length(self.kick) < KICK_EPS {
            self.kick = [0.0; 3];
        }
    }

    /// Whether it moves the camera at all.
    pub fn is_active(&self) -> bool {
        self.amplitude > 0.0 || self.kick != [0.0; 3]
    }

    /// The camera's offset now (world units) and its roll (radians): exactly zero when inactive.
    pub fn offset(&self) -> (V3, f32) {
        if !self.is_active() {
            return ([0.0; 3], 0.0);
        }
        let w = TAU * self.frequency * self.t;
        let layer = |phase: f32, k: f32| {
            (1.0 - self.roughness) * (w * k + phase).sin()
                + self.roughness * (w * k * 2.9 + phase * 1.7).sin()
        };
        let a = self.amplitude;
        let moved = add(
            [
                a * layer(0.0, 1.0),
                a * layer(1.7, 1.31),
                a * 0.5 * layer(4.1, 0.73),
            ],
            self.kick,
        );
        (moved, 0.05 * a * layer(2.3, 0.9) + 0.25 * self.kick[0])
    }
}

/// Where a shot's camera comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Held still.
    Hold(Pose),
    /// Flown from wherever the camera was when the shot began to `to`, eased.
    Fly { to: Pose, ease: Ease },
    /// Through these poses evenly over the shot (Catmull-Rom on each number; the azimuth unwrapped).
    Path(Vec<Pose>),
    /// About `around`'s target: its azimuth turned by `turns` whole turns over the shot.
    Orbit { around: Pose, turns: f32 },
}

/// How a shot is entered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShotEntry {
    Cut,
    /// From the camera's pose when the shot began to the shot's own over `seconds`, eased.
    Blend {
        seconds: f32,
        ease: Ease,
    },
}

/// A source for `seconds` (`f32::INFINITY`: until the next cut), entered by a transition.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub source: Source,
    pub seconds: f32,
    pub transition: ShotEntry,
}

impl Shot {
    /// Held at `pose` for `seconds`, cut to.
    pub fn hold(pose: Pose, seconds: f32) -> Shot {
        Shot {
            source: Source::Hold(pose),
            seconds,
            transition: ShotEntry::Cut,
        }
    }

    /// The same shot entered by a blend.
    pub fn blended(self, seconds: f32, ease: Ease) -> Shot {
        Shot {
            transition: ShotEntry::Blend { seconds, ease },
            ..self
        }
    }

    /// Whether the shot moves the camera at `t` seconds in (a blend under way, a fly, a path or an orbit).
    fn moves_at(&self, t: f32) -> bool {
        let blending = matches!(self.transition, ShotEntry::Blend { seconds, .. } if t < seconds);
        blending
            || match &self.source {
                Source::Hold(_) => false,
                // a move of no finite length is at its end at once (it rests)
                Source::Fly { .. } | Source::Path(_) | Source::Orbit { .. } => {
                    self.seconds.is_finite() && t < self.seconds
                }
            }
    }
}

fn catmull(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    0.5 * (2.0 * p1
        + (p2 - p0) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t2 * t)
}

fn path_at(poses: &[Pose], u: f32) -> Option<Pose> {
    let n = poses.len();
    match n {
        0 => return None,
        1 => return Some(poses[0]),
        _ => {}
    }
    // the azimuths unwrapped, so the path never takes the long way round
    let mut az = vec![poses[0].azimuth];
    for p in &poses[1..] {
        let last = *az.last().expect("one pushed");
        az.push(last + ((p.azimuth - last + PI).rem_euclid(TAU) - PI));
    }
    let x = u.clamp(0.0, 1.0) * (n - 1) as f32;
    let i = (x.floor() as usize).min(n - 2);
    let t = x - i as f32;
    let at = |k: isize| k.clamp(0, n as isize - 1) as usize;
    let (a, b, c, d) = (at(i as isize - 1), i, i + 1, at(i as isize + 2));
    let f = |g: &dyn Fn(usize) -> f32| catmull(g(a), g(b), g(c), g(d), t);
    Some(Pose {
        target: [
            f(&|k| poses[k].target[0]),
            f(&|k| poses[k].target[1]),
            f(&|k| poses[k].target[2]),
        ],
        azimuth: f(&|k| az[k]),
        elevation: f(&|k| poses[k].elevation),
        radius: f(&|k| poses[k].radius).max(1e-3),
        roll: f(&|k| poses[k].roll),
        fov: f(&|k| poses[k].fov),
    })
}

struct Running {
    shot: Shot,
    /// The camera's pose when the shot began (a fly's start, a blend's).
    from: Pose,
    t: f32,
}

impl Running {
    fn source_at(&self, t: f32) -> Pose {
        let u = if self.shot.seconds.is_finite() && self.shot.seconds > 0.0 {
            (t / self.shot.seconds).clamp(0.0, 1.0)
        } else {
            1.0
        };
        match &self.shot.source {
            Source::Hold(pose) => *pose,
            Source::Fly { to, ease } => self.from.lerp(to, ease.at(u)),
            Source::Path(poses) => path_at(poses, u).unwrap_or(self.from),
            Source::Orbit { around, turns } => Pose {
                azimuth: around.azimuth + TAU * turns * u,
                ..*around
            },
        }
    }

    fn pose_at(&self, t: f32) -> Pose {
        let own = self.source_at(t);
        match self.shot.transition {
            ShotEntry::Blend { seconds, ease } if seconds > 0.0 && t < seconds => {
                self.from.lerp(&own, ease.at(t / seconds))
            }
            _ => own,
        }
    }
}

/// The shots in turn and the shake over them.
pub struct Director {
    pose: Pose,
    running: Option<Running>,
    queue: VecDeque<Shot>,
    /// Whether the last poll moved the camera (a settled one does not draw again).
    moved: bool,
    pub shake: Shake,
}

impl Director {
    /// A director holding the camera at `pose`.
    pub fn new(pose: Pose) -> Director {
        Director {
            pose,
            running: None,
            queue: VecDeque::new(),
            moved: true,
            shake: Shake::default(),
        }
    }

    /// The camera now (the shake not included).
    pub fn pose(&self) -> Pose {
        self.pose
    }

    /// The camera now with the shake's offset on it.
    pub fn shown(&self) -> Pose {
        self.pose.shaken(self.shake.offset())
    }

    /// Starts `shot` now, from wherever the camera is; the queued shots follow it.
    pub fn cut(&mut self, shot: Shot) {
        self.running = Some(Running {
            from: self.pose,
            shot,
            t: 0.0,
        });
        self.moved = true;
    }

    /// Plays `shot` after the ones queued (now, when nothing plays or the playing shot holds for ever).
    pub fn queue(&mut self, shot: Shot) {
        let endless = self
            .running
            .as_ref()
            .is_some_and(|r| !r.shot.seconds.is_finite());
        if self.running.is_none() || endless && self.queue.is_empty() {
            self.cut(shot);
        } else {
            self.queue.push_back(shot);
        }
    }

    /// Flies to `pose` over `seconds`, eased, and holds there.
    pub fn fly_to(&mut self, pose: Pose, seconds: f32, ease: Ease) {
        self.queue.clear();
        self.cut(Shot {
            source: Source::Fly { to: pose, ease },
            seconds: seconds.max(0.0),
            transition: ShotEntry::Cut,
        });
    }

    /// Lets the queued shots go (the playing one plays on).
    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    /// Whether the camera moves now (a shot under way or the shake).
    pub fn is_moving(&self) -> bool {
        self.shake.is_active() || self.running.as_ref().is_some_and(|r| r.shot.moves_at(r.t))
    }

    /// Seconds until a still camera moves again of its own (the playing hold ends and the next shot starts); `None`
    /// when nothing is due.
    pub fn next_change_in(&self) -> Option<f32> {
        let r = self.running.as_ref()?;
        if self.queue.is_empty() || !r.shot.seconds.is_finite() {
            return None;
        }
        Some((r.shot.seconds - r.t).max(0.0))
    }

    /// Moves the director on by `dt` seconds: `Some(pose)` (the shake on it) when the camera moved since the last
    /// poll, `None` when it is where it was (draw nothing).
    pub fn poll(&mut self, dt: f32) -> Option<Pose> {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let was = self.shown();
        let shaking = self.shake.is_active();
        self.shake.update(dt);
        let mut left = dt;
        while let Some(r) = self.running.as_mut() {
            let end = r.shot.seconds;
            if r.t + left < end || self.queue.is_empty() {
                r.t = (r.t + left).min(if end.is_finite() { end } else { f32::MAX });
                self.pose = r.pose_at(r.t);
                break;
            }
            // the shot ends inside this step: its last pose, then the next shot with what is left
            left -= (end - r.t).max(0.0);
            self.pose = r.pose_at(end);
            let next = self.queue.pop_front().expect("not empty");
            self.cut(next);
        }
        let now = self.shown();
        let moved = self.moved || shaking || now != was;
        self.moved = false;
        moved.then_some(now)
    }
}

/// The pose that frames a box (`min`, `max`) so its bounding sphere fills `fill` (0..1) of the view's height
/// through a lens of `fov`, from `elevation` and `azimuth` (radians).
pub fn frame(bounds: (V3, V3), fill: f32, elevation: f32, azimuth: f32, fov: f32) -> Pose {
    let (lo, hi) = bounds;
    let center = scale(add(lo, hi), 0.5);
    let r = (0.5 * length([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]])).max(1e-3);
    let fill = if fill.is_nan() {
        0.5
    } else {
        fill.clamp(0.05, 1.0)
    };
    let half = (fov * 0.5 * fill).clamp(1e-3, 1.5);
    Pose {
        target: center,
        azimuth,
        elevation,
        radius: r / half.sin(),
        roll: 0.0,
        fov,
    }
}

#[cfg(test)]
#[path = "director_tests.rs"]
mod tests;
