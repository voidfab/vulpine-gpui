//! points-on-curve 0.2.0 and points-on-path 0.2.1 (Copyright (c) 2020 Preet Shihn, MIT) as sketch-main ports them (the
//! notices are `LICENSE-rough`): Bézier flattening by flatness, Ramer-Douglas-Peucker and `curveToBezier`, so a curve
//! or a path is filled the way rough.js fills it.

use super::{v2, PathCmd, V2};

fn flatness(p: &[V2]) -> f64 {
    let mut ux = 3.0 * p[1].x - 2.0 * p[0].x - p[3].x;
    ux *= ux;
    let mut uy = 3.0 * p[1].y - 2.0 * p[0].y - p[3].y;
    uy *= uy;
    let mut vx = 3.0 * p[2].x - 2.0 * p[3].x - p[0].x;
    vx *= vx;
    let mut vy = 3.0 * p[2].y - 2.0 * p[3].y - p[0].y;
    vy *= vy;
    ux.max(vx) + uy.max(vy)
}

fn split_bezier(p: [V2; 4], tol: f64, out: &mut Vec<V2>) {
    if flatness(&p) < tol {
        if let Some(l) = out.last() {
            if l.dist(p[0]) > 1.0 {
                out.push(p[0]);
            }
        } else {
            out.push(p[0]);
        }
        out.push(p[3]);
    } else {
        let q1 = p[0].lerp(p[1], 0.5);
        let q2 = p[1].lerp(p[2], 0.5);
        let q3 = p[2].lerp(p[3], 0.5);
        let r1 = q1.lerp(q2, 0.5);
        let r2 = q2.lerp(q3, 0.5);
        let red = r1.lerp(r2, 0.5);
        split_bezier([p[0], q1, r1, red], tol, out);
        split_bezier([red, r2, q3, p[3]], tol, out);
    }
}

fn seg_dist_sq(p: V2, v: V2, w: V2) -> f64 {
    let l2 = (v.x - w.x).powi(2) + (v.y - w.y).powi(2);
    if l2 == 0.0 {
        return (p.x - v.x).powi(2) + (p.y - v.y).powi(2);
    }
    let t = (((p.x - v.x) * (w.x - v.x) + (p.y - v.y) * (w.y - v.y)) / l2).clamp(0.0, 1.0);
    let q = v.lerp(w, t);
    (p.x - q.x).powi(2) + (p.y - q.y).powi(2)
}

fn rdp(points: &[V2], start: usize, end: usize, eps: f64, out: &mut Vec<V2>) {
    let s = points[start];
    let e = points[end - 1];
    let mut max_d = 0.0;
    let mut max_i = 1;
    for (i, p) in points.iter().enumerate().take(end - 1).skip(start + 1) {
        let d = seg_dist_sq(*p, s, e);
        if d > max_d {
            max_d = d;
            max_i = i;
        }
    }
    if max_d.sqrt() > eps {
        rdp(points, start, max_i + 1, eps, out);
        rdp(points, max_i, end, eps, out);
    } else {
        if out.is_empty() {
            out.push(s);
        }
        out.push(e);
    }
}

fn simplify(points: &[V2], d: f64) -> Vec<V2> {
    let mut out = Vec::new();
    if !points.is_empty() {
        rdp(points, 0, points.len(), d, &mut out);
    }
    out
}

pub(super) fn points_on_bezier_curves(pts: &[V2], tol: f64, dist: Option<f64>) -> Vec<V2> {
    let mut out = Vec::new();
    let n = (pts.len().saturating_sub(1)) / 3;
    for i in 0..n {
        let o = i * 3;
        split_bezier([pts[o], pts[o + 1], pts[o + 2], pts[o + 3]], tol, &mut out);
    }
    match dist {
        Some(d) if d > 0.0 && !out.is_empty() => simplify(&out, d),
        _ => out,
    }
}

pub(super) fn curve_to_bezier(pin: &[V2], tightness: f64) -> Vec<V2> {
    let len = pin.len();
    if len == 3 {
        return vec![pin[0], pin[1], pin[2], pin[2]];
    }
    let mut pts = vec![pin[0], pin[0]];
    for (i, p) in pin.iter().enumerate().skip(1) {
        pts.push(*p);
        if i == len - 1 {
            pts.push(*p);
        }
    }
    let s = 1.0 - tightness;
    let mut out = vec![pts[0]];
    let mut i = 1;
    while i + 2 < pts.len() {
        let p = pts[i];
        out.push(v2(
            p.x + (s * pts[i + 1].x - s * pts[i - 1].x) / 6.0,
            p.y + (s * pts[i + 1].y - s * pts[i - 1].y) / 6.0,
        ));
        out.push(v2(
            pts[i + 1].x + (s * pts[i].x - s * pts[i + 2].x) / 6.0,
            pts[i + 1].y + (s * pts[i].y - s * pts[i + 2].y) / 6.0,
        ));
        out.push(pts[i + 1]);
        i += 1;
    }
    out
}

pub(super) fn points_on_path(segs: &[PathCmd], tol: f64, dist: f64) -> Vec<Vec<V2>> {
    let mut sets: Vec<Vec<V2>> = Vec::new();
    let mut cur: Vec<V2> = Vec::new();
    let mut start = V2::ZERO;
    let mut pending: Vec<V2> = Vec::new();
    let flush_curve = |cur: &mut Vec<V2>, pending: &mut Vec<V2>| {
        if pending.len() >= 4 {
            cur.extend(points_on_bezier_curves(pending, tol, None));
        }
        pending.clear();
    };
    for s in segs {
        match *s {
            PathCmd::M(p) => {
                flush_curve(&mut cur, &mut pending);
                if !cur.is_empty() {
                    sets.push(std::mem::take(&mut cur));
                }
                start = p;
                cur.push(p);
            }
            PathCmd::L(p) => {
                flush_curve(&mut cur, &mut pending);
                cur.push(p);
            }
            PathCmd::C(a, b, p) => {
                if pending.is_empty() {
                    pending.push(*cur.last().unwrap_or(&start));
                }
                pending.extend([a, b, p]);
            }
            PathCmd::Z => {
                flush_curve(&mut cur, &mut pending);
                cur.push(start);
            }
        }
    }
    flush_curve(&mut cur, &mut pending);
    if !cur.is_empty() {
        sets.push(cur);
    }
    sets.into_iter()
        .map(|s| simplify(&s, dist))
        .filter(|s| !s.is_empty())
        .collect()
}
