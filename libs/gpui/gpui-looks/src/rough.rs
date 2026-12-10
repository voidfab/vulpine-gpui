//! rough.js 4.6.4 in Rust: hand-drawn geometry, seeded. A rectangle, an ellipse, a polygon, a line, a curve or a path
//! comes back as rough.js's op sets (move, line and cubic ops, [`DrawOp`]) in a stroke kind ([`SetKind`]: the outline,
//! a solid fill's outline, or a sketched fill's hatch lines), which a painter feeds to a path builder (`crate::sketch`
//! does it for GPUI). The wobble is a pure function of the shape, the settings and the seed: the same seed draws the
//! same lines on every run and every machine, so a host caches the result and draws 0 frames at rest while the seed is
//! held.
//!
//! Ported from sketch-main's `src/render/rough.rs` (MIT OR Apache-2.0), itself a port of rough.js 4.6.4's renderer,
//! generator and fillers (Copyright (c) 2019 Preet Shihn, MIT), hachure-fill 0.5.2 (Copyright (c) 2023 Preet Shihn,
//! MIT), points-on-curve 0.2.0 and points-on-path 0.2.1 (Copyright (c) 2020 Preet Shihn, MIT) and Excalidraw's
//! `adjustRoughness` (Copyright (c) 2020 Excalidraw, MIT); the notices are `LICENSE-rough` beside this crate. The
//! random-number call order is rough.js's exactly, and the tests hold every op to rough.js's own output
//! (`tests/fixtures/rough/roughjs-4.6.4-reference.json`, sketch-main's fixture; it holds no dots fill, upstream's gap too,
//! so the dots fill is checked only to draw). What changed in the port: sketch's
//! canvas types (its Node, Rect, V2, VPath, DrawOp) are this module's own small [`V2`], [`Rect`] and [`Segs`], and
//! drawing is the painter's job; the Excalidraw node mapping is left out; [`Rough`] is the short form a host fills in.
//!
//! Pure and library-shaped: no window, no device, nothing of vulpine's; on every target.

#[path = "rough/fill.rs"]
mod fill;
#[path = "rough/points.rs"]
mod points;

use std::cell::Cell;
use std::rc::Rc;

pub use fill::pattern_fill;

/// A point (or a vector), in whatever units the host draws in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

/// A point.
pub const fn v2(x: f64, y: f64) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub const ZERO: V2 = v2(0.0, 0.0);

    /// The distance to `o`.
    pub fn dist(self, o: V2) -> f64 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }

    /// The point `t` of the way to `o`.
    pub fn lerp(self, o: V2, t: f64) -> V2 {
        v2(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }
}

impl std::ops::Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f64> for V2 {
    type Output = V2;
    fn mul(self, k: f64) -> V2 {
        v2(self.x * k, self.y * k)
    }
}

/// A rectangle: its top-left corner and its size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn min(&self) -> V2 {
        v2(self.x, self.y)
    }

    pub fn max(&self) -> V2 {
        v2(self.x + self.w, self.y + self.h)
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn center(&self) -> V2 {
        v2(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

// ---------------------------------------------------------------------------------- rng + options

/// rough.js's `Random`: a Park-Miller style LCG on i32 (`Math.imul(48271, seed)`). Cloning shares the generator.
#[derive(Debug, Clone)]
pub(crate) struct Rng(Rc<Cell<i32>>);

impl Rng {
    fn new(seed: i32) -> Rng {
        Rng(Rc::new(Cell::new(seed)))
    }

    pub(crate) fn next(&self) -> f64 {
        let s = self.0.get().wrapping_mul(48271);
        self.0.set(s);
        (s & 0x7fff_ffff) as f64 / 2147483648.0
    }
}

/// How a closed shape is filled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FillStyle {
    /// Parallel hand-drawn lines (rough.js's default).
    #[default]
    Hachure,
    /// One wobbly closed outline, filled.
    Solid,
    /// Hachure lines joined into a zigzag.
    Zigzag,
    /// Hachure, then again at a right angle.
    CrossHatch,
    /// Small rough ellipses along the hachure lines.
    Dots,
}

impl FillStyle {
    /// Every style, in a picker's order.
    pub const ALL: [FillStyle; 5] = [
        FillStyle::Hachure,
        FillStyle::CrossHatch,
        FillStyle::Zigzag,
        FillStyle::Dots,
        FillStyle::Solid,
    ];

    /// The style's key (a control's word, rough.js's own name).
    pub fn key(self) -> &'static str {
        match self {
            FillStyle::Hachure => "hachure",
            FillStyle::Solid => "solid",
            FillStyle::Zigzag => "zigzag",
            FillStyle::CrossHatch => "cross-hatch",
            FillStyle::Dots => "dots",
        }
    }

    /// The style a key names.
    pub fn from_key(key: &str) -> Option<FillStyle> {
        FillStyle::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// rough.js's options (its names, its defaults). Cloning shares the random generator (as `Object.assign({}, o)` does
/// after the randomizer exists); a generator call starts a fresh one from `seed`.
#[derive(Debug, Clone)]
pub struct Opts {
    pub max_randomness_offset: f64,
    pub roughness: f64,
    pub bowing: f64,
    pub stroke_width: f64,
    pub curve_tightness: f64,
    pub curve_fitting: f64,
    pub curve_step_count: f64,
    pub fill_style: FillStyle,
    /// The hatch lines' width (negative: half the stroke's).
    pub fill_weight: f64,
    pub hachure_angle: f64,
    /// The gap between hatch lines (negative: four strokes).
    pub hachure_gap: f64,
    pub seed: i32,
    pub disable_multi_stroke: bool,
    pub disable_multi_stroke_fill: bool,
    pub preserve_vertices: bool,
    pub fill_shape_roughness_gain: f64,
    /// Whether a closed shape is filled, and whether it is outlined.
    pub fill: bool,
    pub stroke: bool,
    pub(crate) rng: Rng,
}

impl Opts {
    /// rough.js's defaults at `seed` (0 reads as 1).
    pub fn new(seed: i32) -> Opts {
        let seed = if seed == 0 { 1 } else { seed };
        Opts {
            max_randomness_offset: 2.0,
            roughness: 1.0,
            bowing: 1.0,
            stroke_width: 1.0,
            curve_tightness: 0.0,
            curve_fitting: 0.95,
            curve_step_count: 9.0,
            fill_style: FillStyle::Hachure,
            fill_weight: -1.0,
            hachure_angle: -41.0,
            hachure_gap: -1.0,
            seed,
            disable_multi_stroke: false,
            disable_multi_stroke_fill: false,
            preserve_vertices: false,
            fill_shape_roughness_gain: 0.8,
            fill: false,
            stroke: true,
            rng: Rng::new(seed),
        }
    }

    /// Options for a new generator call: the same settings, a fresh generator from `seed`.
    fn fresh(&self) -> Opts {
        Opts {
            rng: Rng::new(self.seed),
            ..self.clone()
        }
    }

    /// rough.js's `cloneOptionsAlterSeed`: the next seed, its own generator.
    fn alter_seed(&self) -> Opts {
        let seed = self.seed.wrapping_add(1);
        Opts {
            seed,
            rng: Rng::new(seed),
            ..self.clone()
        }
    }
}

/// The short form a host fills in: how rough, how bowed, which seed, the fill (none: outline only) and the stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rough {
    /// 0 draws straight lines; rough.js's default is 1, 2 is a quick sketch.
    pub roughness: f64,
    pub bowing: f64,
    pub seed: i32,
    pub fill: Option<FillStyle>,
    pub stroke_width: f64,
    /// The gap between hatch lines (none: four strokes).
    pub hachure_gap: Option<f64>,
    pub hachure_angle: f64,
}

impl Rough {
    /// rough.js's defaults, outline only, at `seed`.
    pub const fn new(seed: i32) -> Rough {
        Rough {
            roughness: 1.0,
            bowing: 1.0,
            seed,
            fill: None,
            stroke_width: 1.0,
            hachure_gap: None,
            hachure_angle: -41.0,
        }
    }

    pub const fn roughness(self, roughness: f64) -> Rough {
        Rough { roughness, ..self }
    }

    pub const fn filled(self, style: FillStyle) -> Rough {
        Rough {
            fill: Some(style),
            ..self
        }
    }

    pub const fn stroke_width(self, stroke_width: f64) -> Rough {
        Rough {
            stroke_width,
            ..self
        }
    }

    pub const fn gap(self, gap: f64) -> Rough {
        Rough {
            hachure_gap: Some(gap),
            ..self
        }
    }

    /// rough.js's options for these settings.
    pub fn opts(&self) -> Opts {
        let mut o = Opts::new(self.seed);
        o.roughness = self.roughness.max(0.0);
        o.bowing = self.bowing;
        o.stroke_width = self.stroke_width;
        o.fill = self.fill.is_some();
        o.fill_style = self.fill.unwrap_or_default();
        o.hachure_gap = self.hachure_gap.unwrap_or(-1.0);
        o.hachure_angle = self.hachure_angle;
        o
    }
}

/// One drawing op: rough.js's `move`, `bcurveTo` and `lineTo`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawOp {
    Move(V2),
    /// A cubic Bézier: two control points, then the end.
    Bez(V2, V2, V2),
    Line(V2),
}

/// What an op set draws: an outline stroke, a solid fill's outline (filled), or a sketched fill's lines (stroked thin).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SetKind {
    Path,
    FillPath,
    FillSketch,
}

impl SetKind {
    /// rough.js's name for the kind.
    pub fn word(self) -> &'static str {
        match self {
            SetKind::Path => "path",
            SetKind::FillPath => "fillPath",
            SetKind::FillSketch => "fillSketch",
        }
    }
}

/// One op set: ops and how they are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct OpSet {
    pub kind: SetKind,
    pub ops: Vec<DrawOp>,
}

pub(crate) fn offset(min: f64, max: f64, o: &Opts, gain: f64) -> f64 {
    o.roughness * gain * (o.rng.next() * (max - min) + min)
}

fn offset_opt(x: f64, o: &Opts, gain: f64) -> f64 {
    offset(-x, x, o, gain)
}

pub(crate) fn rnd(x: f64, o: &Opts) -> f64 {
    offset_opt(x, o, 1.0)
}

// ---------------------------------------------------------------------------------- renderer

fn line_ops(a: V2, b: V2, o: &Opts, mv: bool, overlay: bool) -> Vec<DrawOp> {
    let len_sq = (a.x - b.x).powi(2) + (a.y - b.y).powi(2);
    let len = len_sq.sqrt();
    let gain = if len < 200.0 {
        1.0
    } else if len > 500.0 {
        0.4
    } else {
        -0.0016668 * len + 1.233334
    };
    let mut off = o.max_randomness_offset;
    if off * off * 100.0 > len_sq {
        off = len / 10.0;
    }
    let half = off / 2.0;
    let diverge = 0.2 + o.rng.next() * 0.2;
    let mdx = offset_opt(
        o.bowing * o.max_randomness_offset * (b.y - a.y) / 200.0,
        o,
        gain,
    );
    let mdy = offset_opt(
        o.bowing * o.max_randomness_offset * (a.x - b.x) / 200.0,
        o,
        gain,
    );
    let r = if overlay { half } else { off };
    let rr = || offset_opt(r, o, gain);
    let pv = o.preserve_vertices;
    let mut ops = Vec::with_capacity(2);
    if mv {
        let x = a.x + if pv { 0.0 } else { rr() };
        let y = a.y + if pv { 0.0 } else { rr() };
        ops.push(DrawOp::Move(v2(x, y)));
    }
    let c1x = mdx + a.x + (b.x - a.x) * diverge + rr();
    let c1y = mdy + a.y + (b.y - a.y) * diverge + rr();
    let c2x = mdx + a.x + 2.0 * (b.x - a.x) * diverge + rr();
    let c2y = mdy + a.y + 2.0 * (b.y - a.y) * diverge + rr();
    let ex = b.x + if pv { 0.0 } else { rr() };
    let ey = b.y + if pv { 0.0 } else { rr() };
    ops.push(DrawOp::Bez(v2(c1x, c1y), v2(c2x, c2y), v2(ex, ey)));
    ops
}

pub(crate) fn double_line(a: V2, b: V2, o: &Opts, filling: bool) -> Vec<DrawOp> {
    let single = if filling {
        o.disable_multi_stroke_fill
    } else {
        o.disable_multi_stroke
    };
    let mut ops = line_ops(a, b, o, true, false);
    if !single {
        ops.extend(line_ops(a, b, o, true, true));
    }
    ops
}

pub fn linear_path(pts: &[V2], close: bool, o: &Opts) -> OpSet {
    let mut ops = Vec::new();
    if pts.len() > 2 {
        for w in pts.windows(2) {
            ops.extend(double_line(w[0], w[1], o, false));
        }
        if close && let Some(last) = pts.last() {
            ops.extend(double_line(*last, pts[0], o, false));
        }
    } else if pts.len() == 2 {
        ops = double_line(pts[0], pts[1], o, false);
    }
    OpSet {
        kind: SetKind::Path,
        ops,
    }
}

fn curve_ops(points: &[V2], o: &Opts) -> Vec<DrawOp> {
    let len = points.len();
    let mut ops = Vec::new();
    if len > 3 {
        let s = 1.0 - o.curve_tightness;
        ops.push(DrawOp::Move(points[1]));
        let mut i = 1;
        while i + 2 < len {
            let p = points[i];
            let b1 = v2(
                p.x + (s * points[i + 1].x - s * points[i - 1].x) / 6.0,
                p.y + (s * points[i + 1].y - s * points[i - 1].y) / 6.0,
            );
            let b2 = v2(
                points[i + 1].x + (s * points[i].x - s * points[i + 2].x) / 6.0,
                points[i + 1].y + (s * points[i].y - s * points[i + 2].y) / 6.0,
            );
            ops.push(DrawOp::Bez(b1, b2, points[i + 1]));
            i += 1;
        }
    } else if len == 3 {
        ops.push(DrawOp::Move(points[1]));
        ops.push(DrawOp::Bez(points[1], points[2], points[2]));
    } else if len == 2 {
        ops.extend(double_line(points[0], points[1], o, false));
    }
    ops
}

fn curve_with_offset(points: &[V2], off: f64, o: &Opts) -> Vec<DrawOp> {
    let j = |p: V2| {
        let x = p.x + rnd(off, o);
        let y = p.y + rnd(off, o);
        v2(x, y)
    };
    let mut ps = vec![j(points[0]), j(points[0])];
    for i in 1..points.len() {
        ps.push(j(points[i]));
        if i == points.len() - 1 {
            ps.push(j(points[i]));
        }
    }
    curve_ops(&ps, o)
}

pub fn curve(points: &[V2], o: &Opts) -> OpSet {
    let mut ops = curve_with_offset(points, 1.0 * (1.0 + o.roughness * 0.2), o);
    if !o.disable_multi_stroke {
        let o2 = o.alter_seed();
        ops.extend(curve_with_offset(
            points,
            1.5 * (1.0 + o.roughness * 0.22),
            &o2,
        ));
    }
    OpSet {
        kind: SetKind::Path,
        ops,
    }
}

pub(crate) struct EllipseParams {
    increment: f64,
    rx: f64,
    ry: f64,
}

pub(crate) fn ellipse_params(w: f64, h: f64, o: &Opts) -> EllipseParams {
    use std::f64::consts::PI;
    let psq = (PI * 2.0 * (((w / 2.0).powi(2) + (h / 2.0).powi(2)) / 2.0).sqrt()).sqrt();
    let steps = o
        .curve_step_count
        .max(o.curve_step_count / 200f64.sqrt() * psq)
        .ceil();
    let increment = PI * 2.0 / steps;
    let mut rx = (w / 2.0).abs();
    let mut ry = (h / 2.0).abs();
    let fit = 1.0 - o.curve_fitting;
    rx += rnd(rx * fit, o);
    ry += rnd(ry * fit, o);
    EllipseParams { increment, rx, ry }
}

fn ellipse_points(
    inc: f64,
    c: V2,
    rx: f64,
    ry: f64,
    off: f64,
    overlap: f64,
    o: &Opts,
) -> (Vec<V2>, Vec<V2>) {
    use std::f64::consts::PI;
    let mut core = Vec::new();
    let mut all = Vec::new();
    if o.roughness == 0.0 {
        let inc = inc / 4.0;
        all.push(v2(c.x + rx * (-inc).cos(), c.y + ry * (-inc).sin()));
        let mut a = 0.0;
        while a <= PI * 2.0 {
            let p = v2(c.x + rx * a.cos(), c.y + ry * a.sin());
            core.push(p);
            all.push(p);
            a += inc;
        }
        all.push(v2(c.x + rx, c.y));
        all.push(v2(c.x + rx * inc.cos(), c.y + ry * inc.sin()));
    } else {
        let rad = rnd(0.5, o) - PI / 2.0;
        let jx = rnd(off, o);
        let jy = rnd(off, o);
        all.push(v2(
            jx + c.x + 0.9 * rx * (rad - inc).cos(),
            jy + c.y + 0.9 * ry * (rad - inc).sin(),
        ));
        let end = PI * 2.0 + rad - 0.01;
        let mut a = rad;
        while a < end {
            let jx = rnd(off, o);
            let jy = rnd(off, o);
            let p = v2(jx + c.x + rx * a.cos(), jy + c.y + ry * a.sin());
            core.push(p);
            all.push(p);
            a += inc;
        }
        for (k, ang) in [
            (1.0, rad + PI * 2.0 + overlap * 0.5),
            (0.98, rad + overlap),
            (0.9, rad + overlap * 0.5),
        ] {
            let jx = rnd(off, o);
            let jy = rnd(off, o);
            all.push(v2(
                jx + c.x + k * rx * ang.cos(),
                jy + c.y + k * ry * ang.sin(),
            ));
        }
    }
    (all, core)
}

pub(crate) fn ellipse_with_params(c: V2, o: &Opts, p: &EllipseParams) -> (Vec<V2>, OpSet) {
    let inner = offset(0.4, 1.0, o, 1.0);
    let overlap = p.increment * offset(0.1, inner, o, 1.0);
    let (ap1, cp1) = ellipse_points(p.increment, c, p.rx, p.ry, 1.0, overlap, o);
    let mut ops = curve_ops(&ap1, o);
    if !o.disable_multi_stroke && o.roughness != 0.0 {
        let (ap2, _) = ellipse_points(p.increment, c, p.rx, p.ry, 1.5, 0.0, o);
        ops.extend(curve_ops(&ap2, o));
    }
    (
        cp1,
        OpSet {
            kind: SetKind::Path,
            ops,
        },
    )
}

fn bezier_to(c1: V2, c2: V2, p: V2, cur: V2, o: &Opts) -> Vec<DrawOp> {
    let mro = if o.max_randomness_offset != 0.0 {
        o.max_randomness_offset
    } else {
        1.0
    };
    let ros = [mro, mro + 0.3];
    let iterations = if o.disable_multi_stroke { 1 } else { 2 };
    let pv = o.preserve_vertices;
    let mut ops = Vec::new();
    for (i, r) in ros.iter().take(iterations).enumerate() {
        if i == 0 {
            ops.push(DrawOp::Move(cur));
        } else {
            let x = cur.x + if pv { 0.0 } else { rnd(ros[0], o) };
            let y = cur.y + if pv { 0.0 } else { rnd(ros[0], o) };
            ops.push(DrawOp::Move(v2(x, y)));
        }
        let f = if pv {
            p
        } else {
            let x = p.x + rnd(*r, o);
            let y = p.y + rnd(*r, o);
            v2(x, y)
        };
        let a = v2(c1.x + rnd(*r, o), c1.y + rnd(*r, o));
        let bx = c2.x + rnd(*r, o);
        let by = c2.y + rnd(*r, o);
        ops.push(DrawOp::Bez(a, v2(bx, by), f));
    }
    ops
}

/// Absolute, normalized path segments (M, L, C, Z), as rough.js's path-data-parser hands them over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCmd {
    M(V2),
    L(V2),
    C(V2, V2, V2),
    Z,
}

/// A path written as a pen moves, quadratics raised to the cubics they equal (as sketch's `segs_of` does).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Segs {
    segs: Vec<PathCmd>,
    cur: V2,
    start: V2,
}

impl Segs {
    pub fn new() -> Segs {
        Segs::default()
    }

    pub fn move_to(mut self, p: V2) -> Segs {
        self.segs.push(PathCmd::M(p));
        self.cur = p;
        self.start = p;
        self
    }

    pub fn line_to(mut self, p: V2) -> Segs {
        self.segs.push(PathCmd::L(p));
        self.cur = p;
        self
    }

    /// A quadratic through control `c` to `p`.
    pub fn quad_to(mut self, c: V2, p: V2) -> Segs {
        let c1 = self.cur + (c - self.cur) * (2.0 / 3.0);
        let c2 = p + (c - p) * (2.0 / 3.0);
        self.segs.push(PathCmd::C(c1, c2, p));
        self.cur = p;
        self
    }

    pub fn cubic_to(mut self, a: V2, b: V2, p: V2) -> Segs {
        self.segs.push(PathCmd::C(a, b, p));
        self.cur = p;
        self
    }

    pub fn close(mut self) -> Segs {
        self.segs.push(PathCmd::Z);
        self.cur = self.start;
        self
    }

    pub fn segs(&self) -> &[PathCmd] {
        &self.segs
    }
}

pub fn svg_path(segs: &[PathCmd], o: &Opts) -> OpSet {
    let mut ops = Vec::new();
    let mut first = V2::ZERO;
    let mut cur = V2::ZERO;
    for s in segs {
        match *s {
            PathCmd::M(p) => {
                cur = p;
                first = p;
            }
            PathCmd::L(p) => {
                ops.extend(double_line(cur, p, o, false));
                cur = p;
            }
            PathCmd::C(a, b, p) => {
                ops.extend(bezier_to(a, b, p, cur, o));
                cur = p;
            }
            PathCmd::Z => {
                ops.extend(double_line(cur, first, o, false));
                cur = first;
            }
        }
    }
    OpSet {
        kind: SetKind::Path,
        ops,
    }
}

pub fn solid_fill_polygon(polys: &[Vec<V2>], o: &Opts) -> OpSet {
    let mut ops = Vec::new();
    for pts in polys {
        if pts.len() > 2 {
            let off = o.max_randomness_offset;
            let x = pts[0].x + rnd(off, o);
            let y = pts[0].y + rnd(off, o);
            ops.push(DrawOp::Move(v2(x, y)));
            for p in &pts[1..] {
                let x = p.x + rnd(off, o);
                let y = p.y + rnd(off, o);
                ops.push(DrawOp::Line(v2(x, y)));
            }
        }
    }
    OpSet {
        kind: SetKind::FillPath,
        ops,
    }
}

// ---------------------------------------------------------------------------------- generator

/// Drop every `move` but the first, giving one closed fill outline.
fn merged_shape(ops: Vec<DrawOp>) -> Vec<DrawOp> {
    ops.into_iter()
        .enumerate()
        .filter(|(i, op)| *i == 0 || !matches!(op, DrawOp::Move(_)))
        .map(|(_, op)| op)
        .collect()
}

pub fn g_line(a: V2, b: V2, o: &Opts) -> Vec<OpSet> {
    let o = o.fresh();
    vec![OpSet {
        kind: SetKind::Path,
        ops: double_line(a, b, &o, false),
    }]
}

pub fn g_rectangle(r: Rect, o: &Opts) -> Vec<OpSet> {
    let pts = vec![r.min(), v2(r.right(), r.y), r.max(), v2(r.x, r.bottom())];
    g_polygon(&pts, o)
}

pub fn g_polygon(pts: &[V2], o: &Opts) -> Vec<OpSet> {
    let o = o.fresh();
    let outline = linear_path(pts, true, &o);
    let mut sets = Vec::new();
    if o.fill {
        sets.push(if o.fill_style == FillStyle::Solid {
            solid_fill_polygon(&[pts.to_vec()], &o)
        } else {
            pattern_fill(&[pts.to_vec()], &o)
        });
    }
    if o.stroke {
        sets.push(outline);
    }
    sets
}

pub fn g_linear_path(pts: &[V2], o: &Opts) -> Vec<OpSet> {
    let o = o.fresh();
    vec![linear_path(pts, false, &o)]
}

pub fn g_ellipse(c: V2, w: f64, h: f64, o: &Opts) -> Vec<OpSet> {
    let o = o.fresh();
    let params = ellipse_params(w, h, &o);
    let (est, outline) = ellipse_with_params(c, &o, &params);
    let mut sets = Vec::new();
    if o.fill {
        if o.fill_style == FillStyle::Solid {
            let (_, mut shape) = ellipse_with_params(c, &o, &params);
            shape.kind = SetKind::FillPath;
            sets.push(shape);
        } else {
            sets.push(pattern_fill(&[est], &o));
        }
    }
    if o.stroke {
        sets.push(outline);
    }
    sets
}

pub fn g_curve(pts: &[V2], o: &Opts) -> Vec<OpSet> {
    let o = o.fresh();
    let outline = curve(pts, &o);
    let mut sets = Vec::new();
    if o.fill && pts.len() >= 3 {
        if o.fill_style == FillStyle::Solid {
            let fo = Opts {
                disable_multi_stroke: true,
                roughness: if o.roughness != 0.0 {
                    o.roughness + o.fill_shape_roughness_gain
                } else {
                    0.0
                },
                ..o.clone()
            };
            let shape = curve(pts, &fo);
            sets.push(OpSet {
                kind: SetKind::FillPath,
                ops: merged_shape(shape.ops),
            });
        } else {
            let poly = points::points_on_bezier_curves(
                &points::curve_to_bezier(pts, 0.0),
                10.0,
                Some((1.0 + o.roughness) / 2.0),
            );
            sets.push(pattern_fill(&[poly], &o));
        }
    }
    if o.stroke {
        sets.push(outline);
    }
    sets
}

pub fn g_path(segs: &[PathCmd], o: &Opts) -> Vec<OpSet> {
    let o = o.fresh();
    let mut sets = Vec::new();
    if segs.is_empty() {
        return sets;
    }
    let point_sets = points::points_on_path(segs, 1.0, (1.0 + o.roughness) / 2.0);
    let shape = svg_path(segs, &o);
    if o.fill {
        if o.fill_style == FillStyle::Solid {
            if point_sets.len() == 1 {
                let fo = Opts {
                    disable_multi_stroke: true,
                    roughness: if o.roughness != 0.0 {
                        o.roughness + o.fill_shape_roughness_gain
                    } else {
                        0.0
                    },
                    ..o.clone()
                };
                let fs = svg_path(segs, &fo);
                sets.push(OpSet {
                    kind: SetKind::FillPath,
                    ops: merged_shape(fs.ops),
                });
            } else {
                sets.push(solid_fill_polygon(&point_sets, &o));
            }
        } else {
            sets.push(pattern_fill(&point_sets, &o));
        }
    }
    if o.stroke {
        sets.push(shape);
    }
    sets
}

/// Excalidraw's `adjustRoughness`: small shapes get less wobble.
pub fn adjust_roughness(r: f64, w: f64, h: f64, rounded: bool, linear: bool) -> f64 {
    let (mx, mn) = (w.max(h), w.min(h));
    if (mn >= 20.0 && mx >= 50.0) || (mn >= 15.0 && rounded) || (linear && mx >= 50.0) {
        return r;
    }
    (r / if mx < 10.0 { 3.0 } else { 2.0 }).min(2.5)
}

// ---------------------------------------------------------------------------------- the short form

/// A rectangle in `rough`'s hand (its fill first when it has one, then its outline).
pub fn rect(r: Rect, rough: &Rough) -> Vec<OpSet> {
    g_rectangle(r, &rough.opts())
}

/// An ellipse centred on `c`, `w` by `h`.
pub fn ellipse(c: V2, w: f64, h: f64, rough: &Rough) -> Vec<OpSet> {
    g_ellipse(c, w, h, &rough.opts())
}

/// A closed polygon.
pub fn polygon(pts: &[V2], rough: &Rough) -> Vec<OpSet> {
    g_polygon(pts, &rough.opts())
}

/// One line.
pub fn line(a: V2, b: V2, rough: &Rough) -> Vec<OpSet> {
    g_line(a, b, &rough.opts())
}

/// A curve through `pts`.
pub fn curve_through(pts: &[V2], rough: &Rough) -> Vec<OpSet> {
    g_curve(pts, &rough.opts())
}

/// A path.
pub fn path(segs: &[PathCmd], rough: &Rough) -> Vec<OpSet> {
    g_path(segs, &rough.opts())
}

/// The picked fill's lines (hachure unless one is picked; solid as one outline) over `polys`, no outline.
pub fn fill(polys: &[Vec<V2>], rough: &Rough) -> OpSet {
    let o = rough.opts().fresh();
    if o.fill_style == FillStyle::Solid {
        solid_fill_polygon(polys, &o)
    } else {
        pattern_fill(polys, &o)
    }
}

#[cfg(test)]
#[path = "rough_tests.rs"]
mod tests;
