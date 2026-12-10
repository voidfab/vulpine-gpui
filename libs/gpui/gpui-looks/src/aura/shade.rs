//! The CPU twin of `aura_glow`: the same layers, masks and band, pixel by pixel, for the tests and the stills (after
//! voice-glow's `VoiceGlowShaders.metal`, MIT License, Copyright (c) 2026 Jakub Antalik).

use super::{band_reach, GpuLobe, Params, RAMP};
use vulpine_gpui_motion::easing::smoothstep;

fn rounded_rect_sdf(p: [f32; 2], half: [f32; 2], radius: f32) -> f32 {
    let q = [p[0].abs() - half[0] + radius, p[1].abs() - half[1] + radius];
    let outside = (q[0].max(0.0).powi(2) + q[1].max(0.0).powi(2)).sqrt();
    outside + q[0].max(q[1]).min(0.0) - radius
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The ellipse mask: 1 at the centre, 0.5 at `mid`, `tail` at 0.85 (when not negative), 0 at the edge.
fn mask_alpha(d: f32, mid: f32, tail: f32) -> f32 {
    if d >= 1.0 {
        return 0.0;
    }
    if d <= mid {
        return mix(1.0, 0.5, d / mid.max(1e-4));
    }
    if tail < 0.0 {
        return mix(0.5, 0.0, (d - mid) / (1.0 - mid).max(1e-4));
    }
    if d <= 0.85 {
        return mix(0.5, tail, (d - mid) / (0.85 - mid).max(1e-4));
    }
    mix(tail, 0.0, (d - 0.85) / 0.15)
}

fn ellipse_distance(p: [f32; 2], m: [f32; 4]) -> f32 {
    if m[2] <= 0.0 || m[3] <= 0.0 {
        return 1e6;
    }
    let dx = (p[0] - m[0]) / m[2];
    let dy = (p[1] - m[1]) / m[3];
    (dx * dx + dy * dy).sqrt()
}

fn over(src: [f32; 4], dst: [f32; 4]) -> [f32; 4] {
    let k = 1.0 - src[3];
    [
        src[0] + dst[0] * k,
        src[1] + dst[1] * k,
        src[2] + dst[2] * k,
        src[3] + dst[3] * k,
    ]
}

fn scaled(c: [f32; 4], k: f32) -> [f32; 4] {
    c.map(|v| v * k)
}

/// The lobes of one layer, first on top, each a linear fall to 0 at `fade` of its ellipse.
fn lobes_at(lobes: &[GpuLobe], q: [f32; 2], fade: f32) -> [f32; 4] {
    let mut col = [0.0; 4];
    for l in lobes.iter().rev() {
        let d = ellipse_distance(q, l.geo);
        let a = l.color[3] * (1.0 - d / fade).max(0.0);
        if a <= 0.0 {
            continue;
        }
        col = over([l.color[0] * a, l.color[1] * a, l.color[2] * a, a], col);
    }
    col
}

/// A stroke `width` wide at a distance `d` from its centre line, under a Gaussian of `sigma`.
fn stroke(d: f32, width: f32, sigma: f32) -> f32 {
    let k = std::f32::consts::FRAC_1_SQRT_2 / sigma.max(0.001);
    let h = width / 2.0;
    0.5 * (crate::light::erf((d + h) * k) - crate::light::erf((d - h) * k))
}

/// The band's centre line at `x` shifted by (ox, oy): its y and slope, or `None` past its run.
fn band_at(p: &Params, band: &[f32], x: f32) -> Option<(f32, f32)> {
    let (x0, x1) = (p.band[0], p.band[1]);
    let n = p.band_n as f32;
    if x1 <= x0 || band.len() < 2 {
        return None;
    }
    let t = (x - x0) / (x1 - x0) * n;
    if !(0.0..=n).contains(&t) {
        return None;
    }
    let i = (t.floor() as usize).min(band.len() - 2);
    let f = t - i as f32;
    let y = band[i] + (band[i + 1] - band[i]) * f;
    let slope = (band[i + 1] - band[i]) / ((x1 - x0) / n);
    Some((y, slope))
}

/// The CPU twin of the shader (see [`Aura::shade`]).
pub fn shade(p: &Params, lobes: &[GpuLobe; 21], band: &[f32], q: [f32; 2]) -> [f32; 4] {
    let [w, h] = p.host;
    let center = [w / 2.0, h / 2.0];
    let rel = [q[0] - center[0], q[1] - center[1]];
    let radius = p.geom[0].min(w / 2.0).min(h / 2.0);
    let outer_sdf = rounded_rect_sdf(rel, center, radius);
    let outer_cov = 1.0 - smoothstep(-0.5, 0.5, outer_sdf);
    if outer_cov <= 0.0 {
        return [0.0; 4];
    }
    let mut out = [0.0_f32; 4];

    // inner light (kind 1): the ellipse mask x the corner fades x the lobes, an inset shadow
    let d = ellipse_distance(q, p.mask);
    let m_inner = mask_alpha(d, p.mask_shape[0], p.mask_shape[1]);
    if p.layers[0] > 0.0 && m_inner > 0.0 {
        let cf = p.inner[0];
        let v = (1.0 - q[1] / cf)
            .max(0.0)
            .max((1.0 - (h - q[1]) / cf).max(0.0));
        let hz = (1.0 - q[0] / cf)
            .max(0.0)
            .max((1.0 - (w - q[0]) / cf).max(0.0));
        let geom = outer_cov * (v + hz * (1.0 - v));
        if geom > 0.0 {
            let mut col = lobes_at(&lobes[0..7], q, p.geom[2]);
            if p.shadow[3] > 0.0 {
                let e = -outer_sdf;
                let blur = p.inner[1];
                let s = p.shadow[3] * (1.0 - smoothstep(1.0 - blur, 1.0 + blur, e));
                col = over([p.shadow[0] * s, p.shadow[1] * s, p.shadow[2] * s, s], col);
            }
            out = over(scaled(col, geom * m_inner * p.layers[0]), out);
        }
    }

    // edge stroke (kind 0): the 1 pt ring, its lobes and the hot core
    let m_stroke = mask_alpha(d, p.mask_shape[0], p.mask_shape[2]);
    if p.layers[1] > 0.0 && m_stroke > 0.0 {
        let bw = p.geom[1];
        let inner_r = (radius - bw).max(0.0);
        let inner_sdf = rounded_rect_sdf(rel, [center[0] - bw, center[1] - bw], inner_r);
        let inner_cov = 1.0 - smoothstep(-0.5, 0.5, inner_sdf);
        let geom = (outer_cov - inner_cov).max(0.0);
        if geom > 0.0 {
            let mut col = lobes_at(&lobes[7..14], q, p.geom[2]);
            let hd = ellipse_distance(q, p.highlight);
            let (a0, p1, a1, p2) = (
                p.highlight_color[3],
                p.highlight_stops[0],
                p.highlight_stops[1],
                p.highlight_stops[2],
            );
            let a = if hd <= p1 {
                mix(a0, a1, hd / p1.max(1e-4))
            } else if hd < p2 {
                mix(a1, 0.0, (hd - p1) / (p2 - p1).max(1e-4))
            } else {
                0.0
            };
            if a > 0.0 {
                let c = p.highlight_color;
                col = over([c[0] * a, c[1] * a, c[2] * a, a], col);
            }
            out = over(scaled(col, geom * m_stroke * p.layers[1]), out);
        }
    }

    // bloom (kind 2): its own wider mask, cut to the box
    if p.layers[2] > 0.0 {
        let m = mask_alpha(
            ellipse_distance(q, p.bloom_mask),
            p.bloom_shape[0],
            p.bloom_shape[1],
        );
        if m > 0.0 {
            let col = lobes_at(&lobes[14..21], q, p.geom[3]);
            out = over(scaled(col, outer_cov * m * p.layers[2]), out);
        }
    }

    // the band: a hazy halo, then the ridges (above, mid, below, core), each stacked strokes of shrinking width
    if p.layers[3] > 0.0 && p.band[2] > 0.0 {
        let (x0, x1) = (p.band[0], p.band[1]);
        let u = (q[0] - x0) / (x1 - x0).max(1.0);
        let fade = p.band_shape[3];
        let g = if u <= 0.0 || u >= 1.0 {
            0.0
        } else if u < fade {
            u / fade
        } else if u > 1.0 - fade {
            (1.0 - u) / fade
        } else {
            1.0
        };
        if g > 0.0 {
            let (base, blur) = (p.band[2], p.band[3]);
            let (thickness, dx, dy) = (p.band_shape[0], p.band_shape[1], p.band_shape[2]);
            let dist = |ox: f32, oy: f32| {
                band_at(p, band, q[0] - ox)
                    .map(|(y, slope)| (q[1] - (y + oy)).abs() / (1.0 + slope * slope).sqrt())
            };
            let mut col = [0.0_f32; 4];
            let core = p.band_colors[0];
            let near = dist(0.0, 0.0).is_some_and(|d| d <= band_reach(p));
            if near && let Some(d) = dist(0.0, 0.0) {
                let a = base * 0.3 * g * stroke(d, thickness * 2.2, blur * 3.0);
                col = over([core[0] * a, core[1] * a, core[2] * a, a], col);
            }
            let ridges = [
                (p.band_colors[1], dx, -dy),
                (p.band_colors[2], dx * 0.35, -dy * 0.35),
                (p.band_colors[3], -dx, dy),
                (core, 0.0, 0.0),
            ];
            for (c, ox, oy) in ridges {
                if !near {
                    break;
                }
                let Some(d) = dist(ox, oy) else { continue };
                for (wm, am) in RAMP {
                    let a = base * c[3] * am * g * stroke(d, (thickness * wm).max(0.6), blur);
                    if a > 0.0 {
                        col = over([c[0] * a, c[1] * a, c[2] * a, a], col);
                    }
                }
            }
            out = over(scaled(col, outer_cov * p.layers[3]), out);
        }
    }
    out
}
