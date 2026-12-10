//! The border beam's geometry and colour maths (Libraries.dev border-beam, MIT, Copyright (c) 2026 Jakub Antalik):
//! `BeamShaders.metal:22-80` (the rounded-rect SDF, the piecewise stops, the CSS conic's fraction, source-over and the
//! arc-length coordinate of a rounded rect's border), `BeamColorMatrix.swift` (the CSS filter chain as one matrix),
//! `BeamAnimation.swift` (CSS timing curves) and `PulseDriver.swift`'s ping-pong. Plain numbers, f32, no GPU: the
//! CPU twin and the tests read them, `beam.metal` and `beam.wgsl` say the same in shader text.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Signed distance to a rounded rect centred at the origin (negative inside).
pub fn rounded_rect_sdf(p: [f32; 2], half: [f32; 2], radius: f32) -> f32 {
    let q = [p[0].abs() - half[0] + radius, p[1].abs() - half[1] + radius];
    let outside = (q[0].max(0.0).powi(2) + q[1].max(0.0).powi(2)).sqrt();
    outside + q[0].max(q[1]).min(0.0) - radius
}

/// The CSS conic's fraction at `p` round `center`: 0 at 12 o'clock, rising clockwise (y down), in 0..1.
pub fn conic_fraction(p: [f32; 2], center: [f32; 2]) -> f32 {
    let d = [p[0] - center[0], p[1] - center[1]];
    let theta = d[0].atan2(-d[1]);
    fract(theta / TAU + 1.0)
}

/// `x - floor(x)`, as the shaders' `fract`.
pub fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// A point's place on a rounded rect's border.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PathCoord {
    /// Clockwise arc length from the top centre.
    pub s: f32,
    /// Distance inside the border (negative outside).
    pub d: f32,
    pub perimeter: f32,
}

/// The straight runs' half lengths and a corner arc's length.
fn runs(half: [f32; 2], radius: f32) -> (f32, f32, f32) {
    (
        (half[0] - radius).max(0.0),
        (half[1] - radius).max(0.0),
        FRAC_PI_2 * radius,
    )
}

/// The border's length.
pub fn perimeter(half: [f32; 2], radius: f32) -> f32 {
    let (ex, ey, arc) = runs(half, radius);
    4.0 * ex + 4.0 * ey + 4.0 * arc
}

/// `borderPathCoord`: the arc-length coordinate of `rel` (from the centre) on the border of a rounded rect: `s`
/// clockwise from the top centre, `d` inside the border. In the interior's cross (far from every edge) `s` snaps to
/// the nearest edge's projection; callers read only border-hugging fields there.
pub fn border_path(rel: [f32; 2], half: [f32; 2], radius: f32) -> PathCoord {
    let (ex, ey, arc) = runs(half, radius);
    let p = 4.0 * ex + 4.0 * ey + 4.0 * arc;
    let [x, y] = rel;
    let (ax, ay) = (x.abs(), y.abs());
    let at = |s: f32, d: f32| PathCoord { s, d, perimeter: p };
    if ax > ex && ay > ey {
        // a corner arc: the angle round its centre
        let k = [ex.copysign(x), ey.copysign(y)];
        let v = [x - k[0], y - k[1]];
        let d = radius - (v[0] * v[0] + v[1] * v[1]).sqrt();
        let (a, base) = if x >= 0.0 && y < 0.0 {
            (v[0].atan2(-v[1]), ex)
        } else if x >= 0.0 {
            (v[1].atan2(v[0]), ex + arc + 2.0 * ey)
        } else if y >= 0.0 {
            ((-v[0]).atan2(v[1]), 3.0 * ex + 2.0 * arc + 2.0 * ey)
        } else {
            ((-v[1]).atan2(-v[0]), 3.0 * ex + 3.0 * arc + 4.0 * ey)
        };
        return at(base + radius * a.clamp(0.0, FRAC_PI_2), d);
    }
    let vertical = if ax > ex {
        true
    } else if ay > ey {
        false
    } else {
        (half[0] - ax) < (half[1] - ay)
    };
    if vertical {
        if x >= 0.0 {
            return at(ex + arc + (y + ey), half[0] - x);
        }
        return at(3.0 * ex + 3.0 * arc + 2.0 * ey + (ey - y), x + half[0]);
    }
    if y < 0.0 {
        return at(if x >= 0.0 { x } else { p + x }, y + half[1]);
    }
    at(ex + 2.0 * arc + 2.0 * ey + (ex - x), half[1] - y)
}

/// The point on the border at arc length `s` (clockwise from the top centre, wrapping): `border_path`'s inverse at
/// `d = 0`, so a beam placed by arc length travels the border at constant speed, corners included.
pub fn border_point(s: f32, half: [f32; 2], radius: f32) -> [f32; 2] {
    let (ex, ey, arc) = runs(half, radius);
    let p = 4.0 * ex + 4.0 * ey + 4.0 * arc;
    if p <= 0.0 {
        return [0.0, -half[1]];
    }
    let mut s = s - p * (s / p).floor();
    let (hx, hy) = (half[0], half[1]);
    let corner = |k: [f32; 2], v: [f32; 2]| [k[0] + v[0], k[1] + v[1]];
    let angle = |t: f32| if radius > 0.0 { t / radius } else { 0.0 };
    // the top run's right half
    if s < ex {
        return [s, -hy];
    }
    s -= ex;
    if s < arc {
        let a = angle(s);
        return corner([ex, -ey], [radius * a.sin(), -radius * a.cos()]);
    }
    s -= arc;
    if s < 2.0 * ey {
        return [hx, s - ey];
    }
    s -= 2.0 * ey;
    if s < arc {
        let a = angle(s);
        return corner([ex, ey], [radius * a.cos(), radius * a.sin()]);
    }
    s -= arc;
    if s < 2.0 * ex {
        return [ex - s, hy];
    }
    s -= 2.0 * ex;
    if s < arc {
        let a = angle(s);
        return corner([-ex, ey], [-radius * a.sin(), radius * a.cos()]);
    }
    s -= arc;
    if s < 2.0 * ey {
        return [-hx, ey - s];
    }
    s -= 2.0 * ey;
    if s < arc {
        let a = angle(s);
        return corner([-ex, -ey], [-radius * a.cos(), -radius * a.sin()]);
    }
    s -= arc;
    // the top run's left half, back to the centre
    [-ex + s, -hy]
}

/// The travelling fraction at `q` (the element's own coordinates, its top left at 0): the CSS conic round the centre,
/// as the web library and its ports draw it, or the arc length along the border over the perimeter (constant speed
/// along the border whatever the element's aspect).
pub fn travel_fraction(q: [f32; 2], size: [f32; 2], radius: f32, arc_length: bool) -> f32 {
    let center = [size[0] * 0.5, size[1] * 0.5];
    if arc_length {
        let c = border_path([q[0] - center[0], q[1] - center[1]], center, radius);
        if c.perimeter > 0.0 {
            return fract(c.s / c.perimeter);
        }
    }
    conic_fraction(q, center)
}

/// `stopsAlpha`: a piecewise-linear alpha through `[position, alpha]` stops (position 0..1); 1 with no stops.
pub fn stops_alpha(stops: &[[f32; 2]], t: f32) -> f32 {
    let Some(first) = stops.first() else {
        return 1.0;
    };
    if t <= first[0] {
        return first[1];
    }
    for w in stops.windows(2) {
        let ([p0, a0], [p1, a1]) = (w[0], w[1]);
        if t <= p1 {
            let f = if p1 > p0 { (t - p0) / (p1 - p0) } else { 0.0 };
            return a0 + (a1 - a0) * f;
        }
    }
    stops[stops.len() - 1][1]
}

/// Premultiplied source-over.
pub fn src_over(src: [f32; 4], dst: [f32; 4]) -> [f32; 4] {
    let k = 1.0 - src[3];
    [
        src[0] + dst[0] * k,
        src[1] + dst[1] * k,
        src[2] + dst[2] * k,
        src[3] + dst[3] * k,
    ]
}

/// Abramowitz and Stegun 7.1.26, odd-extended: the aura shader's `auraErf`, so the bloom's closed-form blur is the
/// same function on the GPU and here.
pub fn erf(x: f32) -> f32 {
    let a = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * a);
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_8) * t - 0.284_496_74) * t
            + 0.254_829_6)
            * t
            * (-a * a).exp();
    y.copysign(x)
}

/// `PulseDriver.pingPong`: a cosine ease in and out, 0 at phase 0 and 1, 1 at a half.
pub fn ping_pong(phase: f32) -> f32 {
    (1.0 - (TAU * phase).cos()) / 2.0
}

/// y at progress `x` on a CSS `cubic-bezier(x1, y1, x2, y2)` curve (bisection, as `BeamAnimation`).
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (mut lo, mut hi, mut t) = (0.0_f32, 1.0_f32, x);
    for _ in 0..16 {
        let mt = 1.0 - t;
        let bx = 3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t;
        if bx < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    let mt = 1.0 - t;
    3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t
}

/// CSS `ease`, the fade's curve.
pub fn css_ease(x: f32) -> f32 {
    cubic_bezier(0.25, 0.1, 0.25, 1.0, x)
}

/// The CSS filter chain `hue-rotate(θ) brightness(b) saturate(s)` as one 3 x 3 matrix on straight RGB (the W3C
/// feColorMatrix forms browsers use, not an HSL rotation), row-major.
pub mod matrix {
    use super::PI;

    pub type Matrix = [f32; 9];

    pub const IDENTITY: Matrix = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

    pub fn hue_rotate(degrees: f32) -> Matrix {
        let rad = degrees * PI / 180.0;
        let (s, c) = rad.sin_cos();
        [
            0.213 + c * 0.787 - s * 0.213,
            0.715 - c * 0.715 - s * 0.715,
            0.072 - c * 0.072 + s * 0.928,
            0.213 - c * 0.213 + s * 0.143,
            0.715 + c * 0.285 + s * 0.140,
            0.072 - c * 0.072 - s * 0.283,
            0.213 - c * 0.213 - s * 0.787,
            0.715 - c * 0.715 + s * 0.715,
            0.072 + c * 0.928 + s * 0.072,
        ]
    }

    pub fn saturate(s: f32) -> Matrix {
        [
            0.213 + 0.787 * s,
            0.715 - 0.715 * s,
            0.072 - 0.072 * s,
            0.213 - 0.213 * s,
            0.715 + 0.285 * s,
            0.072 - 0.072 * s,
            0.213 - 0.213 * s,
            0.715 - 0.715 * s,
            0.072 + 0.928 * s,
        ]
    }

    pub fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
        std::array::from_fn(|i| {
            let (row, col) = (i / 3, i % 3);
            (0..3).map(|k| a[row * 3 + k] * b[k * 3 + col]).sum()
        })
    }

    /// The chain applied left to right: `saturate x (brightness x hue)`.
    pub fn composed(hue_degrees: f32, brightness: f32, saturation: f32) -> Matrix {
        let hue = hue_rotate(hue_degrees).map(|v| v * brightness);
        multiply(&saturate(saturation), &hue)
    }

    /// `m` applied to straight RGB, clamped to 0..1 as the shaders clamp it.
    pub fn apply(m: &Matrix, rgb: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|r| {
            (m[r * 3] * rgb[0] + m[r * 3 + 1] * rgb[1] + m[r * 3 + 2] * rgb[2]).clamp(0.0, 1.0)
        })
    }
}
