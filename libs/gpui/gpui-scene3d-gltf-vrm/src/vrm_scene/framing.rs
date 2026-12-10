//! Whole-figure fitting in model coordinates, preserving both axes on resize.
use omuzaki_core::glam::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    /// Centre real geometry, not a presumed root at x=0 or a head-only portrait.
    /// The margin includes the local wave and spring overshoot; z extent keeps
    /// the near face of a deep model inside the same fit.
    pub fn camera(self, aspect: f32) -> (Vec3, Vec3, f32) {
        let center = (self.min + self.max) * 0.5;
        let half = (self.max - self.min) * 0.5;
        let margin = (half.y * 0.16).max(0.05);
        let tan = (30.0_f32.to_radians() * 0.5).tan();
        let distance =
            ((half.y + margin) / tan).max((half.x + margin) / (tan * aspect.max(0.1))) + half.z;
        (center + Vec3::Z * distance, center, distance * 4.0 + 10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifted_full_body_fits_portrait_landscape_and_square() {
        let b = Bounds {
            min: Vec3::new(-0.4, -0.1, -0.2),
            max: Vec3::new(1.0, 1.9, 0.3),
        };
        for aspect in [0.25, 0.7, 1.0, 1.6, 2.4] {
            let (eye, center, _) = b.camera(aspect);
            assert!((center.x - 0.3).abs() < 1e-5);
            assert!((center.y - 0.9).abs() < 1e-5);
            for x in [b.min.x, b.max.x] {
                for y in [b.min.y, b.max.y] {
                    for z in [b.min.z, b.max.z] {
                        let half_y = (eye.z - z) * (15.0_f32.to_radians()).tan();
                        assert!((x - center.x).abs() < half_y * aspect);
                        assert!((y - center.y).abs() < half_y);
                    }
                }
            }
        }
    }
}
