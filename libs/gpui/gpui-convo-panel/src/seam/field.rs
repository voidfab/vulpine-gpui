//! The field: two bodies of dots, stepped by the turn and drawn as one depth-sorted list.
//!
//! Ported from thinking-orbs-mega's `src/seam/field.ts` (MIT, Fox9 / voidfab), with the sphere lattice and the projector
//! of its `src/engine/core.ts` and the pointer spring of its `src/interaction.ts` (MIT, Jakub Antalik's thinking-orbs and
//! the forks the megafork credits; LICENSE-thinking-orbs-mega beside the crate). The one change: the motes' chance
//! comes from a seeded generator, not `Math.random`, so a field fed the same steps draws the same frames (a test's
//! still, a reel). No GPUI here: a host on any toolkit draws the [`Dot`]s.

use std::f32::consts::{PI, TAU};

use super::knobs::{rail_count, Knobs};
use super::knot::{rail_phi, torus_knot, torus_knot_rail, wave_displace, wrap_tau, Layout, Ribbon};
use super::{Hull, Internal, Phase, Variant};

/// One mark to draw: a disc at (x, y) in the field's points, its radius, its opacity and its colour (0 to 255 a
/// channel). A frame's dots come far first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub r: f32,
    pub a: f32,
    pub rgb: [f32; 3],
}

/// The field's colours (0 to 255 a channel): the knot's bone, the voice's ichor, the reply's vein, the model's void,
/// and the globe's four (the first generation's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pigments {
    pub bone: [f32; 3],
    pub ichor: [f32; 3],
    pub vein: [f32; 3],
    pub void: [f32; 3],
    pub listen: [f32; 3],
    pub think: [f32; 3],
    pub speak: [f32; 3],
    pub idle: [f32; 3],
}

impl Pigments {
    /// The seam's own colours on a dark ground.
    pub fn dark() -> Pigments {
        Pigments {
            bone: [232.0, 224.0, 208.0],
            ichor: [168.0, 255.0, 72.0],
            vein: [255.0, 48.0, 132.0],
            void: [90.0, 70.0, 255.0],
            listen: [120.0, 210.0, 255.0],
            think: [186.0, 140.0, 255.0],
            speak: [255.0, 196.0, 130.0],
            idle: [210.0, 214.0, 220.0],
        }
    }

    /// The same on a light ground (the bone and the idle globe in ink).
    pub fn light() -> Pigments {
        Pigments {
            bone: [28.0, 24.0, 22.0],
            idle: [40.0, 44.0, 52.0],
            ..Pigments::dark()
        }
    }
}

/// What one frame is drawn with.
#[derive(Clone, Copy, Debug)]
pub struct FrameOpts {
    pub variant: Variant,
    pub generation: Hull,
    pub vad: f32,
    /// Seconds on the field's clock.
    pub t: f32,
    /// The pointer over the field, 0 to 1 across and down, and how much it is felt (0 to 1).
    pub pointer: (f32, f32, f32),
    /// A barge-in's flash, 1 at the click, falling to 0.
    pub barge: f32,
    /// Something else (an orb) fills the inner body's place: the field leaves it empty.
    pub core_occupied: bool,
    /// The inner body, else the variant's.
    pub internal: Option<Internal>,
    pub palette: Pigments,
}

impl FrameOpts {
    pub fn new(variant: Variant, generation: Hull, t: f32) -> FrameOpts {
        FrameOpts {
            variant,
            generation,
            vad: 0.0,
            t,
            pointer: (0.5, 0.5, 0.0),
            barge: 0.0,
            core_occupied: false,
            internal: None,
            palette: Pigments::dark(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Field,
    In,
    Out,
}

#[derive(Clone, Copy, Debug)]
struct Mote {
    x: f32,
    y: f32,
    z: f32,
    u: f32,
    life: f32,
    seed: f32,
    rail: usize,
    kind: Kind,
}

const RIBBON: usize = 240;
const GOLDEN: f32 = PI * 0.763_932; // π (3 − √5)
const FIELD_MOTES: usize = 280;

/// The seeded chance the motes are born from (xorshift).
#[derive(Clone, Copy, Debug)]
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A stable direction on the unit sphere (the Fibonacci lattice): the `i`th of `n`.
pub fn fib_dir(i: usize, n: usize) -> [f32; 3] {
    let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
    let rad = (1.0 - y * y).max(0.0).sqrt();
    let a = i as f32 * GOLDEN;
    [rad * a.cos(), y, rad * a.sin()]
}

/// The spin, the tilt and the orthographic projection into the field's points: (x, y, depth).
#[derive(Clone, Copy, Debug)]
pub struct Projector {
    sy: f32,
    cy: f32,
    st: f32,
    ct: f32,
    cx0: f32,
    cy0: f32,
    scale: f32,
}

impl Projector {
    pub fn new(yaw: f32, tilt: f32, cx: f32, cy: f32, scale: f32) -> Projector {
        Projector {
            sy: yaw.sin(),
            cy: yaw.cos(),
            st: tilt.sin(),
            ct: tilt.cos(),
            cx0: cx,
            cy0: cy,
            scale,
        }
    }

    pub fn project(&self, x: f32, y: f32, z: f32) -> [f32; 3] {
        let x1 = x * self.cy + z * self.sy;
        let z1 = -x * self.sy + z * self.cy;
        let y1 = y * self.ct - z1 * self.st;
        let z2 = y * self.st + z1 * self.ct;
        [self.cx0 + x1 * self.scale, self.cy0 - y1 * self.scale, z2]
    }
}

/// A point pushed away from the pointer with a short twist: (x, y, how much).
pub fn spring_point(x: f32, y: f32, px: f32, py: f32, size: f32, strength: f32) -> [f32; 3] {
    if strength <= 0.001 {
        return [x, y, 0.0];
    }
    let (dx, dy) = (x - px, y - py);
    let dist = (dx * dx + dy * dy).sqrt();
    let radius = size * 0.55;
    if dist >= radius || dist <= 0.0001 {
        return [x, y, 0.0];
    }
    let n = 1.0 - dist / radius;
    let influence = n * n * (3.0 - 2.0 * n) * strength;
    let (ux, uy) = (dx / dist, dy / dist);
    let push = size * 0.105 * influence;
    let twist = size * 0.018 * influence;
    [
        x + ux * push - uy * twist,
        y + uy * push + ux * twist,
        influence,
    ]
}

fn approach(c: f32, target: f32, rate: f32, dt: f32) -> f32 {
    c + (target - c) * (1.0 - (-rate * dt).exp())
}

/// The pen every body draws with: the projector, the pointer's fold or spring, the barge-in's flash.
struct Pen<'a> {
    proj: Projector,
    px: f32,
    py: f32,
    size: f32,
    well: f32,
    fold: bool,
    barge: f32,
    centre: f32,
    against: bool,
    out: &'a mut Vec<Dot>,
}

impl Pen<'_> {
    fn push(&mut self, x: f32, y: f32, z: f32, r: f32, a: f32, rgb: [f32; 3]) {
        let [mut sx, mut sy, sz] = self.proj.project(x, y, z);
        let mut rr = r;
        let mut col = rgb;
        if self.fold && self.well > 0.02 {
            let (dx, dy) = (sx - self.px, sy - self.py);
            let dist = (dx * dx + dy * dy).sqrt();
            let rad = self.size * 0.42;
            if dist < rad && dist > 0.2 {
                let k = 1.0 - dist / rad;
                let inf = k * k * (3.0 - 2.0 * k) * self.well;
                let ang = inf * 2.4 * if self.against { -1.0 } else { 1.0 };
                let (sa, ca) = ang.sin_cos();
                sx = self.px + dx * ca - dy * sa;
                sy = self.py + dx * sa + dy * ca;
                rr *= 1.0 + inf * 0.35;
            }
        } else if !self.fold && self.well > 0.01 {
            let [nx, ny, _] = spring_point(sx, sy, self.px, self.py, self.size, self.well);
            sx = nx;
            sy = ny;
        }
        if self.barge > 0.02 {
            let c = self.centre;
            if self.fold {
                let k = 1.0 - self.barge * 0.35;
                sx = c + (sx - c) * k;
                sy = c + (sy - c) * k;
                let inv = self.barge;
                col = col.map(|v| 255.0 * inv + v * (1.0 - inv));
            } else {
                let k = 1.0 + self.barge * 0.22;
                sx = c + (sx - c) * k;
                sy = c + (sy - c) * k;
            }
        }
        self.out.push(Dot {
            x: sx,
            y: sy,
            z: sz,
            r: rr,
            a,
            rgb: col,
        });
    }
}

/// The turn's phases as weights that ease toward the phase named (they sum to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseWeights {
    pub idle: f32,
    pub listening: f32,
    pub thinking: f32,
    pub speaking: f32,
}

impl PhaseWeights {
    /// The weight of `phase`.
    pub fn of(&self, phase: Phase) -> f32 {
        match phase {
            Phase::Idle => self.idle,
            Phase::Listening => self.listening,
            Phase::Thinking => self.thinking,
            Phase::Speaking => self.speaking,
        }
    }
}

/// The seam's field: its weights, its smoothed levels, its motes and the frame it last drew.
#[derive(Clone, Debug)]
pub struct Field {
    field: Vec<Mote>,
    traffic: Vec<Mote>,
    w: PhaseWeights,
    in_s: f32,
    out_s: f32,
    in_acc: f32,
    out_acc: f32,
    generation: Hull,
    ribbon: Ribbon,
    knobs: Knobs,
    chance: Chance,
    dots: Vec<Dot>,
}

impl Default for Field {
    fn default() -> Self {
        Field::new(0x5eed)
    }
}

impl Field {
    /// A field at rest, its motes born from `seed`.
    pub fn new(seed: u64) -> Field {
        let field = (0..FIELD_MOTES)
            .map(|i| {
                let [x, y, z] = fib_dir(i, FIELD_MOTES);
                Mote {
                    x,
                    y,
                    z,
                    u: i as f32 / FIELD_MOTES as f32 * TAU,
                    life: 1.0,
                    seed: (i as f32 * GOLDEN) % TAU,
                    rail: 0,
                    kind: Kind::Field,
                }
            })
            .collect();
        Field {
            field,
            traffic: Vec::new(),
            w: PhaseWeights {
                idle: 1.0,
                listening: 0.0,
                thinking: 0.0,
                speaking: 0.0,
            },
            in_s: 0.0,
            out_s: 0.0,
            in_acc: 0.0,
            out_acc: 0.0,
            generation: Hull::Knot,
            ribbon: Ribbon::default(),
            knobs: Knobs::default(),
            chance: Chance(seed.max(1)),
            dots: Vec::new(),
        }
    }

    pub fn weights(&self) -> PhaseWeights {
        self.w
    }

    /// The motes alive now (the voice's and the reply's).
    pub fn traffic(&self) -> usize {
        self.traffic.len()
    }

    /// The knobs the last step used.
    pub fn knobs(&self) -> Knobs {
        self.knobs
    }

    /// The smoothed levels: (the voice's, the reply's).
    pub fn levels(&self) -> (f32, f32) {
        (self.in_s, self.out_s)
    }

    /// Whether the knot's ribbon is closed (it always is once drawn).
    pub fn ribbon_closed(&self) -> bool {
        self.ribbon.closed()
    }

    /// Whether the weights and the levels have reached `phase`, `input` and `output`.
    pub fn settled(&self, phase: Phase, input: f32, output: f32) -> bool {
        self.w.of(phase) > 0.999
            && (self.in_s - input).abs() < 2e-3
            && (self.out_s - output).abs() < 2e-3
    }

    /// `dt` seconds on: the weights ease toward `phase`, the levels toward `input` (your voice, 0 to 1) and
    /// `output` (the reply's), and the motes are born, travel and die. `knobs` none: the phase's own.
    pub fn step(
        &mut self,
        dt: f32,
        phase: Phase,
        input: f32,
        output: f32,
        generation: Hull,
        knobs: Option<Knobs>,
    ) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        let (input, output) = (clamp01(input), clamp01(output));
        if generation != self.generation {
            self.traffic.clear();
            self.in_acc = 0.0;
            self.out_acc = 0.0;
            self.generation = generation;
        }
        let on = |p: Phase| if phase == p { 1.0 } else { 0.0 };
        let mut w = PhaseWeights {
            idle: approach(self.w.idle, on(Phase::Idle), 4.2, dt),
            listening: approach(self.w.listening, on(Phase::Listening), 5.2, dt),
            thinking: approach(self.w.thinking, on(Phase::Thinking), 4.8, dt),
            speaking: approach(self.w.speaking, on(Phase::Speaking), 5.5, dt),
        };
        let sum = w.idle + w.listening + w.thinking + w.speaking;
        if sum > 0.0 {
            w = PhaseWeights {
                idle: w.idle / sum,
                listening: w.listening / sum,
                thinking: w.thinking / sum,
                speaking: w.speaking / sum,
            };
        }
        self.w = w;
        self.in_s = approach(self.in_s, input, 8.0, dt);
        self.out_s = approach(self.out_s, output, 8.0, dt);
        self.knobs = knobs.unwrap_or_else(|| Knobs::for_phase(phase, input, output));
        match generation {
            Hull::Knot => self.step_knot_traffic(dt),
            Hull::Globe => self.step_globe_traffic(dt),
        }
    }

    fn step_globe_traffic(&mut self, dt: f32) {
        self.in_acc += dt * (self.in_s * 16.0);
        self.out_acc += dt * (self.out_s * 18.0 + self.w.speaking * 3.0);
        while self.in_acc > 1.0 && self.traffic.len() < 90 {
            self.in_acc -= 1.0;
            self.spawn_internal();
        }
        while self.out_acc > 1.0 && self.traffic.len() < 90 {
            self.out_acc -= 1.0;
            self.spawn_globe();
        }
        let (in_s, out_s) = (self.in_s, self.out_s);
        self.traffic.retain_mut(|m| {
            if m.kind == Kind::In {
                m.life -= dt * (0.7 + in_s * 0.5);
                let pull = 1.0 - 0.35 * dt;
                m.x *= pull;
                m.y *= pull;
                m.z *= pull;
                m.life > 0.0 && (m.x * m.x + m.y * m.y + m.z * m.z).sqrt() >= 0.04
            } else {
                let speed = 0.55 + out_s * 0.7;
                m.life -= dt * speed;
                m.y += dt * (0.55 + speed * 0.35);
                let len = (m.x * m.x + m.y * m.y + m.z * m.z).sqrt();
                let len = if len > 0.0 { len } else { 1.0 };
                m.x /= len;
                m.y /= len;
                m.z /= len;
                m.life > 0.0 && m.y <= 1.05
            }
        });
    }

    fn step_knot_traffic(&mut self, dt: f32) {
        let k = self.knobs;
        let density = 2.0 + k.mote_density * 28.0;
        self.in_acc += dt * density * (0.25 + self.in_s);
        self.out_acc += dt * density * (0.25 + self.out_s);
        let cap = 16 + (k.mote_density * 70.0).round() as usize;
        let threads = rail_count(k.rail_threads).max(1);
        while self.in_acc > 1.0 && self.traffic.len() < cap {
            self.in_acc -= 1.0;
            self.spawn_internal();
        }
        while self.out_acc > 1.0 && self.traffic.len() < cap {
            self.out_acc -= 1.0;
            let u = self.chance.next() * TAU;
            let seed = self.chance.next() * TAU;
            let rail = ((self.chance.next() * threads as f32) as usize).min(threads - 1);
            self.traffic.push(Mote {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                u,
                life: 1.0,
                seed,
                rail,
                kind: Kind::Out,
            });
        }
        let speed = 0.25 + k.mote_speed * 2.1;
        let die = 1.0 / (0.28 + k.mote_duration * 1.7);
        self.traffic.retain_mut(|m| {
            m.life -= dt * die;
            if m.kind == Kind::In {
                let (s, c) = (dt * (0.8 + k.mote_speed * 1.4)).sin_cos();
                let x = m.x * c - m.z * s;
                let z = m.x * s + m.z * c;
                m.x = x * 0.985;
                m.z = z * 0.985;
            } else {
                m.u = wrap_tau(m.u + dt * speed);
            }
            m.life > 0.0
        });
    }

    fn spawn_internal(&mut self) {
        let [x, y, z] = fib_dir((self.chance.next() * 200.0) as usize % 200, 200);
        let r = 0.18 + self.chance.next() * 0.12;
        let seed = self.chance.next() * TAU;
        self.traffic.push(Mote {
            x: x * r,
            y: y * r,
            z: z * r,
            u: 0.0,
            life: 1.0,
            seed,
            rail: 0,
            kind: Kind::In,
        });
    }

    fn spawn_globe(&mut self) {
        let a = self.chance.next() * TAU;
        let lat = 0.55 + self.chance.next() * 0.4;
        let r = (1.0 - lat * lat).max(0.0).sqrt();
        let seed = self.chance.next() * TAU;
        self.traffic.push(Mote {
            x: a.cos() * r,
            y: lat,
            z: a.sin() * r,
            u: 0.0,
            life: 1.0,
            seed,
            rail: 0,
            kind: Kind::Out,
        });
    }

    /// The frame at `size` points square: every visible dot, far first.
    pub fn frame(&mut self, size: f32, opts: &FrameOpts) -> &[Dot] {
        let mut dots = std::mem::take(&mut self.dots);
        self.frame_into(size, opts, &mut dots);
        self.dots = dots;
        &self.dots
    }

    /// [`Field::frame`] into the caller's buffer (cleared first, its allocation kept): a view that hands its dots to
    /// a paint closure keeps one buffer instead of copying the frame each time.
    pub fn frame_into(&mut self, size: f32, opts: &FrameOpts, out: &mut Vec<Dot>) {
        out.clear();
        match opts.generation {
            Hull::Knot => self.paint_knot(size, opts, out),
            Hull::Globe => self.paint_globe(size, opts, out),
        }
        out.retain(|d| d.a >= 0.03);
        out.sort_by(|a, b| a.z.total_cmp(&b.z));
    }

    fn pen<'a>(
        &self,
        proj: Projector,
        size: f32,
        well: f32,
        fold: bool,
        opts: &FrameOpts,
        out: &'a mut Vec<Dot>,
    ) -> Pen<'a> {
        Pen {
            proj,
            px: opts.pointer.0 * size,
            py: opts.pointer.1 * size,
            size,
            well,
            fold,
            barge: opts.barge,
            centre: size / 2.0,
            against: self.w.thinking > 0.3,
            out,
        }
    }

    fn paint_globe(&self, size: f32, opts: &FrameOpts, out: &mut Vec<Dot>) {
        let c = size / 2.0;
        let layout = Layout::of(opts.variant);
        let hollow = match opts.variant {
            Variant::Halo => 0.42,
            Variant::Well => 0.16,
            Variant::Conduit => 0.18,
        };
        let big_r = c * match opts.variant {
            Variant::Well => 0.86,
            Variant::Halo => 0.84,
            Variant::Conduit => 0.8,
        };
        let t = opts.t;
        let yaw = t * (self.knobs.yaw_rate * 0.65);
        let tilt = 0.34
            + 0.08 * (t * 0.21).sin()
            + if opts.variant == Variant::Conduit {
                0.08
            } else {
                0.0
            };
        let proj = Projector::new(yaw, tilt, c, c, big_r);
        let mut pen = self.pen(proj, size, opts.pointer.2 * layout.fold, false, opts, out);
        let pal = opts.palette;
        let shells: &[f32] = match opts.variant {
            Variant::Halo => &[0.7, 0.88, 1.0],
            Variant::Well => &[0.55, 0.78, 1.0],
            Variant::Conduit => &[0.72, 1.0],
        };
        for m in &self.field {
            let north = m.y.max(0.0);
            let eq = 1.0 - m.y.abs();
            let breath = 0.012 * (t * 0.9 + m.seed).sin();
            let speak_band = (0.55 * self.w.speaking + 0.9 * self.out_s) * north;
            let think_band = self.w.thinking * eq;
            let mix = speak_band + think_band;
            let col = if mix > 0.001 {
                let (s, th) = (speak_band / mix, think_band / mix);
                let amt = (mix * 1.4).min(1.0);
                [0, 1, 2].map(|i| {
                    (pal.speak[i] * s + pal.think[i] * th) * amt + pal.idle[i] * (1.0 - amt)
                })
            } else {
                pal.idle
            };
            for &shell in shells {
                if shell < hollow + 0.08 {
                    continue;
                }
                let rr = shell * (1.0 + breath + self.out_s * 0.04 * north);
                let depth = (m.z * shell + 1.0) / 2.0;
                pen.push(
                    m.x * rr,
                    m.y * rr,
                    m.z * rr,
                    0.65 + depth * 1.45,
                    0.16 + depth * 0.58 + mix * 0.22,
                    col,
                );
            }
        }
        if self.w.thinking > 0.08 {
            for k in 0..7 {
                let lon = k as f32 / 7.0 * PI + t * 0.35;
                for s in 0..16 {
                    let lat = -0.7 + s as f32 / 15.0 * 1.4;
                    let rr = (1.0 - lat * lat).max(0.0).sqrt();
                    let a = self.w.thinking
                        * (0.15 + 0.35 * (0.5 + 0.5 * (s as f32 * 0.7 + t * 3.0).sin()));
                    pen.push(
                        lon.cos() * rr * 0.58,
                        lat * 0.58,
                        lon.sin() * rr * 0.58,
                        0.7,
                        a,
                        pal.think,
                    );
                }
            }
        }
        if !opts.core_occupied {
            self.paint_internal(&mut pen, opts, layout.internal_scale, pal.listen, pal.idle);
        }
        for m in &self.traffic {
            let depth = (m.z + 1.0) / 2.0;
            if m.kind == Kind::In {
                pen.push(
                    m.x,
                    m.y,
                    m.z,
                    1.1 + depth * 0.4,
                    0.35 + m.life * 0.5,
                    pal.listen,
                );
            } else {
                pen.push(
                    m.x,
                    m.y,
                    m.z,
                    1.35 + depth * 0.6,
                    0.35 + m.life * 0.6,
                    pal.speak,
                );
            }
        }
    }

    fn paint_knot(&mut self, size: f32, opts: &FrameOpts, out: &mut Vec<Dot>) {
        let c = size / 2.0;
        let k = self.knobs;
        let t = opts.t;
        let layout = Layout::of(opts.variant);
        let pulse = 1.0 + k.pulse * 0.14 * (0.55 + 0.45 * (t * 6.2).sin());
        let big_r = size * 0.38 * layout.knot_scale * pulse;
        let hitch = if k.hitch > 0.01 && (t * 11.3).sin() > 0.72 {
            1.0 - k.hitch * 1.35
        } else {
            1.0
        };
        let proj = Projector::new(
            t * k.yaw_rate * hitch,
            k.tilt + 0.08 * (t * 0.17).sin(),
            c,
            c,
            big_r,
        );
        let pal = opts.palette;
        let tube = 0.22 + k.tube * 0.28;
        self.ribbon.ensure(2.0, 3.0, tube, RIBBON);
        let mut pen = self.pen(proj, size, opts.pointer.2 * layout.fold, true, opts, out);
        let travel_speed = 0.8 + k.travel * 3.2;
        for (i, &p) in self.ribbon.points.iter().enumerate() {
            let u = i as f32 / RIBBON as f32 * TAU;
            let along = 0.5 + 0.5 * (u * 3.0 + t * travel_speed).sin();
            let speak_glow = self.out_s * (0.35 + 0.65 * along) * (0.4 + k.travel);
            let think_glow = k.thinking * 0.35 * (0.45 + 0.4 * (u * 5.0 + t * 2.2).sin().abs());
            let rgb = mix_external(pal, speak_glow, think_glow);
            let [wx, wy, wz] = wave_displace(p, u, t, k.wave);
            let depth = (wz + 1.0) / 2.0;
            pen.push(wx, wy, wz, 0.7 + depth * 1.1, 0.18 + depth * 0.55, rgb);
            if k.ghost > 0.04 && i % 2 == 0 && i < RIBBON {
                let [gx, gy, gz] = torus_knot(u + 0.18, 3.0, 5.0, 1.0, 0.22);
                pen.push(
                    gx * 0.78,
                    gy * 0.78,
                    gz * 0.78,
                    0.85,
                    k.ghost * (0.35 + 0.5 * along),
                    pal.void,
                );
            }
        }
        let filaments = if k.filaments < 0.03 {
            0
        } else {
            2 + (k.filaments * 8.0).round() as usize
        };
        for f in 0..filaments {
            let dir = if f % 2 == 0 { 1.0 } else { -1.0 };
            let base = f as f32 / filaments.max(1) as f32 * TAU + t * 0.07 * dir;
            for i in 0..28 {
                let u = i as f32 / 27.0;
                let fade = (u * PI).sin();
                if fade < 0.08 {
                    continue;
                }
                let a = base + u * 1.7 + (t * 0.5 + f as f32).sin() * 0.2;
                let r = 0.55 + 0.35 * u;
                let y = (u - 0.5) * 1.5;
                let squeeze = 1.0 - y.abs() * 0.25;
                pen.push(
                    a.cos() * r * squeeze,
                    y,
                    a.sin() * r * squeeze,
                    0.7,
                    fade * (0.12 + k.filaments * 0.55),
                    pal.bone,
                );
            }
        }
        let threads = rail_count(k.rail_threads);
        for rail in 0..threads {
            let phi = rail_phi(rail, threads, t, k.rail_speed);
            for i in 0..=120 {
                let u = i as f32 / 120.0 * TAU;
                let [x, y, z] = torus_knot_rail(u, 2.0, 3.0, phi, 0.13);
                let depth = (z + 1.0) / 2.0;
                pen.push(
                    x,
                    y,
                    z,
                    0.55 + depth * 0.4,
                    0.22 + k.thinking * 0.35 + depth * 0.2,
                    pal.void,
                );
            }
        }
        if !opts.core_occupied {
            self.paint_internal(&mut pen, opts, layout.internal_scale, pal.ichor, pal.bone);
        }
        for m in &self.traffic {
            if m.kind == Kind::Out {
                let [x, y, z] = if threads > 0 {
                    torus_knot_rail(
                        m.u,
                        2.0,
                        3.0,
                        rail_phi(m.rail, threads, t, k.rail_speed),
                        0.13,
                    )
                } else {
                    torus_knot(m.u, 2.0, 3.0, 1.0, 0.34)
                };
                pen.push(x, y, z, 1.55, 0.45 + m.life * 0.5, pal.vein);
            } else {
                pen.push(m.x, m.y, m.z, 1.2, 0.4 + m.life * 0.5, pal.ichor);
            }
        }
        if k.rift > 0.03 {
            let rift = 10 + (k.rift * 16.0).round() as usize;
            for i in 0..rift {
                let v = (i as f32 / (rift - 1) as f32 - 0.5) * (0.28 + k.rift * 0.28);
                let wobble = 0.025 * (t * 2.4 + i as f32).sin() * (0.25 + k.rift);
                let glow = 0.2 + k.rift * 0.7 + 0.15 * (t * 3.0 + i as f32 * 0.4).sin();
                pen.push(wobble, v, 0.05, 1.45, glow, pal.bone);
                pen.push(-wobble * 0.55, v, -0.04, 0.85, glow * 0.55, pal.void);
            }
        }
    }

    fn paint_internal(
        &self,
        pen: &mut Pen<'_>,
        opts: &FrameOpts,
        scale: f32,
        rgb: [f32; 3],
        bone: [f32; 3],
    ) {
        let shape = opts.internal.unwrap_or(opts.variant.internal());
        let k = self.knobs;
        let t = opts.t;
        let energy = (0.2 * self.w.listening + 0.95 * self.in_s).min(1.0);
        let vad = opts.vad * (0.4 + energy);
        let amp = 0.18 + energy * 0.7 + vad * 0.15;
        let breath = 1.0 + k.breath * 0.28 * (0.45 + 0.55 * (t * 2.35).sin());
        let r_scale = scale * breath * (1.0 + self.in_s * 0.08);
        match shape {
            Internal::Helix => {
                for s in 0..3 {
                    for i in 0..36 {
                        let u = i as f32 / 35.0;
                        let a = u * TAU * 2.4 + s as f32 * TAU / 3.0;
                        let rad = r_scale * (0.42 + 0.18 * (u * PI).sin());
                        let y = (u - 0.5) * r_scale * 2.1;
                        let (x, z) = (a.cos() * rad, a.sin() * rad);
                        let depth = (z + 1.0) / 2.0;
                        pen.push(
                            x,
                            y,
                            z,
                            0.85 + depth * 0.5,
                            amp * (0.45 + 0.55 * (u * PI).sin()),
                            rgb,
                        );
                    }
                }
            }
            Internal::Cube => {
                const CORNERS: [[f32; 3]; 8] = [
                    [-1.0, -1.0, -1.0],
                    [1.0, -1.0, -1.0],
                    [1.0, 1.0, -1.0],
                    [-1.0, 1.0, -1.0],
                    [-1.0, -1.0, 1.0],
                    [1.0, -1.0, 1.0],
                    [1.0, 1.0, 1.0],
                    [-1.0, 1.0, 1.0],
                ];
                const EDGES: [(usize, usize); 12] = [
                    (0, 1),
                    (1, 2),
                    (2, 3),
                    (3, 0),
                    (4, 5),
                    (5, 6),
                    (6, 7),
                    (7, 4),
                    (0, 4),
                    (1, 5),
                    (2, 6),
                    (3, 7),
                ];
                let s = r_scale * 0.72;
                for (a, b) in EDGES {
                    let (a, b) = (CORNERS[a], CORNERS[b]);
                    for i in 0..=7 {
                        let u = i as f32 / 7.0;
                        let p = [0, 1, 2].map(|j| (a[j] + (b[j] - a[j]) * u) * s);
                        pen.push(p[0], p[1], p[2], 0.95, amp * 0.85, rgb);
                    }
                }
            }
            Internal::Orb => {
                for i in 0..86 {
                    let [x, y, z] = fib_dir(i, 86);
                    let b = 1.0 + 0.04 * (t * 2.4 + i as f32 * 0.2).sin() * self.in_s;
                    let depth = (z + 1.0) / 2.0;
                    let col = [0, 1, 2].map(|j| rgb[j] * amp + bone[j] * (1.0 - amp));
                    let r = r_scale * b;
                    pen.push(
                        x * r,
                        y * r,
                        z * r,
                        0.7 + depth * 0.7,
                        0.2 + amp * 0.65,
                        col,
                    );
                }
                if opts.vad > 0.04 {
                    let ring = r_scale * (1.18 + opts.vad * 0.08);
                    for i in 0..28 {
                        let a = i as f32 / 28.0 * TAU + t * 0.6;
                        pen.push(
                            a.cos() * ring,
                            0.0,
                            a.sin() * ring,
                            0.8,
                            self.in_s * opts.vad * 0.55,
                            rgb,
                        );
                    }
                }
            }
        }
    }
}

fn mix_external(pal: Pigments, speak: f32, think: f32) -> [f32; 3] {
    let mix = speak + think;
    if mix <= 0.04 {
        return pal.bone;
    }
    let (s, th) = (speak / mix, think / mix);
    let amt = mix.min(1.0);
    [0, 1, 2].map(|i| (pal.vein[i] * s + pal.void[i] * th) * amt + pal.bone[i] * (1.0 - amt))
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "field_tests.rs"]
mod tests;
