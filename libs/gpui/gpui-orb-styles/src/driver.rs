//! The driver: a state and two signals in, one frame's [`Uniforms`] and "at rest" out (orbkit's `uploadAndDraw`).
//!
//! - Except Liquid's timed profiles, channels glide on vulpine-gpui-motion's analytic [`Spring`]: params, colours, the flow speed and the two
//!   signals. The params, colours and speed share orbkit's `PARAM_EASE` (ω = 4, critically damped), so a state change
//!   cross-fades its look and ramps its motion over the same half second.
//! - Rate params are integrated: `clock += dt × speed × motion × value`, so a new rate changes the speed, never the
//!   phase. The ambient clock (`time`, half real time) and the flow clock (`anim`, its speed following the output
//!   signal) are integrated the same way.
//! - `motion` is this port's one addition: 1 while the state moves, 0 at `Idle`, eased on the same spring; at 0 every
//!   clock stops, so once the springs settle the frame is final and the host stops asking for frames.
//! - Resolution per param (orbkit's order): a pin (uploaded as is, for a host driving the style itself) → an explicit
//!   value → the caller's per-state override → the style's preset → the schema default; the two middle steps merge key
//!   by key, and `Listening` falls back to `Idle`'s presets.

use std::collections::BTreeMap;

use vulpine_gpui_motion::{Easing, Spring, SpringConfig, Tween};

use crate::{hex_rgb, state_chain, OrbState, OrbStyle, Uniforms};
use vulpine_gpui_motion::{siri9::Siri9, voice_env};

/// The longest step a frame takes (orbkit clamps `dt` at 0.05 s, so a stall does not throw the clocks forward).
const MAX_DT: f64 = 0.05;
/// orbkit's `PARAM_EASE`: the critically damped spring's ω for params, colours and the flow speed.
const PARAM_EASE: f64 = 4.0;
/// The signals' ω (orbkit eased them exponentially at a rate of 12 per second).
const LEVEL_EASE: f64 = 12.0;

fn critical(omega: f64) -> SpringConfig {
    SpringConfig::new(omega * omega, 2.0 * omega)
}

/// Retarget at the current sample, including when a voice cuts a transition short.
#[derive(Clone, Copy, Debug)]
enum Glide {
    Elastic(Spring),
    Timed(Tween),
}

impl Glide {
    fn at(value: f64, config: SpringConfig, now: f64) -> Glide {
        Self::Elastic(Spring::new(value, value, 0.0, config, now))
    }

    fn profile(style: &OrbStyle, value: f64, config: SpringConfig, now: f64) -> Self {
        if style.id != "liquid" {
            return Self::at(value, config, now);
        }
        Self::Timed(Tween::new(value, value, now, 0., Easing::EaseInOut))
    }

    fn snap(&mut self, value: f64, now: f64) {
        match self {
            Self::Elastic(s) => *s = Spring::new(value, value, 0.0, s.config(), now),
            Self::Timed(t) => *t = Tween::new(value, value, now, t.duration, t.easing),
        }
    }

    /// The value at `now` heading for `target`, and whether it is there for good.
    fn step(&mut self, target: f64, now: f64) -> (f64, bool) {
        self.follow(target, now, false, 1.)
    }

    fn follow(&mut self, target: f64, now: f64, resting: bool, span: f64) -> (f64, bool) {
        match self {
            Self::Timed(t) => {
                if t.to != target {
                    let from = t.value(now);
                    // orb-states.ts: 220 ms activation, 650 ms release. A full
                    // gesture travels further than the source's optical tweaks.
                    // EaseInOut peaks at 1.725; keep it below 6% per 60 Hz frame.
                    let duration: f64 = if resting { 0.65 } else { 0.22 };
                    let floor = 0.5 * (target - from).abs() / span.max(1e-3);
                    *t = Tween::new(from, target, now, duration.max(floor), t.easing);
                }
                if t.from == t.to || t.is_done(now) {
                    (target, true)
                } else {
                    (t.value(now), false)
                }
            }
            Self::Elastic(s) => {
                if s.target() != target {
                    s.retarget(target, now);
                }
                if s.is_settled(now) {
                    self.snap(target, now);
                    (target, true)
                } else {
                    (s.position(now), false)
                }
            }
        }
    }

    fn value(&self, now: f64) -> f64 {
        match self {
            Self::Elastic(s) => s.position(now),
            Self::Timed(t) => t.value(now),
        }
    }
}

/// The two signals for a frame: `Some` is a live level (the mic, the voice), `None` lets the driver synthesize the
/// state's own (orbkit's `targetVolumes`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Signals {
    pub input: Option<f32>,
    pub output: Option<f32>,
}

/// One frame's request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub state: OrbState,
    pub signals: Signals,
    /// Reduce Motion: every value snaps to its target, the clocks stop and the signals are the state's own at t = 1
    /// (orbkit draws one representative frame and stops).
    pub reduced_motion: bool,
    /// The target's size in pixels.
    pub resolution: [f32; 2],
}

/// What one frame gives the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameOut {
    pub uniforms: Uniforms,
    /// Nothing will change until the request does: the host may stop asking for frames.
    pub settled: bool,
}

/// The caller's retouches of a style, merged key by key over its own presets (orbkit's `params`, `colors`,
/// `statePresets` and `stateColors` props), plus pins for a host that drives the style itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overrides {
    /// Uploaded as is, no glide (an integrated param's pin is its clock).
    pub pins: BTreeMap<String, f32>,
    /// Colours uploaded as is, display values 0..1.
    pub color_pins: BTreeMap<String, [f32; 3]>,
    /// Explicit targets: win over every preset, still glide.
    pub params: BTreeMap<String, f32>,
    pub colors: BTreeMap<String, [f32; 3]>,
    /// Per-state targets over the style's own presets.
    pub state_params: BTreeMap<OrbState, BTreeMap<String, f32>>,
    pub state_colors: BTreeMap<OrbState, BTreeMap<String, [f32; 3]>>,
}

impl Overrides {
    fn param_target(&self, style: &OrbStyle, state: OrbState, key: &str) -> f64 {
        if let Some(v) = self.params.get(key) {
            return f64::from(*v);
        }
        for s in state_chain(state) {
            if let Some(v) = self.state_params.get(s).and_then(|m| m.get(key)) {
                return f64::from(*v);
            }
            if let Some(v) = style
                .presets
                .iter()
                .find(|p| p.state == *s)
                .and_then(|p| p.params.iter().find(|(k, _)| *k == key))
            {
                return f64::from(v.1);
            }
        }
        style
            .params
            .iter()
            .find(|p| p.key == key)
            .map_or(0.0, |p| f64::from(p.default))
    }

    fn color_target(&self, style: &OrbStyle, state: OrbState, key: &str) -> [f32; 3] {
        if let Some(v) = self.colors.get(key) {
            return *v;
        }
        for s in state_chain(state) {
            if let Some(v) = self.state_colors.get(s).and_then(|m| m.get(key)) {
                return *v;
            }
            if let Some(v) = style
                .presets
                .iter()
                .find(|p| p.state == *s)
                .and_then(|p| p.colors.iter().find(|(k, _)| *k == key))
                .and_then(|(_, hex)| hex_rgb(hex))
            {
                return v;
            }
        }
        style
            .colors
            .iter()
            .find(|c| c.key == key)
            .and_then(|c| hex_rgb(c.default))
            .unwrap_or([1.0; 3])
    }
}

/// orbkit's `targetVolumes(state, t)`: the state's own `[input, output]` when no live level is given. `Listening`
/// (this port's) reads as `Idle`; a live mic level is what it is for.
pub fn synth_levels(state: OrbState, t: f64) -> [f32; 2] {
    let c = |v: f64| v.clamp(0.0, 1.0) as f32;
    match state {
        OrbState::Idle | OrbState::Listening => [0.0, 0.3],
        OrbState::Speaking => [
            c(0.65 + (t * 4.8).sin() * 0.22),
            c(0.75 + (t * 3.6).sin() * 0.22),
        ],
        OrbState::Thinking => {
            let base = 0.38 + 0.07 * (t * 0.7).sin();
            let wander = 0.05 * (t * 2.1).sin() * (t * 0.37 + 1.2).sin();
            [c(base + wander), c(0.48 + 0.12 * (t * 1.05 + 0.6).sin())]
        }
    }
}

/// A deterministic start for a clock (orbkit seeds them at random so two orbs never move in step; a fixed seed per
/// style and key keeps captures and tests repeatable while two styles still differ).
fn seed(style: &str, key: &str) -> f64 {
    let h = style
        .bytes()
        .chain(*b"/")
        .chain(key.bytes())
        .fold(0x811c_9dc5u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
        });
    f64::from(h % 10_000) / 100.0
}

/// The id a style's clocks are seeded from: the id it had when its clocks were first seeded. An orbkit style that
/// now goes by its plain name seeds from its old orbkit id ([`crate::ALIASES`]), so the rename moved no clock and no
/// frame.
fn seed_id(id: &str) -> &str {
    crate::registry::ALIASES
        .iter()
        .find(|(_, new)| *new == id)
        .map_or(id, |(old, _)| old)
}

/// orbkit's flow speed for an output level: 0.1 at silence, 1 at full voice.
fn flow_speed(output: f64) -> f64 {
    0.1 + (1.0 - (output - 1.0).powi(2)) * 0.9
}

/// Drives one style: see the module docs.
#[derive(Debug)]
pub struct OrbDriver {
    style: &'static OrbStyle,
    overrides: Overrides,
    params: Vec<Glide>,
    clocks: Vec<f64>,
    colors: Vec<[Glide; 3]>,
    input: Glide,
    output: Glide,
    speed: Glide,
    motion: Glide,
    time: f64,
    anim: f64,
    /// The synthesized signals' clock (orbkit's `tSec`); it runs only while the orb moves.
    elapsed: f64,
    last: Option<f64>,
    started: bool,
    silk: Option<Box<Siri9>>,
}

impl OrbDriver {
    /// A driver for `style`, at rest on `state`'s targets at time `now` (seconds, the caller's clock).
    pub fn new(style: &'static OrbStyle, state: OrbState, now: f64) -> OrbDriver {
        let [i, o] = synth_levels(state, 0.0);
        let motion = if state.rests() { 0.0 } else { 1.0 };
        let mut d = OrbDriver {
            style,
            overrides: Overrides::default(),
            params: Vec::new(),
            clocks: Vec::new(),
            colors: Vec::new(),
            input: Glide::at(
                f64::from(i),
                critical(LEVEL_EASE).with_rest(1e-3, 1e-2),
                now,
            ),
            output: Glide::at(
                f64::from(o),
                critical(LEVEL_EASE).with_rest(1e-3, 1e-2),
                now,
            ),
            speed: Glide::at(
                flow_speed(f64::from(o)),
                critical(PARAM_EASE).with_rest(1e-3, 1e-2),
                now,
            ),
            motion: Glide::at(motion, critical(PARAM_EASE).with_rest(1e-3, 1e-2), now),
            time: 0.0,
            anim: seed(seed_id(style.id), "anim"),
            elapsed: 0.0,
            last: None,
            started: false,
            silk: None,
        };
        d.load_style(state, now);
        d
    }

    pub fn style(&self) -> &'static OrbStyle {
        self.style
    }

    /// Changes the style mid-flight. The shared clocks (`time`, `anim`), the signals, the flow speed and the motion carry
    /// over, so nothing the two styles share jumps; the new style's params start on `state`'s targets.
    pub fn set_style(&mut self, style: &'static OrbStyle, state: OrbState, now: f64) {
        self.style = style;
        self.load_style(state, now);
    }

    pub fn overrides(&self) -> &Overrides {
        &self.overrides
    }

    /// The caller's retouches; a change takes effect (and glides) from the next step.
    pub fn overrides_mut(&mut self) -> &mut Overrides {
        &mut self.overrides
    }

    fn load_style(&mut self, state: OrbState, now: f64) {
        let style = self.style;
        self.silk = (style.id == "wave-silk").then(|| Box::new(Siri9::spawn(20_261_216)));
        self.params = style
            .params
            .iter()
            .map(|p| {
                let target = self.overrides.param_target(style, state, p.key);
                let range = f64::from((p.max - p.min).abs()).max(1e-3);
                Glide::profile(
                    style,
                    target,
                    critical(PARAM_EASE).with_rest(range * 1e-3, range * 1e-2),
                    now,
                )
            })
            .collect();
        let id = seed_id(style.id);
        self.clocks = style.params.iter().map(|p| seed(id, p.key)).collect();
        self.colors = style
            .colors
            .iter()
            .map(|c| {
                let target = self.overrides.color_target(style, state, c.key);
                target.map(|v| {
                    Glide::profile(
                        style,
                        f64::from(v),
                        critical(PARAM_EASE).with_rest(1.0 / 1024.0, 1e-2),
                        now,
                    )
                })
            })
            .collect();
        self.started = false;
    }

    /// One frame at `now` (seconds, the caller's clock; it should not go backwards).
    pub fn step(&mut self, step: &Step, now: f64) -> FrameOut {
        let dt = match self.last {
            Some(last) if now > last => (now - last).min(MAX_DT),
            _ => 1.0 / 60.0,
        };
        self.last = Some(now);
        let style = self.style;
        let mut settled = true;
        let reduced = step.reduced_motion;

        // The signals: live when given, else the state's own (at t = 1 under Reduce Motion, as orbkit's still frame).
        let t = if reduced { 1.0 } else { self.elapsed };
        let [si, so] = synth_levels(step.state, t);
        let (ti, to) = if reduced {
            (si, so)
        } else {
            (
                step.signals.input.unwrap_or(si),
                step.signals.output.unwrap_or(so),
            )
        };
        let (ti, to) = (f64::from(ti.clamp(0.0, 1.0)), f64::from(to.clamp(0.0, 1.0)));
        let motion_target = if step.state.rests() || reduced {
            0.0
        } else {
            1.0
        };

        let (input, output, speed, motion);
        if reduced {
            for (g, v) in [
                (&mut self.input, ti),
                (&mut self.output, to),
                (&mut self.speed, flow_speed(to)),
                (&mut self.motion, 0.0),
            ] {
                g.snap(v, now);
            }
            (input, output, speed, motion) = (ti, to, flow_speed(to), 0.0);
        } else {
            let (i, si) = self.input.step(ti, now);
            let (o, so) = self.output.step(to, now);
            let (s, ss) = self.speed.step(flow_speed(o), now);
            let (m, sm) = self.motion.step(motion_target, now);
            settled &= si && so && ss && sm;
            (input, output, speed, motion) = (i, o, s, m.clamp(0.0, 1.0));
        }
        // Frozen time: the clocks advance only while the orb moves.
        if motion > 0.0 {
            self.elapsed += dt * motion;
            self.time += dt * 0.5 * motion;
            self.anim += dt * speed * motion;
        }

        let mut u = Uniforms::default();
        u.set_resolution(step.resolution);
        u.set_clocks(self.time as f32, self.anim as f32);
        u.set_levels(input as f32, output as f32);

        for (i, def) in style.params.iter().enumerate() {
            if let Some(pin) = self.overrides.pins.get(def.key) {
                u.set_param(i, *pin);
                continue;
            }
            let target = self.overrides.param_target(style, step.state, def.key);
            let value = if reduced {
                self.params[i].snap(target, now);
                target
            } else {
                let (v, s) = self.params[i].follow(
                    target,
                    now,
                    step.state.rests(),
                    f64::from(def.max - def.min),
                );
                settled &= s;
                v
            };
            if def.integrate {
                self.clocks[i] += dt * speed * motion * value;
                u.set_param(i, self.clocks[i] as f32);
            } else {
                u.set_param(i, value as f32);
            }
        }
        for (i, def) in style.colors.iter().enumerate() {
            if let Some(pin) = self.overrides.color_pins.get(def.key) {
                u.set_color(i, *pin);
                continue;
            }
            let target = self.overrides.color_target(style, step.state, def.key);
            let mut rgb = [0.0f32; 3];
            for (k, glide) in self.colors[i].iter_mut().enumerate() {
                let v = if reduced {
                    glide.snap(f64::from(target[k]), now);
                    f64::from(target[k])
                } else {
                    let (v, s) = glide.follow(f64::from(target[k]), now, step.state.rests(), 1.);
                    settled &= s;
                    v
                };
                rgb[k] = v as f32;
            }
            u.set_color(i, rgb);
        }
        if let Some(wave) = &mut self.silk {
            if reduced {
                **wave = Siri9::spawn(20_261_216);
            } else {
                let signal = match step.state {
                    OrbState::Listening => ti,
                    OrbState::Speaking => to,
                    _ => 0.,
                };
                wave.step(dt, f64::from(voice_env::shape(signal as f32, 0.035)));
                settled &= wave.asleep();
                // Only this style reads the tail of the block, after its
                // six public settings. Unused partials keep their zero gain.
                for (i, value) in wave.partials().flatten().enumerate() {
                    u.set_param(style.params.len() + i, value as f32);
                }
            }
        }
        // A still has already snapped every channel on this draw. It needs
        // no follow-up frame, even on a cold launch or a style change.
        let settled = (reduced || self.started) && settled && motion == 0.0;
        self.started = true;
        if settled {
            // The next change starts from a fresh clock, not a 0.05 s jump.
            self.last = None;
        }
        FrameOut {
            uniforms: u,
            settled,
        }
    }

    /// The current flow speed and motion (a test's and a HUD's read).
    pub fn speed_and_motion(&self, now: f64) -> (f64, f64) {
        (self.speed.value(now), self.motion.value(now))
    }
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
