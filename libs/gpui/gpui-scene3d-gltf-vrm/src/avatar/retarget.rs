//! The VRMA clip retarget ("Clips"): one clip library, played on any rig whose bones have a rest pose, by the VRM
//! animation spec's four-quaternion formula (VRMC_vrm_animation-1.0, `how_to_transform_human_pose.md`; bevy_vrm1's
//! `vrma/animation/bone_rotation.rs` applies the same): a source bone's local rotation is first normalized against the
//! source's rest (local and global), then denormalized onto the destination's rest:
//!
//! ```text
//! normalized = src_rest_global * src_rest_local^-1 * src_pose * src_rest_global^-1
//! dst_pose   = dst_rest_local * dst_rest_global^-1 * normalized * dst_rest_global
//! ```
//!
//! So a clip authored on one VRM plays on another VRM, on the 3D fox rig and on a rigged Meshy fox, whatever rest
//! orientation each bone was modeled in. The quaternion here is the module's own (`[x, y, z, w]`), so the contract
//! needs no math crate; the VRM scene converts to and from glam at its edge.

/// A rotation, `[x, y, z, w]`, unit length.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Quat(pub [f32; 4]);

impl Quat {
    pub const IDENTITY: Quat = Quat([0.0, 0.0, 0.0, 1.0]);

    /// The rotation of `angle` radians about `axis` (normalized here).
    pub fn from_axis_angle(axis: [f32; 3], angle: f32) -> Quat {
        let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        if len <= f32::EPSILON {
            return Quat::IDENTITY;
        }
        let (s, c) = (angle * 0.5).sin_cos();
        let k = s / len;
        Quat([axis[0] * k, axis[1] * k, axis[2] * k, c])
    }

    /// The inverse of a unit rotation (its conjugate).
    pub fn inverse(self) -> Quat {
        let [x, y, z, w] = self.0;
        Quat([-x, -y, -z, w])
    }

    /// Unit length (the identity for a zero quaternion).
    pub fn normalize(self) -> Quat {
        let [x, y, z, w] = self.0;
        let len = (x * x + y * y + z * z + w * w).sqrt();
        if len <= f32::EPSILON {
            Quat::IDENTITY
        } else {
            Quat([x / len, y / len, z / len, w / len])
        }
    }

    /// Whether `self` and `other` are the same rotation within `eps` (q and -q are one rotation).
    pub fn same_as(self, other: Quat, eps: f32) -> bool {
        let dot: f32 = self.0.iter().zip(other.0).map(|(a, b)| a * b).sum();
        1.0 - dot.abs() <= eps
    }
}

impl std::ops::Mul for Quat {
    type Output = Quat;

    /// The Hamilton product `self * rhs` (apply `rhs`, then `self`).
    fn mul(self, rhs: Quat) -> Quat {
        let [ax, ay, az, aw] = self.0;
        let [bx, by, bz, bw] = rhs.0;
        Quat([
            aw * bx + ax * bw + ay * bz - az * by,
            aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw,
            aw * bw - ax * bx - ay * by - az * bz,
        ])
    }
}

/// One bone's rests on the source (the clip's rig) and the destination (the rig it plays on): each the bone's local
/// rest rotation and its global (model-space) rest rotation.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Rests {
    pub src_local: Quat,
    pub src_global: Quat,
    pub dst_local: Quat,
    pub dst_global: Quat,
}

impl Rests {
    /// Both rigs at rest in the normalized T-pose (identity everywhere): the formula passes a pose through.
    pub const NORMALIZED: Rests = Rests {
        src_local: Quat::IDENTITY,
        src_global: Quat::IDENTITY,
        dst_local: Quat::IDENTITY,
        dst_global: Quat::IDENTITY,
    };

    /// The destination's local rotation for the source's local `src_pose`.
    pub fn retarget(&self, src_pose: Quat) -> Quat {
        let normalized =
            self.src_global * self.src_local.inverse() * src_pose * self.src_global.inverse();
        (self.dst_local * self.dst_global.inverse() * normalized * self.dst_global).normalize()
    }
}
