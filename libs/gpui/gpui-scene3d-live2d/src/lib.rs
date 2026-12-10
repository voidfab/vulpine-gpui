//! The Live2D loader of the GPUI library's renderers layer (no Cubism): a Live2D model as a surface3d scene (the kit's
//! `surface3d::live2d`), the native Live2D tile (a web host can keep Cubism Core for its own models; the
//! native path runs on A.R.I.A), and the 2D puppet ([`puppet2d`]).
//!
//! - **Read without Cubism.** [`moc::MocModel`] reads a `.model3.json`, its `.moc3` and its pages through A.R.I.A's MIT
//!   model core (`libs/gpui/vendor/aria`); no Cubism Core or Framework code is linked, and no moc3 or model file is in
//!   git. [`fixture::FoxModel`] is the CC0 test model: the puppet2d fox, textured.
//! - **Drawn as the puppet2d draws, with what a Live2D model needs on top**: texture pages (mipmapped), multiply/screen
//!   colours, additive and multiplicative blends, clip masks and inverted masks, the model's own draw order,
//!   premultiplied, 4x MSAA ([`gpu`]).
//! - **Driven by the shared puppeting contract** ([`drive`]; `surface3d::avatar`): the same [`Command`]s (decision.v1
//!   expression picks through `avatar::picks_from_answer`, blink and vowel picks, the fake stream, a lip track, a
//!   director face, a gaze) eased by the same `avatar::Ease`, written onto the model's face parameters by recipe;
//!   [`Link::set`] aims any parameter directly (eased at puppet2d's [`RATE`](crate::puppet2d::RATE)).
//! - **Followers** ([`model::Follow`]): a parameter no mesh is keyed on carries the ones its physics file fills from
//!   it, so a model can turn its head on `ParamAngleX` (kept for what the physics solver does not write).
//! - **Its own life** ([`life`], [`extras`]): the model's idle motion3 looped, breath, blinks of its own, physics3
//!   stepped by A.R.I.A's solver, its exp3 expressions worn by the emotion picks, pose3's part groups, the blink and
//!   lip-sync groups and hit areas ([`Link::hit`]); [`Staging::life`] (or [`Link::live`]) switches each. While only
//!   that life moves the scene draws at [`life::OwnMotions::fps`].
//! - **Framed on what shows** ([`Framing`]): the whole figure, a portrait (the top of it), or a fixed box; the box comes
//!   from a coarse CPU raster of the rest pose with its pages' alpha and its masks, not from the meshes' points
//!   (atlas margins and FX quads would widen it).
//! - **At rest it draws nothing**: once every value sits on its target, no pick is held and nothing of its own moves
//!   (physics settled, no idle loop or breath) the scene answers [`Wake::Idle`]; a held pick answers [`Wake::At`] its
//!   release, a blink of its own its start.

#![cfg(target_os = "macos")]

pub mod drive;
pub mod extras;
pub mod fixture;
mod gpu;
pub mod life;
#[cfg(test)]
mod life_tests;
pub mod moc;
pub mod model;
pub mod puppet2d;
#[cfg(test)]
mod tests;
pub mod vulpi;
pub mod vulpi_art;
pub mod vulpi_paint;

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use drive::{Drives, FaceControl};
use life::{Alive, OwnMotions};
use model::{Model, Pose};

use crate::puppet2d::{RATE, SNAP};
use vulpine_gpui_scene3d_gltf_vrm::avatar::{Command, Ease};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

pub use gpu::{Drawn, MAX_MASK_LAYERS};

/// How much of the model the view shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Framing {
    /// The whole figure.
    Whole,
    /// The top [`PORTRAIT`] of the figure: head and shoulders.
    Portrait,
    /// The shorter edge spans `extent` model units each way from `center` (puppet2d's framing).
    Fixed { center: [f32; 2], extent: f32 },
}

/// The share of the figure's height a portrait shows, from the top.
pub const PORTRAIT: f32 = 0.3;
/// The margin around a fitted figure, a share of its larger side.
const MARGIN: f32 = 0.04;

/// How the model is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Staging {
    /// The clear behind the model, straight RGBA (alpha 0: transparent).
    pub ground: [f32; 4],
    pub framing: Framing,
    /// Which of the model's own motions run (all by default).
    pub life: OwnMotions,
}

impl Default for Staging {
    fn default() -> Self {
        Staging {
            ground: [0.03, 0.035, 0.05, 1.0],
            framing: Framing::Whole,
            life: OwnMotions::default(),
        }
    }
}

/// What the scene counted.
#[derive(Debug, Default)]
pub struct Counts {
    /// Frames drawn.
    pub frames: AtomicU64,
    /// Frames drawn while something moved.
    pub moving: AtomicU64,
    /// Times the scene came to rest.
    pub rests: AtomicU64,
    /// Poses evaluated (the model's evaluator ran).
    pub poses: AtomicU64,
    /// The last pose's evaluation, microseconds.
    pub pose_us: AtomicU64,
    /// The last frame's meshes and mask layers.
    pub meshes: AtomicU64,
    pub mask_layers: AtomicU64,
    /// Poses the evaluator refused (the last frame's picture is kept).
    pub errors: AtomicU64,
    /// Physics steps taken, and the last frame's draw on the CPU (posing and encoding), microseconds.
    pub physics_steps: AtomicU64,
    pub frame_us: AtomicU64,
}

/// The window's handle on the scene: parameter targets, picks and the framing in; counts out; from any thread.
#[derive(Debug)]
pub struct Link {
    names: Vec<String>,
    ranges: Vec<(f32, f32)>,
    targets: Mutex<Vec<f32>>,
    commands: Mutex<Vec<Command>>,
    framing: Mutex<Option<Framing>>,
    /// A life switched at run time, and the hit areas' triangles last drawn (clip space).
    life: Mutex<Option<OwnMotions>>,
    hits: Mutex<Vec<(String, Vec<[f32; 2]>)>>,
    pub counts: Counts,
}

impl Link {
    fn new(model: &dyn Model) -> Link {
        Link {
            names: model.params().iter().map(|p| p.id.clone()).collect(),
            ranges: model.params().iter().map(|p| (p.min, p.max)).collect(),
            targets: Mutex::new(model.defaults()),
            commands: Mutex::new(Vec::new()),
            framing: Mutex::new(None),
            life: Mutex::new(None),
            hits: Mutex::new(Vec::new()),
            counts: Counts::default(),
        }
    }

    /// Switches the model's own motions from the next frame (Reduce Motion: [`OwnMotions::STILL`]). Wake the view
    /// after.
    pub fn live(&self, life: OwnMotions) {
        if let Ok(mut l) = self.life.lock() {
            *l = Some(life);
        }
    }

    /// The hit area under a point of the view, in clip space (`-1..=1`, y up), by its name; the topmost listed first
    /// when two overlap. None before the first frame.
    pub fn hit(&self, at: [f32; 2]) -> Option<String> {
        let inside = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
            let side = |p: [f32; 2], q: [f32; 2]| {
                (q[0] - p[0]) * (at[1] - p[1]) - (q[1] - p[1]) * (at[0] - p[0])
            };
            let (x, y, z) = (side(a, b), side(b, c), side(c, a));
            (x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)
        };
        let hits = self.hits.lock().ok()?;
        hits.iter()
            .find(|(_, tris)| {
                tris.as_chunks::<3>()
                    .0
                    .iter()
                    .any(|t| inside(t[0], t[1], t[2]))
            })
            .map(|(name, _)| name.clone())
    }

    /// Aims parameter `id` at `value` (clamped to its range); false for a name the model does not have. Wake the
    /// view after.
    pub fn set(&self, id: &str, value: f32) -> bool {
        let Some(i) = self.names.iter().position(|n| n == id) else {
            return false;
        };
        let (a, b) = self.ranges[i];
        if let Ok(mut targets) = self.targets.lock() {
            targets[i] = value.clamp(a.min(b), a.max(b));
        }
        true
    }

    /// A pick, the stream or a lip track: the VRM scene's [`Command`]. Wake the view after.
    pub fn command(&self, command: Command) {
        if let Ok(mut c) = self.commands.lock() {
            c.push(command);
        }
    }

    /// Shows the model framed this way from the next frame. Wake the view after.
    pub fn frame(&self, framing: Framing) {
        if let Ok(mut f) = self.framing.lock() {
            *f = Some(framing);
        }
    }

    /// The parameter names, in the model's order.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    fn targets(&self) -> Vec<f32> {
        self.targets.lock().map(|t| t.clone()).unwrap_or_default()
    }

    fn take_commands(&self) -> Vec<Command> {
        self.commands
            .lock()
            .map(|mut c| std::mem::take(&mut *c))
            .unwrap_or_default()
    }

    fn take_framing(&self) -> Option<Framing> {
        self.framing.lock().ok().and_then(|mut f| f.take())
    }

    fn take_life(&self) -> Option<OwnMotions> {
        self.life.lock().ok().and_then(|mut l| l.take())
    }
}

/// The figure's box, model units: (min, max).
type Bounds = ([f32; 2], [f32; 2]);

/// Model units to clip space for a view of `size` pixels: (scale, offset).
pub fn clip_of(
    framing: Framing,
    figure: Bounds,
    y_down: bool,
    size: (u32, u32),
) -> ([f32; 2], [f32; 2]) {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let flip = if y_down { -1.0 } else { 1.0 };
    let (center, px_per_unit) = match framing {
        Framing::Fixed { center, extent } => (center, w.min(h) / (2.0 * extent.max(1e-6))),
        Framing::Whole | Framing::Portrait => {
            let (lo, mut hi) = figure;
            let (mut lo, height) = (lo, hi[1] - lo[1]);
            if framing == Framing::Portrait {
                // the top of the figure: the low y when y grows down, the high y when it grows up
                if y_down {
                    hi[1] = lo[1] + height * PORTRAIT;
                } else {
                    lo[1] = hi[1] - height * PORTRAIT;
                }
            }
            let (bw, bh) = ((hi[0] - lo[0]).max(1e-6), (hi[1] - lo[1]).max(1e-6));
            let margin = 1.0 + 2.0 * MARGIN;
            (
                [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
                (w / (bw * margin)).min(h / (bh * margin)),
            )
        }
    };
    let scale = [2.0 * px_per_unit / w, flip * 2.0 * px_per_unit / h];
    (scale, [-center[0] * scale[0], -center[1] * scale[1]])
}

/// The Live2D scene.
pub struct Live2d {
    model: Box<dyn Model>,
    link: Arc<Link>,
    drives: Drives,
    /// The direct values (eased toward the link's targets), before the picks and the followers.
    values: Vec<f32>,
    ease: Ease,
    /// The model's own life.
    alive: Alive,
    look: Staging,
    figure: Bounds,
    draw: gpu::Draw,
    /// The pose drawn last and the values (and part opacities) it was posed at.
    posed: Option<(Vec<f32>, Pose)>,
    posed_parts: Vec<f32>,
    last: Option<f64>,
    at_rest: bool,
}

impl Live2d {
    /// `model` on `gpu`, for targets of `format`: its rest pose framed, its pages uploaded.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        mut model: Box<dyn Model>,
        look: Staging,
    ) -> Result<Live2d, String> {
        let mut rest = model.defaults();
        model::with_follows(model.params(), model.follows(), &mut rest);
        let extras = model.extras();
        let mut drives = Drives::resolve_grouped(
            model.params(),
            model.follows(),
            &extras.eye_blink,
            &extras.lip_sync,
        );
        drives.wear(&extras.expressions);
        let eyes: Vec<usize> = [FaceControl::EyeLOpen, FaceControl::EyeROpen]
            .into_iter()
            .filter_map(|c| drives.param(c))
            .collect();
        let alive = Alive::new(
            model.params(),
            model.parts(),
            model.part_defaults(),
            extras,
            &eyes,
        );
        let pose = model.pose_with_parts(&rest, &alive.parts)?;
        let figure = model::opaque_bounds(model.as_ref(), &pose, 160)
            .ok_or("the model shows nothing at rest")?;
        let draw = gpu::Draw::new(gpu, format, model.as_ref());
        Ok(Live2d {
            link: Arc::new(Link::new(model.as_ref())),
            drives,
            values: model.defaults(),
            ease: Ease::default(),
            alive,
            look,
            figure,
            draw,
            posed: None,
            posed_parts: Vec::new(),
            last: None,
            at_rest: false,
            model,
        })
    }

    /// The model's own life (what its files gave: physics, the idle motion, expressions, the pose, notes).
    pub fn alive(&self) -> &Alive {
        &self.alive
    }

    /// The part opacities the model was last posed at.
    pub fn posed_parts(&self) -> &[f32] {
        &self.posed_parts
    }

    /// The handle the window keeps.
    pub fn link(&self) -> Arc<Link> {
        self.link.clone()
    }

    /// Which face channels the model has.
    pub fn drives(&self) -> &Drives {
        &self.drives
    }

    /// The values the model was last posed at (after the picks and the followers).
    pub fn posed_values(&self) -> Option<&[f32]> {
        self.posed.as_ref().map(|(v, _)| v.as_slice())
    }

    /// The figure's box at rest, model units.
    pub fn figure(&self) -> Bounds {
        self.figure
    }

    /// The model.
    pub fn model(&self) -> &dyn Model {
        self.model.as_ref()
    }

    /// Moves each direct value toward its target over `dt` seconds; true while any still moves.
    fn step(&mut self, dt: f32) -> bool {
        let targets = self.link.targets();
        let keep = (-RATE * dt).exp();
        let mut moving = false;
        for (i, v) in self.values.iter_mut().enumerate() {
            let Some(&target) = targets.get(i) else {
                continue;
            };
            let p = &self.model.params()[i];
            let snap = SNAP * (p.max - p.min).abs().max(f32::EPSILON);
            let next = target + (*v - target) * keep;
            if (next - target).abs() <= snap {
                *v = target;
            } else {
                *v = next;
                moving = true;
            }
        }
        moving
    }

    /// The values to pose at: the direct values, the idle motion over them, the picks' offsets (an emotion wearing
    /// the model's exp3), the followers the solver does not replace, then blink, breath, physics and the pose.
    fn composed(&mut self, dt: f32, now: f64) -> (Vec<f32>, life::Beat) {
        let life = self.look.life;
        let params = self.model.params();
        let mut values = self.values.clone();
        let idle = self.alive.before_picks(&life, &mut values, now);
        self.drives.apply_with(
            params,
            &self.ease,
            &mut values,
            &self.alive.extras.expressions,
        );
        let follows: Vec<model::Follow> = self
            .model
            .follows()
            .iter()
            .copied()
            .filter(|f| !(life.physics && self.alive.physics_writes(f.to)))
            .collect();
        model::with_follows(params, &follows, &mut values);
        let mut beat = self.alive.after_picks(&life, params, &mut values, dt, now);
        beat.moving |= idle;
        (values, beat)
    }

    /// The hit areas' triangles in clip space, for [`Link::hit`].
    fn hit_triangles(
        &self,
        pose: &Pose,
        clip: ([f32; 2], [f32; 2]),
    ) -> Vec<(String, Vec<[f32; 2]>)> {
        let meshes = self.model.meshes();
        self.alive
            .extras
            .hit_areas
            .iter()
            .filter_map(|(name, i)| {
                let (Some(Some(p)), Some(m)) = (pose.meshes.get(*i), meshes.get(*i)) else {
                    return None;
                };
                let tris = m
                    .triangles
                    .iter()
                    .filter_map(|&k| p.points.get(usize::from(k)))
                    .map(|q| [q[0] * clip.0[0] + clip.1[0], q[1] * clip.0[1] + clip.1[1]])
                    .collect();
                Some((name.clone(), tris))
            })
            .collect()
    }
}

impl Scene3d for Live2d {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let started = std::time::Instant::now();
        let link = self.link.clone();
        let counts = &link.counts;
        counts.frames.fetch_add(1, Relaxed);
        if let Some(framing) = self.link.take_framing() {
            self.look.framing = framing;
        }
        let switched = match self.link.take_life() {
            Some(life) => {
                self.look.life = life;
                true
            }
            None => false,
        };
        let commands = self.link.take_commands();
        let input = switched || !commands.is_empty();
        for command in commands {
            self.ease.take(command, f.now);
        }
        let dt = self
            .last
            .map_or(1.0 / 60.0, |l| (f.now - l).clamp(0.0, 0.1) as f32);
        let direct = self.step(dt);
        let (picks, _) = self.ease.step(f.now);
        let fading = self
            .alive
            .tick(&self.look.life, f.now, input || direct || picks);
        let (values, mut beat) = self.composed(dt, f.now);
        beat.moving |= fading;
        counts
            .physics_steps
            .store(self.alive.physics_steps(), Relaxed);
        if self.posed.as_ref().is_none_or(|(v, _)| *v != values)
            || self.posed_parts != self.alive.parts
        {
            let start = std::time::Instant::now();
            match self.model.pose_with_parts(&values, &self.alive.parts) {
                Ok(pose) => {
                    counts.poses.fetch_add(1, Relaxed);
                    counts
                        .pose_us
                        .store(start.elapsed().as_micros() as u64, Relaxed);
                    self.posed = Some((values, pose));
                    self.posed_parts.clone_from(&self.alive.parts);
                }
                Err(e) => {
                    counts.errors.fetch_add(1, Relaxed);
                    eprintln!("live2d: {e}");
                }
            }
        }
        let clip = clip_of(self.look.framing, self.figure, self.model.y_down(), f.size);
        let [r, g, b, a] = self.look.ground;
        let ground = [r * a, g * a, b * a, a];
        if let Some((_, pose)) = &self.posed {
            let drawn = self.draw.encode(f, self.model.as_ref(), pose, clip, ground);
            counts.meshes.store(u64::from(drawn.meshes), Relaxed);
            counts
                .mask_layers
                .store(u64::from(drawn.mask_layers), Relaxed);
            if !self.alive.extras.hit_areas.is_empty() {
                let hits = self.hit_triangles(pose, clip);
                if let Ok(mut h) = link.hits.lock() {
                    *h = hits;
                }
            }
        }
        counts
            .frame_us
            .store(started.elapsed().as_micros() as u64, Relaxed);
        if direct || picks {
            counts.moving.fetch_add(1, Relaxed);
            self.last = Some(f.now);
            self.at_rest = false;
            return Wake::Frame;
        }
        if beat.moving {
            // only the model's own life moves: at its pace, not every vsync
            counts.moving.fetch_add(1, Relaxed);
            self.last = Some(f.now);
            self.at_rest = false;
            let fps = self.look.life.fps;
            let fps = if fps.is_finite() {
                fps.clamp(1.0, 240.0)
            } else {
                30.0
            };
            return Wake::At(f.now + 1.0 / f64::from(fps));
        }
        self.last = None;
        self.ease.rest();
        if let Some(at) = self
            .ease
            .next_release()
            .into_iter()
            .chain(beat.next)
            .reduce(f64::min)
        {
            return Wake::At(at);
        }
        if !self.at_rest {
            self.at_rest = true;
            counts.rests.fetch_add(1, Relaxed);
        }
        Wake::Idle
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        self.draw = gpu::Draw::new(gpu, format, self.model.as_ref());
        true
    }
}
