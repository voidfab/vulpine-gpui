//! The 2D puppet: a rig of named parameters, each with a range and a rest value, that a director sets by id (an angle,
//! an eye's openness, the mouth). The library defines the trait and nothing behind it: a Live2D model is drawn by an
//! app-edge adapter that implements [`Puppet2d`] (the Cubism runtime is proprietary and never enters the library), and
//! the kit's puppet2d fox implements it too.

/// One parameter of a 2D puppet.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// The parameter's id in the model (Live2D's `ParamAngleX`, say).
    pub id: String,
    pub min: f32,
    pub max: f32,
    /// Its rest value.
    pub default: f32,
}

impl Param {
    /// `value` held to the parameter's range (a NaN is its rest value).
    pub fn clamp(&self, value: f32) -> f32 {
        if value.is_nan() {
            self.default
        } else {
            value.clamp(self.min.min(self.max), self.max.max(self.min))
        }
    }
}

/// A 2D puppet, whatever draws it.
pub trait Puppet2d {
    /// The rig's parameters, in the model's order.
    fn params(&self) -> Vec<Param>;

    /// Aims parameter `id` at `value`, held to its range; false when the rig has no such parameter.
    fn set_param(&mut self, id: &str, value: f32) -> bool;

    /// The value parameter `id` is aimed at, `None` when the rig has no such parameter.
    fn param(&self, id: &str) -> Option<f32>;
}

/// What one [`drive_params`] laid onto a puppet: how many it took, and the ids it has no parameter for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Set2d {
    pub set: usize,
    pub missing: Vec<String>,
}

/// A frame's parameter values laid onto `puppet`.
pub fn drive_params<P: Puppet2d + ?Sized>(puppet: &mut P, values: &[(&str, f32)]) -> Set2d {
    let mut out = Set2d::default();
    for &(id, value) in values {
        if puppet.set_param(id, value) {
            out.set += 1;
        } else {
            out.missing.push(id.to_string());
        }
    }
    out
}
