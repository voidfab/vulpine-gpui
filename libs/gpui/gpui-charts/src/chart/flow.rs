//! A live flow graph: a source on the left, a sink on the right, and one node a lane between them; glowing motes travel
//! source to lane to sink, faster on a faster lane; a new lane grows out of the one above it, a finished lane fades,
//! and every move eases at the same pace at any frame rate. After shard's connection graph (MIT OR Apache-2.0,
//! Copyright (c) 2026 The Shard Authors; src/ui.rs `GraphAnim` and its `settled`, `paint_graph` and `glow_dot`;
//! LICENSE-shard), re-derived for a chart: lanes are keyed numbers, the speeds are the caller's, the drawing is the
//! kit's shapes.
//!
//! - [`FlowGraph::step`]: moves the nodes one draw toward the caller's [`FlowTarget`]s (at most [`MOST_NODES`]; the
//!   rest fold into one still "+N" node, a plain one in a box too low for words), easing with a 140 ms time constant
//!   and snapping after a rare frame;
//! - [`FlowGraph::settled`]: every lane idle and every node where it is going. While any lane is active the motes
//!   travel (a frame a draw, the point of a live graph); once it settles nothing is asked, so an idle graph draws 0
//!   frames;
//! - [`FlowChart`]: one frame as a [`Chart`]: an idle graph is one faint dashed line source to sink.
//!
//! Library-shaped: keys and speeds in, shapes out; no vulpine type. Under Reduce Motion the caller steps with
//! `reduce`: every node lands at once and no mote is drawn.

use gpui::Rgba;

use super::live::bezier_at;
use super::settle::{ease_share, Underway};
use super::{fx, Chart};
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// Most nodes drawn; more lanes fold the slowest into one "+N" node (shard's MAX_NODES).
pub const MOST_NODES: usize = 6;
/// The ease's time constant and the step past which it snaps, s (shard: 0.14, 0.1).
pub const TAU_S: f32 = 0.14;
pub const SNAP_S: f32 = 0.1;
/// An idle lane's alpha (shard: 0.42).
pub const IDLE_ALPHA: f32 = 0.42;
/// Motes on an edge, and how fast they travel: edge lengths a second, from slowest to fastest lane.
pub const MOTES: usize = 3;
pub const RATE: (f32, f32) = (0.25, 1.35);

/// What the caller wants on screen: a lane by key, whether it is busy, and its throughput (any unit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowTarget {
    pub key: u32,
    pub active: bool,
    pub speed: f32,
}

/// A lane's node as drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowNode {
    pub key: u32,
    /// Its height in the graph, a share of the box (0 top .. 1 bottom).
    pub y: f32,
    pub alpha: f32,
    pub speed: f32,
    pub active: bool,
    /// Where its motes are, in edge lengths (0..2 spans both curves).
    pub phase: f32,
    target_y: f32,
    target_alpha: f32,
    target_speed: f32,
}

/// The graph's nodes and how many lanes are folded away.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlowGraph {
    pub nodes: Vec<FlowNode>,
    pub hidden: usize,
    max_speed: f32,
}

impl FlowGraph {
    pub fn new() -> FlowGraph {
        FlowGraph::default()
    }

    /// One draw's move toward `targets` after `dt_s`; `reduce` (Reduce Motion) lands it at once. Whether it still
    /// moves (a lane is active, or a node is not where it is going).
    pub fn step(&mut self, targets: &[FlowTarget], dt_s: f32, reduce: bool) -> Underway<()> {
        let mut want: Vec<FlowTarget> = targets.to_vec();
        let all = want.len();
        if all > MOST_NODES {
            want.sort_by(|a, b| b.active.cmp(&a.active).then(b.speed.total_cmp(&a.speed)));
            want.truncate(MOST_NODES - 1);
        }
        want.sort_by_key(|t| t.key);
        self.hidden = all - want.len();
        let n = want.len() + usize::from(self.hidden > 0);
        let k = if reduce || self.nodes.is_empty() {
            1.0
        } else {
            ease_share(dt_s, TAU_S, SNAP_S)
        };
        self.max_speed = want.iter().map(|t| t.speed).fold(1.0, f32::max);
        for node in &mut self.nodes {
            node.target_alpha = 0.0;
            node.target_speed = 0.0;
            node.active = false;
        }
        for (i, t) in want.iter().enumerate() {
            let y = slot(i, n);
            let alpha = if t.active { 1.0 } else { IDLE_ALPHA };
            if let Some(node) = self.nodes.iter_mut().find(|n| n.key == t.key) {
                node.target_y = y;
                node.target_alpha = alpha;
                node.target_speed = t.speed;
                node.active = t.active;
            } else {
                // A new lane grows out of the one above it (the nearest smaller key).
                let from = self
                    .nodes
                    .iter()
                    .filter(|n| n.key < t.key)
                    .max_by_key(|n| n.key)
                    .map_or(y, |n| n.y);
                let snap = k >= 1.0;
                self.nodes.push(FlowNode {
                    key: t.key,
                    y: if snap { y } else { from },
                    alpha: if snap { alpha } else { 0.0 },
                    speed: if snap { t.speed } else { 0.0 },
                    active: t.active,
                    phase: (t.key as f32 * 0.618).fract() * 2.0,
                    target_y: y,
                    target_alpha: alpha,
                    target_speed: t.speed,
                });
            }
        }
        let max_speed = self.max_speed;
        for node in &mut self.nodes {
            node.y += (node.target_y - node.y) * k;
            node.alpha += (node.target_alpha - node.alpha) * k;
            node.speed += (node.target_speed - node.speed) * k;
            if node.active && !reduce {
                let rate = RATE.0 + (RATE.1 - RATE.0) * (node.speed / max_speed).clamp(0.0, 1.0);
                node.phase = (node.phase + dt_s.max(0.0) * rate) % 2.0;
            }
        }
        self.nodes
            .retain(|n| n.target_alpha > 0.0 || (n.alpha > 0.02 && k < 1.0));
        self.nodes.sort_by(|a, b| a.target_y.total_cmp(&b.target_y));
        Underway {
            now: (),
            moving: !self.settled(),
        }
    }

    /// Every lane idle and every node where it is going (shard's `settled`).
    pub fn settled(&self) -> bool {
        self.nodes.iter().all(|n| {
            !n.active && (n.y - n.target_y).abs() < 0.002 && (n.alpha - n.target_alpha).abs() < 0.01
        })
    }

    /// One frame as a chart in `ink`; `motes` false draws no motes (Reduce Motion).
    pub fn chart(&self, ink: FlowInk, motes: bool) -> FlowChart {
        FlowChart {
            nodes: self.nodes.clone(),
            hidden: self.hidden,
            max_speed: self.max_speed.max(1.0),
            ink,
            motes,
        }
    }

    /// The graph in words: "3 lanes, 2 busy" or "idle".
    pub fn says(&self) -> String {
        let shown: Vec<&FlowNode> = self.nodes.iter().filter(|n| n.target_alpha > 0.0).collect();
        if shown.is_empty() {
            return "idle".into();
        }
        let busy = shown.iter().filter(|n| n.active).count();
        let more = if self.hidden > 0 {
            format!(", {} more", self.hidden)
        } else {
            String::new()
        };
        format!("{} lanes, {busy} busy{more}", shown.len())
    }
}

/// Where node `i` of `n` stands, a share of the box's height.
fn slot(i: usize, n: usize) -> f32 {
    let spacing = if n > 1 {
        (0.8 / (n - 1) as f32).min(0.2)
    } else {
        0.0
    };
    0.5 + (i as f32 - (n as f32 - 1.0) / 2.0) * spacing
}

/// The graph's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowInk {
    /// The source and sink blocks.
    pub ends: Rgba,
    /// A lane's node and edge.
    pub lane: Rgba,
    /// The fastest lane, its motes too.
    pub fastest: Rgba,
    /// An idle line and the "+N" node.
    pub faint: Rgba,
}

/// One frame of a flow graph.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowChart {
    pub nodes: Vec<FlowNode>,
    pub hidden: usize,
    pub max_speed: f32,
    pub ink: FlowInk,
    pub motes: bool,
}

/// The ends' and nodes' widths as shares of the box.
const END_W: f32 = 0.08;
const NODE_W: f32 = 0.1;
/// The "+N" node's words, px, and a mono character's width as a share of that.
const FOLD_SIZE: f32 = 10.0;
const MONO: f32 = 0.6;

impl FlowChart {
    fn flat(&self, w: f32, h: f32) -> Vec<Figure> {
        let mut out = Vec::new();
        let mid = h / 2.0;
        let (end_w, node_w) = (w * END_W, w * NODE_W);
        let end_h = (h * 0.5).min(64.0);
        let source = (end_w, mid);
        let sink = (w - end_w, mid);
        let cx = w / 2.0;
        for (x, _) in [(0.0, source), (w - end_w, sink)] {
            out.push(Figure::Rect {
                x,
                y: mid - end_h / 2.0,
                w: end_w,
                h: end_h,
                color: self.ink.ends,
                radius: 3.0,
            });
        }
        if self.nodes.iter().all(|n| n.alpha < 0.02) {
            out.push(Figure::Line {
                points: vec![source, sink],
                width: 1.0,
                color: with_alpha(self.ink.faint, 0.5),
                dashed: true,
            });
            return out;
        }
        let fastest = self
            .nodes
            .iter()
            .filter(|n| n.active)
            .max_by(|a, b| a.speed.total_cmp(&b.speed))
            .map(|n| n.speed);
        let curve = |a: (f32, f32), z: (f32, f32)| {
            let dx = (z.0 - a.0) * 0.5;
            [a, (a.0 + dx, a.1), (z.0 - dx, z.1), z]
        };
        if self.hidden > 0 {
            // The lanes folded away: one still node in the last slot, in words where the slots leave room.
            let y = (slot(MOST_NODES - 1, MOST_NODES) * h).clamp(4.0, (h - 4.0).max(4.0));
            let text = format!("+{}", self.hidden);
            let said = h * (slot(1, MOST_NODES) - slot(0, MOST_NODES)) >= FOLD_SIZE + 4.0;
            let words_w = text.len() as f32 * FOLD_SIZE * MONO;
            let half = if said {
                node_w.max(words_w + 4.0)
            } else {
                node_w
            } / 2.0;
            for c in [curve(source, (cx - half, y)), curve((cx + half, y), sink)] {
                out.push(Figure::Line {
                    points: (0..=16).map(|k| bezier_at(&c, k as f32 / 16.0)).collect(),
                    width: 1.0,
                    color: with_alpha(self.ink.faint, 0.35 * IDLE_ALPHA),
                    dashed: true,
                });
            }
            out.push(if said {
                Figure::Text {
                    x: cx - words_w / 2.0,
                    y: (y - FOLD_SIZE / 2.0).min(h - FOLD_SIZE),
                    text,
                    size: FOLD_SIZE,
                    color: self.ink.faint,
                }
            } else {
                Figure::Rect {
                    x: cx - node_w / 2.0,
                    y: y - 4.0,
                    w: node_w,
                    h: 8.0,
                    color: with_alpha(self.ink.faint, IDLE_ALPHA),
                    radius: 4.0,
                }
            });
        }
        for node in &self.nodes {
            let y = (node.y * h).clamp(4.0, h - 4.0);
            let norm = (node.speed / self.max_speed).clamp(0.0, 1.0);
            let left = curve(source, (cx - node_w / 2.0, y));
            let right = curve((cx + node_w / 2.0, y), sink);
            let is_fast = node.active && Some(node.speed) == fastest;
            let (width, color, dashed) = if !node.active {
                (1.0, with_alpha(self.ink.faint, 0.35 * node.alpha), true)
            } else if is_fast {
                (
                    1.2 + 2.3 * norm,
                    with_alpha(self.ink.fastest, 0.9 * node.alpha),
                    false,
                )
            } else {
                (
                    1.0 + 2.0 * norm,
                    with_alpha(self.ink.lane, (0.22 + 0.45 * norm) * node.alpha),
                    false,
                )
            };
            for c in [left, right] {
                let points: Vec<(f32, f32)> =
                    (0..=16).map(|k| bezier_at(&c, k as f32 / 16.0)).collect();
                out.push(Figure::Line {
                    points,
                    width,
                    color,
                    dashed,
                });
            }
            out.push(Figure::Rect {
                x: cx - node_w / 2.0,
                y: y - 4.0,
                w: node_w,
                h: 8.0,
                color: with_alpha(
                    if is_fast {
                        self.ink.fastest
                    } else {
                        self.ink.lane
                    },
                    node.alpha,
                ),
                radius: 4.0,
            });
            if self.motes && node.active && node.alpha > 0.3 {
                let ink = if is_fast {
                    self.ink.fastest
                } else {
                    self.ink.lane
                };
                for m in 0..MOTES {
                    let t = (node.phase + m as f32 * 2.0 / MOTES as f32) % 2.0;
                    let (c, u) = if t < 1.0 { (left, t) } else { (right, t - 1.0) };
                    let (x, y) = bezier_at(&c, u);
                    let r = 1.6 + norm;
                    out.push(Figure::Dot {
                        x,
                        y,
                        r: r * 2.6,
                        color: with_alpha(ink, (if is_fast { 0.28 } else { 0.14 }) * node.alpha),
                    });
                    out.push(Figure::Dot {
                        x,
                        y,
                        r,
                        color: with_alpha(ink, node.alpha),
                    });
                }
            }
        }
        out
    }
}

impl Chart for FlowChart {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        fx::relook(self.flat(w, h), look, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn busy(keys: &[u32]) -> Vec<FlowTarget> {
        keys.iter()
            .map(|k| FlowTarget {
                key: *k,
                active: true,
                speed: 10.0 * *k as f32,
            })
            .collect()
    }

    fn ink() -> FlowInk {
        FlowInk {
            ends: rgb(0x2a3039),
            lane: rgb(0xe8eaee),
            fastest: rgb(0xff7a3d),
            faint: rgb(0x888c96),
        }
    }

    #[test]
    fn equal_activity_never_picks_an_arbitrary_winner() {
        let mut graph = FlowGraph::new();
        for speed in [0., 5.] {
            let mut targets = busy(&[1, 2, 3]);
            for t in &mut targets {
                t.speed = speed;
            }
            graph.step(&targets, 0., true);
            let paths: Vec<_> = graph
                .chart(ink(), false)
                .flat(164., 16.)
                .into_iter()
                .filter_map(|f| {
                    if let Figure::Line { width, color, .. } = f {
                        Some((width, color))
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(paths.len(), 6);
            assert!(paths.iter().all(|p| p == &paths[0]));
        }
    }

    #[test]
    fn an_idle_graph_is_settled_and_asks_nothing() {
        let mut g = FlowGraph::new();
        for _ in 0..3 {
            assert!(!g.step(&[], 0.016, false).moving, "idle: 0 frames");
        }
        assert!(g.settled());
        assert_eq!(g.says(), "idle");
    }

    #[test]
    fn active_lanes_keep_moving_then_finish_fade_and_settle() {
        let mut g = FlowGraph::new();
        assert!(
            g.step(&busy(&[1, 2]), 0.016, false).moving,
            "busy lanes travel"
        );
        let before = g.nodes[0].phase;
        g.step(&busy(&[1, 2]), 0.016, false);
        assert_ne!(g.nodes[0].phase, before, "the motes moved");
        // A third lane splits out of lane 2 and grows in.
        g.step(&busy(&[1, 2, 3]), 0.016, false);
        let new = g.nodes.iter().find(|n| n.key == 3).unwrap();
        assert!(new.alpha < 0.5, "it grows in, not pops: {}", new.alpha);
        assert_eq!(g.says(), "3 lanes, 3 busy");
        // Everything finishes: the nodes fade and the graph settles.
        let mut frames = 0;
        while g.step(&[], 0.016, false).moving {
            frames += 1;
            assert!(frames < 400, "never settles");
        }
        assert!(frames > 3, "a fade, not a cut: {frames}");
        assert!(g.nodes.is_empty(), "faded away");
        assert!(!g.step(&[], 0.016, false).moving);
    }

    #[test]
    fn a_faster_lane_travels_faster() {
        let mut g = FlowGraph::new();
        let targets = busy(&[1, 4]);
        g.step(&targets, 0.016, false);
        let p0: Vec<f32> = g.nodes.iter().map(|n| n.phase).collect();
        g.step(&targets, 0.05, false);
        let d: Vec<f32> = g
            .nodes
            .iter()
            .zip(&p0)
            .map(|(n, p)| (n.phase - p).rem_euclid(2.0))
            .collect();
        assert!(d[1] > d[0], "{d:?}");
    }

    #[test]
    fn too_many_lanes_fold_into_one_more_node() {
        let mut g = FlowGraph::new();
        g.step(&busy(&[1, 2, 3, 4, 5, 6, 7, 8]), 0.016, true);
        assert_eq!(g.nodes.len(), MOST_NODES - 1);
        assert_eq!(g.hidden, 3);
        assert!(g.says().ends_with("3 more"), "{}", g.says());
    }

    #[test]
    fn reduce_motion_lands_at_once_and_draws_no_motes() {
        let mut g = FlowGraph::new();
        g.step(&busy(&[1]), 0.016, true);
        g.step(&busy(&[1, 2]), 0.016, true);
        assert!(g.nodes.iter().all(|n| (n.alpha - 1.0).abs() < 1e-6));
        let flat = g.chart(ink(), false).shapes(PaintMode::Flat, 300.0, 120.0);
        assert!(
            !flat.iter().any(|s| matches!(s, Figure::Dot { .. })),
            "no motes"
        );
        g.step(&[], 0.016, true);
        assert!(g.settled() && g.nodes.is_empty());
    }

    #[test]
    fn the_chart_draws_in_its_box_and_idle_is_one_dashed_line() {
        let idle = FlowGraph::new()
            .chart(ink(), true)
            .shapes(PaintMode::Flat, 300.0, 120.0);
        assert_eq!(
            idle.iter()
                .filter(|s| matches!(s, Figure::Line { dashed: true, .. }))
                .count(),
            1
        );
        let mut g = FlowGraph::new();
        g.step(&busy(&[1, 2, 3]), 0.016, true);
        let chart = g.chart(ink(), true);
        for look in PaintMode::ALL {
            assert!(!chart.shapes(look, 300.0, 120.0).is_empty(), "{look:?}");
        }
        for s in chart.shapes(PaintMode::Flat, 300.0, 120.0) {
            if let Figure::Line { points, .. } = s {
                for (x, y) in points {
                    assert!((0.0..=300.01).contains(&x) && (0.0..=120.01).contains(&y));
                }
            }
        }
    }

    /// The lanes past the most drawn are one quiet node in the slot kept for them, saying how many.
    #[test]
    fn the_folded_lanes_are_drawn_as_one_node() {
        let mut g = FlowGraph::new();
        g.step(&busy(&[1, 2, 3, 4, 5, 6]), 0.016, true);
        let words = |g: &FlowGraph, w: f32, h: f32| -> Vec<(f32, String)> {
            g.chart(ink(), true)
                .shapes(PaintMode::Flat, w, h)
                .into_iter()
                .filter_map(|s| match s {
                    Figure::Text { y, text, .. } => Some((y, text)),
                    _ => None,
                })
                .collect()
        };
        assert!(words(&g, 300.0, 120.0).is_empty(), "nothing folded");
        g.step(&busy(&[1, 2, 3, 4, 5, 6, 7, 8]), 0.016, true);
        let said = words(&g, 300.0, 120.0);
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].1, "+3");
        let lowest = g.nodes.iter().map(|n| n.y * 120.0).fold(0.0, f32::max);
        assert!(
            said[0].0 > lowest,
            "under the lanes: {said:?} against {lowest}"
        );
        // A strip too low for words keeps the node and drops them.
        assert!(words(&g, 164.0, 16.0).is_empty());
        let nodes = |g: &FlowGraph| {
            g.chart(ink(), false)
                .flat(164.0, 16.0)
                .iter()
                .filter(|s| matches!(s, Figure::Rect { .. }))
                .count()
        };
        assert_eq!(nodes(&g), 2 + MOST_NODES);
        for look in PaintMode::ALL {
            let shapes = g.chart(ink(), true).shapes(look, 300.0, 120.0);
            fx::inside(&shapes, 300.0, 120.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
        }
    }
}
