//! The classic disc's face: the port of the Glyph's `Orb.tsx` drive. Every input the page's disc reads
//! (`OrbFaceProps`), Reduce Motion (`stepOrbDrive`'s still branch), the colours eased toward their targets over 0.3 s
//! and greyed with the mic off, the theme look's pose scales (`applyOrbLook`). The energy, the swell and the core glide
//! on vulpine-gpui-motion's analytic spring; the drive pins every param of the registry's `classic` style each frame.
//!
//! It is one half of [`super::OrbFace`], the one way every host draws an orb; a host never steps it directly.

use vulpine_gpui_motion::{Spring, SpringConfig};

use super::{FaceInputs, Phase};
use crate::{Uniforms, CLASSIC};

// ---------------------------------------------------------------- the drive (Orb.tsx)

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Level {
    Mic,
    Voice,
    None,
}

/// `OrbPose`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    energy: f64,
    energy_gain: f64,
    swell: f64,
    swell_gain: f64,
    core: f64,
    core_gain: f64,
    flow: f64,
    flow_gain: f64,
    spin: f64,
    breathe: bool,
    pub(crate) level: Level,
    grey: f64,
    /// 1 while it thinks (one ridge ticks round the fan; the look's thinking, in place of the breath of light).
    furl: f64,
    /// 1 while it speaks: the plate's own voice pleats it whole (a voice heard pleats it a little).
    say: f64,
}

fn base(energy: f64, swell: f64, core: f64) -> Pose {
    Pose {
        energy,
        energy_gain: 0.0,
        swell,
        swell_gain: 0.0,
        core,
        core_gain: 0.0,
        flow: 0.0,
        flow_gain: 0.0,
        spin: 0.0,
        breathe: false,
        level: Level::None,
        grey: 0.0,
        furl: 0.0,
        say: 0.0,
    }
}

/// `orbPose(phase, audioEnabled, reducedMotion)`.
pub fn pose(phase: Phase, audio_enabled: bool, reduced_motion: bool) -> Pose {
    if !audio_enabled {
        return Pose {
            grey: 1.0,
            ..base(0.3, 0.08, 0.04)
        };
    }
    // `still`: Reduce Motion keeps the pose's levels and drops every motion and level gain.
    let still = |p: Pose| {
        if reduced_motion {
            Pose {
                energy_gain: 0.0,
                swell_gain: 0.0,
                core_gain: 0.0,
                flow: 0.0,
                flow_gain: 0.0,
                spin: 0.0,
                breathe: false,
                level: Level::None,
                ..p
            }
        } else {
            p
        }
    };
    match phase {
        Phase::Listening => still(Pose {
            energy_gain: 0.3,
            swell_gain: 0.55,
            core_gain: 0.5,
            flow: 0.35,
            flow_gain: 0.5,
            spin: 0.14,
            level: Level::Mic,
            ..base(0.62, 0.3, 0.46)
        }),
        Phase::Armed => still(Pose {
            energy_gain: 0.2,
            swell_gain: 0.45,
            core_gain: 0.34,
            flow: 0.55,
            flow_gain: 0.5,
            spin: 0.22,
            level: Level::Mic,
            ..base(0.9, 0.5, 0.8)
        }),
        Phase::Thinking => still(Pose {
            flow: 1.5,
            spin: 0.9,
            breathe: true,
            furl: 1.0,
            ..base(0.5, 0.18, 0.24)
        }),
        Phase::Speaking => still(Pose {
            energy_gain: 0.25,
            swell_gain: 0.3,
            core_gain: 0.5,
            flow: 0.5,
            flow_gain: 0.9,
            spin: 0.26,
            level: Level::Voice,
            say: 1.0,
            ..base(0.8, 0.34, 0.5)
        }),
        Phase::Idle => base(0.34, 0.12, 0.05),
    }
}

/// A theme's `[orb.classic]` pose scales (`OrbLook`, orbLook.ts); the radius and the rim are the page's CSS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseScales {
    pub energy_scale: f64,
    pub swell_scale: f64,
    pub core_scale: f64,
    pub flow_scale: f64,
    pub spin_scale: f64,
    pub level_gain: f64,
}

impl PoseScales {
    /// `DEFAULT_ORB_LOOK`'s scales: today's look.
    pub const DEFAULT: PoseScales = PoseScales {
        energy_scale: 1.0,
        swell_scale: 1.0,
        core_scale: 1.0,
        flow_scale: 1.0,
        spin_scale: 1.0,
        level_gain: 1.0,
    };
}

/// `applyOrbLook(pose, look)`: brightness, swell and core scale, the level gains scale, flow and spin speed up or slow
/// down; mic off (grey) keeps its still pose.
pub fn apply_look(p: Pose, look: Option<&PoseScales>) -> Pose {
    let Some(l) = look else { return p };
    if p.grey >= 1.0 {
        return p;
    }
    Pose {
        energy: p.energy * l.energy_scale,
        energy_gain: p.energy_gain * l.level_gain,
        swell: p.swell * l.swell_scale,
        swell_gain: p.swell_gain * l.level_gain,
        core: p.core * l.core_scale,
        core_gain: p.core_gain * l.level_gain,
        flow: p.flow * l.flow_scale,
        flow_gain: p.flow_gain * l.flow_scale * l.level_gain,
        spin: p.spin * l.spin_scale,
        ..p
    }
}

pub(crate) fn level(source: Level, input: f64, output: f64) -> f64 {
    let raw = match source {
        Level::Mic => input,
        Level::Voice => output,
        Level::None => 0.0,
    };
    if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The disc's radius over the canvas's half-height: a `circleGeometry` of 3.5 seen by R3F's default camera (fov 75,
/// at z 5).
pub fn disc_radius() -> f32 {
    (3.5 / (5.0 * (37.5f64.to_radians()).tan())) as f32
}

/// The classic disc's quiet step, seconds. Listening in a quiet room, all that moves is the steady drift of its flow
/// and turn; a host may then draw it this often in place of every display frame (`OrbFace::slow_step`, `crate::quiet`).
/// The rate is the slowest at which the drift reads as it does on every frame (`quiet_step_tests`: held no further from
/// the every-frame picture than the Iris on its chosen step).
///
/// 15 a second (it was 12): the leaves' shuffle moves more of the picture each step than the old drift did, and at 12
/// the stepped picture stood 0.420 levels off the every-frame one against the Iris's 0.396.
///
/// 30 a second: the Fold's wings re-aim in about a second, and on a slower step a re-aim stands further off the
/// every-frame picture than the bar (0.809 levels at 20 pictures a second against the Iris's 0.396).
pub const QUIET_STEP_S: f64 = 1.0 / 30.0;
/// The longest stretch one step of the drift covers, seconds (a quarter second, the longest step `crate::quiet`
/// admits): a host on the quiet step keeps real time; a longer gap (a window hidden, a machine asleep) is not played
/// back.
pub const QUIET_LONGEST_S: f64 = 0.25;
/// How near its pose's rate the flow and the turn run to count as steady drift (their ease leaves a tail).
const DRIFT_EPS: f64 = 0.002;

/// An exponential ease (`useOrbDriver`'s): the level, the flow, the spin and the grey still use it.
pub(crate) fn approach(value: f64, target: f64, dt: f64, tau: f64) -> f64 {
    value + (target - value) * (1.0 - (-dt / tau).exp())
}

/// A critically damped vulpine-gpui-motion spring with the feel of an exponential ease of `tau` seconds (63 % of the
/// way at about the same time), at rest within `delta`.
pub(crate) fn spring_config(tau: f64, delta: f64) -> SpringConfig {
    let omega = 2.15 / tau;
    SpringConfig::new(omega * omega, 2.0 * omega).with_rest(delta, delta * 10.0)
}

/// The pose's ease toward its levels (`approach(.., 0.22)` on the page).
const EASE: (f64, f64) = (0.22, 0.002);
/// The value's follow of the ease plus the level's gain (`approach(.., 0.08)` on the page).
const FOLLOW: (f64, f64) = (0.08, 0.003);

/// The level's own follow, a little softer than the pose's (a syllable's attack is a tenth of a second; on the 0.08 s
/// follow the pinned level stepped 0.0601 of its range in one 60 Hz frame at a change of state).
const VOICE: (f64, f64) = (0.11, 0.003);

/// A value on a spring: retargeted when its target moves (the velocity carries over), snapped to it once the spring
/// has settled for good (its energy test), which is what lets the face come to rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sprung(Spring);

impl Sprung {
    pub(crate) fn at(value: f64, (tau, delta): (f64, f64)) -> Sprung {
        Sprung(Spring::new(
            value,
            value,
            0.0,
            spring_config(tau, delta),
            0.0,
        ))
    }

    /// The value at `now`, without stepping it.
    pub(crate) fn position(&self, now: f64) -> f64 {
        self.0.position(now)
    }

    pub(crate) fn snap(&mut self, value: f64, now: f64) {
        self.0 = Spring::new(value, value, 0.0, self.0.config(), now);
    }

    /// The value at `now` heading for `target`, and whether it is there for good.
    pub(crate) fn to(&mut self, target: f64, now: f64) -> (f64, bool) {
        if self.0.target() != target {
            self.0.retarget(target, now);
        }
        if self.0.is_settled(now) {
            self.snap(target, now);
            (target, true)
        } else {
            (self.0.position(now), false)
        }
    }
}

/// `OrbDrive`, with the energy, the swell and the core on springs (vulpine-gpui-motion) where the page eases them
/// exponentially.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbDrive {
    level: f64,
    energy: f64,
    energy_ease: Sprung,
    energy_spring: Sprung,
    swell: f64,
    swell_ease: Sprung,
    swell_spring: Sprung,
    core: f64,
    core_ease: Sprung,
    core_spring: Sprung,
    flow: f64,
    spin: f64,
    grey: f64,
    breath: f64,
    time: f64,
    rotation: f64,
    /// The pose's steady brightness, reach and hub (the eases, before the level's gain and the breath) and the furl,
    /// which the fragment reads so a voice and thinking move the leaves and never the disc's light.
    calm: f64,
    open: f64,
    glow: f64,
    furl: f64,
    /// Speaking, eased (the fragment's `say`).
    say: f64,
    /// The level on the follow spring (it starts from rest, so the pinned value never pops at a state change).
    voice: f64,
    voice_spring: Sprung,
    /// The springs' clock: the sum of the steps' `dt`.
    clock: f64,
    /// The last step moved only the steady drift (the flow and the turn at their pose's rates): everything else had
    /// landed.
    drifting: bool,
}

impl OrbDrive {
    /// `createOrbDrive`.
    pub fn new(p: &Pose) -> OrbDrive {
        OrbDrive {
            level: 0.0,
            energy: p.energy,
            energy_ease: Sprung::at(p.energy, EASE),
            energy_spring: Sprung::at(p.energy, FOLLOW),
            swell: p.swell,
            swell_ease: Sprung::at(p.swell, EASE),
            swell_spring: Sprung::at(p.swell, FOLLOW),
            core: p.core,
            core_ease: Sprung::at(p.core, EASE),
            core_spring: Sprung::at(p.core, FOLLOW),
            flow: 0.0,
            spin: 0.0,
            grey: p.grey,
            breath: 0.0,
            time: 0.0,
            rotation: 0.0,
            calm: p.energy,
            open: p.swell,
            glow: p.core,
            furl: p.furl,
            say: p.say,
            voice: 0.0,
            voice_spring: Sprung::at(0.0, VOICE),
            clock: 0.0,
            drifting: false,
        }
    }

    /// `stepOrbDrive`: true once the face is at rest. Under Reduce Motion the face takes its pose at once.
    pub fn step(&mut self, p: &Pose, input: f64, output: f64, dt: f64, reduced: bool) -> bool {
        let target = level(p.level, input, output);
        self.clock += dt;
        let now = self.clock;
        if reduced {
            for (s, v) in [
                (&mut self.energy_ease, p.energy),
                (&mut self.energy_spring, p.energy),
                (&mut self.swell_ease, p.swell),
                (&mut self.swell_spring, p.swell),
                (&mut self.core_ease, p.core),
                (&mut self.core_spring, p.core),
            ] {
                s.snap(v, now);
            }
            (self.level, self.energy, self.swell, self.core) = (0.0, p.energy, p.swell, p.core);
            (self.flow, self.spin, self.grey, self.breath) = (0.0, 0.0, p.grey, 0.0);
            (self.calm, self.open, self.glow, self.furl) = (p.energy, p.swell, p.core, p.furl);
            self.say = p.say;
            self.voice_spring.snap(0.0, now);
            self.voice = 0.0;
            self.drifting = false;
            return true;
        }
        let tau_level = if target > self.level { 0.1 } else { 0.26 };
        self.level = approach(self.level, target, dt, tau_level);
        let (energy_ease, e1) = self.energy_ease.to(p.energy, now);
        let (swell_ease, s1) = self.swell_ease.to(p.swell, now);
        let (core_ease, c1) = self.core_ease.to(p.core, now);
        let (energy, e2) = self
            .energy_spring
            .to(energy_ease + p.energy_gain * self.level, now);
        let (swell, s2) = self
            .swell_spring
            .to(swell_ease + p.swell_gain * self.level, now);
        let (core, c2) = self
            .core_spring
            .to(core_ease + p.core_gain * self.level, now);
        (self.energy, self.swell, self.core) = (energy, swell, core);
        (self.calm, self.open, self.glow) = (energy_ease, swell_ease, core_ease);
        let (voice, v2) = self.voice_spring.to(self.level, now);
        self.voice = voice;
        self.furl = approach(self.furl, p.furl, dt, 0.5);
        if (self.furl - p.furl).abs() < 0.002 {
            self.furl = p.furl;
        }
        self.say = approach(self.say, p.say, dt, 0.3);
        if (self.say - p.say).abs() < 0.002 {
            self.say = p.say;
        }
        self.flow = approach(self.flow, p.flow + p.flow_gain * self.level, dt, 0.45);
        self.spin = approach(self.spin, p.spin, dt, 0.6);
        if p.flow == 0.0 && self.flow < 0.004 {
            self.flow = 0.0;
        }
        if p.spin == 0.0 && self.spin < 0.004 {
            self.spin = 0.0;
        }
        self.grey = approach(self.grey, p.grey, dt, 0.3);
        // The grey lands on its target (it used to be called landed 0.003 short and kept easing: unseen on a pale pair,
        // a step of a dark ink's display value on a deep one, drawn after the face said it rested).
        if (self.grey - p.grey).abs() < 0.003 {
            self.grey = p.grey;
        }
        self.time += self.flow * dt;
        // The turn is not wrapped: it feeds the wobble's clock (`animation`), which a wrap ran back by 0.31 once a turn
        // (a jolt of the rim). f64 holds days of turning.
        self.rotation += self.spin * dt;
        if p.breathe || self.breath != 0.0 {
            self.breath += dt * ((std::f64::consts::PI * 2.0) / 2.8);
            if !p.breathe && self.breath.cos() > 0.995 {
                self.breath = 0.0;
            } else if self.breath > std::f64::consts::PI * 2.0 {
                self.breath -= std::f64::consts::PI * 2.0;
            }
        }
        // The springs' own settle test (their energy, so a spring sweeping through its target is not called at rest)
        // stands for the page's distance checks on the energy, the swell and the core.
        let landed = (self.level - target).abs() < 0.002
            && e1
            && s1
            && c1
            && e2
            && s2
            && c2
            && (self.grey - p.grey).abs() < 0.003
            && self.furl == p.furl
            && self.say == p.say
            && v2
            && !p.breathe
            && self.breath == 0.0;
        let settled = landed && self.flow == 0.0 && self.spin == 0.0;
        // With everything else landed, the flow and the turn running steady at their pose's rates are the drift a quiet
        // room shows (listening, nobody talking): the face is not at rest, but it reads the same on a slower step.
        self.drifting = landed
            && !settled
            && (self.flow - (p.flow + p.flow_gain * self.level)).abs() < DRIFT_EPS
            && (self.spin - p.spin).abs() < DRIFT_EPS;
        settled
    }

    /// Whether the last step moved only the steady drift ([`DiscMotion::drifting`]).
    pub fn drifting(&self) -> bool {
        self.drifting
    }

    /// `orbBreath`: the 0..1 breath wave.
    pub fn breath_wave(&self) -> f64 {
        if self.breath != 0.0 {
            0.5 - 0.5 * self.breath.cos()
        } else {
            0.0
        }
    }
}

// ---------------------------------------------------------------- the page's integer arithmetic

/// `splitmix32(seed)`: the generator the page draws the petal offsets from.
pub fn splitmix32(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x9e37_79b9);
        let mut t = a ^ (a >> 16);
        t = t.wrapping_mul(0x21f0_aaad);
        t ^= t >> 15;
        t = t.wrapping_mul(0x735a_2d97);
        t ^= t >> 15;
        f64::from(t) / 4_294_967_296.0
    }
}

/// The seven petal offsets (`ClassicScene`'s `offsets` for `seed`; OrbUI's disc is seed 1000).
pub fn petal_offsets(seed: u32) -> [f32; 7] {
    let mut random = splitmix32(seed);
    std::array::from_fn(|_| (random() * std::f64::consts::PI * 2.0) as f32)
}

/// An sRGB colour as three's linear working values (`new THREE.Color("#ff7a3d")` with colour management on).
pub fn linear(rgb: [u8; 3]) -> [f32; 3] {
    rgb.map(|c| {
        let c = f64::from(c) / 255.0;
        let l = if c < 0.04045 {
            c * 0.0773993808
        } else {
            (c * 0.9478672986 + 0.0521327014).powf(2.4)
        };
        l as f32
    })
}

/// A linear working value back to its sRGB display value, the classic style's colour uniform (its fragment makes
/// it linear again, as every style's colours arrive as display values).
pub fn display(linear: [f32; 3]) -> [f32; 3] {
    linear.map(|l| {
        let l = f64::from(l.max(0.0));
        let c = if l <= 0.0031308 {
            l * 12.92
        } else {
            1.055 * l.powf(1.0 / 2.4) - 0.055
        };
        c as f32
    })
}

/// `ORB_WARM_GREY`, the colour the face fades to with the mic off.
pub const WARM_GREY: [u8; 3] = [0x76, 0x6f, 0x64];

// ---------------------------------------------------------------- the disc's colours and uniforms

/// The colours as `useOrbDriver` eases them: toward the targets over 0.3 s, then the mic-off grey on top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EasedColors {
    c1: [f32; 3],
    c2: [f32; 3],
}

impl EasedColors {
    pub fn new(targets: [[u8; 3]; 2]) -> EasedColors {
        EasedColors {
            c1: linear(targets[0]),
            c2: linear(targets[1]),
        }
    }

    /// One frame toward `targets`; true once they are there (within the page's 0.006).
    pub fn step(&mut self, targets: [[u8; 3]; 2], dt: f64, reduced: bool) -> bool {
        let (t1, t2) = (linear(targets[0]), linear(targets[1]));
        if reduced {
            (self.c1, self.c2) = (t1, t2);
            return true;
        }
        let k = (1.0 - (-dt / 0.3).exp()) as f32;
        for i in 0..3 {
            self.c1[i] += (t1[i] - self.c1[i]) * k;
            self.c2[i] += (t2[i] - self.c2[i]) * k;
        }
        let far: f32 = (0..3)
            .map(|i| (self.c1[i] - t1[i]).abs() + (self.c2[i] - t2[i]).abs())
            .sum();
        if far > 0.006 {
            return false;
        }
        (self.c1, self.c2) = (t1, t2);
        true
    }

    /// The pair to draw with, linear: greyed by the drive's `grey` (× 0.88).
    pub fn drawn(&self, grey: f64) -> ([f32; 3], [f32; 3]) {
        let g = linear(WARM_GREY);
        let k = (grey * 0.88) as f32;
        let mix = |c: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| c[i] + (g[i] - c[i]) * k) };
        (mix(self.c1), mix(self.c2))
    }
}

/// The classic style's param by key (the registry's schema order).
fn classic_param(u: &mut Uniforms, key: &str, value: f32) {
    if let Some(i) = CLASSIC.param_index(key) {
        u.set_param(i, value);
    }
}

/// One frame's uniforms from the drive (`ClassicScene`'s `useOrbDriver` callback), as the registry's `classic` style
/// reads them: every param pinned, the colours as display values.
pub fn uniforms(
    d: &OrbDrive,
    colors: ([f32; 3], [f32; 3]),
    offsets: [f32; 7],
    small: bool,
    res: [f32; 2],
) -> Uniforms {
    let breath = d.breath_wave();
    let mut u = Uniforms::default();
    u.set_resolution(res);
    for (i, o) in offsets.iter().enumerate() {
        classic_param(&mut u, ["o0", "o1", "o2", "o3", "o4", "o5", "o6"][i], *o);
    }
    classic_param(&mut u, "time", (6.0 + d.time * 0.9) as f32);
    classic_param(
        &mut u,
        "animation",
        (0.1 + d.time * 0.6 + d.rotation * 0.05) as f32,
    );
    classic_param(&mut u, "input_volume", d.swell.min(1.0) as f32);
    classic_param(&mut u, "output_volume", (d.energy * 0.8).min(1.0) as f32);
    classic_param(&mut u, "listen", (d.core + breath * 0.18).min(1.0) as f32);
    classic_param(&mut u, "energy", (d.energy * (1.0 - 0.22 * breath)) as f32);
    classic_param(&mut u, "small", if small { 1.0 } else { 0.0 });
    classic_param(&mut u, "radius", disc_radius());
    classic_param(&mut u, "calm", d.calm as f32);
    classic_param(&mut u, "glow", d.glow.min(1.0) as f32);
    classic_param(&mut u, "open", d.open.min(1.0) as f32);
    classic_param(&mut u, "voice", d.voice.clamp(0.0, 1.0) as f32);
    classic_param(&mut u, "furl", d.furl as f32);
    classic_param(&mut u, "say", d.say as f32);
    // The look's own finish, as it ships (the drive pins every param, so these are not left at zero).
    classic_param(&mut u, "dither", 1.0);
    classic_param(&mut u, "pilot", 1.0);
    let (c1, c2) = colors;
    u.set_color(0, display(c1));
    u.set_color(1, display(c2));
    u
}

/// The classic face's motion, apart from the GPU: what one frame steps and whether it rests.
#[derive(Debug, Default)]
pub struct DiscMotion {
    drive: Option<OrbDrive>,
    colors: Option<EasedColors>,
    last: Option<f64>,
    /// The last step moved only the steady drift.
    drifting: bool,
}

impl DiscMotion {
    /// Steps the face to `now` (seconds) under `inputs`; returns the uniforms and whether the face is at rest.
    pub fn step(&mut self, inputs: &FaceInputs, now: f64, res: [f32; 2]) -> (Uniforms, bool) {
        let p = apply_look(
            pose(inputs.phase, inputs.audio_enabled, inputs.reduced_motion),
            inputs.look.as_ref(),
        );
        // R3F's delta, clamped as useOrbDriver clamps it; the first frame of a run steps 1/60 s. A step after steady
        // drift keeps real time up to two quiet steps, so a host on the quiet step drifts as fast as one on every
        // frame.
        let cap = if self.drifting {
            QUIET_LONGEST_S.max(0.05)
        } else {
            0.05
        };
        let dt = match self.last {
            Some(last) if now > last => (now - last).min(cap),
            _ => 1.0 / 60.0,
        };
        self.last = Some(now);
        let drive = self.drive.get_or_insert_with(|| OrbDrive::new(&p));
        let mut settled = drive.step(&p, inputs.input, inputs.output, dt, inputs.reduced_motion);
        let colors = self
            .colors
            .get_or_insert_with(|| EasedColors::new(inputs.colors));
        let tinted = colors.step(inputs.colors, dt, inputs.reduced_motion);
        settled &= tinted;
        let drawn = colors.drawn(drive.grey);
        let u = uniforms(drive, drawn, petal_offsets(1000), inputs.small, res);
        self.drifting = drive.drifting() && tinted;
        if settled {
            // The next change starts from a fresh clock, not a 0.05 s jump.
            self.last = None;
        }
        (u, settled)
    }

    /// Whether all that moved in the last step was the steady drift of a quiet room (the flow and the turn at their
    /// pose's rates; the level, the swell, the colours and the grey landed): the face then reads the same drawn every
    /// [`QUIET_STEP_S`] as drawn every display frame.
    pub fn drifting(&self) -> bool {
        self.drifting
    }
}

#[cfg(test)]
#[path = "classic_tests.rs"]
mod tests;
