//! Light reflected from a picture into its own margin. No window or desktop reads.
//!
//! After nijimi (Aaron Seabrook, MIT). The host supplies a cropped linear-addressed
//! picture and a padded destination. Units can be pixels or UVs for the fold;
//! the shader takes device pixels. The intermediate images live only during motion.

pub type UvPoint = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReflectionBounds {
    pub min: UvPoint,
    pub max: UvPoint,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bleed {
    pub content: ReflectionBounds,
    pub margin: f32,
    pub strength: f32,
}

/// Mirror each axis with a triangle wave. At an outside corner ease back
/// towards the two adjoining edge samples to round off the diagonal. Bounds that are inside out answer some point,
/// never a panic.
pub fn bleed_rect_uv(uv: UvPoint, content: ReflectionBounds) -> UvPoint {
    let ReflectionBounds { min, max } = content;
    let edge: UvPoint = std::array::from_fn(|i| uv[i].max(min[i]).min(max[i]));
    let [dx, dy] = [(uv[0] - edge[0]).abs(), (uv[1] - edge[1]).abs()];
    let blend = 0.5 * dx.min(dy) / dx.max(dy).max(1e-6);
    std::array::from_fn(|i| {
        let width = max[i] - min[i];
        if min[i] <= uv[i] && uv[i] <= max[i] || width == 0. {
            return edge[i];
        }
        let phase = (uv[i] - min[i]).rem_euclid(2. * width);
        let folded = max[i] - (phase - width).abs();
        folded + (edge[i] - folded) * blend
    })
}

/// Center, then each symmetric pair. The wide pass doubles the distances.
pub const WEIGHTS: [f32; 5] = [0.2042, 0.1802, 0.1238, 0.0663, 0.0276];
pub const OFFSETS: [f32; 4] = [2., 4., 8., 12.];
pub const SHADER: &str = include_str!("bleed.wgsl");

impl Bleed {
    /// Parameters shared by prepare, both blur pairs and the final composite.
    pub fn uniforms(self, direction: UvPoint, ground: [f32; 4]) -> [f32; 20] {
        let mut u = [0.; 20];
        u[..2].copy_from_slice(&self.content.min);
        u[2..4].copy_from_slice(&self.content.max);
        u[4..6].copy_from_slice(&direction);
        u[6] = self.margin;
        u[7] = self.strength.clamp(0., 1.);
        u[8..11].copy_from_slice(&ground[..3]);
        u[11..16].copy_from_slice(&WEIGHTS);
        u[16..].copy_from_slice(&OFFSETS);
        u
    }
}

/// Called on changed pictures only. A still (including the last frame of an
/// interrupted move) gets an exact reflection and needs no history.
#[derive(Default)]
pub struct ReflectionClock(Option<f64>);

impl ReflectionClock {
    pub fn refresh(&mut self, now: f64, moving: bool) -> bool {
        if moving
            && self
                .0
                .is_some_and(|last| now >= last && now - last + 1e-9 < 1. / 30.)
        {
            return false;
        }
        self.0 = moving.then_some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: ReflectionBounds = ReflectionBounds {
        min: [0.25, 0.125],
        max: [0.75, 0.875],
    };

    #[test]
    fn bleed_folds_repeatedly_and_preserves_the_entire_picture() {
        for x in -100..=100 {
            for y in -100..=100 {
                let p = [x as f32 / 32., y as f32 / 32.];
                let q = bleed_rect_uv(p, BOX);
                let inside = |v: UvPoint| (0..2).all(|i| (BOX.min[i]..=BOX.max[i]).contains(&v[i]));
                assert!(inside(q), "{p:?} → {q:?}");
                if inside(p) {
                    assert_eq!(p, q);
                }
            }
        }
        assert_eq!(bleed_rect_uv([0., 0.5], BOX), [0.5, 0.5]);
        assert_eq!(bleed_rect_uv([1.5, 0.5], BOX), [0.5, 0.5]);
    }

    #[test]
    fn bleed_meets_edges_and_corners_continuously() {
        for x in [0.25, 0.5, 0.75] {
            for y in [0.125, 0.5, 0.875] {
                for d in [-1e-5, 1e-5] {
                    let [u, v] = bleed_rect_uv([x + d, y - d], BOX);
                    assert!((u - x).abs().max((v - y).abs()) < 2e-5);
                }
            }
        }
        let [x, y] = bleed_rect_uv([0.15, 0.025], BOX);
        assert!((0.25..0.35).contains(&x) && (0.125..0.225).contains(&y));
        assert!((x - y - 0.125).abs() < 1e-6);
    }

    #[test]
    fn bleed_caps_refresh_but_always_finishes_on_the_final_picture() {
        let mut clock = ReflectionClock::default();
        let refreshed: Vec<_> = (0..120)
            .filter(|&i| clock.refresh(i as f64 / 120., true))
            .collect();
        assert_eq!(refreshed, (0..120).step_by(4).collect::<Vec<_>>());
        assert!(clock.refresh(0.999, false));
        assert!(clock.refresh(1., true));
    }

    #[test]
    fn bounds_that_are_inside_out_or_no_number_do_not_panic() {
        for (min, max) in [
            ([0.75, 0.875], [0.25, 0.125]),
            ([f32::NAN; 2], [1.0; 2]),
            ([0.0; 2], [f32::NAN; 2]),
        ] {
            let _ = bleed_rect_uv([0.5, 2.0], ReflectionBounds { min, max });
        }
    }
}
