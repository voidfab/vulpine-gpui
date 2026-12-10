//! vulpine's (not upstream's): the one type `physics.rs` and `motion.rs` name from upstream's `rig.rs`, with the same
//! fields and derives. Upstream's file also holds VTube Studio tracking bindings, which are not taken.

/// A parameter's range, default and current value.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct RigParameter {
    pub id: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub value: f32,
}
