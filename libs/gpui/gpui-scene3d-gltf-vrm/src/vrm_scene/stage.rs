//! The kit's frame loop for an imported avatar, in place of omuzaki-stage's `AvatarStage` (section 5.1: the stage
//! brings 39 crates; a character needs its rig, its evaluator and an upload).
//!
//! One frame, in omuzaki's order:
//! 1. the pose goes through the rig: humanoid pose, IK and look-at, node constraints, spring bones;
//! 2. the expression evaluator turns the channels into morph weights and material binds, and a material a bind moved
//!    is re-sent;
//! 3. the scene gets one instance per mesh, its joint run (each bone's model-space matrix times the mesh's own inverse
//!    bind) and the morph weights, and is rendered into the target.
//!
//! Ported from omuzaki-stage's `avatar/mod.rs`, `avatar/draw.rs`, `avatar/ease.rs` and `frame/rig.rs` (Dazsel and
//! Omuzaki contributors, MIT OR Apache-2.0; notice in this crate's
//! `LICENSE-omuzaki`). Left out: the ground disc, the
//! environment and the backdrop (the kit's scene sets its own background and lights). The bone
//! gaze route is `eyes.rs`.

use omuzaki_anim_api::{
    BoneId, ChannelBuf, HumanoidBone, HumanoidPose, IkGoals, IkSolver, Pose, Skeleton, Tick,
    MAX_BONES,
};
use omuzaki_avatar::buffers::{BindDeltas, MorphWeights};
use omuzaki_avatar::evaluator::ExpressionEvaluator;
use omuzaki_avatar_api::avatar::ImportedAvatar;
use omuzaki_avatar_api::gaze::AvatarLookAt;
use omuzaki_char_api::JointRef;
use omuzaki_core::glam::{Mat4, Quat, Vec3};
use omuzaki_core::time::Seconds;
use omuzaki_render_api::{
    FrameInfo, FrameReport, Instance, JointRange, MaterialId, MeshId, MorphRange, Quality,
    Renderer, Scene, TargetId,
};
use omuzaki_rig::constraint::VrmConstraintSolver;
use omuzaki_rig::full::FullRig;
use omuzaki_rig::ik::look_at::LookAtIk;
use omuzaki_rig::ik::TwoBoneIk;
use omuzaki_rig::skeleton::RigSkeleton;
use omuzaki_rig::spring::VrmSpringSolver;

use super::eyes;
use super::upload::AvatarUpload;
use super::VrmError;
use crate::avatar::gaze::GazePose;

/// Both IK solvers as one: the gaze first (it turns the chest and neck, which carry the arms), then the limbs.
#[derive(Debug, Default)]
struct LimbsAndGaze {
    limbs: TwoBoneIk,
    gaze: LookAtIk,
}

impl IkSolver for LimbsAndGaze {
    fn solve(&mut self, skeleton: &Skeleton, goals: &IkGoals, pose: &mut Pose) {
        self.gaze.solve(skeleton, goals, pose);
        self.limbs.solve(skeleton, goals, pose);
    }

    fn reset(&mut self) {
        self.limbs.reset();
        self.gaze.reset();
    }
}

/// One joint of a mesh's run: the bone that moves it and the mesh's inverse bind for it.
#[derive(Copy, Clone, Debug)]
struct Joint {
    bone: usize,
    inverse_bind: Mat4,
}

/// What one mesh needs each frame, resolved once.
#[derive(Debug)]
struct Draw {
    mesh: MeshId,
    material: MaterialId,
    casts_shadow: bool,
    order: i16,
    skin: Option<JointRange>,
    morph: Option<MorphRange>,
}

/// An imported avatar on a renderer with everything its frame loop needs.
pub(super) struct AvatarFrame {
    pub(super) avatar: ImportedAvatar,
    upload: Option<AvatarUpload>,
    rig: FullRig<LimbsAndGaze, VrmSpringSolver>,
    local: Box<Pose>,
    skin: Vec<Mat4>,
    evaluator: ExpressionEvaluator,
    weights: MorphWeights,
    binds: BindDeltas,
    draws: Vec<Draw>,
    joints: Box<[Joint]>,
    /// The pose an animator layers onto: the bind with T-pose arms lowered to hang at ease.
    base: HumanoidPose,
    motion: super::motion::Player,
    /// The avatar breathes at rest.
    life: super::Life,
    /// The VRMA clips and the one playing.
    clips: super::clips::Clips,
    /// The gaze's body share this frame, degrees (yaw, pitch) per spine, chest, neck and head.
    gaze: [(f32, f32); 4],
    /// The range maps the eye bones follow, on the bone gaze route only.
    eye_bones: Option<AvatarLookAt>,
    /// The eye turns the last frame drew (left, right).
    pub(super) eye_turns: (eyes::EyeTurn, eyes::EyeTurn),
    pub(super) scene: Scene,
    target: TargetId,
    quality: Quality,
    index: u64,
    time: f64,
}

impl AvatarFrame {
    /// Checks `avatar`, uploads it to `renderer` and prepares its frame loop. Cold: allocates.
    pub(super) fn new(
        renderer: &mut dyn Renderer,
        avatar: ImportedAvatar,
        mut scene: Scene,
        target: TargetId,
    ) -> Result<Self, VrmError> {
        avatar
            .validate()
            .map_err(|e| VrmError::Avatar(e.to_string()))?;
        let evaluator = ExpressionEvaluator::new(&avatar);
        let weights = evaluator.morph_weights();
        let binds = evaluator.bind_deltas();
        let upload = AvatarUpload::upload(renderer, &avatar, &binds)?;
        let prepared = rig_for(&avatar).and_then(|rig| {
            plan(&avatar, &upload, &weights).map(|(draws, joints)| (rig, draws, joints))
        });
        let (rig, draws, joints) = match prepared {
            Ok(parts) => parts,
            Err(error) => {
                let _ = upload.release(renderer);
                return Err(error);
            }
        };
        scene.instances.reserve(draws.len());
        scene.joints.reserve(joints.len());
        scene.morph_weights.reserve(weights.as_slice().len());
        let bones = avatar.skeleton.len().min(MAX_BONES);
        Ok(Self {
            base: at_ease(&avatar.bind),
            motion: super::motion::Player::default(),
            life: super::Life::Still,
            clips: super::clips::Clips::default(),
            gaze: [(0.0, 0.0); 4],
            eye_bones: eyes::bone_route(avatar.gaze, avatar.look_at),
            eye_turns: Default::default(),
            avatar,
            upload: Some(upload),
            rig,
            local: Box::new(Pose::IDENTITY),
            skin: vec![Mat4::IDENTITY; bones],
            evaluator,
            weights,
            binds,
            draws,
            joints,
            scene,
            target,
            quality: Quality::live(),
            index: 0,
            time: 0.0,
        })
    }

    /// Runs one frame of `dt` seconds with `channels`, the avatar at `root`, and renders it into the target.
    pub(super) fn tick(
        &mut self,
        renderer: &mut dyn Renderer,
        channels: &ChannelBuf,
        root: Mat4,
        dt: f32,
    ) -> Result<FrameReport, VrmError> {
        let tick = Tick {
            index: self.index,
            time: Seconds(self.time),
            dt,
        };
        self.index += 1;
        self.time += f64::from(dt);
        self.rig.set_goals(&IkGoals::NONE);
        let (animated, _) = self.motion.pose(&self.base, self.time);
        let mut animated = self.clips.pose(&animated, self.time);
        if self.life == super::Life::Alive {
            animated = super::motion::breathe(&animated, self.time as f32);
        }
        // A flick last, so a clip's head track never erases it; it starts at this frame's time
        let (animated, _) = self.motion.flick(&animated, self.time);
        let mut posed = gazed(&animated, &self.gaze);
        if let Some(look_at) = &self.eye_bones {
            self.eye_turns = eyes::eye_turns(look_at, channels);
            posed = eyes::turned(&posed, self.eye_turns);
        }
        self.rig
            .solve_and_skin(tick, &posed, &mut self.local, &mut self.skin);
        self.evaluator
            .evaluate(channels, &mut self.weights, &mut self.binds);
        if let Some(upload) = self.upload.as_mut() {
            upload.send_binds(renderer, &self.binds)?;
        }
        self.fill(root);
        self.scene.frame = FrameInfo {
            index: self.index,
            time: tick.time,
        };
        renderer
            .render(self.target, &self.scene, &self.quality)
            .map_err(|e| VrmError::Render(format!("the frame: {e}")))
    }

    /// The scene's instances, joint palette and morph weights for this frame. Hot path: nothing allocates.
    fn fill(&mut self, root: Mat4) {
        let world = self.rig.world();
        let scene = &mut self.scene;
        scene.instances.clear();
        scene.joints.clear();
        scene.morph_weights.clear();
        scene
            .morph_weights
            .extend_from_slice(self.weights.as_slice());
        scene.joints.extend(
            self.joints
                .iter()
                .map(|j| world.local[j.bone].to_mat4() * j.inverse_bind),
        );
        for draw in &self.draws {
            let mut instance = Instance::new(draw.mesh, draw.material, root);
            instance.casts_shadow = draw.casts_shadow;
            instance.order = draw.order;
            instance.morph = draw.morph;
            instance.skin = draw.skin;
            scene.instances.push(instance);
        }
    }

    /// The gaze's body share for the next frames (the eyes go on the channels).
    pub(super) fn set_gaze(&mut self, gaze: &GazePose) {
        self.gaze = gaze.body;
    }

    /// Idle life on or off.
    pub(super) fn set_life(&mut self, life: super::Life) {
        self.life = life;
    }

    pub(super) fn start_motion(&mut self, motion: super::Routine, reduced: bool) {
        self.motion.start(motion, self.time, reduced);
    }

    pub(super) fn motion_active(&mut self) -> bool {
        self.motion.active(&self.base, self.time) || self.clips.active(self.time)
    }

    /// The clip library, bound to this avatar (its rest hips `hips_height` metres up).
    pub(super) fn set_clips(&mut self, library: Vec<crate::vrma::Vrma>, hips_height: f32) {
        self.clips = super::clips::Clips::new(library, hips_height);
    }

    /// The clips' names, in library order.
    pub(super) fn clip_names(&self) -> Vec<String> {
        self.clips.names()
    }

    /// Plays clip `which` looping (`None`: stops), crossfading.
    pub(super) fn play_clip(&mut self, which: Option<usize>) {
        self.clips.play(which, self.time);
    }

    /// The morph weights of the last frame, mesh after mesh.
    pub(super) fn weights(&self) -> &[f32] {
        self.weights.as_slice()
    }

    /// The model-space matrix of `bone` as the last frame posed it, or `None` for a bone the skeleton lacks.
    pub(super) fn bone_world(&self, bone: BoneId) -> Option<Mat4> {
        (bone.index() < self.avatar.skeleton.len())
            .then(|| self.rig.world().local[bone.index()].to_mat4())
    }

    /// Gives every resource back to `renderer`.
    pub(super) fn release(&mut self, renderer: &mut dyn Renderer) -> Result<(), VrmError> {
        self.upload.take().map_or(Ok(()), |u| u.release(renderer))
    }
}

/// The rig for a body that brings its own skeleton: springs and node constraints from its sets.
fn rig_for(avatar: &ImportedAvatar) -> Result<FullRig<LimbsAndGaze, VrmSpringSolver>, VrmError> {
    let skeleton = RigSkeleton::new(avatar.skeleton.clone());
    let springs = if avatar.springs.chains.is_empty() {
        None
    } else {
        Some(
            VrmSpringSolver::new(&avatar.springs, skeleton.skeleton())
                .map_err(|e| VrmError::Rig(e.to_string()))?,
        )
    };
    let mut rig = FullRig::from_parts(skeleton.clone(), LimbsAndGaze::default(), springs);
    if !avatar.constraints.constraints.is_empty() {
        let solver = VrmConstraintSolver::new(&avatar.constraints, skeleton.skeleton())
            .map_err(|e| VrmError::Rig(e.to_string()))?;
        rig = rig.with_constraints(solver);
    }
    Ok(rig)
}

/// The bone a mesh's joint names in `avatar`'s skeleton.
fn bone_of(avatar: &ImportedAvatar, joint: &JointRef) -> Option<usize> {
    let id = match joint {
        JointRef::Humanoid(bone) => avatar.skeleton.humanoid_bone(*bone),
        JointRef::Named(name) => avatar.skeleton.find(name.as_str()),
    }?;
    (id.index() < MAX_BONES).then_some(id.index())
}

/// Every mesh resolved against its upload, the skeleton and the evaluator's weight layout, in `render_order`; and the
/// joint palette, one run per distinct skin.
fn plan(
    avatar: &ImportedAvatar,
    upload: &AvatarUpload,
    weights: &MorphWeights,
) -> Result<(Vec<Draw>, Box<[Joint]>), VrmError> {
    if upload.meshes.len() != avatar.meshes.len() || weights.meshes() != avatar.meshes.len() {
        return Err(VrmError::Avatar(
            "the upload or the weights were made for another avatar".into(),
        ));
    }
    let mut keyed = Vec::with_capacity(avatar.meshes.len());
    let mut palette: Vec<Joint> = Vec::new();
    let mut runs: Vec<JointRange> = Vec::new();
    for (index, (avatar_mesh, up)) in avatar.meshes.iter().zip(&upload.meshes).enumerate() {
        let mesh = &avatar_mesh.mesh;
        if avatar_mesh.inverse_bind.len() != mesh.joint_bones.len() {
            return Err(VrmError::Avatar(format!(
                "mesh {index} ('{}') has {} joints and {} inverse binds",
                mesh.name,
                mesh.joint_bones.len(),
                avatar_mesh.inverse_bind.len()
            )));
        }
        let joints = mesh
            .joint_bones
            .iter()
            .zip(&avatar_mesh.inverse_bind)
            .map(|(joint, inverse_bind)| {
                bone_of(avatar, joint)
                    .map(|bone| Joint {
                        bone,
                        inverse_bind: *inverse_bind,
                    })
                    .ok_or_else(|| {
                        VrmError::Avatar(format!(
                            "mesh {index} ('{}') is skinned to {joint:?}, which the skeleton lacks",
                            mesh.name
                        ))
                    })
            })
            .collect::<Result<Vec<Joint>, _>>()?;
        let skin = (!joints.is_empty()).then(|| share(&mut palette, &mut runs, &joints));
        let morph = weights
            .range(index)
            .filter(|range| !range.is_empty())
            .map(|range| MorphRange {
                start: range.start,
                len: range.end - range.start,
            });
        let order = i16::try_from(
            mesh.render_order
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX)),
        )
        .unwrap_or_default();
        keyed.push((
            mesh.render_order,
            Draw {
                mesh: up.mesh,
                material: up.material,
                casts_shadow: mesh.casts_shadow,
                order,
                skin,
                morph,
            },
        ));
    }
    keyed.sort_by_key(|(render_order, _)| *render_order);
    Ok((
        keyed.into_iter().map(|(_, draw)| draw).collect(),
        palette.into_boxed_slice(),
    ))
}

/// The range of `joints` in `palette`: an earlier run with the same bones and inverse binds, else `joints` added.
fn share(palette: &mut Vec<Joint>, runs: &mut Vec<JointRange>, joints: &[Joint]) -> JointRange {
    let same = |run: &&JointRange| {
        let start = run.start as usize;
        palette
            .get(start..start + run.len as usize)
            .is_some_and(|earlier| {
                earlier.len() == joints.len()
                    && earlier
                        .iter()
                        .zip(joints)
                        .all(|(a, b)| a.bone == b.bone && a.inverse_bind == b.inverse_bind)
            })
    };
    if let Some(run) = runs.iter().find(same) {
        return *run;
    }
    let run = JointRange {
        start: u32::try_from(palette.len()).unwrap_or(u32::MAX),
        len: u32::try_from(joints.len()).unwrap_or(u32::MAX),
    };
    palette.extend_from_slice(joints);
    runs.push(run);
    run
}

/// How far below the horizontal an arm hangs at ease, degrees (omuzaki's A-pose).
const HANG_DEG: f32 = 60.0;
/// An arm whose bind hangs less than this below the horizontal is a T-pose arm, lowered at ease.
const T_ARM_DEG: f32 = 20.0;
/// How far the elbow bends forward at ease, degrees.
const ELBOW_DEG: f32 = 10.0;

/// `base` with the gaze's body share on the spine, chest, neck and head. VRM's normalized space has every bone's rest
/// at the identity (+Y up, facing +Z), so each turn is a yaw about Y (positive toward +X, the character's left) and a
/// pitch about X (positive up, so a negative angle about X), put before the bone's own rotation. A skeleton without a
/// chest leaves its share out.
pub(super) fn gazed(base: &HumanoidPose, gaze: &[(f32, f32); 4]) -> HumanoidPose {
    let mut pose = *base;
    let bones = [
        HumanoidBone::Spine,
        HumanoidBone::Chest,
        HumanoidBone::Neck,
        HumanoidBone::Head,
    ];
    for (bone, (yaw, pitch)) in bones.into_iter().zip(gaze) {
        if *yaw == 0.0 && *pitch == 0.0 {
            continue;
        }
        let turn =
            Quat::from_rotation_y(yaw.to_radians()) * Quat::from_rotation_x(-pitch.to_radians());
        pose.set(bone, (turn * base.get(bone)).normalize());
    }
    pose
}

/// `bind` with its T-pose arms lowered to hang at ease (a VRM rests in the T-pose; nobody wants it on a stream).
pub(super) fn at_ease(bind: &HumanoidPose) -> HumanoidPose {
    let mut pose = *bind;
    for (side, shoulder, upper, lower) in [
        (
            1.0,
            HumanoidBone::LeftShoulder,
            HumanoidBone::LeftUpperArm,
            HumanoidBone::LeftLowerArm,
        ),
        (
            -1.0,
            HumanoidBone::RightShoulder,
            HumanoidBone::RightUpperArm,
            HumanoidBone::RightLowerArm,
        ),
    ] {
        let shoulder_turn = bind.get(shoulder);
        let along = (shoulder_turn * bind.get(upper)) * (Vec3::X * side);
        let hang = (-along.y).clamp(-1.0, 1.0).asin().to_degrees();
        if hang >= T_ARM_DEG {
            continue;
        }
        let across = along.cross(Vec3::NEG_Y).normalize();
        let lower_by = Quat::from_axis_angle(
            shoulder_turn.inverse() * across,
            (HANG_DEG - hang).to_radians(),
        );
        pose.set(upper, (lower_by * bind.get(upper)).normalize());
        let elbow = Quat::from_rotation_y(-side * ELBOW_DEG.to_radians());
        pose.set(lower, (elbow * bind.get(lower)).normalize());
    }
    pose
}
