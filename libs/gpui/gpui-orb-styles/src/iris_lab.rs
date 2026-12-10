//! The Iris lab. A lab, not the default: a host that opts in steps a [`Lab`] beside the face and lays its frame over
//! the Iris's uniforms ([`Lab::apply`]); the face, the style and every other host are unchanged, and a lab at its
//! defaults draws the Iris exactly as before.
//!
//! - **Perspective.** The fragment stacks the eye in layers at depths (glass in front, the ring as the body, the
//!   blades, the core deepest), so a yaw or a pitch slides each by its depth. The moves ([`LAB_MOVES`]): the eye turns
//!   toward the speaker while listening and looks up while thinking, nods once when a request is acknowledged
//!   (listening into thinking), leans in (a dolly) while listening and on a wake, then settles back.
//! - **Surfaces** ([`Surface`]): machined metal (the default), ceramic, carbon weave, bioluminescent, holographic film.
//! - **Moods** ([`Temper`]): presets of palette, pupil size, motion speed and glimmer.
//! - **Effects**, one element each: a lens flare on the glass, caustics in the core, a ring of scan-light across the
//!   blades once as the eye starts to speak.
//!
//! Like the face, nothing loops without a signal: the moves are one-shots and tweens of 120 to 400 ms a segment on
//! named easings, the caustics' clock runs only while the eye moves (any phase but idle), and a lab at rest asks for
//! no frame. Under Reduce Motion every pose lands at once and the one-shots do not play.

use crate::face::iris::{Move, Shot, Tween, EASE_IN_OUT_SINE, EASE_OUT_CUBIC};
use crate::face::{muted, Phase};
use crate::{hex_rgb, Uniforms, IRIS};

/// The surface the blades and the ring are made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Surface {
    #[default]
    Machined,
    Ceramic,
    Carbon,
    Bioluminescent,
    Holographic,
}

impl Surface {
    pub const ALL: [Surface; 5] = [
        Surface::Machined,
        Surface::Ceramic,
        Surface::Carbon,
        Surface::Bioluminescent,
        Surface::Holographic,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Surface::Machined => "machined metal",
            Surface::Ceramic => "ceramic",
            Surface::Carbon => "carbon weave",
            Surface::Bioluminescent => "bioluminescent",
            Surface::Holographic => "holographic film",
        }
    }

    /// The fragment's `texture` value.
    pub fn index(self) -> f32 {
        Surface::ALL.iter().position(|s| *s == self).unwrap_or(0) as f32
    }
}

/// The thinking reticle's variant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Reticle {
    /// Three lit arcs surging round the core, never holding (the default).
    #[default]
    Arcs,
    /// "Reticulating splines": a target lock in the lock red, a head gliding round the fibres with a comet tail, its
    /// laps tightening until it hands off to the speaking lock with one flash (`face::iris::reticle`).
    Splines,
}

impl Reticle {
    pub const ALL: [Reticle; 2] = [Reticle::Arcs, Reticle::Splines];

    /// The name a person sees.
    pub fn word(self) -> &'static str {
        match self {
            Reticle::Arcs => "three arcs",
            Reticle::Splines => "Reticulating splines",
        }
    }

    /// The command key (`iris reticle arcs|splines`).
    pub fn key(self) -> &'static str {
        match self {
            Reticle::Arcs => "arcs",
            Reticle::Splines => "splines",
        }
    }

    pub fn from_key(key: &str) -> Option<Reticle> {
        Reticle::ALL.into_iter().find(|r| r.key() == key)
    }
}

/// A mood: the palette, how far the pupil opens beyond its pose, how fast the face moves, how much it glimmers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoodPreset {
    pub ink: &'static str,
    pub ember: &'static str,
    pub open: f32,
    pub speed: f64,
    pub glimmer: f32,
    pub why: &'static str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Temper {
    /// The Iris's own steady amber, as it is by default.
    #[default]
    Steady,
    Calm,
    Alert,
    Curious,
    Sleepy,
    Playful,
    Wary,
}

impl Temper {
    pub const ALL: [Temper; 7] = [
        Temper::Steady,
        Temper::Calm,
        Temper::Alert,
        Temper::Curious,
        Temper::Sleepy,
        Temper::Playful,
        Temper::Wary,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Temper::Steady => "steady",
            Temper::Calm => "calm",
            Temper::Alert => "alert",
            Temper::Curious => "curious",
            Temper::Sleepy => "sleepy",
            Temper::Playful => "playful",
            Temper::Wary => "wary",
        }
    }

    pub fn preset(self) -> MoodPreset {
        let p = |ink, ember, open, speed, glimmer, why| MoodPreset {
            ink,
            ember,
            open,
            speed,
            glimmer,
            why,
        };
        match self {
            Temper::Steady => p("#e8c48c", "#b47830", 0.0, 1.0, 1.0, "the Iris as it is"),
            Temper::Calm => p(
                "#a8cbe8",
                "#3e6a96",
                -0.04,
                0.8,
                0.8,
                "cool blue, a little narrower, slower",
            ),
            Temper::Alert => p(
                "#fff0c0",
                "#e0a020",
                0.12,
                1.3,
                1.3,
                "bright gold, wide open, quick",
            ),
            Temper::Curious => p(
                "#c8f0a0",
                "#5aa040",
                0.06,
                1.1,
                1.2,
                "fresh green, open, lively glints",
            ),
            Temper::Sleepy => p(
                "#c4b0e8",
                "#5a4890",
                -0.14,
                0.6,
                0.5,
                "dusk violet, heavy-lidded, slow, dim",
            ),
            Temper::Playful => p(
                "#ffb8d8",
                "#e0508a",
                0.04,
                1.4,
                1.5,
                "pink, quick, extra sparkle",
            ),
            Temper::Wary => p(
                "#ff9a70",
                "#a83018",
                -0.1,
                1.0,
                0.7,
                "ember red, narrowed, guarded",
            ),
        }
    }
}

/// The lab's moves (the receipt prints this table beside the face's).
pub const LAB_MOVES: [Move; 6] = [
    Move {
        name: "look toward the speaker",
        element: "the whole eye (yaw and pitch, each layer sliding by its depth)",
        trigger: "a change of phase: toward the speaker while listening, up while thinking, back while speaking",
        segments: &[(0.32, "easeOutCubic")],
        why: "a turn of the head says who it attends to; the parallax sells the eye as an object, not a picture",
    },
    Move {
        name: "nod",
        element: "the whole eye (pitch)",
        trigger: "listening into thinking: the request acknowledged",
        segments: &[(0.16, "easeOutCubic"), (0.24, "easeInOutSine")],
        why: "one small dip reads as 'got it' before the work starts",
    },
    Move {
        name: "lean in",
        element: "the whole eye (z dolly)",
        trigger: "listening (in 280 ms, back in 360 ms), and a wake (a one-shot)",
        segments: &[(0.28, "easeOutCubic"), (0.36, "easeInOutSine")],
        why: "coming closer while you speak is attention you can feel",
    },
    Move {
        name: "scan-light",
        element: "the blades",
        trigger: "the eye starting to speak (with the effect on)",
        segments: &[(0.4, "easeInOutSine")],
        why: "a ring of light leaving the pupil marks the first word",
    },
    Move {
        name: "reticulating splines",
        element: "the core's fibres (behind the blades)",
        trigger: "the thinking phase, with the Reticulating splines chosen: a target lock sweeping round the fibres \
                  (face::iris::reticle), handing off to the speaking lock with one flash",
        segments: &[(0.24, "easeOutCubic")],
        why: "a loading spinner in red, read as a sci-fi target being acquired: a gliding \
              head, a comet tail, laps from 1.8 s tightening to 1.05 s, a fibre lit at most once a second",
    },
    Move {
        name: "caustics",
        element: "the core",
        trigger: "any phase but idle (with the effect on); the clock stops at idle",
        segments: &[(0.24, "easeOutCubic")],
        why: "light moving through the fibres while the eye works; still at rest",
    },
];

/// One frame of the lab: the pose and the effects' state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabFrame {
    pub yaw: f32,
    pub pitch: f32,
    pub dolly: f32,
    pub scan_at: f32,
    pub scan_amt: f32,
    pub caustic_t: f32,
    pub caustic_amt: f32,
    pub settled: bool,
}

/// The pose a phase looks for: yaw, pitch (radians; pitch down is positive), dolly.
fn pose(phase: Phase, awake: bool) -> [f64; 3] {
    if !awake {
        return [0.0, 0.0, 0.0];
    }
    match phase {
        Phase::Listening | Phase::Armed => [0.22, 0.05, 0.9],
        Phase::Thinking => [-0.12, -0.1, 0.0],
        Phase::Speaking => [0.08, 0.0, 0.0],
        Phase::Idle => [0.0, 0.0, 0.0],
    }
}

/// The lab's state: its choices and its motion.
#[derive(Clone, Debug)]
pub struct Lab {
    pub surface: Surface,
    pub mood: Temper,
    pub flare: bool,
    pub caustics: bool,
    pub scan: bool,
    /// The perspective moves (off: the eye faces front).
    pub moves: bool,
    /// The thinking reticle's variant.
    pub reticle: Reticle,
    phase: Option<(Phase, bool)>,
    yaw: Tween,
    pitch: Tween,
    dolly: Tween,
    nod: Option<Shot>,
    lean: Option<Shot>,
    scan_start: Option<f64>,
    caustic: Tween,
    caustic_t: f64,
    clock: f64,
    last: Option<f64>,
    stepped: Option<f64>,
}

impl Default for Lab {
    fn default() -> Lab {
        Lab {
            surface: Surface::default(),
            mood: Temper::default(),
            flare: false,
            caustics: false,
            scan: false,
            moves: true,
            reticle: Reticle::Arcs,
            phase: None,
            yaw: Tween::at(0.0, 0.32, EASE_OUT_CUBIC),
            pitch: Tween::at(0.0, 0.32, EASE_OUT_CUBIC),
            dolly: Tween::at(0.0, 0.28, EASE_OUT_CUBIC),
            nod: None,
            lean: None,
            scan_start: None,
            caustic: Tween::at(0.0, 0.24, EASE_OUT_CUBIC),
            caustic_t: 0.0,
            clock: 0.0,
            last: None,
            stepped: None,
        }
    }
}

impl Lab {
    /// A lab in `surface` and `mood`, the moves on and no effect, at rest.
    pub fn new(surface: Surface, mood: Temper) -> Lab {
        Lab {
            surface,
            mood,
            ..Lab::default()
        }
    }

    /// The same choices, at rest (a replayed play starts from here).
    pub fn fresh(&self) -> Lab {
        Lab {
            surface: self.surface,
            mood: self.mood,
            flare: self.flare,
            caustics: self.caustics,
            scan: self.scan,
            moves: self.moves,
            reticle: self.reticle,
            ..Lab::default()
        }
    }

    /// The scan-light, once, from `now` (whether or not it is on for the eye's speaking).
    pub fn fire_scan(&mut self, now: f64) {
        self.scan_start = Some(now);
    }

    /// The face's clock under the mood's speed: a host steps the face at `face_time(now)` instead of `now`.
    pub fn face_time(&mut self, now: f64) -> f64 {
        if self.last.is_none() {
            // The lab's clock starts where the host's is, so a face already running never steps back.
            self.clock = now;
        }
        let dt = self.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.1));
        self.last = Some(now);
        self.clock += dt * self.mood.preset().speed;
        self.clock
    }

    /// One frame at `now` (seconds) for the face's phase and whether the eye is awake (behind an open shutter).
    pub fn step(&mut self, phase: Phase, awake: bool, now: f64, reduced_motion: bool) -> LabFrame {
        let target = if self.moves {
            pose(phase, awake)
        } else {
            [0.0; 3]
        };
        let was = self.phase.replace((phase, awake));
        let dt = self
            .stepped
            .replace(now)
            .map_or(0.0, |l| (now - l).clamp(0.0, 0.05));
        if reduced_motion {
            self.yaw.land(target[0]);
            self.pitch.land(target[1]);
            self.dolly.land(target[2]);
            (self.nod, self.lean, self.scan_start) = (None, None, None);
            self.caustic.land(0.0);
        } else {
            if let Some((was_phase, was_awake)) = was
                && self.moves
            {
                if was_phase != phase
                    && matches!(was_phase, Phase::Listening | Phase::Armed)
                    && phase == Phase::Thinking
                {
                    self.nod = Some(Shot {
                        start: now,
                        hold: 0.0,
                        lead: (0.0, 0.0),
                        from: 0.0,
                        peak: 0.2,
                        rise: (0.16, EASE_OUT_CUBIC),
                        fall: (0.24, EASE_IN_OUT_SINE),
                    });
                }
                if awake && !was_awake {
                    self.lean = Some(Shot {
                        start: now,
                        hold: 0.0,
                        lead: (0.0, 0.0),
                        from: 0.0,
                        peak: 0.8,
                        rise: (0.16, EASE_OUT_CUBIC),
                        fall: (0.36, EASE_IN_OUT_SINE),
                    });
                }
            }
            if self.scan
                && phase == Phase::Speaking
                && was.is_some_and(|(p, _)| p != Phase::Speaking)
            {
                self.scan_start = Some(now);
            }
            self.yaw.toward(target[0], now);
            self.pitch.toward(target[1], now);
            let (seconds, easing) = if target[2] > self.dolly.value(now) {
                (0.28, EASE_OUT_CUBIC)
            } else {
                (0.36, EASE_IN_OUT_SINE)
            };
            self.dolly.toward_with(target[2], now, seconds, easing);
            let on = self.caustics && phase != Phase::Idle;
            self.caustic.toward(if on { 1.0 } else { 0.0 }, now);
            if self.caustic.value(now) > 0.0 {
                self.caustic_t += dt * self.mood.preset().speed;
            }
        }
        for shot in [&mut self.nod, &mut self.lean] {
            if shot.is_some_and(|s| s.done(now)) {
                *shot = None;
            }
        }
        let (scan_at, scan_amt) = match self.scan_start {
            Some(start) if now - start < 0.4 => {
                let t = ((now - start) / 0.4).clamp(0.0, 1.0);
                (
                    EASE_IN_OUT_SINE.apply(t) as f32,
                    (std::f64::consts::PI * t).sin() as f32,
                )
            }
            _ => {
                self.scan_start = None;
                (0.0, 0.0)
            }
        };
        let shot = |s: &Option<Shot>| s.as_ref().map_or(0.0, |s| s.value(now));
        LabFrame {
            yaw: self.yaw.value(now) as f32,
            pitch: (self.pitch.value(now) + shot(&self.nod)) as f32,
            dolly: (self.dolly.value(now) + shot(&self.lean)) as f32,
            scan_at,
            scan_amt,
            caustic_t: self.caustic_t as f32,
            caustic_amt: self.caustic.value(now) as f32,
            settled: self.yaw.done(now)
                && self.pitch.done(now)
                && self.dolly.done(now)
                && self.caustic.done(now)
                && self.caustic.value(now) == 0.0
                && self.nod.is_none()
                && self.lean.is_none()
                && self.scan_start.is_none(),
        }
    }

    /// The shutter follows the lean: its lens grows with the dolly as the Iris's does (a tilt is not followed: the
    /// shutter plays at wake and sleep, when the eye faces front).
    pub fn apply_shutter(&self, f: &LabFrame, sh: &mut crate::shutter::ShutterUniforms) {
        let k = 1.0 + 0.1 * f.dolly;
        for i in [4, 5, 6] {
            sh.0[i] *= k;
        }
    }

    /// Lays the frame over the Iris's uniforms (from `OrbFace::step` for the Iris): the pose, the surface, the
    /// mood's palette (under the face's mic-off fade), pupil and glimmer, the effects.
    pub fn apply(&self, f: &LabFrame, u: &mut Uniforms) {
        let set = |u: &mut Uniforms, key: &str, v: f32| {
            if let Some(i) = IRIS.param_index(key) {
                u.set_param(i, v);
            }
        };
        let get = |u: &Uniforms, key: &str| IRIS.param_index(key).map_or(0.0, |i| u.param(i));
        let m = self.mood.preset();
        set(u, "tilt_x", f.yaw);
        set(u, "tilt_y", f.pitch);
        set(u, "dolly", f.dolly);
        set(u, "texture", self.surface.index());
        set(u, "glimmer", m.glimmer);
        set(u, "flare", if self.flare { 0.8 } else { 0.0 });
        set(u, "caustic", 0.8 * f.caustic_amt);
        set(u, "lab_time", f.caustic_t);
        set(u, "scan_at", f.scan_at);
        set(u, "scan_amt", f.scan_amt);
        set(
            u,
            "ret_style",
            if self.reticle == Reticle::Splines {
                1.0
            } else {
                0.0
            },
        );
        let open = get(u, "open");
        set(
            u,
            "open",
            (open + m.open * (1.0 - get(u, "grey"))).clamp(0.0, 1.15),
        );
        let grey = get(u, "grey");
        for (i, hex) in [m.ink, m.ember].into_iter().enumerate() {
            let c = hex_rgb(hex).unwrap_or([1.0; 3]);
            let g = muted(c);
            u.set_color(i, std::array::from_fn(|j| c[j] + (g[j] - c[j]) * grey));
        }
    }
}

#[cfg(test)]
#[path = "iris_lab_tests.rs"]
mod tests;
