//! A plexus: a graph laid out as a seeded 3D cloud and turned slowly about its upright axis. The nodes
//! start on a Fibonacci sphere, roughened by a seeded generator so a seed gives the same cloud every time, then a
//! cooling force layout (Fruchterman-Reingold in 3D) pulls linked nodes together and pushes the rest apart. Edges fade
//! with depth, painted far to near under the nodes; a node's size follows its weight and its depth; a lit path (a
//! turn's route from the hub, [`Plexus::activation_order`] gives the sweep) wears the primary color.
//!
//! Ported from sinapsi (MIT, Copyright (c) 2026 Neongate AI; `LICENSE-sinapsi`): layout.compute.ts:7-59 (the sphere
//! and the force pass; its `Math.random()` replaced by a seeded generator), activation-order.compute.ts:7-44 (the
//! breadth-first sweep from the most connected node) and renderer.service.ts:51-103 (edge alpha `0.14 + 0.28 * near`,
//! far-to-near order, radius `lerp(1.5, 5, weight^1.7)`), with their tests. The canvas and motion glue stay out.
//!
//! Library-shaped: labels, weights, index pairs and colors in; no caller type. Cost: the layout is O(n^2) a step, run
//! once per change of topology (n under 100); painting is one [`Chart::shapes`] per frame, and frames are the caller's
//! (while it turns; none at rest).

use std::collections::VecDeque;
use std::f32::consts::PI;

use gpui::Rgba;

use super::Chart;
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// How far the eye sits from the cloud's center, in radii (the perspective's strength).
const CAMERA: f32 = 3.0;
/// The share of the box's short side the cloud's radius spans at the center's depth.
const FILL: f32 = 0.42;
/// The box side the node and word sizes are given for; a bigger box scales them up.
const BASE_VIEW: f32 = 256.0;
/// A node's radius at weight 0 and 1 (px at [`BASE_VIEW`]).
const NODE_R: (f32, f32) = (1.5, 5.0);
/// An edge's alpha far and the alpha it gains near.
const EDGE_ALPHA: (f32, f32) = (0.14, 0.28);
/// A lit edge's width (an edge is 1 px).
const LIT_WIDTH: f32 = 1.6;
/// A label's size (px at [`BASE_VIEW`]).
const LABEL_SIZE: f32 = 9.0;

/// One node: its words and its weight (0..1: a hub near 1, a leaf low).
#[derive(Clone, Debug, PartialEq)]
pub struct PlexusNode {
    pub label: String,
    pub weight: f32,
    /// Whether its label is drawn (a hub's, say); off for a leaf.
    pub labeled: bool,
}

impl PlexusNode {
    /// A node named `label` of `weight`, its label drawn when it weighs 0.6 or more.
    pub fn new(label: impl Into<String>, weight: f32) -> PlexusNode {
        let weight = if weight.is_finite() {
            weight.clamp(0.0, 1.0)
        } else {
            0.0
        };
        PlexusNode {
            label: label.into(),
            weight,
            labeled: weight >= 0.6,
        }
    }
}

/// A node's place on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projected {
    pub x: f32,
    pub y: f32,
    /// 0 nearest the eye, 1 farthest.
    pub depth: f32,
}

/// The graph, its seed and its laid-out points.
#[derive(Clone, Debug, PartialEq)]
pub struct Plexus {
    pub nodes: Vec<PlexusNode>,
    pub edges: Vec<(u32, u32)>,
    pub seed: u64,
    /// The cloud's radius (world units; the farthest node sits on it).
    pub radius: f32,
    /// How far a start point strays from the sphere (a share of the radius).
    pub roughness: f32,
    points: Vec<[f32; 3]>,
    lit: Vec<f32>,
}

/// SplitMix64: a small seeded generator, the same numbers for the same seed on every machine.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in -1..1.
    fn signed(&mut self) -> f32 {
        ((self.next() >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scaled(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn length(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

impl Plexus {
    /// `nodes` linked by `edges` (an edge to a missing node or to itself is dropped), laid on the seeded sphere; call
    /// [`Plexus::layout`] to settle it.
    pub fn new(nodes: Vec<PlexusNode>, edges: Vec<(u32, u32)>, seed: u64) -> Plexus {
        let n = nodes.len();
        let edges = edges
            .into_iter()
            .filter(|&(a, b)| a != b && (a as usize) < n && (b as usize) < n)
            .collect();
        let mut p = Plexus {
            nodes,
            edges,
            seed,
            radius: 1.0,
            roughness: 0.08,
            points: Vec::new(),
            lit: vec![0.0; n],
        };
        p.points = p.sphere();
        p
    }

    /// A plexus at given points (a test, a host that keeps its own layout).
    pub fn from_points(
        nodes: Vec<PlexusNode>,
        edges: Vec<(u32, u32)>,
        points: Vec<[f32; 3]>,
    ) -> Plexus {
        let mut p = Plexus::new(nodes, edges, 0);
        p.points = points;
        p
    }

    /// The start: the nodes spread evenly over a sphere of the radius (a Fibonacci spiral), each strayed by the seeded
    /// roughness. One node sits at the center.
    fn sphere(&self) -> Vec<[f32; 3]> {
        let n = self.nodes.len();
        if n == 1 {
            return vec![[0.0; 3]];
        }
        let golden = PI * (3.0 - 5f32.sqrt());
        let mut rng = SplitMix(self.seed);
        let stray = self.roughness * self.radius;
        (0..n)
            .map(|i| {
                let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
                let ring = (1.0 - y * y).max(0.0).sqrt();
                let a = golden * i as f32;
                [
                    (a.cos() * ring) * self.radius + rng.signed() * stray,
                    y * self.radius + rng.signed() * stray,
                    (a.sin() * ring) * self.radius + rng.signed() * stray,
                ]
            })
            .collect()
    }

    /// Settles the cloud: from the seeded sphere, `iters` cooling force steps, then scaled so the farthest node sits on
    /// the radius. The same seed and graph give the same points.
    pub fn layout(&mut self, iters: u16) {
        let n = self.nodes.len();
        let mut points = self.sphere();
        if n < 2 {
            self.points = points;
            return;
        }
        // The ideal spacing: the cloud's box shared out between the nodes.
        let k = 2.0 * self.radius / (n as f32).cbrt();
        let start = 0.1 * self.radius;
        for step in 0..iters {
            let heat = start * (1.0 - step as f32 / iters as f32);
            let mut moves = vec![[0.0f32; 3]; n];
            for i in 0..n {
                for j in (i + 1)..n {
                    let d = sub(points[i], points[j]);
                    let dist = length(d).max(1e-4);
                    let f = scaled(d, k * k / dist / dist);
                    moves[i] = add(moves[i], f);
                    moves[j] = sub(moves[j], f);
                }
            }
            for (a, b) in self.links() {
                let d = sub(points[a], points[b]);
                let dist = length(d).max(1e-4);
                let f = scaled(d, dist / k);
                moves[a] = sub(moves[a], f);
                moves[b] = add(moves[b], f);
            }
            for (p, m) in points.iter_mut().zip(&moves) {
                let len = length(*m);
                if len > 0.0 {
                    *p = add(*p, scaled(*m, len.min(heat) / len));
                }
            }
        }
        // Centered, then scaled so the farthest node sits on the radius.
        let mut mean = [0.0f32; 3];
        for p in &points {
            mean = add(mean, scaled(*p, 1.0 / n as f32));
        }
        let far = points
            .iter()
            .map(|&p| length(sub(p, mean)))
            .fold(0.0, f32::max);
        let scale = if far > 1e-6 { self.radius / far } else { 1.0 };
        for p in &mut points {
            *p = scaled(sub(*p, mean), scale);
        }
        self.points = points;
    }

    /// The nodes' points (world units).
    pub fn points(&self) -> &[[f32; 3]] {
        &self.points
    }

    /// The edges whose two nodes are there (`edges` is the caller's to change).
    fn links(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let n = self.nodes.len();
        self.edges
            .iter()
            .map(|&(a, b)| (a as usize, b as usize))
            .filter(move |&(a, b)| a < n && b < n)
    }

    /// Each node's edge count.
    pub fn degrees(&self) -> Vec<u32> {
        let mut deg = vec![0u32; self.nodes.len()];
        for (a, b) in self.links() {
            deg[a] += 1;
            deg[b] += 1;
        }
        deg
    }

    /// The order a sweep from the hub lights the nodes: breadth first from the most connected node (neighbors by
    /// degree, then index), each part of a disconnected graph after the last, by its own most connected node.
    pub fn activation_order(&self) -> Vec<u32> {
        let n = self.nodes.len();
        let deg = self.degrees();
        let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (a, b) in self.links() {
            next[a].push(b);
            next[b].push(a);
        }
        // Most connected first, then the lower index.
        let rank = |i: &usize| (std::cmp::Reverse(deg[*i]), *i);
        for list in &mut next {
            list.sort_by_key(rank);
            list.dedup();
        }
        let mut by_degree: Vec<usize> = (0..n).collect();
        by_degree.sort_by_key(rank);
        let mut seen = vec![false; n];
        let mut order = Vec::with_capacity(n);
        for root in by_degree {
            if seen[root] {
                continue;
            }
            seen[root] = true;
            let mut queue = VecDeque::from([root]);
            while let Some(i) = queue.pop_front() {
                order.push(i as u32);
                for &j in &next[i] {
                    if !seen[j] {
                        seen[j] = true;
                        queue.push_back(j);
                    }
                }
            }
        }
        order
    }

    /// Lights the nodes of `path` (an index past the nodes is skipped); every other node goes dark.
    pub fn light(&mut self, path: &[u32]) {
        self.lit = vec![0.0; self.nodes.len()];
        for &i in path {
            if let Some(l) = self.lit.get_mut(i as usize) {
                *l = 1.0;
            }
        }
    }

    /// Node `i`'s light (0 dark, 1 lit).
    pub fn lit(&self, i: usize) -> f32 {
        self.lit.get(i).copied().unwrap_or(0.0)
    }

    /// The nodes on a `w` x `h` box with the cloud turned `yaw` radians about its upright axis, in perspective.
    pub fn project(&self, yaw: f32, w: f32, h: f32) -> Vec<Projected> {
        self.projected(yaw, w, h)
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    }

    /// Each node's place and its perspective scale (1 at the center's depth, more near).
    fn projected(&self, yaw: f32, w: f32, h: f32) -> Vec<(Projected, f32)> {
        let r = self.radius.max(1e-6);
        let yaw = if yaw.is_finite() { yaw } else { 0.0 };
        let (sin, cos) = yaw.sin_cos();
        let fill = FILL * w.min(h).max(0.0);
        self.points
            .iter()
            .take(self.nodes.len())
            .map(|p| {
                let x = p[0] * cos + p[2] * sin;
                let z = -p[0] * sin + p[2] * cos;
                let s = CAMERA / (CAMERA - (z / r).clamp(-CAMERA + 0.5, CAMERA - 0.5));
                let at = Projected {
                    x: w / 2.0 + x / r * fill * s,
                    y: h / 2.0 - p[1] / r * fill * s,
                    depth: ((1.0 - z / r) / 2.0).clamp(0.0, 1.0),
                };
                (at, s)
            })
            .collect()
    }
}

/// The plexus's colors: a leaf's, a hub's and words', and the lit path's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlexusColors {
    pub muted: Rgba,
    pub text: Rgba,
    pub primary: Rgba,
}

/// A plexus turned to `yaw`, as a [`Chart`] (`chart::chart` draws it).
#[derive(Clone, Debug, PartialEq)]
pub struct PlexusChart {
    pub plexus: Plexus,
    pub yaw: f32,
    pub colors: PlexusColors,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba {
        r: lerp(a.r, b.r, t),
        g: lerp(a.g, b.g, t),
        b: lerp(a.b, b.b, t),
        a: lerp(a.a, b.a, t),
    }
}

impl Chart for PlexusChart {
    /// Flat in every look: the depth fade is the plexus's own treatment.
    fn shapes(&self, _look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let p = &self.plexus;
        let at = p.projected(self.yaw, w, h);
        if at.is_empty() {
            return Vec::new();
        }
        let unit = w.min(h).max(0.0) / BASE_VIEW;
        let c = self.colors;
        let mut out = Vec::with_capacity(p.edges.len() + at.len() * 2);
        // Edges far to near, under every node.
        let mut edges: Vec<(f32, usize, usize)> = p
            .edges
            .iter()
            .map(|&(a, b)| (a as usize, b as usize))
            .filter(|&(a, b)| a < at.len() && b < at.len())
            .map(|(a, b)| ((at[a].0.depth + at[b].0.depth) / 2.0, a, b))
            .collect();
        edges.sort_by(|x, y| y.0.total_cmp(&x.0));
        for (depth, a, b) in edges {
            let near = 1.0 - depth;
            let lit = p.lit(a) > 0.5 && p.lit(b) > 0.5;
            let (color, width) = if lit {
                (with_alpha(c.primary, 0.55 + 0.4 * near), LIT_WIDTH)
            } else {
                (with_alpha(c.muted, EDGE_ALPHA.0 + EDGE_ALPHA.1 * near), 1.0)
            };
            out.push(Figure::Line {
                points: vec![(at[a].0.x, at[a].0.y), (at[b].0.x, at[b].0.y)],
                width,
                color,
                dashed: false,
            });
        }
        // Nodes far to near, then the labels over them.
        let mut order: Vec<usize> = (0..at.len()).collect();
        order.sort_by(|&x, &y| at[y].0.depth.total_cmp(&at[x].0.depth));
        let mut labels = Vec::new();
        let captions = p
            .nodes
            .iter()
            .any(|node| node.labeled && !node.label.is_empty());
        let mut occupied = Vec::new();
        for i in order {
            let (pt, s) = at[i];
            let node = &p.nodes[i];
            let near = 1.0 - pt.depth;
            let lit = p.lit(i);
            let base = mix(mix(c.muted, c.text, node.weight), c.primary, lit);
            let r = lerp(NODE_R.0, NODE_R.1, node.weight.powf(1.7)) * s * unit + lit * unit;
            if captions {
                occupied.push((pt.x - r, pt.y - r, pt.x + r, pt.y + r));
            }
            out.push(Figure::Dot {
                x: pt.x,
                y: pt.y,
                r,
                color: with_alpha(base, 0.45 + 0.55 * near),
            });
            if node.labeled && !node.label.is_empty() {
                labels.push((node, pt, r, near));
            }
        }
        // In perspective even well-separated hubs can share a screen position.
        // Reserve ink for the larger hubs first. Keep the caption attached to its
        // node rather than stacking several names on an unrelated empty patch.
        use vulpine_gpui_components::look::{ASCII_ADVANCE, ASCII_LINE};
        labels.sort_by(|a, b| b.0.weight.total_cmp(&a.0.weight));
        let size = LABEL_SIZE * unit;
        let line = size * ASCII_LINE;
        for (node, pt, r, near) in labels {
            let width = size * ASCII_ADVANCE * node.label.chars().count() as f32;
            let gap = r + 2.0 * unit;
            let left = pt.x - width / 2.0;
            let top = pt.y - line / 2.0;
            let choices = [
                (pt.x + gap, top),
                (pt.x - gap - width, top),
                (left, pt.y - gap - line),
                (left, pt.y + gap),
                (pt.x + gap, pt.y - gap - line),
                (pt.x + gap, pt.y + gap),
                (pt.x - gap - width, pt.y - gap - line),
                (pt.x - gap - width, pt.y + gap),
            ];
            // When a foreground hub occludes its neighbor, slide along the
            // perimeter before dropping a caption. Keep the nearest clear slot.
            let offsets = [0.5, -0.5, 1., -1., 1.5, -1.5].into_iter().flat_map(|dy| {
                [
                    (pt.x + gap, top + dy * line),
                    (pt.x - gap - width, top + dy * line),
                ]
            });
            let Some((x, y)) = choices.into_iter().chain(offsets).find(|&(x, y)| {
                x >= 0.
                    && y >= 0.
                    && x + width <= w
                    && y + line <= h
                    && occupied.iter().all(|&(l, t, right, bottom)| {
                        right <= x || l >= x + width || bottom <= y || t >= y + line
                    })
            }) else {
                continue;
            };
            occupied.push((x, y, x + width, y + line));
            out.push(Figure::Text {
                x,
                y,
                text: node.label.clone(),
                size,
                color: with_alpha(c.text, 0.35 + 0.65 * near),
            });
        }
        out
    }
}

#[cfg(test)]
#[path = "plexus_tests.rs"]
mod tests;
