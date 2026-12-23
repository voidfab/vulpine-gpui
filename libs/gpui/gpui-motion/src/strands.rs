//! Skein: a bundle of fine light strands streaming from one box to another. Each strand leaves the source box by the
//! edge that faces the target, arcs across with the rest of the bundle, twists once with it mid-flight and converges
//! on the target box's middle, a bright head trailing a fading tail. The heads set off over a short spell, so they
//! arrive in a ripple a host can pulse the target on.
//!
//! - [`Skein::new`]: a source box, a target box, a seed and a [`SkeinShape`] to the strands, worked out once; the same
//!   seed gives the same strands.
//! - [`Skein::frame`]: the strands at a moment as polylines ([`StrandFrame`]: vertices with alphas, a span per
//!   strand, the head last and brightest), a pure function of time, never more than [`MAX_STRANDS`] strands of
//!   [`MAX_SEGMENTS`] segments.
//! - [`Skein::arrived`], [`Skein::first_arrival`], [`Skein::last_arrival`]: the ripple at the target.
//! - [`Skein::needs_frame`] and [`Skein::settles_at`]: frames only while a tail is in view, 0 frames after the
//!   last one fades.
//!
//! Plain numbers, no toolkit and no colors: a host strokes each strand in its own ink. Summed with "over" blending
//! in one ink, `n` strands of alpha `a` cover `1 - (1 - a)^n`, the hue kept (a dense bundle saturates to its own
//! color, never to white). Our own design, first drawn on a page of live cards.

use std::f32::consts::{PI, TAU};

use crate::easing::smoothstep;
pub use crate::flight::Rect;
use crate::shatter::hash01;

/// The most strands one bundle draws, whatever its shape asks.
pub const MAX_STRANDS: usize = 256;
/// The most segments one strand's tail is cut into.
pub const MAX_SEGMENTS: usize = 24;

/// A bundle's shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkeinShape {
    /// How many strands (cut at [`MAX_STRANDS`]).
    pub strands: usize,
    /// How many segments a strand's tail is cut into (1 to [`MAX_SEGMENTS`]).
    pub segments: usize,
    /// How long a head takes from the source to the target, on average, seconds.
    pub travel: f32,
    /// The spell over which the strands set off, seconds: the arrival ripple's length.
    pub stagger: f32,
    /// A tail's length, as a share of its strand (0 to 1).
    pub tail: f32,
    /// How far a strand strays from the bundle's spine mid-flight, at most, in the host's units.
    pub spread: f32,
    /// How far the bundle twists in flight, in turns: half a turn reads as one twist (the strands on one side of the
    /// spine cross to the other once).
    pub turns: f32,
    /// How far the bundle bows off the straight line between the boxes, as a share of that line (signed).
    pub bow: f32,
}

impl SkeinShape {
    /// The magic page's threads: 160 strands of 20 segments, under a second across, a third of a second of ripple.
    pub const THREADS: SkeinShape = SkeinShape {
        strands: 160,
        segments: 20,
        travel: 0.82,
        stagger: 0.34,
        tail: 0.38,
        spread: 26.0,
        turns: 0.5,
        bow: 0.16,
    };

    /// The shape within the caps.
    pub fn capped(self) -> SkeinShape {
        SkeinShape {
            strands: self.strands.min(MAX_STRANDS),
            segments: self.segments.clamp(1, MAX_SEGMENTS),
            travel: self.travel.max(1e-3),
            stagger: self.stagger.max(0.0),
            tail: self.tail.clamp(1e-3, 1.0),
            ..self
        }
    }
}

/// One vertex of a strand: where, and how strongly a host strokes it (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub alpha: f32,
}

/// One strand in a frame: its vertices `first..first + len` in [`StrandFrame::vertices`] (tail first, head last),
/// which strand it is, where its head is along it (0 to 1) and whether the head has reached the target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strand {
    pub strand: usize,
    pub first: usize,
    pub len: usize,
    pub head_u: f32,
    pub arrived: bool,
}

/// The strands in view at one moment. Reused frame to frame, so a host allocates nothing once it has grown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrandFrame {
    pub vertices: Vec<Vertex>,
    pub spans: Vec<Strand>,
}

impl StrandFrame {
    /// A span's vertices, tail first.
    pub fn strand(&self, span: &Strand) -> &[Vertex] {
        &self.vertices[span.first..span.first + span.len]
    }

    /// How many line segments the frame strokes.
    pub fn segments(&self) -> usize {
        self.spans.iter().map(|s| s.len.saturating_sub(1)).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.spans.clear();
    }
}

/// One strand, worked out once: its cubic from the source's edge to the target's middle, when it sets off, how long it
/// takes, and its place in the bundle (an angle round the spine and a share of the spread).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lane {
    p: [[f32; 2]; 4],
    /// The unit normal to the straight line between the boxes: the side a strand strays to.
    side: [f32; 2],
    delay: f32,
    travel: f32,
    phase: f32,
    radius: f32,
}

/// A bundle of strands from a source box to a target box.
#[derive(Clone, Debug, PartialEq)]
pub struct Skein {
    shape: SkeinShape,
    lanes: Vec<Lane>,
}

impl Skein {
    pub fn new(source: Rect, target: Rect, seed: u32, shape: SkeinShape) -> Skein {
        let shape = shape.capped();
        let (s, t) = (corners(&source), corners(&target));
        let (cs, ct) = (middle(s), middle(t));
        let d = [ct[0] - cs[0], ct[1] - cs[1]];
        let len = d[0].hypot(d[1]).max(1.0);
        let side = [-d[1] / len, d[0] / len];
        // the edge that faces the target: the way the boxes are further apart for their size
        let across = d[0].abs() / (s[2] + t[2]).max(1e-3) >= d[1].abs() / (s[3] + t[3]).max(1e-3);
        let out = if across {
            [sign(d[0]), 0.0]
        } else {
            [0.0, sign(d[1])]
        };
        let reach = len * 0.42;
        let bow = shape.bow * len;
        let lanes = (0..shape.strands)
            .map(|i| {
                let h = |k: u32| {
                    hash01(
                        seed ^ 0x7e1d_5eed,
                        (i as u32).wrapping_mul(8).wrapping_add(k),
                    )
                };
                // just inside the facing edge, spread along its middle
                let along = 0.12 + 0.76 * h(0);
                let p0 = if across {
                    let inset = (s[2] * 0.25).min(0.5);
                    let x = if d[0] >= 0.0 {
                        s[0] + s[2] - inset
                    } else {
                        s[0] + inset
                    };
                    [x, s[1] + s[3] * along]
                } else {
                    let inset = (s[3] * 0.25).min(0.5);
                    let y = if d[1] >= 0.0 {
                        s[1] + s[3] - inset
                    } else {
                        s[1] + inset
                    };
                    [s[0] + s[2] * along, y]
                };
                // the ends gather round the target's middle
                let p3 = [
                    ct[0] + (h(1) - 0.5) * t[2] * 0.5,
                    ct[1] + (h(2) - 0.5) * t[3] * 0.5,
                ];
                let p1 = [
                    p0[0] + out[0] * reach + side[0] * bow,
                    p0[1] + out[1] * reach + side[1] * bow,
                ];
                let p2 = [
                    p3[0] - out[0] * reach + side[0] * bow * 0.5,
                    p3[1] - out[1] * reach + side[1] * bow * 0.5,
                ];
                Lane {
                    p: [p0, p1, p2, p3],
                    side,
                    delay: shape.stagger * h(3),
                    travel: shape.travel * (0.86 + 0.28 * h(4)),
                    phase: TAU * h(5),
                    // even over the bundle's cross-section
                    radius: h(6).sqrt(),
                }
            })
            .collect();
        Skein { shape, lanes }
    }

    /// How many strands the bundle has.
    pub fn len(&self) -> usize {
        self.lanes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lanes.is_empty()
    }

    /// The shape, within the caps.
    pub fn shape(&self) -> SkeinShape {
        self.shape
    }

    /// Strand `i` at `u` along it (0 the source's edge, 1 the target), its place in the bundle included.
    pub fn point(&self, i: usize, u: f32) -> [f32; 2] {
        let l = &self.lanes[i];
        let b = cubic(&l.p, u.clamp(0.0, 1.0));
        let o = self.offset(i, u);
        [b[0] + l.side[0] * o, b[1] + l.side[1] * o]
    }

    /// How far strand `i` strays from its own cubic at `u`, signed along the bundle's side (0 at both ends): its place
    /// round the spine, turned as the bundle twists, out to its share of the spread, swelling mid-flight.
    pub fn offset(&self, i: usize, u: f32) -> f32 {
        let l = &self.lanes[i];
        let u = u.clamp(0.0, 1.0);
        let swell = if u <= 0.0 || u >= 1.0 {
            0.0
        } else {
            (PI * u).sin()
        };
        self.shape.spread * l.radius * swell * self.turn(l, u).cos()
    }

    /// Where round the spine strand `l` is at `u`: its own angle, plus the bundle's twist over the middle of the flight.
    fn turn(&self, l: &Lane, u: f32) -> f32 {
        l.phase + TAU * self.shape.turns * smoothstep(0.1, 0.9, u)
    }

    /// How far along its flight strand `i` is at `t` (unclamped: under 0 before it sets off, 1 on arrival, more as its
    /// tail drains in).
    fn run(&self, i: usize, t: f32) -> f32 {
        let l = &self.lanes[i];
        (t - l.delay) / l.travel
    }

    /// Where strand `i`'s head is along it at `t` seconds after the send (0 before it sets off, 1 once arrived).
    pub fn head_u(&self, i: usize, t: f32) -> f32 {
        smoothstep(0.0, 1.0, self.run(i, t))
    }

    /// When strand `i`'s head reaches the target.
    pub fn arrives_at(&self, i: usize) -> f32 {
        let l = &self.lanes[i];
        l.delay + l.travel
    }

    /// When the first head reaches the target, seconds after the send.
    pub fn first_arrival(&self) -> f32 {
        (0..self.len())
            .map(|i| self.arrives_at(i))
            .fold(f32::INFINITY, f32::min)
    }

    /// When the last head reaches the target.
    pub fn last_arrival(&self) -> f32 {
        (0..self.len())
            .map(|i| self.arrives_at(i))
            .fold(0.0, f32::max)
    }

    /// How many heads have reached the target by `t`.
    pub fn arrived(&self, t: f32) -> usize {
        (0..self.len()).filter(|&i| t >= self.arrives_at(i)).count()
    }

    /// When the last tail has drained into the target: nothing is drawn from then on.
    pub fn settles_at(&self) -> f32 {
        self.lanes
            .iter()
            .map(|l| l.delay + l.travel * (1.0 + self.shape.tail))
            .fold(0.0, f32::max)
    }

    /// Whether a tail is still in view at `t` (frames are asked only then).
    pub fn needs_frame(&self, t: f32) -> bool {
        !self.is_empty() && t < self.settles_at()
    }

    /// The strands in view at `t`, into `out` (cleared first): each from its tail to its head, the tail's alpha rising
    /// to the head's, the head dimmer when the twist turns it to the back of the bundle, and the whole strand dimming as
    /// its tail drains into the target.
    pub fn frame(&self, t: f32, out: &mut StrandFrame) {
        out.clear();
        let tail = self.shape.tail;
        let n = self.shape.segments;
        for (i, l) in self.lanes.iter().enumerate() {
            let r = self.run(i, t);
            // the strand's end worked out as `settles_at` works it, so the two agree to the bit
            if r <= 0.0 || t >= l.delay + l.travel * (1.0 + tail) {
                continue;
            }
            let head = smoothstep(0.0, 1.0, r);
            let from = smoothstep(0.0, 1.0, r - tail);
            if head - from <= 1e-6 {
                continue;
            }
            let life = 1.0 - smoothstep(1.0, 1.0 + tail, r);
            let front = 0.5 + 0.5 * self.turn(l, head).sin();
            let bright = life * (0.45 + 0.55 * front);
            let first = out.vertices.len();
            for k in 0..=n {
                let s = k as f32 / n as f32;
                // the head exactly where its strand is at `head`
                let u = if k == n {
                    head
                } else {
                    from + (head - from) * s
                };
                let p = self.point(i, u);
                out.vertices.push(Vertex {
                    x: p[0],
                    y: p[1],
                    alpha: s.powf(1.5) * bright,
                });
            }
            out.spans.push(Strand {
                strand: i,
                first,
                len: n + 1,
                head_u: head,
                arrived: r >= 1.0,
            });
        }
    }
}

/// A box as `[x, y, w, h]` in f32.
fn corners(r: &Rect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
}

fn middle(b: [f32; 4]) -> [f32; 2] {
    [b[0] + b[2] * 0.5, b[1] + b[3] * 0.5]
}

/// -1 or 1 (1 for 0).
fn sign(v: f32) -> f32 {
    if v < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// A cubic Bézier at `u`.
fn cubic(p: &[[f32; 2]; 4], u: f32) -> [f32; 2] {
    let v = 1.0 - u;
    let (a, b, c, d) = (v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u);
    [
        a * p[0][0] + b * p[1][0] + c * p[2][0] + d * p[3][0],
        a * p[0][1] + b * p[1][1] + c * p[2][1] + d * p[3][1],
    ]
}

#[cfg(test)]
#[path = "strands_tests.rs"]
mod tests;
