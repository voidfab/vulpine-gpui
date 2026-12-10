//! A VRM character as a surface3d scene (feature `vrm`): omuzaki's MToon renderer, morph targets, rig and spring bones
//! on the view's own device, driven by typed expression picks.
//!
//! Drew a VRM through omuzaki on GPUI's device; this is its recommended integration (section 5.1), on omuzaki's crates
//! vendored at `libs/gpui/vendor/omuzaki`:
//!
//! - [`VrmModel::load`] reads a VRM (1.0 first, else 0.x) and prepares it as an avatar on the CPU (the humanoid map,
//!   the T rest, the ARKit channels its presets give, MToon, springs). A file that is not a humanoid VRM is refused.
//! - [`VrmScene::new`] puts it on `WgpuRenderer::from_device` with the view's device, so it is built on the view's
//!   producer thread (`Surface3d::open_on_producer_with`): nothing crosses threads but the model and the picks.
//! - Each frame runs the kit's own loop (`stage.rs`, in place of omuzaki-stage): rig and springs, the expression
//!   evaluator, the render into the renderer's target, and a blit into the drawable.
//! - Typed picks ([`Pick`], decision.v1-shaped: one `noul` per expression question; [`picks_from_nouls`]) and the
//!   fake stream ([`Command::Stream`], which also sways the body) arrive on a channel; the view's
//!   [`FrameWaker`](vulpine_gpui_surface::FrameWaker) wakes the producer for them.
//! - **At rest it draws nothing**: once every weight reaches its pick, the stream has stopped and the springs have had
//!   [`SETTLE_FRAMES`] frames to come to rest, the scene answers [`Wake::Idle`]; a held pick answers [`Wake::At`] its
//!   release.
//! - The drawable stays 8-bit sRGB (`FORMAT`): no wide gamut, as for the other scenes.
//! - Every VRM preset an [`Expression`] names reaches the model whole through a channel of its own (`route.rs`); the
//!   decision model's `expression` choice becomes picks ([`picks_from_answer`], through an [`ExpressionDriver`]:
//!   [`FakeStream`] in tests, the app's decision client for real); the mouth shapes play as a [`LipTrack`] on the lip
//!   presets aa, ih, ou, ee and oh ([`Command::Speak`]), and the scene rests once it has settled.
//! - The picks, the ease, the lips and the expression question are the shared puppeting contract's now
//!   ([`crate::avatar`], re-exported here unchanged); what is the VRM's own stays here (`presets.rs`: each expression's
//!   preset and ARKit channels, the eyes' look channels). Each frame draws the face composed under the override table
//!   ([`Ease::face`]) and the gaze split: the spine, chest, neck and head turned on the animator's base pose, the eyes
//!   on the `eyeLook*` channels.

mod clips;
mod eyes;
mod framing;
mod gpu;
mod motion;
mod presets;
mod route;
mod stage;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_expressions;
#[cfg(test)]
mod tests_motion;
#[cfg(test)]
mod tests_puppeting;
#[cfg(test)]
mod tests_real_model;
#[cfg(test)]
mod tests_vrm_puppet;
mod upload;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use omuzaki_anim_api::{ChannelBuf, HumanoidBone, Pose};
use omuzaki_avatar_api::avatar::ImportedAvatar;
use omuzaki_avatar_api::gaze::AvatarGaze;
use omuzaki_core::colour::Colour;
use omuzaki_core::glam::{Mat4, UVec2, Vec3};
use omuzaki_render::WgpuRenderer;
use omuzaki_render_api::{
    AlphaEncoding, Background, Camera, Light, Projection, Renderer, Scene, TargetDesc, TargetId,
};

// The shared puppeting contract, re-exported where and the callers found it.
pub use crate::avatar::{
    decide, expression_answer, expression_question, expression_request, face_from_answer,
    mood_weights, picks_from_answer, picks_from_nouls, stream_pick, Command, DecisionAnswer,
    DecisionAnswerValue, DecisionQuestion, DecisionRequest, Ease, Expression, ExpressionDriver,
    FakeStream, LipTrack, Lips, Mood, Pick, PickError, Weights, EXPRESSIONS, FLOOR,
    GUARD_TOLERANCE, LIP_EASE_MS, QUESTION,
};
use crate::vrm::Meta;
use crate::vrma::Vrma;
pub use clips::CROSSFADE_S;
pub use framing::Bounds;
pub use motion::{breathe, Life, Routine, BREATH_S, FLICK_S, LIFE_HZ};
pub use presets::eye_channels;
pub use route::{Route, Routes};

use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// Frames the scene keeps drawing after the stream stopped, so the springs come to rest before the view does (90: 1.5 s
/// at 60 fps).
pub const SETTLE_FRAMES: u32 = 90;

/// How far the body sways while the stream runs, radians (the springs follow it).
const SWAY_RAD: f32 = 0.35;

/// Why a VRM could not be loaded or drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum VrmError {
    /// The file could not be read.
    Read(String),
    /// Neither importer took it, or the avatar preparation refused it (not a humanoid VRM).
    Import(String),
    /// The avatar breaks a rule the frame loop needs.
    Avatar(String),
    /// The springs or constraints do not fit the skeleton.
    Rig(String),
    /// The renderer refused a resource or a frame.
    Render(String),
}

impl std::fmt::Display for VrmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VrmError::Read(s) => write!(f, "read: {s}"),
            VrmError::Import(s) => write!(f, "import: {s}"),
            VrmError::Avatar(s) => write!(f, "avatar: {s}"),
            VrmError::Rig(s) => write!(f, "rig: {s}"),
            VrmError::Render(s) => write!(f, "render: {s}"),
        }
    }
}

impl std::error::Error for VrmError {}

/// A VRM read and prepared on the CPU, ready to go on a view's device.
pub struct VrmModel {
    avatar: ImportedAvatar,
    /// Geometry skinned into the relaxed pose, for full-body viewport fitting.
    pub bounds: Bounds,
    /// Upper-body geometry for the opt-in portrait camera.
    pub portrait_bounds: Bounds,
    /// Where each expression goes on this model (its presets bound to channels of their own).
    pub routes: Routes,
    /// The file's name, its VRM version, and what the preparation made of it.
    pub info: ModelInfo,
}

/// What a loaded VRM holds, for a window's words and a receipt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelInfo {
    pub file: String,
    /// `1.0` or `0.x`.
    pub version: &'static str,
    pub meshes: usize,
    pub mtoon_materials: usize,
    /// Every expression the avatar has, by name (a VRM preset like `happy`, or an ARKit channel's copy).
    pub expressions: Vec<String>,
    /// Spring chains, all the file's own.
    pub spring_chains: usize,
    /// The head's height in the rest pose, metres (the camera frames by it).
    pub height_m: f32,
    /// The preparation's findings (what it fixed, dropped or could not map).
    pub findings: usize,
    /// Full import and preparation findings for local intake inspection.
    pub finding_details: Vec<String>,
    /// The expressions that reach their own preset (question ids).
    pub presets: Vec<&'static str>,
    /// The expressions that reach nothing on this model (no preset, no ARKit channel), e.g. `surprised` on a VRM 0.x
    /// file.
    pub missing: Vec<&'static str>,
    /// Who made the model and what its license allows, in words (the VRM spec asks an app to show it).
    pub meta: Meta,
    /// How the eyes follow a gaze on this model: `eye bones`, `eye shapes`, `look presets` or `none` (omuzaki's route,
    /// chosen at preparation).
    pub gaze_route: &'static str,
}

impl VrmModel {
    /// Reads and prepares the VRM at `path`.
    pub fn load(path: &Path) -> Result<VrmModel, VrmError> {
        let bytes =
            std::fs::read(path).map_err(|e| VrmError::Read(format!("{}: {e}", path.display())))?;
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        VrmModel::from_bytes(&bytes, &file)
    }

    /// Prepares a VRM held in `bytes`, called `file`.
    pub fn from_bytes(bytes: &[u8], file: &str) -> Result<VrmModel, VrmError> {
        // the registrations an omuzaki app makes at startup: the shading programs here; the importers and contracts in
        // the glTF/VRM loader's import (the import moved to the renderers layer)
        omuzaki_render::link();
        let imported = crate::vrm::import(bytes, file).map_err(|e| VrmError::Import(e.0))?;
        let (mut avatar, version, findings, finding_details, meta) = (
            imported.avatar,
            imported.version,
            imported.findings,
            imported.finding_details,
            imported.meta,
        );
        let routes = Routes::bind(&mut avatar);
        let bounds = pose_bounds(&avatar, &stage::at_ease(&avatar.bind));
        let portrait_bounds = pose_bounds_above(
            &avatar,
            &stage::at_ease(&avatar.bind),
            head_height(&avatar) * 0.72,
        );
        let info = ModelInfo {
            file: file.to_string(),
            version,
            meshes: avatar.meshes.len(),
            mtoon_materials: avatar.mtoon.len(),
            expressions: avatar
                .expressions
                .iter()
                .map(|e| e.name.to_string())
                .collect(),
            spring_chains: avatar.springs.chains.len(),
            height_m: head_height(&avatar),
            findings,
            finding_details,
            presets: routes.presets(),
            missing: routes.missing(),
            meta,
            gaze_route: gaze_route(avatar.gaze),
        };
        Ok(VrmModel {
            avatar,
            bounds,
            portrait_bounds,
            routes,
            info,
        })
    }
}

/// A gaze route in words.
fn gaze_route(gaze: AvatarGaze) -> &'static str {
    match gaze {
        AvatarGaze::Bone => "eye bones",
        AvatarGaze::NativeArkit => "eye shapes",
        AvatarGaze::Presets => "look presets",
        _ => "none",
    }
}

/// Skin vertices into the same normalized relaxed pose the renderer starts in.
/// Accessor bounds may be mesh-local and cannot be used directly as a camera target.
fn pose_bounds(avatar: &ImportedAvatar, pose: &omuzaki_anim_api::HumanoidPose) -> Bounds {
    pose_bounds_above(avatar, pose, f32::NEG_INFINITY)
}

fn pose_bounds_above(
    avatar: &ImportedAvatar,
    pose: &omuzaki_anim_api::HumanoidPose,
    floor: f32,
) -> Bounds {
    use omuzaki_avatar_api::anchors::bind_matrices;
    use omuzaki_char_api::JointRef;
    let world = bind_matrices(&avatar.skeleton, pose);
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for mesh in &avatar.meshes {
        let palette: Vec<Mat4> = mesh
            .mesh
            .joint_bones
            .iter()
            .zip(&mesh.inverse_bind)
            .map(|(joint, inverse)| {
                let bone = match joint {
                    JointRef::Humanoid(b) => avatar.skeleton.humanoid_bone(*b),
                    JointRef::Named(n) => avatar.skeleton.find(n.as_str()),
                };
                bone.and_then(|b| world.get(b.index()))
                    .copied()
                    .unwrap_or(Mat4::IDENTITY)
                    * *inverse
            })
            .collect();
        let geometry = &mesh.mesh.geometry;
        for (i, vertex) in geometry.positions.iter().enumerate() {
            let p = match (geometry.joints.get(i), geometry.weights.get(i)) {
                (Some(joints), Some(weights)) if !palette.is_empty() => {
                    joints.iter().zip(weights).fold(Vec3::ZERO, |p, (j, w)| {
                        p + palette
                            .get(usize::from(*j))
                            .copied()
                            .unwrap_or(Mat4::IDENTITY)
                            .transform_point3(*vertex)
                            * *w
                    })
                }
                _ => *vertex,
            };
            if p.is_finite() && p.y >= floor {
                min = min.min(p);
                max = max.max(p);
            }
        }
    }
    if !min.is_finite() || !max.is_finite() || max.y - min.y < 0.05 {
        Bounds {
            min: Vec3::new(-0.5, 0.0, -0.3),
            max: Vec3::new(0.5, head_height(avatar) * 1.2, 0.3),
        }
    } else {
        Bounds { min, max }
    }
}

/// The head's height in the rest pose (1.6 m when the skeleton has no head).
fn head_height(avatar: &ImportedAvatar) -> f32 {
    rest_height(avatar, HumanoidBone::Head, 1.6)
}

/// The hips' height in the rest pose (0.9 m when the skeleton has none): a clip's hips motion scales by it.
fn hips_height(avatar: &ImportedAvatar) -> f32 {
    rest_height(avatar, HumanoidBone::Hips, 0.9)
}

/// `bone`'s height in the rest pose, else `fallback`.
fn rest_height(avatar: &ImportedAvatar, bone: HumanoidBone, fallback: f32) -> f32 {
    let skeleton = &avatar.skeleton;
    let Some(found) = skeleton.humanoid_bone(bone) else {
        return fallback;
    };
    let mut world = Box::new(Pose::IDENTITY);
    skeleton.world_pose(&skeleton.rest_pose(), &mut world);
    let y = world.local[found.index()].to_mat4().w_axis.y;
    if y.is_finite() && y > 0.05 {
        y
    } else {
        fallback
    }
}

/// What a view's words and a test read from any thread.
#[derive(Debug, Default)]
pub struct Probe {
    /// Frames drawn.
    pub draws: AtomicU64,
    /// The scene's build on the producer thread (upload, pipelines), ns.
    pub build_ns: AtomicU64,
    /// The first frame's CPU time, ns.
    pub first_draw_ns: AtomicU64,
    /// CPU time inside the draws, ns, summed.
    pub draw_ns: AtomicU64,
    /// The bracket's GPU time, ns, summed, over `gpu_frames` frames.
    pub gpu_ns: AtomicU64,
    pub gpu_frames: AtomicU64,
    /// The largest morph weight the last frame drew, thousandths.
    pub weight_milli: AtomicU64,
    /// How far the tracked spring tip moved in the avatar's own frame from where it first stood, mm, the most.
    pub spring_mm: AtomicU64,
    /// Validation errors the frames raised.
    pub errors: AtomicU64,
    /// The build's notes and the first errors.
    pub notes: Mutex<Vec<String>>,
    /// The largest lip weight the last frame drew, thousandths (0 when nothing is spoken).
    pub lip_milli: AtomicU64,
    /// Real rig wrist displacement from its relaxed model-space position, mm.
    pub hand_travel_mm: AtomicU64,
    /// The largest eye-bone turn the last frame drew, thousandths of a degree (0 off the bone gaze route).
    pub eye_milli_deg: AtomicU64,
}

impl Probe {
    pub fn note(&self, text: impl Into<String>) {
        if let Ok(mut n) = self.notes.lock()
            && n.len() < 32
        {
            n.push(text.into());
        }
    }

    /// The mean bracket GPU time a frame, ms (`None` before the first stamp is read back).
    pub fn gpu_ms(&self) -> Option<f64> {
        let frames = self.gpu_frames.load(Relaxed);
        (frames > 0).then(|| self.gpu_ns.load(Relaxed) as f64 / frames as f64 / 1e6)
    }
}

/// The VRM on omuzaki's renderer, on the view's device.
pub struct VrmScene {
    renderer: WgpuRenderer,
    frame: stage::AvatarFrame,
    target: TargetId,
    blit: gpu::Blit,
    bracket: gpu::Bracket,
    size: (u32, u32),
    rx: Receiver<Command>,
    ease: Ease,
    channels: ChannelBuf,
    sway: f32,
    settle: u32,
    /// The spring chain's tip the probe follows (the first chain's last bone) and where it first stood.
    tip: Option<(omuzaki_anim_api::BoneId, Option<Vec3>)>,
    probe: Arc<Probe>,
    /// Where each expression goes on this model.
    routes: Routes,
    bounds: Bounds,
    motions: Option<Receiver<Routine>>,
    reduce_motion: bool,
    hand_rest: Option<Vec3>,
    /// Idle life (breath and blinks at rest).
    life: Life,
}

impl VrmScene {
    /// Opt-in portrait framing on the same renderer and authored materials.
    /// Existing callers retain the full-body camera.
    pub fn new_portrait(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        mut model: VrmModel,
        rx: Receiver<Command>,
        probe: Arc<Probe>,
    ) -> Result<VrmScene, VrmError> {
        model.bounds = model.portrait_bounds;
        probe.note("portrait: original authored materials, upper-body geometry framing");
        Self::new(gpu, format, model, rx, probe)
    }

    /// Puts `model` on `gpu`'s device (call it on the view's producer thread), drawing into `format` targets.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        model: VrmModel,
        rx: Receiver<Command>,
        probe: Arc<Probe>,
    ) -> Result<VrmScene, VrmError> {
        let start = Instant::now();
        let mut renderer =
            WgpuRenderer::from_device(&gpu.adapter, gpu.device.clone(), gpu.queue.clone())
                .map_err(|e| VrmError::Render(format!("from_device: {e}")))?;
        let size = (640, 400);
        let target = renderer
            .create_target(&TargetDesc {
                size: UVec2::new(size.0, size.1),
                alpha: AlphaEncoding::Straight,
            })
            .map_err(|e| VrmError::Render(format!("create_target: {e}")))?;
        let tip = model
            .avatar
            .springs
            .chains
            .first()
            .and_then(|c| c.joints.last().map(|j| (j.bone, None)));
        let bounds = model.bounds;
        let routes = model.routes;
        let frame =
            stage::AvatarFrame::new(&mut renderer, model.avatar, scene(bounds, 1.6), target)?;
        probe.note(format!(
            "whole-body framing: min {:?}, max {:?}",
            bounds.min, bounds.max
        ));
        probe.note(format!(
            "omuzaki on {} (the view's device), morph path {}",
            gpu.adapter.get_info().name,
            renderer.morph_path()
        ));
        probe
            .build_ns
            .store(start.elapsed().as_nanos() as u64, Relaxed);
        Ok(VrmScene {
            blit: gpu::Blit::new(&gpu.device, format),
            bracket: gpu::Bracket::new(gpu),
            renderer,
            frame,
            target,
            size,
            rx,
            ease: Ease::default(),
            channels: ChannelBuf::NEUTRAL,
            sway: 0.0,
            settle: 0,
            tip,
            probe,
            routes,
            bounds,
            motions: None,
            reduce_motion: false,
            hand_rest: None,
            life: Life::Still,
        })
    }

    /// Optional local showcase adapter, not a decision.v1 or shared avatar command.
    pub fn with_motion(mut self, motions: Receiver<Routine>, reduce_motion: bool) -> Self {
        self.motions = Some(motions);
        self.reduce_motion = reduce_motion;
        self
    }

    /// The avatar lives at rest ([`Life::Alive`]: it breathes and blinks, drawn at [`LIFE_HZ`]) or rests still.
    pub fn with_life(mut self, life: Life) -> Self {
        self.set_life(life);
        self
    }

    fn set_life(&mut self, life: Life) {
        self.life = life;
        self.ease.alive = life == Life::Alive;
        self.frame.set_life(life);
    }

    /// The VRMA clips [`Routine::Clip`] plays, by index, bound to this model (their hips' motion scaled to its hips
    /// height).
    pub fn with_clips(mut self, library: Vec<Vrma>) -> Self {
        let hips = hips_height(&self.frame.avatar);
        self.frame.set_clips(library, hips);
        self
    }

    /// The clips' names, in library order.
    pub fn clip_names(&self) -> Vec<String> {
        self.frame.clip_names()
    }

    /// Whether the avatar lives at rest.
    pub fn life(&self) -> Life {
        self.life
    }

    /// The lip weights of the last frame, in [`Lips`] order.
    pub fn lips(&self) -> Lips {
        self.ease.lips
    }

    /// Where `expression` goes on this model.
    pub fn route(&self, expression: Expression) -> Route {
        self.routes.of(expression)
    }

    /// The morph weights of the last frame, mesh after mesh.
    pub fn weights(&self) -> &[f32] {
        self.frame.weights()
    }

    /// The eased expression weights of the last frame, in [`Expression::ALL`] order.
    pub fn expression_weights(&self) -> Weights {
        self.ease.now
    }

    /// The face the last frame drew (composed under the override table), in [`Expression::ALL`] order.
    pub fn drawn_face(&self) -> Weights {
        self.ease.face().weights
    }

    /// Frames left before the springs are counted at rest.
    pub fn settling(&self) -> u32 {
        self.settle
    }

    /// Gives the avatar's resources back to the renderer (a view closing).
    pub fn release(&mut self) -> Result<(), VrmError> {
        self.frame.release(&mut self.renderer)
    }

    /// The spring tip's travel in the avatar's own (model) space, the sway left out: a rigid tail does not move
    /// there, a spring does.
    fn follow_tip(&mut self) {
        let Some((bone, first)) = &mut self.tip else {
            return;
        };
        let Some(world) = self.frame.bone_world(*bone) else {
            return;
        };
        let at = world.w_axis.truncate();
        let from = *first.get_or_insert(at);
        let mm = (at - from).length() * 1000.0;
        self.probe.spring_mm.fetch_max(mm as u64, Relaxed);
    }

    /// The spring tip's position in the avatar's own space as the last frame posed it (tests).
    pub fn spring_tip(&self) -> Option<Vec3> {
        let (bone, _) = self.tip?;
        self.frame.bone_world(bone).map(|m| m.w_axis.truncate())
    }
}

/// The scene the avatar stands in: a camera framing a figure whose head is `height` metres up (from the waist up to
/// a little above the head, so the face reads at a tile's size and a tail or skirt still shows), a key light and a
/// sky/ground fill, the kit's slate background.
fn scene(bounds: Bounds, aspect: f32) -> Scene {
    let fov = 30.0_f32;
    let (eye, center, far) = bounds.camera(aspect);
    let mut scene = Scene::new(Camera::look_at(
        eye,
        center,
        Vec3::Y,
        Projection::Perspective {
            fov_y_deg: fov,
            near: 0.05,
            far,
        },
    ));
    scene.background = Background::Solid {
        colour: Colour::rgb(15, 23, 42),
    };
    scene.lights = vec![
        Light::Directional {
            to_light: Vec3::new(0.4, 0.8, 0.6),
            colour: Colour::rgb(255, 255, 255),
            intensity: 2.2,
            casts_shadow: false,
        },
        Light::Hemisphere {
            sky: Colour::rgb(200, 210, 230),
            ground: Colour::rgb(90, 80, 70),
            intensity: 0.6,
        },
    ];
    scene
}

impl Scene3d for VrmScene {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let start = Instant::now();
        if let Some(rx) = &self.motions {
            let motions: Vec<Routine> = rx.try_iter().collect();
            for motion in motions {
                match motion {
                    Routine::Life(life) => {
                        self.set_life(life);
                        continue;
                    }
                    Routine::Clip(which) => {
                        self.frame.play_clip(which);
                        self.probe.note(format!("clip: {which:?}"));
                        continue;
                    }
                    Routine::Idle | Routine::Wave | Routine::Reset | Routine::Flick { .. } => {}
                }
                self.frame.start_motion(motion, self.reduce_motion);
                self.settle = SETTLE_FRAMES;
                self.probe
                    .note(format!("local procedural motion: {motion:?}"));
            }
        }
        while let Ok(command) = self.rx.try_recv() {
            self.ease.take(command, frame.now);
        }
        let (moving, dt) = self.ease.step(frame.now);
        // The face composed under the override table, then the gaze: the eyes on their look channels, the body on the
        // base pose
        let face = self.ease.face();
        for expression in Expression::ALL {
            self.routes
                .apply(expression, face.get(expression), &mut self.channels);
        }
        let gaze = self.ease.gaze_pose();
        let (reach_yaw, reach_pitch) = self.ease.gaze.split.eyes_max;
        eye_channels(&gaze, reach_yaw, reach_pitch, &mut self.channels);
        self.frame.set_gaze(&gaze);
        let lip = self.ease.lips.iter().fold(0.0f32, |m, w| m.max(*w));
        self.probe.lip_milli.store((lip * 1000.0) as u64, Relaxed);
        let rig_motion = self.frame.motion_active();
        if self.ease.streaming || rig_motion {
            self.sway += dt as f32;
            self.settle = SETTLE_FRAMES;
        } else {
            self.sway = 0.0;
            self.settle = self.settle.saturating_sub(1);
        }
        let yaw = if self.ease.streaming && !self.reduce_motion {
            SWAY_RAD * (self.sway * 2.2).sin()
        } else {
            0.0
        };
        if frame.size != self.size {
            self.size = frame.size;
            self.frame.scene.camera = scene(
                self.bounds,
                frame.size.0.max(1) as f32 / frame.size.1.max(1) as f32,
            )
            .camera;
            let size = UVec2::new(frame.size.0.max(1), frame.size.1.max(1));
            if let Err(e) = self.renderer.resize_target(self.target, size) {
                self.probe.note(format!("resize_target: {e}"));
            }
        }
        let root = Mat4::from_rotation_y(yaw);
        {
            // the renderer submits its own command buffers: under the device's submit lock, in an error scope
            let _quiet = frame.gpu.submitting();
            let scope = frame
                .gpu
                .device
                .push_error_scope(wgpu::ErrorFilter::Validation);
            let probe = &self.probe;
            let stamp = self.bracket.before(frame.gpu, |ms| {
                if ms.is_finite() && ms >= 0.0 {
                    probe
                        .gpu_ns
                        .fetch_add((f64::from(ms) * 1e6) as u64, Relaxed);
                    probe.gpu_frames.fetch_add(1, Relaxed);
                }
            });
            let ticked = self
                .frame
                .tick(&mut self.renderer, &self.channels, root, dt as f32);
            self.bracket.after(frame.gpu, stamp);
            if let Err(e) = ticked {
                self.probe.note(format!("tick: {e}"));
            }
            if let Some(e) = pollster::block_on(scope.pop())
                && self.probe.errors.fetch_add(1, Relaxed) < 3
            {
                self.probe.note(format!("validation: {e}"));
            }
        }
        let (left, right) = self.frame.eye_turns;
        let eye = [left.yaw, left.pitch, right.yaw, right.pitch]
            .iter()
            .fold(0.0f32, |m, a| m.max(a.abs()));
        self.probe
            .eye_milli_deg
            .store((eye * 1000.0) as u64, Relaxed);
        let top = self.frame.weights().iter().fold(0.0f32, |m, w| m.max(*w));
        self.probe
            .weight_milli
            .store((top.max(0.0) * 1000.0) as u64, Relaxed);
        self.follow_tip();
        match self.renderer.target_texture(self.target) {
            Ok(texture) => self.blit.draw(frame, &texture),
            Err(e) => self.probe.note(format!("target_texture: {e}")),
        }
        let ns = start.elapsed().as_nanos() as u64;
        if let Some(hand) = self
            .frame
            .avatar
            .skeleton
            .humanoid_bone(HumanoidBone::RightHand)
            .and_then(|b| self.frame.bone_world(b))
        {
            let position = hand.w_axis.truncate();
            let rest = *self.hand_rest.get_or_insert(position);
            self.probe
                .hand_travel_mm
                .fetch_max(((position - rest).length() * 1000.0) as u64, Relaxed);
        }
        if self.probe.draws.fetch_add(1, Relaxed) == 0 {
            self.probe.first_draw_ns.store(ns, Relaxed);
        }
        self.probe.draw_ns.fetch_add(ns, Relaxed);
        self.wake(moving, frame.now)
    }

    fn rebuild(&mut self, _gpu: &Gpu, _format: wgpu::TextureFormat) -> bool {
        // the avatar's resources lived on the lost device; the window opens the view again
        false
    }
}

impl VrmScene {
    /// Rest once nothing moves, the stream stopped and the springs had their frames; a held pick wakes at its release.
    /// A living avatar never rests: with nothing else moving it draws its breath at [`LIFE_HZ`] (the clock keeps
    /// running, so the breath and the springs step by real time).
    fn wake(&mut self, moving: bool, now: f64) -> Wake {
        if moving || self.settle > 0 || self.ease.streaming || self.frame.motion_active() {
            return Wake::Frame;
        }
        if self.life == Life::Alive {
            let next = now + 1.0 / LIFE_HZ;
            return Wake::At(self.ease.next_release().map_or(next, |at| at.min(next)));
        }
        self.ease.rest();
        match self.ease.next_release() {
            Some(at) => Wake::At(at),
            None => Wake::Idle,
        }
    }
}

impl Drop for VrmScene {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
