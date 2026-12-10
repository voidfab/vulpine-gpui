//! The fox head as the shaders draw it (`shaders/common.wgsl`, `fx_fox`), on the CPU: the constellation part
//! samples it into points. The same five triangles a side; keep the two in step.

type P = [f32; 2];

fn segment(p: P, a: P, b: P) -> f32 {
    let (pa, ba) = ([p[0] - a[0], p[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
    let h = ((pa[0] * ba[0] + pa[1] * ba[1]) / (ba[0] * ba[0] + ba[1] * ba[1])).clamp(0.0, 1.0);
    (pa[0] - ba[0] * h).hypot(pa[1] - ba[1] * h)
}

fn cross(a: P, b: P, p: P) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// Signed distance to a triangle, negative inside, any winding.
fn triangle(p: P, a: P, b: P, c: P) -> f32 {
    let d = segment(p, a, b).min(segment(p, b, c)).min(segment(p, c, a));
    let (s0, s1, s2) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
    let inside = (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0);
    if inside {
        -d
    } else {
        d
    }
}

/// What a point of the head is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Fur,
    InnerEar,
    Muzzle,
}

/// The head's outline distance: negative inside. About -0.64..0.82 tall and 0.66 wide each way.
pub fn distance(q: P) -> f32 {
    let p = [q[0].abs(), q[1]];
    let face = triangle(p, [0.0, -0.62], [0.64, 0.16], [0.0, 0.34]);
    let ear = triangle(p, [0.12, 0.20], [0.62, 0.12], [0.50, 0.80]);
    face.min(ear) - 0.02
}

/// The eyes and the nose: where the head is dark.
pub fn dark(q: P) -> bool {
    let p = [q[0].abs(), q[1]];
    let eye = segment(p, [0.17, 0.03], [0.33, 0.11]) - 0.035;
    let nose = triangle(p, [0.0, -0.63], [0.085, -0.50], [0.0, -0.46]) - 0.01;
    eye < 0.0 || nose < 0.0
}

pub fn tone(q: P) -> Tone {
    let p = [q[0].abs(), q[1]];
    if triangle(p, [0.27, 0.27], [0.51, 0.22], [0.46, 0.60]) < 0.0 {
        Tone::InnerEar
    } else if triangle(p, [0.0, -0.64], [0.36, -0.20], [0.0, -0.02]) < 0.0 {
        Tone::Muzzle
    } else {
        Tone::Fur
    }
}

/// `count` points of the head, the same every call: the outline dense, the inside sparse, the eyes and the nose
/// left empty so they read as holes.
pub fn points(count: usize) -> Vec<(P, Tone)> {
    let mut seed = 0x0f0c_5eedu32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 16_777_216.0
    };
    let mut out = Vec::with_capacity(count);
    while out.len() < count {
        let q = [next() * 1.4 - 0.7, next() * 1.5 - 0.66];
        let keep = next();
        let d = distance(q);
        if d > 0.0 || dark(q) {
            continue;
        }
        if d > -0.035 || keep < 0.42 {
            out.push((q, tone(q)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_has_a_face_two_ears_and_holes_for_the_eyes() {
        assert!(distance([0.0, 0.0]) < 0.0, "the middle of the face");
        assert!(
            distance([0.45, 0.6]) < 0.0 && distance([-0.45, 0.6]) < 0.0,
            "both ears"
        );
        assert!(distance([0.0, 0.7]) > 0.0, "between the ears");
        assert!(distance([0.9, 0.0]) > 0.0 && distance([0.0, -0.8]) > 0.0);
        assert!(dark([0.25, 0.07]) && dark([-0.25, 0.07]) && dark([0.0, -0.55]));
        assert_eq!(tone([0.05, -0.3]), Tone::Muzzle);
        assert_eq!(tone([0.42, 0.4]), Tone::InnerEar);
        assert_eq!(tone([0.3, -0.05]), Tone::Fur);
        let a = points(600);
        assert_eq!(a, points(600), "the same points every time");
        assert!(a.iter().all(|(q, _)| distance(*q) <= 0.0 && !dark(*q)));
        assert!(a.iter().any(|(q, _)| q[0] < -0.3) && a.iter().any(|(q, _)| q[0] > 0.3));
    }
}
