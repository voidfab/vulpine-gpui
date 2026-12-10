//! rough.js's fillers (`bin/fillers/*`) and hachure-fill 0.5.2's scan-line hachure, as sketch-main ports them (MIT;
//! the notices are `LICENSE-rough`): hachure, cross-hatch, zigzag and dots over any set of polygons.

use super::{
    double_line, ellipse_params, ellipse_with_params, v2, DrawOp, FillStyle, OpSet, Opts, SetKind,
    V2,
};

/// JS `Math.round` (halves round up).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn rotate(p: V2, deg: f64) -> V2 {
    let a = std::f64::consts::PI / 180.0 * deg;
    let (s, c) = a.sin_cos();
    v2(p.x * c - p.y * s, p.x * s + p.y * c)
}

/// hachure-fill `hachureLines`: scan-line fill of rotated polygons.
fn hachure_lines(polys: &[Vec<V2>], gap: f64, angle: f64, step: f64) -> Vec<(V2, V2)> {
    let gap = gap.max(0.1);
    let rotated: Vec<Vec<V2>> = polys
        .iter()
        .map(|p| {
            p.iter()
                .map(|q| if angle != 0.0 { rotate(*q, angle) } else { *q })
                .collect()
        })
        .collect();
    let mut lines = straight_hachure(&rotated, gap, step);
    if angle != 0.0 {
        for l in &mut lines {
            l.0 = rotate(l.0, -angle);
            l.1 = rotate(l.1, -angle);
        }
    }
    lines
}

struct Edge {
    ymin: f64,
    ymax: f64,
    x: f64,
    islope: f64,
}

fn straight_hachure(polys: &[Vec<V2>], gap: f64, step: f64) -> Vec<(V2, V2)> {
    let mut verts: Vec<Vec<V2>> = Vec::new();
    for p in polys {
        if p.is_empty() {
            continue;
        }
        let mut v = p.clone();
        if v[0] != *v.last().unwrap() {
            v.push(v[0]);
        }
        if v.len() > 2 {
            verts.push(v);
        }
    }
    let mut edges: Vec<Edge> = Vec::new();
    for v in &verts {
        for w in v.windows(2) {
            let (p1, p2) = (w[0], w[1]);
            if p1.y != p2.y {
                let ymin = p1.y.min(p2.y);
                edges.push(Edge {
                    ymin,
                    ymax: p1.y.max(p2.y),
                    x: if ymin == p1.y { p1.x } else { p2.x },
                    islope: (p2.x - p1.x) / (p2.y - p1.y),
                });
            }
        }
    }
    edges.sort_by(|a, b| {
        a.ymin
            .partial_cmp(&b.ymin)
            .unwrap()
            .then(a.x.partial_cmp(&b.x).unwrap())
            .then(a.ymax.partial_cmp(&b.ymax).unwrap())
    });
    let mut lines = Vec::new();
    if edges.is_empty() {
        return lines;
    }
    let mut pending: std::collections::VecDeque<Edge> = edges.into();
    let mut active: Vec<Edge> = Vec::new();
    let mut y = pending[0].ymin;
    let mut iteration = 0.0f64;
    while !active.is_empty() || !pending.is_empty() {
        while pending.front().is_some_and(|e| e.ymin <= y) {
            active.push(pending.pop_front().unwrap());
        }
        active.retain(|e| e.ymax > y);
        // Stable sort by x (ties keep their order, like the JS comparator returning 0).
        active.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
        if (step != 1.0 || iteration % gap == 0.0) && active.len() > 1 {
            let mut i = 0;
            while i + 1 < active.len() {
                let (ce, ne) = (&active[i], &active[i + 1]);
                lines.push((v2(js_round(ce.x), y), v2(js_round(ne.x), y)));
                i += 2;
            }
        }
        y += step;
        for e in &mut active {
            e.x += step * e.islope;
        }
        iteration += 1.0;
    }
    lines
}

fn polygon_hachure_lines(polys: &[Vec<V2>], o: &Opts) -> Vec<(V2, V2)> {
    let angle = o.hachure_angle + 90.0;
    let mut gap = if o.hachure_gap < 0.0 {
        o.stroke_width * 4.0
    } else {
        o.hachure_gap
    };
    gap = gap.max(0.1);
    let mut skip = 1.0;
    if o.roughness >= 1.0 && o.rng.next() > 0.7 {
        skip = gap;
    }
    hachure_lines(polys, gap, angle, skip)
}

fn render_lines(lines: &[(V2, V2)], o: &Opts) -> Vec<DrawOp> {
    let mut ops = Vec::new();
    for (a, b) in lines {
        ops.extend(double_line(*a, *b, o, true));
    }
    ops
}

pub fn pattern_fill(polys: &[Vec<V2>], o: &Opts) -> OpSet {
    let ops = match o.fill_style {
        FillStyle::CrossHatch => {
            let mut ops = render_lines(&polygon_hachure_lines(polys, o), o);
            let o2 = Opts {
                hachure_angle: o.hachure_angle + 90.0,
                ..o.clone()
            };
            ops.extend(render_lines(&polygon_hachure_lines(polys, &o2), &o2));
            ops
        }
        FillStyle::Zigzag => {
            let gap = if o.hachure_gap < 0.0 {
                o.stroke_width * 4.0
            } else {
                o.hachure_gap
            }
            .max(0.1);
            let o2 = Opts {
                hachure_gap: gap,
                ..o.clone()
            };
            let lines = polygon_hachure_lines(polys, &o2);
            let a = o.hachure_angle.to_radians();
            let (dgx, dgy) = (gap * 0.5 * a.cos(), gap * 0.5 * a.sin());
            let mut zz = Vec::new();
            for (p1, p2) in lines {
                if p1.dist(p2) > 0.0 {
                    zz.push((v2(p1.x - dgx, p1.y + dgy), p2));
                    zz.push((v2(p1.x + dgx, p1.y - dgy), p2));
                }
            }
            render_lines(&zz, o)
        }
        FillStyle::Dots => {
            // rough.js jitters dots with Math.random; we use the seeded generator instead.
            let o2 = Opts {
                hachure_angle: 0.0,
                ..o.clone()
            };
            let lines = polygon_hachure_lines(polys, &o2);
            let gap = if o.hachure_gap < 0.0 {
                o.stroke_width * 4.0
            } else {
                o.hachure_gap
            }
            .max(0.1);
            let fw = if o.fill_weight < 0.0 {
                o.stroke_width / 2.0
            } else {
                o.fill_weight
            };
            let ro = gap / 4.0;
            let mut ops = Vec::new();
            for (a, b) in lines {
                let length = a.dist(b);
                let count = (length / gap).ceil() as i64 - 1;
                let off = length - count as f64 * gap;
                let x = (a.x + b.x) / 2.0 - gap / 4.0;
                let min_y = a.y.min(b.y);
                for i in 0..count.max(0) {
                    let y = min_y + off + i as f64 * gap;
                    let cx = x - ro + o.rng.next() * 2.0 * ro;
                    let cy = y - ro + o.rng.next() * 2.0 * ro;
                    let p = ellipse_params(fw, fw, o);
                    ops.extend(ellipse_with_params(v2(cx, cy), o, &p).1.ops);
                }
            }
            ops
        }
        _ => render_lines(&polygon_hachure_lines(polys, o), o),
    };
    OpSet {
        kind: SetKind::FillSketch,
        ops,
    }
}
