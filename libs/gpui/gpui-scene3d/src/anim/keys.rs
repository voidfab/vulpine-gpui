//! One glTF animation sampler: its key times and values, sampled at any time (STEP, LINEAR, CUBICSPLINE).
//!
//! Re-derived from glTF 2.0's Appendix C, with GitTurtle's evaluator (https://github.com/FernandoX7/GitTurtle
//! at commit a755d60202, MIT, `deformation/animation.rs`) as the code reference and
//! [caixa-bevy-animation](https://github.com/pleme-io/caixa-bevy-animation)'s `gltf_curves.rs` (MIT OR Apache-2.0) as
//! the oracle the tests hold it to: before the first key the first value, after the last key the last value; STEP holds
//! the left key; LINEAR interpolates (rotations by the shortest-path slerp); CUBICSPLINE is the Hermite spline with
//! each key's out-tangent and the next key's in-tangent scaled by the interval between them. A rotation is always unit
//! length.

use std::fmt;

/// How a sampler moves between its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    Step,
    Linear,
    /// Each key stores an in-tangent, the value and an out-tangent.
    CubicSpline,
}

impl Interpolation {
    /// glTF's name (`interpolation` absent is LINEAR).
    pub fn parse(name: Option<&str>) -> Option<Interpolation> {
        match name.unwrap_or("LINEAR") {
            "STEP" => Some(Interpolation::Step),
            "LINEAR" => Some(Interpolation::Linear),
            "CUBICSPLINE" => Some(Interpolation::CubicSpline),
            _ => None,
        }
    }

    /// Values stored per key and component: 3 for CUBICSPLINE's tangents, else 1.
    pub fn per_key(self) -> usize {
        match self {
            Interpolation::CubicSpline => 3,
            _ => 1,
        }
    }
}

/// What the values are: plain vectors (translation, scale, morph weights) or unit quaternions `[x, y, z, w]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Vector,
    Quaternion,
}

/// Why a sampler was not kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeysError(pub String);

impl fmt::Display for KeysError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KeysError {}

/// A sampler's keys, checked once: times finite and strictly increasing, values finite, the counts agreeing.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    interpolation: Interpolation,
    space: Space,
    width: usize,
    times: Vec<f32>,
    values: Vec<f32>,
}

impl Keys {
    /// Keys of `width` components each (4 for a quaternion). Quaternion keys are normalized here (a zero one is
    /// refused).
    ///
    /// # Errors
    /// No keys, a time not finite or not after the one before, a value not finite, a value count that is not
    /// `times * width * per_key`, or a zero-length quaternion.
    pub fn new(
        interpolation: Interpolation,
        space: Space,
        width: usize,
        times: Vec<f32>,
        mut values: Vec<f32>,
    ) -> Result<Keys, KeysError> {
        let bad = |why: &str| Err(KeysError(why.into()));
        if times.is_empty() || width == 0 {
            return bad("a sampler has no keys");
        }
        if space == Space::Quaternion && width != 4 {
            return bad("a rotation sampler is not four wide");
        }
        if !times.iter().all(|t| t.is_finite()) || times.windows(2).any(|w| w[0] >= w[1]) {
            return bad("key times must be finite and strictly increasing");
        }
        let want = times
            .len()
            .checked_mul(width)
            .and_then(|n| n.checked_mul(interpolation.per_key()));
        if want != Some(values.len()) {
            return bad("the value count does not match the keys");
        }
        if !values.iter().all(|v| v.is_finite()) {
            return bad("a key value is not finite");
        }
        if space == Space::Quaternion && interpolation != Interpolation::CubicSpline {
            for q in values.as_chunks_mut::<4>().0 {
                if !normalize4(q) {
                    return bad("a rotation key has zero length");
                }
            }
        }
        Ok(Keys {
            interpolation,
            space,
            width,
            times,
            values,
        })
    }

    pub fn interpolation(&self) -> Interpolation {
        self.interpolation
    }

    /// Components per sample.
    pub fn width(&self) -> usize {
        self.width
    }

    /// The last key's time.
    pub fn end(&self) -> f32 {
        *self.times.last().expect("keys are never empty")
    }

    /// The number of keys.
    pub fn len(&self) -> usize {
        self.times.len()
    }

    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    /// Key `k`'s slot (0 in-tangent, 1 value, 2 out-tangent for CUBICSPLINE; always the value otherwise).
    fn key(&self, k: usize, slot: usize) -> &[f32] {
        let at = match self.interpolation {
            Interpolation::CubicSpline => (k * 3 + slot) * self.width,
            _ => k * self.width,
        };
        &self.values[at..at + self.width]
    }

    /// The value at `t` seconds into `out` (`out.len()` is [`Keys::width`]).
    ///
    /// # Panics
    /// When `out` is not [`Keys::width`] long.
    pub fn sample(&self, t: f32, out: &mut [f32]) {
        assert_eq!(out.len(), self.width, "a sample's width");
        let n = self.times.len();
        // the first key whose time is after t
        let right = self.times.partition_point(|&k| k <= t);
        if right == 0 || right >= n || t.is_nan() {
            let k = if right == 0 || t.is_nan() { 0 } else { n - 1 };
            out.copy_from_slice(self.key(k, 1));
        } else {
            let left = right - 1;
            let dt = self.times[right] - self.times[left];
            let s = ((t - self.times[left]) / dt).clamp(0.0, 1.0);
            let (a, b) = (self.key(left, 1), self.key(right, 1));
            match (self.interpolation, self.space) {
                (Interpolation::Step, _) => out.copy_from_slice(a),
                (Interpolation::Linear, Space::Vector) => {
                    for (o, (x, y)) in out.iter_mut().zip(a.iter().zip(b)) {
                        *o = x + (y - x) * s;
                    }
                }
                (Interpolation::Linear, Space::Quaternion) => slerp(a, b, s, out),
                (Interpolation::CubicSpline, _) => {
                    let (out_a, in_b) = (self.key(left, 2), self.key(right, 0));
                    let (s2, s3) = (s * s, s * s * s);
                    let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
                    let h10 = s3 - 2.0 * s2 + s;
                    let h01 = -2.0 * s3 + 3.0 * s2;
                    let h11 = s3 - s2;
                    for (i, o) in out.iter_mut().enumerate() {
                        *o = h00 * a[i] + h10 * dt * out_a[i] + h01 * b[i] + h11 * dt * in_b[i];
                    }
                }
            }
        }
        if self.space == Space::Quaternion && !normalize4(out) {
            out.copy_from_slice(&[0.0, 0.0, 0.0, 1.0]);
        }
    }
}

/// Normalizes a quaternion in place; false (and untouched) when its length is zero or not finite.
fn normalize4(q: &mut [f32]) -> bool {
    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !l.is_finite() || l < 1e-12 {
        return false;
    }
    for v in q {
        *v /= l;
    }
    true
}

/// The shortest-path slerp of two unit quaternions; a normalized lerp when they are nearly equal.
fn slerp(a: &[f32], b: &[f32], s: f32, out: &mut [f32]) {
    let mut cos: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let sign = if cos < 0.0 { -1.0 } else { 1.0 };
    cos *= sign;
    if cos > 0.9995 {
        for (o, (x, y)) in out.iter_mut().zip(a.iter().zip(b)) {
            *o = x + (sign * y - x) * s;
        }
        return;
    }
    let angle = cos.clamp(-1.0, 1.0).acos();
    let sin = angle.sin();
    let (wa, wb) = (
        ((1.0 - s) * angle).sin() / sin,
        sign * (s * angle).sin() / sin,
    );
    for (o, (x, y)) in out.iter_mut().zip(a.iter().zip(b)) {
        *o = x * wa + y * wb;
    }
}
