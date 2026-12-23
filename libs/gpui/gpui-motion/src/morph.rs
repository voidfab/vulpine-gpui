//! Shape morphs: rounded polygons as closed cubic outlines, a morph between any two of them, the seven-shape "thinking"
//! form that cycles through them, and a wavy indeterminate bar.
//!
//! After gpui-material's loading indicator (Apache-2.0, on the polymorpher crate): a mark that morphs, shape after shape,
//! while something waits, and a progress line that waves. Nothing is ported: the outlines, the matching and the bar
//! are re-derived here, std only, so any toolkit can draw them (vulpine-gpui-components' `path_motion` paints them in GPUI).
//!
//! - [`Shape`]: a closed outline of cubic Béziers in the unit box (`0..1` on both axes, centred on `(0.5, 0.5)`, y
//!   down), clockwise on screen, starting on the ray from the centre to the right. [`Shape::rounded_polygon`] rounds
//!   each corner of a polygon with a circular arc (one cubic a corner); [`Shape::star`], [`Shape::ellipse`] and the
//!   seven [`shapes`] are built on it.
//! - [`Morph`]: two shapes cut so they have the same number of cubics, cubic `k` of the one paired with cubic `k` of
//!   the other by arc length from the shared start. [`Morph::at`] blends them point for point: `at(0.0)` is the first
//!   shape and `at(1.0)` the second, cubic for cubic (the blend is `a·(1−t) + b·t`, exact at both ends).
//! - [`Thinking`]: the seven shapes in a ring, [`STEP`] seconds a morph with a smoothstep in each, a quarter turn a
//!   shape. It asks for frames only while the host says it is thinking ([`Thinking::wants_frame`]); Reduce Motion
//!   holds the first shape still.
//! - [`wavy`]: a line between two fractions of a width that waves with a phase, and [`Indeterminate`], the bar's
//!   moving segment as a function of time.

use std::f32::consts::{PI, TAU};

#[path = "pill_card.rs"]
pub mod pill;

#[cfg(test)]
#[path = "pill_card_tests.rs"]
mod pill_card_tests;

/// A point in a shape's unit box (y down).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn lerp(self, other: Point, t: f32) -> Point {
        Point::new(
            self.x * (1.0 - t) + other.x * t,
            self.y * (1.0 - t) + other.y * t,
        )
    }

    fn sub(self, other: Point) -> Point {
        Point::new(self.x - other.x, self.y - other.y)
    }

    fn add(self, other: Point) -> Point {
        Point::new(self.x + other.x, self.y + other.y)
    }

    fn scale(self, k: f32) -> Point {
        Point::new(self.x * k, self.y * k)
    }

    fn len(self) -> f32 {
        self.x.hypot(self.y)
    }

    fn unit(self) -> Point {
        let l = self.len();
        if l > 0.0 {
            self.scale(1.0 / l)
        } else {
            self
        }
    }

    fn distance(self, other: Point) -> f32 {
        self.sub(other).len()
    }

    /// Turned `radians` about `centre`.
    fn turned(self, centre: Point, radians: f32) -> Point {
        let (s, c) = radians.sin_cos();
        let d = self.sub(centre);
        Point::new(centre.x + d.x * c - d.y * s, centre.y + d.x * s + d.y * c)
    }
}

/// One cubic Bézier: from `p0`, pulled by `c0` and `c1`, to `p1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    pub p0: Point,
    pub c0: Point,
    pub c1: Point,
    pub p1: Point,
}

/// Samples a cubic's length is measured over.
const LENGTH_STEPS: usize = 24;

impl Cubic {
    pub const fn new(p0: Point, c0: Point, c1: Point, p1: Point) -> Cubic {
        Cubic { p0, c0, c1, p1 }
    }

    /// A straight line as a cubic (controls at a third and two thirds), so it blends with a curve.
    pub fn line(p0: Point, p1: Point) -> Cubic {
        Cubic::new(p0, p0.lerp(p1, 1.0 / 3.0), p0.lerp(p1, 2.0 / 3.0), p1)
    }

    /// The point at `t` (de Casteljau).
    pub fn point(&self, t: f32) -> Point {
        let (a, b, c) = (
            self.p0.lerp(self.c0, t),
            self.c0.lerp(self.c1, t),
            self.c1.lerp(self.p1, t),
        );
        let (d, e) = (a.lerp(b, t), b.lerp(c, t));
        d.lerp(e, t)
    }

    /// The two halves at `t`: `[0, t]` and `[t, 1]`, which trace the same curve.
    pub fn split(&self, t: f32) -> (Cubic, Cubic) {
        let (a, b, c) = (
            self.p0.lerp(self.c0, t),
            self.c0.lerp(self.c1, t),
            self.c1.lerp(self.p1, t),
        );
        let (d, e) = (a.lerp(b, t), b.lerp(c, t));
        let m = d.lerp(e, t);
        (Cubic::new(self.p0, a, d, m), Cubic::new(m, e, c, self.p1))
    }

    /// The length, over [`LENGTH_STEPS`] chords.
    pub fn length(&self) -> f32 {
        let mut total = 0.0;
        let mut prev = self.p0;
        for i in 1..=LENGTH_STEPS {
            let p = self.point(i as f32 / LENGTH_STEPS as f32);
            total += prev.distance(p);
            prev = p;
        }
        total
    }

    /// The `t` at which `share` (0..1) of the length is behind the pen, over the same chords as [`Cubic::length`].
    fn t_at_share(&self, share: f32) -> f32 {
        let target = share.clamp(0.0, 1.0) * self.length();
        let mut walked = 0.0;
        let mut prev = self.p0;
        for i in 1..=LENGTH_STEPS {
            let t = i as f32 / LENGTH_STEPS as f32;
            let p = self.point(t);
            let step = prev.distance(p);
            if walked + step >= target {
                let local = if step > 0.0 {
                    (target - walked) / step
                } else {
                    1.0
                };
                return (i as f32 - 1.0 + local) / LENGTH_STEPS as f32;
            }
            walked += step;
            prev = p;
        }
        1.0
    }

    /// The blend of two cubics, point for point: `a·(1−t) + b·t`, so `t = 0` is `a` and `t = 1` is `b` exactly.
    pub fn blend(a: &Cubic, b: &Cubic, t: f32) -> Cubic {
        Cubic::new(
            a.p0.lerp(b.p0, t),
            a.c0.lerp(b.c0, t),
            a.c1.lerp(b.c1, t),
            a.p1.lerp(b.p1, t),
        )
    }

    fn map(&self, f: impl Fn(Point) -> Point) -> Cubic {
        Cubic::new(f(self.p0), f(self.c0), f(self.c1), f(self.p1))
    }
}

/// The unit box's centre.
pub const CENTRE: Point = Point::new(0.5, 0.5);

/// A closed outline of cubics in the unit box.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    cubics: Vec<Cubic>,
}

impl Shape {
    /// The outline as it is (a host's own cubics: closed, each ending where the next begins).
    pub fn from_cubics(cubics: Vec<Cubic>) -> Shape {
        Shape { cubics }
    }

    /// A polygon (`vertices` clockwise on screen) with every corner rounded by a circular arc of `rounding` (in the
    /// unit box), each arc held to half of its shorter edge, the straight edges between them; started on the ray to
    /// the right of the centre.
    pub fn rounded_polygon(vertices: &[Point], rounding: f32) -> Shape {
        let corners: Vec<f32> = vec![rounding; vertices.len()];
        Shape::rounded_polygon_each(vertices, &corners)
    }

    /// [`Shape::rounded_polygon`] with a radius for each corner.
    pub fn rounded_polygon_each(vertices: &[Point], rounding: &[f32]) -> Shape {
        let n = vertices.len();
        if n < 3 {
            return Shape { cubics: Vec::new() };
        }
        // Where each corner's arc leaves its two edges (towards the previous vertex, towards the next).
        let mut arcs: Vec<(Point, Point, Point, Point)> = Vec::with_capacity(n);
        for i in 0..n {
            let v = vertices[i];
            let prev = vertices[(i + n - 1) % n];
            let next = vertices[(i + 1) % n];
            let (to_prev, to_next) = (prev.sub(v), next.sub(v));
            let (u_prev, u_next) = (to_prev.unit(), to_next.unit());
            let cos = (u_prev.x * u_next.x + u_prev.y * u_next.y).clamp(-1.0, 1.0);
            let angle = cos.acos(); // the corner's opening, 0..π
            let radius = rounding.get(i).copied().unwrap_or(0.0).max(0.0);
            let half = (angle / 2.0).tan();
            let room = 0.5 * to_prev.len().min(to_next.len());
            let cut = if half > 1e-6 {
                (radius / half).min(room)
            } else {
                0.0
            };
            let a = v.add(u_prev.scale(cut));
            let b = v.add(u_next.scale(cut));
            // The arc's radius once held to its room, and the handle of a circular arc turning (π − angle).
            let r = cut * half;
            let handle = 4.0 / 3.0 * ((PI - angle) / 4.0).tan() * r;
            let c0 = a.add(v.sub(a).unit().scale(handle));
            let c1 = b.add(v.sub(b).unit().scale(handle));
            arcs.push((a, c0, c1, b));
        }
        let mut cubics = Vec::with_capacity(2 * n);
        for i in 0..n {
            let (a, c0, c1, b) = arcs[i];
            if a.distance(b) > 1e-6 {
                cubics.push(Cubic::new(a, c0, c1, b));
            }
            let next = arcs[(i + 1) % n].0;
            if b.distance(next) > 1e-6 {
                cubics.push(Cubic::line(b, next));
            }
        }
        Shape { cubics }.started_right()
    }

    /// A star of `points` tips on a circle of radius `outer` round the centre, its valleys at `inner` (both in the
    /// unit box), the tips rounded by `tip` and the valleys by `valley`; the first tip straight up, turned by `turn`
    /// radians.
    pub fn star(points: usize, outer: f32, inner: f32, tip: f32, valley: f32, turn: f32) -> Shape {
        let points = points.max(3);
        let mut vertices = Vec::with_capacity(2 * points);
        let mut rounding = Vec::with_capacity(2 * points);
        for i in 0..2 * points {
            let a = -PI / 2.0 + turn + i as f32 * PI / points as f32;
            let r = if i % 2 == 0 { outer } else { inner };
            vertices.push(Point::new(CENTRE.x + r * a.cos(), CENTRE.y + r * a.sin()));
            rounding.push(if i % 2 == 0 { tip } else { valley });
        }
        Shape::rounded_polygon_each(&vertices, &rounding)
    }

    /// A regular polygon of `sides` round the centre (radius `r`), a vertex straight up, its corners rounded.
    pub fn regular(sides: usize, r: f32, rounding: f32) -> Shape {
        let sides = sides.max(3);
        let vertices: Vec<Point> = (0..sides)
            .map(|i| {
                let a = -PI / 2.0 + i as f32 * TAU / sides as f32;
                Point::new(CENTRE.x + r * a.cos(), CENTRE.y + r * a.sin())
            })
            .collect();
        Shape::rounded_polygon(&vertices, rounding)
    }

    /// An ellipse `w` by `h` round the centre: eight quarter-circle-handled arcs, started on the right.
    pub fn ellipse(w: f32, h: f32) -> Shape {
        let k = 4.0 / 3.0 * (PI / 16.0).tan(); // the handle of an eighth of a circle
        let (rx, ry) = (w / 2.0, h / 2.0);
        let at = |a: f32| Point::new(CENTRE.x + rx * a.cos(), CENTRE.y + ry * a.sin());
        let tangent = |a: f32| Point::new(-rx * a.sin(), ry * a.cos());
        let cubics = (0..8)
            .map(|i| {
                let (a0, a1) = (i as f32 * TAU / 8.0, (i + 1) as f32 * TAU / 8.0);
                let (p0, p1) = (at(a0), at(a1));
                Cubic::new(
                    p0,
                    p0.add(tangent(a0).scale(k)),
                    p1.sub(tangent(a1).scale(k)),
                    p1,
                )
            })
            .collect();
        Shape { cubics }
    }

    pub fn cubics(&self) -> &[Cubic] {
        &self.cubics
    }

    /// The outline's length.
    pub fn length(&self) -> f32 {
        self.cubics.iter().map(Cubic::length).sum()
    }

    /// The shape turned `radians` about the centre.
    pub fn turned(&self, radians: f32) -> Shape {
        Shape {
            cubics: self
                .cubics
                .iter()
                .map(|c| c.map(|p| p.turned(CENTRE, radians)))
                .collect(),
        }
    }

    /// The same outline, its first cubic the one whose start is nearest the ray to the right of the centre.
    fn started_right(mut self) -> Shape {
        let angle = |p: Point| {
            let a = (p.y - CENTRE.y).atan2(p.x - CENTRE.x);
            a.abs()
        };
        if let Some(first) = (0..self.cubics.len())
            .min_by(|&i, &j| angle(self.cubics[i].p0).total_cmp(&angle(self.cubics[j].p0)))
        {
            self.cubics.rotate_left(first);
        }
        self
    }

    /// Where each cubic ends, as a share of the outline's length (the last is 1).
    fn cut_shares(&self) -> Vec<f32> {
        let lengths: Vec<f32> = self.cubics.iter().map(Cubic::length).collect();
        let total: f32 = lengths.iter().sum();
        let mut walked = 0.0;
        lengths
            .iter()
            .map(|l| {
                walked += l;
                if total > 0.0 {
                    walked / total
                } else {
                    1.0
                }
            })
            .collect()
    }

    /// The outline cut at every share in `cuts` (sorted, inside 0..1, each a share of the length): one cubic for
    /// each span between neighbouring cuts, the same curve traced.
    fn cut_at(&self, cuts: &[f32]) -> Vec<Cubic> {
        let ends = self.cut_shares();
        let mut out = Vec::with_capacity(cuts.len() + 1);
        let mut start = 0.0_f32;
        let mut next_cut = cuts.iter().copied().peekable();
        for (cubic, &end) in self.cubics.iter().zip(&ends) {
            let mut rest = *cubic;
            let mut rest_from = start;
            while let Some(&cut) = next_cut.peek() {
                if cut >= end - EPS {
                    break;
                }
                next_cut.next();
                if cut <= rest_from + EPS {
                    continue;
                }
                let share = (cut - rest_from) / (end - rest_from);
                let (head, tail) = rest.split(rest.t_at_share(share));
                out.push(head);
                rest = tail;
                rest_from = cut;
            }
            out.push(rest);
            start = end;
        }
        out
    }
}

/// Two cut shares this close are one cut.
const EPS: f32 = 1e-4;

/// A morph between two shapes: both cut to the same cubics by arc length from their shared start.
#[derive(Clone, Debug, PartialEq)]
pub struct Morph {
    from: Vec<Cubic>,
    to: Vec<Cubic>,
}

impl Morph {
    pub fn new(from: &Shape, to: &Shape) -> Morph {
        let (a, b) = (from.cut_shares(), to.cut_shares());
        // Every cut either outline has, inside the open span (the shared end, 1, is not a cut).
        let mut cuts: Vec<f32> = a
            .iter()
            .chain(&b)
            .copied()
            .filter(|&s| s < 1.0 - EPS)
            .collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() < EPS);
        let (mut from, mut to) = (from.cut_at(&cuts), to.cut_at(&cuts));
        // A host's outline can hold cubics shorter than EPS of it, whose cuts the dedup merged: the counts then differ,
        // and a zip would drop cubics and open the outline. Split the longest cubic of the shorter outline in half
        // (the same curve) until they match; an empty outline takes the other's, a morph that stands still.
        if from.is_empty() || to.is_empty() {
            let one = if from.is_empty() {
                to.clone()
            } else {
                from.clone()
            };
            (from, to) = (one.clone(), one);
        }
        balance(&mut from, to.len());
        balance(&mut to, from.len());
        Morph { from, to }
    }

    /// The outline at `t` (0..1, clamped): the first shape at 0, the second at 1, cubic for cubic.
    pub fn at(&self, t: f32) -> Vec<Cubic> {
        let t = t.clamp(0.0, 1.0);
        self.from
            .iter()
            .zip(&self.to)
            .map(|(a, b)| Cubic::blend(a, b, t))
            .collect()
    }

    /// The first shape as the morph cut it.
    pub fn start(&self) -> &[Cubic] {
        &self.from
    }

    /// The second shape as the morph cut it.
    pub fn end(&self) -> &[Cubic] {
        &self.to
    }
}

/// Splits the longest cubic of `cubics` in half until it holds `count` (the curve unchanged; nothing when it holds as
/// many or more).
fn balance(cubics: &mut Vec<Cubic>, count: usize) {
    while cubics.len() < count {
        let Some(longest) =
            (0..cubics.len()).max_by(|&i, &j| cubics[i].length().total_cmp(&cubics[j].length()))
        else {
            return;
        };
        let (head, tail) = cubics[longest].split(0.5);
        cubics[longest] = head;
        cubics.insert(longest + 1, tail);
    }
}

/// The seven shapes of the thinking form, in the order it cycles.
pub mod shapes {
    use super::{Point, Shape, CENTRE};

    /// A ten-tipped burst with soft tips.
    pub fn soft_burst() -> Shape {
        Shape::star(10, 0.5, 0.39, 0.06, 0.05, 0.0)
    }

    /// A nine-scalloped cookie.
    pub fn cookie9() -> Shape {
        Shape::star(9, 0.5, 0.42, 0.12, 0.1, 0.0)
    }

    pub fn pentagon() -> Shape {
        Shape::regular(5, 0.5, 0.14)
    }

    /// A pill lying down: a 1 × 0.62 box with its ends fully round.
    pub fn pill() -> Shape {
        let (w, h) = (0.98, 0.62);
        let (l, r, t, b) = (
            CENTRE.x - w / 2.0,
            CENTRE.x + w / 2.0,
            CENTRE.y - h / 2.0,
            CENTRE.y + h / 2.0,
        );
        Shape::rounded_polygon(
            &[
                Point::new(l, t),
                Point::new(r, t),
                Point::new(r, b),
                Point::new(l, b),
            ],
            h / 2.0,
        )
    }

    /// An eight-rayed sun.
    pub fn sunny() -> Shape {
        Shape::star(8, 0.5, 0.4, 0.05, 0.04, 0.0)
    }

    /// A four-lobed cookie, turned an eighth.
    pub fn cookie4() -> Shape {
        Shape::star(4, 0.5, 0.33, 0.22, 0.16, std::f32::consts::FRAC_PI_4)
    }

    pub fn oval() -> Shape {
        Shape::ellipse(1.0, 0.78)
    }

    /// All seven, in the thinking form's order.
    pub fn all() -> [Shape; 7] {
        [
            soft_burst(),
            cookie9(),
            pentagon(),
            pill(),
            sunny(),
            cookie4(),
            oval(),
        ]
    }
}

/// Seconds a thinking morph takes (one shape to the next).
pub const STEP: f32 = 0.6;

/// The thinking form: the seven [`shapes`] in a ring, morphing one into the next.
#[derive(Clone, Debug)]
pub struct Thinking {
    morphs: Vec<Morph>,
}

impl Default for Thinking {
    fn default() -> Self {
        Thinking::new()
    }
}

impl Thinking {
    pub fn new() -> Thinking {
        let shapes = shapes::all();
        let morphs = (0..shapes.len())
            .map(|i| Morph::new(&shapes[i], &shapes[(i + 1) % shapes.len()]))
            .collect();
        Thinking { morphs }
    }

    /// How many shapes the ring holds.
    pub fn len(&self) -> usize {
        self.morphs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.morphs.is_empty()
    }

    /// The outline `seconds` into thinking, and how far it has turned (radians): each morph [`STEP`] seconds with a
    /// smoothstep, a quarter turn a shape. Reduce Motion: the first shape, unturned, whatever the time.
    pub fn at(&self, seconds: f32, reduce_motion: bool) -> (Vec<Cubic>, f32) {
        if self.morphs.is_empty() {
            return (Vec::new(), 0.0);
        }
        if reduce_motion || !seconds.is_finite() || seconds <= 0.0 {
            return (self.morphs[0].start().to_vec(), 0.0);
        }
        let steps = seconds / STEP;
        let index = (steps.floor() as usize) % self.morphs.len();
        let phase = steps.fract();
        let eased = phase * phase * (3.0 - 2.0 * phase);
        let turn = (steps.floor() + eased) * std::f32::consts::FRAC_PI_2;
        (self.morphs[index].at(eased), turn % TAU)
    }

    /// Whether the host asks for a frame: only while it is thinking, and never under Reduce Motion.
    pub fn wants_frame(thinking: bool, reduce_motion: bool) -> bool {
        thinking && !reduce_motion
    }
}

/// A wavy line across a box `width` wide, from the share `from` to the share `to` of it, on the middle line:
/// `amplitude` up and down, a wave every `wavelength` (both in the same units as `width`), shifted by `phase` (0..1
/// a wave). One point every `step` along the width; the ends exact.
pub fn wavy(
    width: f32,
    from: f32,
    to: f32,
    amplitude: f32,
    wavelength: f32,
    phase: f32,
    step: f32,
) -> Vec<Point> {
    let (from, to) = (from.clamp(0.0, 1.0), to.clamp(0.0, 1.0));
    if to <= from || width <= 0.0 {
        return Vec::new();
    }
    let span = (to - from) * width;
    let count = ((span / step.max(0.5)).ceil() as usize).max(1);
    let wavelength = wavelength.max(1e-3);
    (0..=count)
        .map(|i| {
            let x = from * width + span * i as f32 / count as f32;
            Point::new(x, amplitude * ((x / wavelength - phase) * TAU).sin())
        })
        .collect()
}

/// The indeterminate bar's moving segment: the period of one sweep, seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Indeterminate {
    pub period: f32,
}

impl Default for Indeterminate {
    fn default() -> Self {
        Indeterminate { period: 1.8 }
    }
}

impl Indeterminate {
    /// The segment `seconds` in, as shares of the bar (`from`, `to`): the head leads on an ease out, the tail
    /// follows on an ease in, so the segment stretches across the middle and shrinks at the ends. Reduce Motion: a
    /// still segment across the middle.
    pub fn segment(&self, seconds: f32, reduce_motion: bool) -> (f32, f32) {
        if reduce_motion || !seconds.is_finite() {
            return (0.3, 0.7);
        }
        let p = (seconds / self.period.max(1e-3)).rem_euclid(1.0);
        // The pen travels 0..1.4 so the tail leaves the bar before the next sweep.
        let head = 1.4 * (1.0 - (1.0 - p).powi(2));
        let tail = 1.4 * p * p;
        (tail.min(1.0), head.min(1.0))
    }

    /// The wave's phase `seconds` in (one wave a second); 0 under Reduce Motion.
    pub fn phase(seconds: f32, reduce_motion: bool) -> f32 {
        if reduce_motion || !seconds.is_finite() {
            0.0
        } else {
            seconds.rem_euclid(1.0)
        }
    }
}

#[cfg(test)]
#[path = "morph_tests.rs"]
mod tests;
