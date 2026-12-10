//! The sketch look: rough.js's hand-drawn geometry ([`crate::rough`]) painted with GPUI's paths: a card's frame, a dot
//! and hand-drawn plot bars with hachure (or cross-hatch, zigzag, dots, solid) fills, the jittered double strokes
//! rough.js draws. Library-shaped: GPUI's own types, nothing of vulpine's.
//!
//! - **The geometry** ([`card`], [`bars`]) is a pure function of the size, the values and the [`Rough`] settings (its
//!   seed included): the same card draws the same lines every frame, so a held seed draws 0 frames at rest and a host
//!   that re-seeds (a napkin look that wobbles while thinking) asks one frame per new seed.
//! - **The painter** ([`paint`]) strokes an outline set at the ink's width, strokes a sketched fill's lines at the hatch
//!   width in the fill colour, and fills a solid fill's outline; [`element`] is a canvas that does all of it inside its
//!   bounds.

use gpui::{
    canvas, point, px, Bounds, IntoElement, PathBuilder, Pixels, Point, Rgba, Styled, Window,
};

use crate::rough::{self, v2, DrawOp, OpSet, Rect, Rough, SetKind, V2};

/// The colours and widths a sketch is painted in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    /// The outlines' colour and width (points).
    pub stroke: Rgba,
    pub width: f32,
    /// The fills' colour, and a sketched fill's line width (points).
    pub fill: Rgba,
    pub hatch: f32,
}

/// One part of a card, so a painter can colour it (the frame and the axis in the stroke, the bars and the dot filled).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Frame,
    Axis,
    Bar,
    Dot,
}

/// A card's sketched parts, each its op sets, in paint order.
pub type Sketch = Vec<(Part, Vec<OpSet>)>;

/// Hand-drawn plot bars in a `w` x `h` box (points, from its top-left): one bar a value (0..1 of the box's height),
/// a twelfth of the width apart, filled in `rough`'s fill, then the axis under them. Each bar wobbles by its own seed
/// (the card's seed plus its index), as rough.js would draw a chart's bars one call each.
pub fn bars(w: f64, h: f64, values: &[f32], rough: &Rough) -> Sketch {
    let n = values.len().max(1) as f64;
    let gap = w / (n * 4.0 + 1.0);
    let bar = gap * 3.0;
    let mut out: Sketch = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let tall = f64::from(v.clamp(0.0, 1.0)) * h;
            let x = gap + i as f64 * (bar + gap);
            let r = Rough {
                seed: rough.seed.wrapping_add(i as i32 + 1),
                ..*rough
            };
            (
                Part::Bar,
                rough::rect(Rect::new(x, h - tall, bar, tall), &r),
            )
        })
        .collect();
    let line = Rough {
        fill: None,
        ..*rough
    };
    out.push((Part::Axis, rough::line(v2(0.0, h), v2(w, h), &line)));
    out
}

/// A sketched card `w` x `h` points: its frame, a filled dot top right and plot bars of `values` along the bottom.
pub fn card(w: f64, h: f64, values: &[f32], rough: &Rough) -> Sketch {
    let pad = (w.min(h) * 0.08).max(8.0);
    let outline = Rough {
        fill: None,
        ..*rough
    };
    let mut out: Sketch = vec![(
        Part::Frame,
        rough::rect(Rect::new(1.0, 1.0, w - 2.0, h - 2.0), &outline),
    )];
    let dot = h * 0.18;
    out.push((
        Part::Dot,
        rough::ellipse(
            v2(w - pad - dot / 2.0, pad + dot / 2.0),
            dot,
            dot,
            &Rough {
                seed: rough.seed.wrapping_add(97),
                ..*rough
            },
        ),
    ));
    let (bw, bh) = (w - 2.0 * pad, h * 0.5);
    let top = h - pad - bh;
    for (part, sets) in bars(bw, bh, values, rough) {
        out.push((
            part,
            sets.into_iter().map(|s| shift(s, v2(pad, top))).collect(),
        ));
    }
    out
}

/// An op set moved by `by`.
pub fn shift(set: OpSet, by: V2) -> OpSet {
    let m = |p: V2| p + by;
    OpSet {
        kind: set.kind,
        ops: set
            .ops
            .into_iter()
            .map(|op| match op {
                DrawOp::Move(p) => DrawOp::Move(m(p)),
                DrawOp::Line(p) => DrawOp::Line(m(p)),
                DrawOp::Bez(a, b, p) => DrawOp::Bez(m(a), m(b), m(p)),
            })
            .collect(),
    }
}

fn at(origin: Point<Pixels>, p: V2) -> Point<Pixels> {
    point(origin.x + px(p.x as f32), origin.y + px(p.y as f32))
}

/// Paints `sets` with their top-left at `origin`: outlines stroked in the ink, a sketched fill's lines stroked thin in
/// the fill colour, a solid fill's outline filled.
pub fn paint(sets: &[OpSet], origin: Point<Pixels>, ink: &Pen, window: &mut Window) {
    for set in sets {
        let (mut builder, color) = match set.kind {
            SetKind::Path => (PathBuilder::stroke(px(ink.width)), ink.stroke),
            SetKind::FillSketch => (PathBuilder::stroke(px(ink.hatch)), ink.fill),
            SetKind::FillPath => (PathBuilder::fill(), ink.fill),
        };
        // A solid fill's outline is drawn twice (rough.js's double stroke); filled under an even-odd rule the two rings
        // would cancel, so the fill takes the first ring alone.
        let ops = match set.kind {
            SetKind::FillPath => {
                let end = set
                    .ops
                    .iter()
                    .skip(1)
                    .position(|op| matches!(op, DrawOp::Move(_)))
                    .map_or(set.ops.len(), |i| i + 1);
                &set.ops[..end]
            }
            _ => &set.ops[..],
        };
        for op in ops {
            match *op {
                DrawOp::Move(p) => builder.move_to(at(origin, p)),
                DrawOp::Line(p) => builder.line_to(at(origin, p)),
                DrawOp::Bez(a, b, p) => {
                    builder.cubic_bezier_to(at(origin, p), at(origin, a), at(origin, b))
                }
            }
        }
        if set.kind == SetKind::FillPath {
            builder.close();
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }
}

/// Paints a whole sketch: the frame and the axis in the stroke, the bars and the dot in their fills.
pub fn paint_sketch(sketch: &Sketch, origin: Point<Pixels>, ink: &Pen, window: &mut Window) {
    for (part, sets) in sketch {
        let ink = match part {
            Part::Frame | Part::Axis => Pen {
                fill: ink.stroke,
                ..*ink
            },
            Part::Bar | Part::Dot => *ink,
        };
        paint(sets, origin, &ink, window);
    }
}

/// A sketched card as an element `w` x `h` points: the geometry is made once here, painted each frame GPUI draws.
pub fn element(w: f32, h: f32, values: &[f32], rough: Rough, ink: Pen) -> impl IntoElement {
    let sketch = card(f64::from(w), f64::from(h), values, &rough);
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            paint_sketch(&sketch, bounds.origin, &ink, window);
        },
    )
    .w(px(w))
    .h(px(h))
}

#[cfg(test)]
#[path = "sketch_tests.rs"]
mod tests;
