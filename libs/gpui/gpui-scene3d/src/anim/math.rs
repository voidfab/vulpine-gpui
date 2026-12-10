//! The column-major 4x4 math the pose needs (glTF's layout: `m[c * 4 + r]`), shared with the static intake.

/// A column-major 4x4 matrix.
pub type Mat4 = [f32; 16];

pub const IDENTITY: Mat4 = [
    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
];

/// `a * b` (b applied first).
pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    out
}

/// glTF's `T * R * S` from a translation, a unit quaternion `[x, y, z, w]` and a scale.
pub fn trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> Mat4 {
    let [x, y, z, w] = q;
    let r = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
    ];
    [
        r[0] * s[0],
        r[1] * s[0],
        r[2] * s[0],
        0.0,
        r[3] * s[1],
        r[4] * s[1],
        r[5] * s[1],
        0.0,
        r[6] * s[2],
        r[7] * s[2],
        r[8] * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

/// A point through `m`.
pub fn apply(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

/// A unit vector, or +y for a zero one.
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// The normal matrix: the upper 3x3's cofactors (its inverse transpose up to the determinant), signed by it.
pub fn normal_matrix(m: &Mat4) -> [f32; 9] {
    let (a, b, c) = ([m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]);
    let cross = |u: [f32; 3], v: [f32; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let (ca, cb, cc) = (cross(b, c), cross(c, a), cross(a, b));
    let det = a[0] * ca[0] + a[1] * ca[1] + a[2] * ca[2];
    let s = if det < 0.0 { -1.0 } else { 1.0 };
    [
        ca[0] * s,
        ca[1] * s,
        ca[2] * s,
        cb[0] * s,
        cb[1] * s,
        cb[2] * s,
        cc[0] * s,
        cc[1] * s,
        cc[2] * s,
    ]
}

/// A normal through a [`normal_matrix`], unit length.
pub fn apply_normal(n: &[f32; 9], v: [f32; 3]) -> [f32; 3] {
    normalize([
        n[0] * v[0] + n[3] * v[1] + n[6] * v[2],
        n[1] * v[0] + n[4] * v[1] + n[7] * v[2],
        n[2] * v[0] + n[5] * v[1] + n[8] * v[2],
    ])
}
