//! A Live2D model's own life between the picks: its idle motion looped, breath, blinks of its own, physics3 stepped by
//! A.R.I.A's particle-chain solver, and pose3's part groups, in the order a frame needs them. [`OwnMotions`] switches
//! each; the scene ([`super::Live2d`]) calls [`Alive::before_picks`] on the eased direct values, adds the picks and the
//! gaze, then calls [`Alive::after_picks`].
//!
//! - **Idle motion** (`aria_core::motion`): the motion's curves overwrite what they key (faded in from the first
//!   frame), so the picks and the gaze, added after it, still show on top.
//! - **Blink**: the `EyeBlink` group's parameters (else the eye channels') scaled down and back over a quarter second,
//!   every 2.5 to 6 s (a fixed pseudo-random sequence, so a test sees the same blinks). Between blinks the scene
//!   rests and wakes At the next one.
//! - **Breath**: `ParamBreath` (when a mesh is keyed on it) on a 3.6 s sine.
//! - **Physics** (`aria_core::physics`): the model's physics3 solver stepped each frame on the composed values; it
//!   writes its outputs (hair, cloth, a head turn's follow-through). Once its inputs hold still and no output moved
//!   more than [`SETTLE`] of its range for [`QUIET`] frames, it stops stepping and its last outputs hold, so a model
//!   at rest draws nothing.
//! - **Pose3** ([`super::extras::Pose3`]): each group's shown part fades in and the others out.
//! - **Pace**: while only this life moves (an idle loop, breath) the scene draws at [`OwnMotions::fps`], not every vsync.
//! - **Linger**: the idle loop, breath and blinks run for [`OwnMotions::linger_s`] after the last input (a pick, a set, a
//!   gaze; the scene's start counts), then fade out over [`FADE_S`] and the model rests: a tile nobody touches draws
//!   0 frames, as every surface3d scene must. An input brings them back, faded in. A stream window that wants the
//!   model alive for ever sets `linger_s` to infinity.

use aria_core::motion::Motion;
use aria_core::physics::Physics;
use aria_core::rig::RigParameter;

use super::extras::{rig_of, Extras, Pose3};
use super::model::Param;

/// Which of the model's own motions run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnMotions {
    /// Plays the model's idle motion3, looped.
    pub motion: bool,
    /// Breathes on `ParamBreath`.
    pub breath: bool,
    /// Blinks on its own.
    pub blink: bool,
    /// Steps physics3.
    pub physics: bool,
    /// The frame rate while only this life moves.
    pub fps: f32,
    /// Seconds the idle loop, breath and blinks run after the last input before they fade and the model rests
    /// (`f32::INFINITY`: for ever).
    pub linger_s: f32,
}

impl Default for OwnMotions {
    fn default() -> Self {
        OwnMotions {
            motion: true,
            breath: true,
            blink: true,
            physics: true,
            fps: 30.0,
            linger_s: LINGER_S,
        }
    }
}

impl OwnMotions {
    /// Nothing of its own moves (Reduce Motion, a still).
    pub const STILL: OwnMotions = OwnMotions {
        motion: false,
        breath: false,
        blink: false,
        physics: false,
        fps: 30.0,
        linger_s: LINGER_S,
    };
    /// Only physics: the host drives the rest (the Glyph portrait's director blinks, breathes and glances itself).
    pub const REACTIVE: OwnMotions = OwnMotions {
        physics: true,
        ..OwnMotions::STILL
    };
}

/// How long the model's own life runs after the last input, seconds (the idle row reads a tile 30 s after its
/// last step).
pub const LINGER_S: f32 = 20.0;
/// How long it fades in or out, seconds.
pub const FADE_S: f32 = 1.0;
/// An output that moves less than this share of its range a frame counts as still.
pub const SETTLE: f32 = 2e-4;
/// Still frames in a row before physics stops stepping.
pub const QUIET: u32 = 12;
/// Breath's period, seconds.
const BREATH_S: f64 = 3.6;
/// A blink's closing, closed and opening times, seconds.
const BLINK: [f64; 3] = [0.08, 0.04, 0.12];
/// The gap between blinks, seconds (low, high).
const GAP: (f64, f64) = (2.5, 6.0);

/// The blinks of its own: a fixed pseudo-random gap sequence.
#[derive(Debug)]
struct Blinker {
    state: u64,
    /// The next blink's start, on the surface's clock.
    next: Option<f64>,
}

impl Blinker {
    fn new() -> Blinker {
        Blinker {
            state: 0x9e37_79b9_7f4a_7c15,
            next: None,
        }
    }

    fn gap(&mut self) -> f64 {
        // xorshift64
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        let unit = (self.state >> 11) as f64 / (1u64 << 53) as f64;
        GAP.0 + unit * (GAP.1 - GAP.0)
    }

    /// The eyes' open share at `now` (1 open) and whether a blink is under way.
    fn open(&mut self, now: f64) -> (f32, bool) {
        let start = *self.next.get_or_insert(now + 1.5);
        let t = now - start;
        let [close, hold, open] = BLINK;
        if t < 0.0 {
            (1.0, false)
        } else if t < close {
            ((1.0 - t / close) as f32, true)
        } else if t < close + hold {
            (0.0, true)
        } else if t < close + hold + open {
            (((t - close - hold) / open) as f32, true)
        } else {
            let gap = self.gap();
            self.next = Some(now + gap);
            (1.0, false)
        }
    }
}

/// Physics3 stepped on the composed values, resting once still.
struct Sim {
    physics: Physics,
    rig: Vec<RigParameter>,
    /// The parameters it writes.
    outputs: Vec<usize>,
    /// Their last values (held while it rests).
    last: Vec<f32>,
    /// The inputs (every value but the outputs) last stepped on.
    inputs: Vec<f32>,
    quiet: u32,
    pub steps: u64,
}

impl Sim {
    fn new(physics: Physics, params: &[Param]) -> Sim {
        let outputs: Vec<usize> = (0..params.len())
            .filter(|&i| physics.controls_parameter(i))
            .collect();
        Sim {
            last: outputs.iter().map(|&i| params[i].default).collect(),
            rig: rig_of(params),
            physics,
            outputs,
            inputs: Vec::new(),
            quiet: 0,
            steps: 0,
        }
    }

    /// Writes the outputs into `values` after `dt` seconds; true while they still move.
    fn step(&mut self, params: &[Param], values: &mut [f32], dt: f32) -> bool {
        let mut inputs = values.to_vec();
        for &o in &self.outputs {
            inputs[o] = 0.0;
        }
        let held = inputs == self.inputs;
        if held && self.quiet >= QUIET {
            for (&o, &v) in self.outputs.iter().zip(&self.last) {
                values[o] = v;
            }
            return false;
        }
        for (r, &v) in self.rig.iter_mut().zip(values.iter()) {
            r.value = v;
        }
        self.physics.update(&mut self.rig, dt);
        self.steps += 1;
        let mut delta = 0.0f32;
        for (k, &o) in self.outputs.iter().enumerate() {
            let v = self.rig[o].value;
            let span = (params[o].max - params[o].min).abs().max(f32::EPSILON);
            delta = delta.max((v - self.last[k]).abs() / span);
            self.last[k] = v;
            values[o] = v;
        }
        self.quiet = if held && delta < SETTLE {
            self.quiet + 1
        } else {
            0
        };
        self.inputs = inputs;
        self.quiet < QUIET
    }
}

/// What this frame's life asks of the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beat {
    /// Something moves from frame to frame (an idle loop, breath, a blink, physics, a pose fade).
    pub moving: bool,
    /// The next moment something starts (a blink), on the surface's clock.
    pub next: Option<f64>,
}

/// The life of one model.
pub struct Alive {
    sim: Option<Sim>,
    idle: Option<(Motion, Option<f64>)>,
    /// The idle motion's parameters and parts (their ids are what its curves name).
    rig: Vec<RigParameter>,
    part_rig: Vec<RigParameter>,
    blinker: Blinker,
    blink: Vec<usize>,
    breath: Option<usize>,
    pose: Option<(Pose3, Vec<usize>)>,
    /// The parts' opacities this frame.
    pub parts: Vec<f32>,
    /// How present the idle loop, breath and blinks are (0..=1), the last input and the last tick.
    presence: f32,
    since: Option<f64>,
    ticked: Option<f64>,
    /// What the files gave that the scene keeps: the expressions, the hit areas, the notes.
    pub extras: Extras,
}

impl Alive {
    /// The life of a model with `params` and parts named `parts` at `part_defaults`, from its `extras`; `eyes` are
    /// the eye channels' parameters, the blink's fallback when the model names no `EyeBlink` group.
    pub fn new(
        params: &[Param],
        parts: &[String],
        part_defaults: Vec<f32>,
        mut extras: Extras,
        eyes: &[usize],
    ) -> Alive {
        let sim = extras.physics.take().map(|p| Sim::new(p, params));
        let idle = extras.idle.take().map(|m| (m, None));
        let blink = if extras.eye_blink.is_empty() {
            eyes.to_vec()
        } else {
            extras.eye_blink.clone()
        };
        let breath = params
            .iter()
            .position(|p| p.id.eq_ignore_ascii_case("ParamBreath") && p.bound);
        let mut parts_now = part_defaults;
        parts_now.resize(parts.len(), 1.0);
        let pose = extras.pose.take().map(|p| {
            let defaults: Vec<f32> = params.iter().map(|p| p.default).collect();
            let shown = p.start(&defaults, &mut parts_now);
            (p, shown)
        });
        Alive {
            sim,
            idle,
            rig: rig_of(params),
            part_rig: parts
                .iter()
                .zip(&parts_now)
                .map(|(id, &o)| RigParameter {
                    id: id.clone(),
                    min: 0.0,
                    max: 1.0,
                    default: o,
                    value: o,
                })
                .collect(),
            blinker: Blinker::new(),
            blink,
            breath,
            pose,
            parts: parts_now,
            presence: 1.0,
            since: None,
            ticked: None,
            extras,
        }
    }

    /// The frame's start at `now`: `input` (a pick, a set, a gaze, a switch) renews the linger; the presence moves
    /// toward 1 within it, toward 0 after it. True while it fades.
    pub fn tick(&mut self, life: &OwnMotions, now: f64, input: bool) -> bool {
        if input || self.since.is_none() {
            self.since = Some(now);
        }
        let since = self.since.unwrap_or(now);
        let target = if (now - since) < f64::from(life.linger_s) {
            1.0
        } else {
            0.0
        };
        let dt = self.ticked.map_or(0.0, |t| (now - t).clamp(0.0, 0.1)) as f32;
        self.ticked = Some(now);
        let step = if FADE_S > 0.0 { dt / FADE_S } else { 1.0 };
        let before = self.presence;
        self.presence = if target > before {
            (before + step).min(target)
        } else {
            (before - step).max(target)
        };
        self.presence != target
    }

    /// How present the idle loop, breath and blinks are now (0..=1).
    pub fn presence(&self) -> f32 {
        self.presence
    }

    /// The model has physics3.
    pub fn has_physics(&self) -> bool {
        self.sim.is_some()
    }

    /// The model has an idle motion.
    pub fn has_idle(&self) -> bool {
        self.idle.is_some()
    }

    /// Physics steps taken.
    pub fn physics_steps(&self) -> u64 {
        self.sim.as_ref().map_or(0, |s| s.steps)
    }

    /// The parameter physics writes.
    pub fn physics_writes(&self, i: usize) -> bool {
        self.sim.as_ref().is_some_and(|s| s.outputs.contains(&i))
    }

    /// The idle motion over `values` (and its part curves over the parts) at `now`; true while it plays.
    pub fn before_picks(&mut self, life: &OwnMotions, values: &mut [f32], now: f64) -> bool {
        let w = self.presence;
        let Some((motion, start)) = self.idle.as_mut().filter(|_| life.motion && w > 0.0) else {
            return false;
        };
        let elapsed = (now - *start.get_or_insert(now)).max(0.0) as f32;
        for (r, &v) in self.rig.iter_mut().zip(values.iter()) {
            r.value = v;
        }
        for (r, &o) in self.part_rig.iter_mut().zip(&self.parts) {
            r.value = o;
        }
        let mut tracks = std::collections::BTreeMap::new();
        motion.apply_all(
            &mut self.rig,
            &mut self.part_rig,
            &mut tracks,
            elapsed,
            true,
            false,
        );
        for (v, r) in values.iter_mut().zip(&self.rig) {
            *v += (r.value - *v) * w;
        }
        for (o, r) in self.parts.iter_mut().zip(&self.part_rig) {
            *o += (r.value - *o) * w;
        }
        true
    }

    /// Blink, breath, physics and the pose over `values` (the picks already on them) after `dt` seconds at `now`.
    pub fn after_picks(
        &mut self,
        life: &OwnMotions,
        params: &[Param],
        values: &mut [f32],
        dt: f32,
        now: f64,
    ) -> Beat {
        let mut beat = Beat::default();
        let w = self.presence;
        if life.blink && !self.blink.is_empty() && w >= 1.0 {
            let (open, blinking) = self.blinker.open(now);
            for &i in &self.blink {
                if let (Some(v), Some(p)) = (values.get_mut(i), params.get(i)) {
                    let low = p.min.min(p.max);
                    *v = low + (*v - low) * open;
                }
            }
            beat.moving |= blinking;
            beat.next = self.blinker.next;
        }
        if life.breath
            && w > 0.0
            && let Some(i) = self.breath
        {
            let p = &params[i];
            let s = 0.5 + 0.5 * (std::f64::consts::TAU * now / BREATH_S).sin() as f32;
            values[i] += (p.min + (p.max - p.min) * s - values[i]) * w;
            beat.moving = true;
        }
        if life.physics
            && let Some(sim) = self.sim.as_mut()
        {
            beat.moving |= sim.step(params, values, dt);
        }
        if let Some((pose, shown)) = self.pose.as_mut() {
            beat.moving |= pose.step(shown, values, &mut self.parts, dt);
        }
        beat
    }
}
