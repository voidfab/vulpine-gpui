//! A glTF model's own rig and clips, posed on the CPU: the skins, morph targets and animation clips the asset already
//! has, sampled at any time and applied to its vertices. Nothing is authored or edited here.
//!
//! - **The order** (glTF 2.0, and [GitTurtle](https://github.com/FernandoX7/GitTurtle)'s `deformation.rs:1-2`): a
//!   clip's channels set their nodes' local translation, rotation, scale and morph weights; the hierarchy composes the
//!   world matrices parent first; morph deltas are added to the mesh's own positions and normals; then a skinned
//!   primitive is placed by `sum(weight * world(joint) * inverseBind)` (its mesh node's own transform ignored, as the
//!   spec says), and any other primitive by its node's world matrix.
//! - **Bounded**: [`MAX_CLIPS`], [`MAX_CHANNELS`], [`MAX_KEYS`], [`MAX_ANIM_FLOATS`], [`MAX_JOINTS`],
//!   [`MAX_MORPH_TARGETS`], and [`MAX_FRAME_WORK`] for what one pose may cost; the reader drops what passes them
//!   with a finding, so the model still draws (at rest).
//! - **Library-shaped**: plain data in, plain arrays out; no GPU, no window, no app types.

pub mod keys;
pub mod math;
// The sampler and the rig's tests read glTF files (the Khronos fox, a tail authored in code): they live with the glTF
// loader (libs/gpui/gpui-scene3d-gltf-vrm/src/anim_tests.rs), which reads them.

pub use keys::{Interpolation, Keys, KeysError, Space};
use math::{apply, apply_normal, mul, normal_matrix, normalize, trs, Mat4, IDENTITY};

/// The most clips a model keeps.
pub const MAX_CLIPS: usize = 64;
/// The most channels one clip may have (a 65-joint Mixamo rig animates 195).
pub const MAX_CHANNELS: usize = 1024;
/// The most keys over every channel of every clip.
pub const MAX_KEYS: usize = 400_000;
/// The most key values (floats, tangents included) over every clip: 16 MiB.
pub const MAX_ANIM_FLOATS: usize = 4_000_000;
/// The most joints one skin may have.
pub const MAX_JOINTS: usize = 256;
/// The most morph targets one primitive may have (ARKit's face rig has 52).
pub const MAX_MORPH_TARGETS: usize = 64;
/// The most vertex-steps one pose may cost (each vertex: 1, plus 1 a morph target, plus 4 when skinned). Over it the
/// model is posed once at rest and its clips are not played on the CPU (the compute pass is the way).
pub const MAX_FRAME_WORK: usize = 8_000_000;
/// The longest clip played, in seconds.
pub const MAX_SECONDS: f32 = 3600.0;

/// A node's rest transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Local {
    /// Translation, unit quaternion `[x, y, z, w]`, scale.
    Trs([f32; 3], [f32; 4], [f32; 3]),
    /// A matrix node (never animated: the spec forbids it).
    Matrix(Mat4),
}

impl Local {
    fn matrix(&self) -> Mat4 {
        match *self {
            Local::Trs(t, r, s) => trs(t, r, s),
            Local::Matrix(m) => m,
        }
    }
}

/// One node of the hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub parent: Option<usize>,
    pub rest: Local,
    /// The node's default morph weights (its own `weights`, else its mesh's), empty without morph targets.
    pub weights: Vec<f32>,
}

/// A skin: its joints (node indices) and their inverse bind matrices.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    pub joints: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
}

/// What a channel drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Property {
    Translation,
    Rotation,
    Scale,
    Weights,
}

/// One channel: a node's property and the sampler that drives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub node: usize,
    pub property: Property,
    pub keys: Keys,
}

/// One animation clip as the file names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    /// The last key's time over its channels, seconds.
    pub duration: f32,
    pub channels: Vec<Channel>,
}

/// One morph target's deltas (`normals` empty when the target has none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Morph {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
}

/// One drawn primitive in its mesh's own space, with what deforms it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deform {
    /// The node that instances the mesh.
    pub node: usize,
    /// The node's skin, an index into [`Rig::skins`].
    pub skin: Option<usize>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// JOINTS_0 (indices into the skin's joints) and WEIGHTS_0 (summing to 1), empty when not skinned.
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub morphs: Vec<Morph>,
}

impl Deform {
    /// What posing it costs (see [`MAX_FRAME_WORK`]).
    pub fn work(&self) -> usize {
        let per = 1 + self.morphs.len() + if self.skin.is_some() { 4 } else { 0 };
        self.positions.len().saturating_mul(per)
    }
}

/// A model's rig: its hierarchy, skins, clips and deformable primitives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    pub nodes: Vec<Node>,
    /// Every node, each after its parent.
    pub order: Vec<usize>,
    pub skins: Vec<Skin>,
    pub clips: Vec<Clip>,
    pub deforms: Vec<Deform>,
}

/// A pose's working state, reused frame to frame (its buffers keep their capacity).
#[derive(Clone, Debug, Default)]
pub struct Pose {
    locals: Vec<Local>,
    weights: Vec<Vec<f32>>,
    worlds: Vec<Mat4>,
    joints: Vec<Vec<Mat4>>,
    sample: Vec<f32>,
}

impl Pose {
    /// Node `node`'s morph weights as [`Rig::pose`] left them, to set over the clip's before [`Rig::deform`] (a
    /// director's morph); `None` for a node the pose does not hold.
    pub fn weights_mut(&mut self, node: usize) -> Option<&mut [f32]> {
        self.weights.get_mut(node).map(Vec::as_mut_slice)
    }
}

impl Rig {
    /// What one pose costs (see [`MAX_FRAME_WORK`]).
    pub fn work(&self) -> usize {
        self.deforms
            .iter()
            .fold(0usize, |sum, d| sum.saturating_add(d.work()))
    }

    /// The joints over every skin.
    pub fn joint_count(&self) -> usize {
        self.skins.iter().map(|s| s.joints.len()).sum()
    }

    /// Poses the rig: `clip` sampled at `t` seconds (clamped into the clip), or the rest pose for `None`.
    pub fn pose(&self, clip: Option<(usize, f32)>, pose: &mut Pose) {
        pose.locals.clear();
        pose.locals.extend(self.nodes.iter().map(|n| n.rest));
        pose.weights.resize_with(self.nodes.len(), Vec::new);
        for (w, n) in pose.weights.iter_mut().zip(&self.nodes) {
            w.clear();
            w.extend_from_slice(&n.weights);
        }
        if let Some(clip) = clip.and_then(|(c, t)| self.clips.get(c).map(|c| (c, t))) {
            let (clip, t) = clip;
            let t = t.clamp(0.0, clip.duration);
            for ch in &clip.channels {
                pose.sample.resize(ch.keys.width(), 0.0);
                ch.keys.sample(t, &mut pose.sample);
                let s = &pose.sample;
                match (ch.property, &mut pose.locals[ch.node]) {
                    (Property::Translation, Local::Trs(tr, _, _)) => *tr = [s[0], s[1], s[2]],
                    (Property::Rotation, Local::Trs(_, r, _)) => *r = [s[0], s[1], s[2], s[3]],
                    (Property::Scale, Local::Trs(_, _, sc)) => *sc = [s[0], s[1], s[2]],
                    (Property::Weights, _) => {
                        let w = &mut pose.weights[ch.node];
                        let n = w.len().min(s.len());
                        w[..n].copy_from_slice(&s[..n]);
                    }
                    // the reader keeps no channel on a matrix node
                    (_, Local::Matrix(_)) => {}
                }
            }
        }
        pose.worlds.clear();
        pose.worlds.resize(self.nodes.len(), IDENTITY);
        for &n in &self.order {
            let local = pose.locals[n].matrix();
            pose.worlds[n] = match self.nodes[n].parent {
                Some(p) => mul(&pose.worlds[p], &local),
                None => local,
            };
        }
        pose.joints.resize_with(self.skins.len(), Vec::new);
        for (out, skin) in pose.joints.iter_mut().zip(&self.skins) {
            out.clear();
            out.extend(
                skin.joints
                    .iter()
                    .zip(&skin.inverse_bind)
                    .map(|(&j, ib)| mul(&pose.worlds[j], ib)),
            );
        }
    }

    /// Deform `index`'s posed positions and normals (world space) into `positions` and `normals`, after
    /// [`Rig::pose`].
    ///
    /// # Panics
    /// When `index` is not a deform of this rig.
    pub fn deform(
        &self,
        pose: &Pose,
        index: usize,
        positions: &mut Vec<[f32; 3]>,
        normals: &mut Vec<[f32; 3]>,
    ) {
        let d = &self.deforms[index];
        positions.clear();
        normals.clear();
        let weights = pose.weights.get(d.node).map_or(&[][..], Vec::as_slice);
        let active: Vec<(usize, f32)> = weights
            .iter()
            .copied()
            .enumerate()
            .filter(|&(k, w)| w != 0.0 && k < d.morphs.len())
            .collect();
        let rigid = normal_matrix(&pose.worlds[d.node]);
        let joints = d.skin.and_then(|s| pose.joints.get(s));
        for v in 0..d.positions.len() {
            let (mut p, mut n) = (d.positions[v], d.normals[v]);
            for &(k, w) in &active {
                let m = &d.morphs[k];
                let dp = m.positions[v];
                p = [p[0] + w * dp[0], p[1] + w * dp[1], p[2] + w * dp[2]];
                if let Some(dn) = m.normals.get(v) {
                    n = [n[0] + w * dn[0], n[1] + w * dn[1], n[2] + w * dn[2]];
                }
            }
            match joints {
                Some(mats) => {
                    let mut blend = [0.0f32; 16];
                    for (j, w) in d.joints[v].iter().zip(d.weights[v]) {
                        if w == 0.0 {
                            continue;
                        }
                        for (b, m) in blend.iter_mut().zip(&mats[usize::from(*j)]) {
                            *b += w * m;
                        }
                    }
                    positions.push(apply(&blend, p));
                    normals.push(apply_normal(&normal_matrix(&blend), n));
                }
                None => {
                    positions.push(apply(&pose.worlds[d.node], p));
                    normals.push(apply_normal(&rigid, normalize(n)));
                }
            }
        }
    }
}
