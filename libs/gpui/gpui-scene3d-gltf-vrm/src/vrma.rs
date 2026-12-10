//! A VRM animation (`.vrma`, `VRMC_vrm_animation-1.0`): a glTF whose `extensions.VRMC_vrm_animation` names the node of
//! each humanoid bone (and of each expression), with one animation over those nodes. [`Vrma::read`] keeps the first
//! animation and turns it into what any VRM can play:
//!
//! - **Rotations in VRM's normalized space.** A clip's key is a local rotation of its own node, whose rest may be any
//!   orientation the exporter chose. The spec's retarget (`how_to_transform_human_pose.md`, the same as three-vrm's
//!   loader and bevy_vrm1's `bone_rotation.rs`) makes it a normalized-space rotation, where every bone rests at the
//!   identity in the T-pose: `parent_world_rest * key * world_rest^-1`.
//! - **The hips' motion** as an offset from the clip's own rest hips, metres in the clip's scale; a player scales it by
//!   its model's hips height over [`Vrma::rest_hips_height`].
//! - **Expression weights**: an expression node's translation x (`preset` names like `blink`, `custom` names as given).
//!
//! The reader is the GLB reader's (bounded, refuses with a reason). Sampling allocates nothing ([`Vrma::sample`] into a
//! caller's [`Sample`]). No VRM type is needed: the bones are named by their VRM 1.0 names.

use serde_json::Value;
use vulpine_gpui_scene3d::anim::{Clip, Local, Property};

use crate::glb::{self, GlbError};

/// A rotation `[x, y, z, w]`.
type Q = [f32; 4];

/// Why a file is not a VRM animation.
#[derive(Clone, Debug, PartialEq)]
pub enum VrmaError {
    /// The GLB reader refused it.
    Glb(GlbError),
    /// It is a glTF, but not a playable VRM animation (no `VRMC_vrm_animation`, no humanoid, no animation).
    NotVrma(String),
}

impl std::fmt::Display for VrmaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VrmaError::Glb(e) => write!(f, "{e}"),
            VrmaError::NotVrma(why) => write!(f, "not a VRM animation: {why}"),
        }
    }
}

impl std::error::Error for VrmaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            VrmaError::Glb(e) => Some(e),
            VrmaError::NotVrma(_) => None,
        }
    }
}

impl From<GlbError> for VrmaError {
    fn from(e: GlbError) -> VrmaError {
        VrmaError::Glb(e)
    }
}

/// One humanoid bone's rotation channel and the rests that normalize it.
#[derive(Clone, Debug)]
struct Track {
    bone: String,
    channel: usize,
    /// The bone's parent's rest rotation in the clip's world.
    parent_world: Q,
    /// The inverse of the bone's own world rest rotation.
    world_inverse: Q,
}

/// The hips' translation channel and the parent frame that puts it in the clip's world.
#[derive(Clone, Debug)]
struct Hips {
    channel: usize,
    parent_rotation: Q,
    parent_position: [f32; 3],
}

/// A VRM animation, ready to sample.
#[derive(Clone, Debug)]
pub struct Vrma {
    /// The animation's name (`clip 1` when it has none).
    pub name: String,
    /// Seconds.
    pub duration: f32,
    /// What was read differently from the file (plain words, one line each).
    pub findings: Vec<String>,
    clip: Clip,
    tracks: Vec<Track>,
    hips: Option<Hips>,
    expressions: Vec<(String, usize)>,
    rest_hips: [f32; 3],
}

/// One moment of a [`Vrma`]: parallel to [`Vrma::bones`] and [`Vrma::expressions`]. Reused frame to frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sample {
    /// Each bone's rotation in VRM's normalized space (the identity is the T-pose), `[x, y, z, w]`.
    pub rotations: Vec<Q>,
    /// The hips' offset from the clip's rest hips, metres in the clip's scale (`None`: the clip does not move them).
    pub hips: Option<[f32; 3]>,
    /// Each expression's weight, `0..=1`.
    pub expressions: Vec<f32>,
    scratch: Vec<f32>,
}

impl Vrma {
    /// Reads a `.vrma` held in `bytes`.
    ///
    /// # Errors
    /// [`VrmaError::Glb`] when the GLB reader refuses it, [`VrmaError::NotVrma`] when it has no
    /// `VRMC_vrm_animation` humanoid, no animation, or no channel on a humanoid bone.
    pub fn read(bytes: &[u8]) -> Result<Vrma, VrmaError> {
        let (json, _) = glb::split(bytes)?;
        let doc: Value = serde_json::from_slice(json)
            .map_err(|e| VrmaError::Glb(GlbError::Malformed(format!("JSON: {e}"))))?;
        let ext = &doc["extensions"]["VRMC_vrm_animation"];
        let Some(human) = ext["humanoid"]["humanBones"].as_object() else {
            return Err(VrmaError::NotVrma(
                "no extensions.VRMC_vrm_animation.humanoid.humanBones".into(),
            ));
        };
        let read = glb::read(bytes)?;
        // the reader names every extension it does not draw; this one is what is read here
        let mut findings: Vec<String> = read
            .findings
            .into_iter()
            .filter(|f| !f.contains("VRMC_vrm_animation"))
            .collect();
        let Some(rig) = read.rig else {
            return Err(VrmaError::NotVrma("it has no animation".into()));
        };
        let Some(clip) = rig.clips.first().cloned() else {
            return Err(VrmaError::NotVrma("it has no playable animation".into()));
        };
        if rig.clips.len() > 1 {
            findings.push(format!(
                "{} animations: the first ({}) is played",
                rig.clips.len(),
                clip.name
            ));
        }
        // every node's rest rotation and position in the clip's world (scale is not carried: a VRMA is unscaled)
        let count = rig.nodes.len();
        let mut world_rotation = vec![IDENTITY; count];
        let mut world_position = vec![[0.0f32; 3]; count];
        for &n in &rig.order {
            let (t, r) = match rig.nodes[n].rest {
                Local::Trs(t, r, _) => (t, r),
                Local::Matrix(_) => {
                    findings.push(format!(
                        "node {n} rests as a matrix: its rest rotation is read as none"
                    ));
                    ([0.0; 3], IDENTITY)
                }
            };
            (world_rotation[n], world_position[n]) = match rig.nodes[n].parent {
                Some(p) => (
                    mul(world_rotation[p], r),
                    add(world_position[p], rotate(world_rotation[p], t)),
                ),
                None => (r, t),
            };
        }
        let node_of = |value: &Value| {
            value["node"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n < count)
        };
        let channel_of = |node: usize, property: Property| {
            clip.channels
                .iter()
                .position(|c| c.node == node && c.property == property)
        };
        let mut tracks = Vec::new();
        let mut hips = None;
        let mut rest_hips = [0.0, 1.0, 0.0];
        let mut names: Vec<&String> = human.keys().collect();
        names.sort();
        for name in names {
            let Some(node) = node_of(&human[name.as_str()]) else {
                findings.push(format!("bone {name} names no node of the file"));
                continue;
            };
            let parent_world = rig.nodes[node]
                .parent
                .map_or(IDENTITY, |p| world_rotation[p]);
            if name == "hips" {
                rest_hips = world_position[node];
                if let Some(channel) = channel_of(node, Property::Translation) {
                    hips = Some(Hips {
                        channel,
                        parent_rotation: parent_world,
                        parent_position: rig.nodes[node]
                            .parent
                            .map_or([0.0; 3], |p| world_position[p]),
                    });
                }
            }
            if let Some(channel) = channel_of(node, Property::Rotation) {
                tracks.push(Track {
                    bone: name.clone(),
                    channel,
                    parent_world,
                    world_inverse: inverse(world_rotation[node]),
                });
            }
        }
        if tracks.is_empty() && hips.is_none() {
            return Err(VrmaError::NotVrma(
                "its animation moves no humanoid bone".into(),
            ));
        }
        let mut expressions = Vec::new();
        for group in ["preset", "custom"] {
            if let Some(map) = ext["expressions"][group].as_object() {
                let mut names: Vec<&String> = map.keys().collect();
                names.sort();
                for name in names {
                    if let Some(channel) = node_of(&map[name.as_str()])
                        .and_then(|n| channel_of(n, Property::Translation))
                    {
                        expressions.push((name.clone(), channel));
                    }
                }
            }
        }
        Ok(Vrma {
            name: clip.name.clone(),
            duration: clip.duration,
            findings,
            clip,
            tracks,
            hips,
            expressions,
            rest_hips,
        })
    }

    /// The humanoid bones the clip turns, by VRM 1.0 name, in [`Sample::rotations`] order.
    pub fn bones(&self) -> impl Iterator<Item = &str> {
        self.tracks.iter().map(|t| t.bone.as_str())
    }

    /// The expressions the clip weighs, in [`Sample::expressions`] order.
    pub fn expressions(&self) -> impl Iterator<Item = &str> {
        self.expressions.iter().map(|(n, _)| n.as_str())
    }

    /// The height of the clip's rest hips, metres: a player scales the hips' motion by its model's over this.
    pub fn rest_hips_height(&self) -> f32 {
        self.rest_hips[1]
    }

    /// The clip at `t` seconds (clamped into the clip; looping is the player's) into `out`.
    pub fn sample(&self, t: f32, out: &mut Sample) {
        let t = t.clamp(0.0, self.duration);
        out.rotations.clear();
        for track in &self.tracks {
            let key = self.read_channel(track.channel, t, &mut out.scratch);
            let q = [key[0], key[1], key[2], key[3]];
            out.rotations.push(normalize(mul(
                mul(track.parent_world, q),
                track.world_inverse,
            )));
        }
        out.hips = self.hips.as_ref().map(|h| {
            let v = self.read_channel(h.channel, t, &mut out.scratch);
            let world = add(
                h.parent_position,
                rotate(h.parent_rotation, [v[0], v[1], v[2]]),
            );
            [
                world[0] - self.rest_hips[0],
                world[1] - self.rest_hips[1],
                world[2] - self.rest_hips[2],
            ]
        });
        out.expressions.clear();
        for (_, channel) in &self.expressions {
            let v = self.read_channel(*channel, t, &mut out.scratch);
            out.expressions.push(v[0].clamp(0.0, 1.0));
        }
    }

    fn read_channel<'s>(&self, channel: usize, t: f32, scratch: &'s mut Vec<f32>) -> &'s [f32] {
        let keys = &self.clip.channels[channel].keys;
        scratch.resize(keys.width(), 0.0);
        keys.sample(t, scratch);
        scratch
    }
}

const IDENTITY: Q = [0.0, 0.0, 0.0, 1.0];

/// The Hamilton product `a * b` (apply `b`, then `a`).
fn mul(a: Q, b: Q) -> Q {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn inverse([x, y, z, w]: Q) -> Q {
    [-x, -y, -z, w]
}

fn normalize(q: Q) -> Q {
    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !l.is_finite() || l < 1e-12 {
        IDENTITY
    } else {
        q.map(|v| v / l)
    }
}

fn rotate(q: Q, v: [f32; 3]) -> [f32; 3] {
    let r = mul(mul(q, [v[0], v[1], v[2], 0.0]), inverse(q));
    [r[0], r[1], r[2]]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
