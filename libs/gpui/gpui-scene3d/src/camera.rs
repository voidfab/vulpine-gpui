//! Preserve the reference horizontal field as a view becomes narrower.
//! A fixed vertical field alone crops subjects in split-pane/portrait targets.
//!
//! [`centering_pan`] slides a camera sideways (or up) until a subject's drawn extent sits on the view's center: the
//! subject's points, not its bounding sphere's center, which a perspective view and a lopsided subject (a tail, a pair
//! of models) leave off center.

pub fn vertical_fov(reference_radians: f32, aspect: f32) -> f32 {
    // f32::max previously mapped NaN to the lower bound; clamp alone would not.
    let aspect = if aspect.is_nan() {
        0.1
    } else {
        aspect.clamp(0.1, 1.0)
    };
    2.0 * ((reference_radians * 0.5).tan() / aspect).atan()
}

/// [`centering_pan`]'s bisection steps: the bracket shrinks to 2^-24 of its width, f32's precision.
const PAN_HALVINGS: u32 = 24;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How far to slide a perspective camera along `axis` so the outermost of `points` lie equally far either side of
/// the view's center along that axis.
///
/// The camera stands at `eye` looking along `forward`; `axis` is its right (or up) direction, a unit vector
/// perpendicular to `forward`. A slide moves the eye and its target together, so each point keeps its depth and its
/// place on the view is `(along - pan) / depth` times a scale (the field and the aspect), which cancels: the answer
/// holds at every aspect. Points behind the eye are ignored; with none in front the answer is 0.
#[must_use]
pub fn centering_pan(points: &[[f32; 3]], eye: [f32; 3], forward: [f32; 3], axis: [f32; 3]) -> f32 {
    // (along / depth, 1 / depth) per point in front of the eye
    let placed: Vec<(f32, f32)> = points
        .iter()
        .filter_map(|p| {
            let rel = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
            let depth = dot(rel, forward);
            (depth > 1e-3).then(|| (dot(rel, axis) / depth, 1.0 / depth))
        })
        .collect();
    if placed.is_empty() {
        return 0.0;
    }
    // the spread's two ends summed: zero when centered, falling as the slide grows
    let middle = |pan: f32| {
        let (lo, hi) = placed
            .iter()
            .map(|(a, b)| a - pan * b)
            .fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        lo + hi
    };
    let reach = placed
        .iter()
        .map(|(a, b)| a.abs() / b)
        .fold(1.0f32, f32::max);
    // f32 carries 24 bits: more halvings change nothing, and each one reads every point (a large Meshy model's are
    // millions, at load)
    let (mut lo, mut hi) = (-reach, reach);
    for _ in 0..PAN_HALVINGS {
        let mid = (lo + hi) / 2.0;
        if middle(mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const EYE: [f32; 3] = [0.0, 1.0, 5.0];
    const FORWARD: [f32; 3] = [0.0, 0.0, -1.0];
    const RIGHT: [f32; 3] = [1.0, 0.0, 0.0];

    #[test]
    fn a_centred_subject_needs_no_slide() {
        let points = [[-1.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
        assert!(centering_pan(&points, EYE, FORWARD, RIGHT).abs() < 1e-4);
    }

    #[test]
    fn a_subject_off_to_the_right_slides_the_camera_by_its_middle() {
        let points = [[-0.5, 1.0, 0.0], [1.5, 1.0, 0.0], [0.2, 2.0, 0.3]];
        let pan = centering_pan(&points, EYE, FORWARD, RIGHT);
        assert!((pan - 0.5).abs() < 1e-3, "pan {pan}");
    }

    #[test]
    fn perspective_weighs_the_nearer_end() {
        // the right end is nearer the eye, so it reaches further out on the view than its x says
        let points = [[-1.0, 1.0, -2.0], [1.0, 1.0, 2.0]];
        let pan = centering_pan(&points, EYE, FORWARD, RIGHT);
        let place = |p: [f32; 3]| (p[0] - pan) / (EYE[2] - p[2]);
        assert!(pan > 0.0, "pan {pan}");
        assert!((place(points[0]) + place(points[1])).abs() < 1e-4);
    }

    #[test]
    fn nothing_in_front_of_the_eye_needs_no_slide() {
        assert_eq!(centering_pan(&[[3.0, 1.0, 9.0]], EYE, FORWARD, RIGHT), 0.0);
        assert_eq!(centering_pan(&[], EYE, FORWARD, RIGHT), 0.0);
    }

    #[test]
    fn aspect_bounds_retain_legacy_finite_and_nan_results() {
        let reference = 40.0_f32.to_radians();
        for (aspect, bound) in [
            (f32::NAN, 0.1),
            (f32::NEG_INFINITY, 0.1),
            (-1.0, 0.1),
            (0.0, 0.1),
            (0.05, 0.1),
            (0.1, 0.1),
            (0.5, 0.5),
            (1.0, 1.0),
            (2.0, 1.0),
            (f32::INFINITY, 1.0),
        ] {
            let expected = 2.0 * ((reference * 0.5).tan() / bound).atan();
            assert_eq!(
                vertical_fov(reference, aspect).to_bits(),
                expected.to_bits()
            );
        }
    }

    #[test]
    fn portrait_views_keep_reference_horizontal_and_vertical_coverage() {
        for degrees in [26.0_f32, 40.0] {
            let base = degrees.to_radians();
            for aspect in [0.25_f32, 0.5, 0.75, 1.0, 1.5, 2.0] {
                let fov = vertical_fov(base, aspect);
                assert!(fov.is_finite() && fov >= base - 1e-6);
                assert!((fov * 0.5).tan() * aspect >= (base * 0.5).tan() - 1e-6);
                if aspect >= 1.0 {
                    assert!((fov - base).abs() < 1e-6);
                }
            }
        }
    }
}
