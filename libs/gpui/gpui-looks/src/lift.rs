//! Lift: a chart's rows laid flat to the same rows as a relief, a pure function of progress.
//!
//! Flat, every row is the flat chart's own polyline on one plot (the newest over its elders, an overlay of the
//! history). Raised, the rows stand one behind another on a tilted ground, the newest at the front, each a share
//! narrower as it goes back, the way a ridgeline landscape stands. In between, each row lifts on its own share of the
//! progress (the front row first, [`Stance::stagger`]), so the rows peel up; flat and relief are exact end states.
//!
//! [`Lift::frame`] cuts each line where the rows in front of it hide it (the horizon method: the rows are walked from
//! the front, the upper edge of everything nearer kept as a polyline, and only what rises above it is shown), so a
//! painter strokes the lines with no fill under them and no line shows in front of a nearer one. The hidden pieces are
//! kept, marked hidden, for a painter that fades them out as the rows rise (at progress 0 they are the flat chart's
//! overlay). A [`GroundRing`] on the ground lights the pieces of shown lines it crosses, and iso lines at a few heights
//! (marching squares between each pair of rows) draw the landscape's contours behind the rows in front of them.
//!
//! [`Rows`] is the history (any width, any depth, the newest first). [`Rows::from_ridgeline`] reads a
//! [`Ridgeline`]'s spectra, and [`Ridgeline::push_series`] takes a chart's series into the shader landscape, so either
//! side feeds the other. Numbers in, points out (screen units, y down); no GPUI, no allocation once the buffers have
//! grown.

use crate::ridgeline::{Ridgeline, BINS, ROWS};

fn unit(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// `series` resampled linearly into `out`, its first and last values kept exactly.
pub fn resample_into(series: &[f32], out: &mut [f32]) {
    let n = out.len();
    let m = series.len();
    if n == 0 {
        return;
    }
    if m == 0 {
        out.fill(0.0);
        return;
    }
    if m == n {
        out.copy_from_slice(series);
        return;
    }
    if m == 1 || n == 1 {
        out.fill(series[0]);
        return;
    }
    for (i, o) in out.iter_mut().enumerate() {
        let x = i as f32 * (m - 1) as f32 / (n - 1) as f32;
        let j = (x.floor() as usize).min(m - 2);
        let t = x - j as f32;
        *o = series[j] + (series[j + 1] - series[j]) * t;
    }
    out[0] = series[0];
    out[n - 1] = series[m - 1];
}

/// The history: up to `depth` rows of `width` values in 0..1, the newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Rows {
    width: usize,
    depth: usize,
    data: Vec<f32>,
    front: usize,
    len: usize,
}

impl Rows {
    /// An empty history (at least 2 wide and 2 deep).
    pub fn new(width: usize, depth: usize) -> Rows {
        let (width, depth) = (width.max(2), depth.max(2));
        Rows {
            width,
            depth,
            data: vec![0.0; width * depth],
            front: 0,
            len: 0,
        }
    }

    /// A ridgeline's spectra, the newest first, as rows of [`BINS`] values [`ROWS`] deep.
    pub fn from_ridgeline(ridge: &Ridgeline) -> Rows {
        let mut rows = Rows::new(BINS, ROWS);
        for age in (0..ROWS).rev() {
            rows.push(ridge.row(age));
        }
        rows
    }

    pub fn width(&self) -> usize {
        self.width
    }

    /// How many rows it keeps (the relief's depth: the oldest row stands at the back whether or not it is full).
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// How many rows it holds.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// A new front row; a series of another length is resampled to the width. Values clamp to 0..1 (not finite: 0).
    pub fn push(&mut self, series: &[f32]) {
        self.front = (self.front + self.depth - 1) % self.depth;
        let w = self.width;
        let row = &mut self.data[self.front * w..(self.front + 1) * w];
        resample_into(series, row);
        for v in row.iter_mut() {
            *v = unit(*v);
        }
        self.len = (self.len + 1).min(self.depth);
    }

    /// The row `age` beats old (0: the newest).
    pub fn row(&self, age: usize) -> &[f32] {
        let i = (self.front + age) % self.depth;
        &self.data[i * self.width..(i + 1) * self.width]
    }
}

/// The flat chart's plot, screen units (y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// How the relief stands, in shares of the plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stance {
    /// How high the farthest row's ground line stands over the front row's, a share of the plot's height.
    pub rise: f32,
    /// The farthest row's width, a share of the front row's (the perspective).
    pub far: f32,
    /// A front row's full height, a share of the plot's height (rows further back shrink with their width).
    pub amp: f32,
    /// How deep the ground runs, in plot widths (the range ring's distance across it).
    pub deep: f32,
    /// How far the rows' lifts spread over the progress: 0 lifts every row at once; at 0.7 the back row starts when
    /// the front row is well up.
    pub stagger: f32,
}

impl Stance {
    pub const DEFAULT: Stance = Stance {
        rise: 0.5,
        far: 0.62,
        amp: 0.4,
        deep: 1.0,
        stagger: 0.7,
    };

    /// A row's own eased progress at the whole's progress `p`, for a row at depth `d` (0 the front, 1 the back):
    /// exactly 0 at `p` 0 and exactly 1 at `p` 1, the front row first.
    pub fn row_progress(&self, p: f32, d: f32) -> f32 {
        if p <= 0.0 {
            return 0.0;
        }
        if p >= 1.0 {
            return 1.0;
        }
        let s = self.stagger.max(0.0);
        let t = (p * (1.0 + s) - s * d.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Where the lift stands: `progress` 0 flat, 1 raised; `arrive` 0 the moment a new row came in (it grows up from the
/// ground at the front while the others step back), 1 at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rise {
    pub progress: f32,
    pub arrive: f32,
}

impl Rise {
    pub const FLAT: Rise = Rise {
        progress: 0.0,
        arrive: 1.0,
    };
    pub const RAISED: Rise = Rise {
        progress: 1.0,
        arrive: 1.0,
    };
}

/// A ring on the ground centered at the front's middle, `radius` and `band` in plot widths: what it crosses lights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundRing {
    pub radius: f32,
    pub band: f32,
}

/// What a run draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// A piece of a row's line (shown, or hidden behind nearer rows).
    Line,
    /// A piece of a shown line the ring lights.
    Lit,
    /// A piece of the iso line at `levels[i]`, between row `age` and the row behind it.
    Iso(usize),
}

/// One polyline of a frame: `points[start..end]` of the [`Landscape`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineRun {
    pub kind: RunKind,
    /// The row it belongs to (0 the newest).
    pub age: usize,
    /// Behind nearer rows (a painter fades these out as the rows rise).
    pub hidden: bool,
    pub start: usize,
    pub end: usize,
    /// The row's depth, 0 the front to 1 the back.
    pub d: f32,
    /// A lit run's brightest light, 0..1 (0 for the others).
    pub glow: f32,
}

/// A frame of the lift: its points and the runs over them, in painter's order (the farthest row first; for each row,
/// its iso lines, then its line, then its lit pieces). The scratch buffers are kept between frames.
#[derive(Clone, Debug, Default)]
pub struct Landscape {
    pub points: Vec<[f32; 2]>,
    pub runs: Vec<LineRun>,
    horizon: Vec<[f32; 2]>,
    next: Vec<[f32; 2]>,
    line: Vec<[f32; 2]>,
}

/// A run being written: what its pieces join onto.
#[derive(Clone, Copy)]
struct Pen {
    kind: RunKind,
    age: usize,
    d: f32,
}

impl Pen {
    /// Adds the piece `a`..`b` to the last run if it continues it, else starts a run.
    fn piece(
        self,
        points: &mut Vec<[f32; 2]>,
        runs: &mut Vec<LineRun>,
        (a, b): ([f32; 2], [f32; 2]),
        hidden: bool,
        glow: f32,
    ) {
        if let Some(r) = runs.last_mut()
            && r.kind == self.kind
            && r.age == self.age
            && r.hidden == hidden
            && r.end == points.len()
        {
            let l = points[r.end - 1];
            if l[0] == a[0] && (l[1] - a[1]).abs() <= 1e-3 {
                // a piece on the same straight line as the one before it (the line cut at a horizon corner, shown on
                // both sides) moves the run's end instead of adding a point: a run keeps the line's own corners
                if r.end - r.start >= 2 {
                    let k = points[r.end - 2];
                    if k[0] < l[0] && l[0] < b[0] {
                        let on = k[1] + (b[1] - k[1]) * ((l[0] - k[0]) / (b[0] - k[0]));
                        if (on - l[1]).abs() <= 1e-4 {
                            points[r.end - 1] = b;
                            r.glow = r.glow.max(glow);
                            return;
                        }
                    }
                }
                points.push(b);
                r.end += 1;
                r.glow = r.glow.max(glow);
                return;
            }
        }
        let start = points.len();
        points.push(a);
        points.push(b);
        runs.push(LineRun {
            kind: self.kind,
            age: self.age,
            hidden,
            start,
            end: start + 2,
            d: self.d,
            glow,
        });
    }
}

fn y_on(p: [f32; 2], q: [f32; 2], x: f32) -> f32 {
    if q[0] <= p[0] {
        return p[1].min(q[1]);
    }
    p[1] + (q[1] - p[1]) * ((x - p[0]) / (q[0] - p[0]))
}

/// Appends `p` to a horizon, dropping the last point when it lies on the straight line to `p` (a step, two points at
/// one x, is kept). Without that the horizon keeps every row's every point, and a frame's sweeps grow with the
/// number of rows times their points rather than with the edge's own corners.
fn push_edge(edge: &mut Vec<[f32; 2]>, p: [f32; 2]) {
    if edge.last() == Some(&p) {
        return;
    }
    if let [.., a, b] = edge.as_slice() {
        let (a, b) = (*a, *b);
        if a[0] < b[0] && b[0] < p[0] {
            let on = a[1] + (p[1] - a[1]) * ((b[0] - a[0]) / (p[0] - a[0]));
            if (on - b[1]).abs() <= 1e-4 {
                if let Some(last) = edge.last_mut() {
                    *last = p;
                }
                return;
            }
        }
    }
    edge.push(p);
}

/// Walks `line` (x increasing) against the horizon `edge` (the upper edge of everything nearer, x increasing; empty:
/// nothing nearer), handing each piece to `piece(a, b, shown)`. With `next`, writes the new horizon there (the
/// pointwise upper edge, smaller y, over both ranges); without it, walks only the line's range.
fn sweep(
    line: &[[f32; 2]],
    edge: &[[f32; 2]],
    piece: &mut impl FnMut([f32; 2], [f32; 2], bool),
    mut next: Option<&mut Vec<[f32; 2]>>,
) {
    if line.len() < 2 {
        if let Some(n) = next {
            n.extend_from_slice(edge);
        }
        return;
    }
    if edge.len() < 2 {
        for w in line.windows(2) {
            piece(w[0], w[1], true);
        }
        if let Some(n) = next {
            n.extend_from_slice(line);
        }
        return;
    }
    let (lx0, lx1) = (line[0][0], line[line.len() - 1][0]);
    let (ex0, ex1) = (edge[0][0], edge[edge.len() - 1][0]);
    let full = next.is_some();
    let mut xa = if full { lx0.min(ex0) } else { lx0 };
    let end = if full { lx1.max(ex1) } else { lx1 };
    let mut i = line.partition_point(|p| p[0] <= xa);
    let mut j = edge.partition_point(|p| p[0] <= xa);
    while xa < end {
        while i < line.len() && line[i][0] <= xa {
            i += 1;
        }
        while j < edge.len() && edge[j][0] <= xa {
            j += 1;
        }
        let nl = line.get(i).map_or(f32::INFINITY, |p| p[0]);
        let ne = edge.get(j).map_or(f32::INFINITY, |p| p[0]);
        let xb = nl.min(ne);
        if !xb.is_finite() {
            break;
        }
        let in_line = xa >= lx0 && xb <= lx1;
        let in_edge = xa >= ex0 && xb <= ex1;
        if in_line {
            let (la, lb) = (
                y_on(line[i - 1], line[i], xa),
                y_on(line[i - 1], line[i], xb),
            );
            if !in_edge {
                piece([xa, la], [xb, lb], true);
                if let Some(n) = next.as_deref_mut() {
                    push_edge(n, [xa, la]);
                    push_edge(n, [xb, lb]);
                }
            } else {
                let (ea, eb) = (
                    y_on(edge[j - 1], edge[j], xa),
                    y_on(edge[j - 1], edge[j], xb),
                );
                let (da, db) = (la - ea, lb - eb);
                if da * db >= 0.0 {
                    piece([xa, la], [xb, lb], da + db < 0.0);
                    if let Some(n) = next.as_deref_mut() {
                        push_edge(n, [xa, la.min(ea)]);
                        push_edge(n, [xb, lb.min(eb)]);
                    }
                } else {
                    let t = da / (da - db);
                    let c = [xa + (xb - xa) * t, la + (lb - la) * t];
                    piece([xa, la], c, da < 0.0);
                    piece(c, [xb, lb], db < 0.0);
                    if let Some(n) = next.as_deref_mut() {
                        push_edge(n, [xa, la.min(ea)]);
                        push_edge(n, c);
                        push_edge(n, [xb, lb.min(eb)]);
                    }
                }
            }
        } else if in_edge && let Some(n) = next.as_deref_mut() {
            push_edge(n, [xa, y_on(edge[j - 1], edge[j], xa)]);
            push_edge(n, [xb, y_on(edge[j - 1], edge[j], xb)]);
        }
        xa = xb;
    }
}

/// The lift over one plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    pub plot: PlotRect,
    pub tilt: Stance,
}

impl Lift {
    pub fn new(plot: PlotRect, tilt: Stance) -> Lift {
        Lift { plot, tilt }
    }

    /// Row `age`'s depth, 0 the front to 1 the back, while a new row arrives (`arrive` < 1: the others step back).
    pub fn depth_of(&self, rows: &Rows, age: usize, arrive: f32) -> f32 {
        let at = if age == 0 {
            0.0
        } else {
            age as f32 - (1.0 - unit(arrive))
        };
        at / (rows.depth() - 1) as f32
    }

    /// The point `u` along a row (0..1), at depth `d`, of value `v`, with the row's own progress `e`: the flat chart's
    /// point at 0 and the relief's at 1, exactly.
    pub fn place(&self, u: f32, d: f32, v: f32, e: f32) -> [f32; 2] {
        let PlotRect { x, y, w, h } = self.plot;
        let flat = [x + u * w, y + h * (1.0 - v)];
        if e <= 0.0 {
            return flat;
        }
        let t = self.tilt;
        let s = 1.0 - (1.0 - t.far) * d;
        let relief = [
            x + w * (0.5 + (u - 0.5) * s),
            y + h - d * t.rise * h - v * t.amp * h * s,
        ];
        if e >= 1.0 {
            return relief;
        }
        [
            flat[0] + (relief[0] - flat[0]) * e,
            flat[1] + (relief[1] - flat[1]) * e,
        ]
    }

    /// The flat chart's polyline of one series: `u` across the plot, the value up it.
    pub fn flat(&self, series: &[f32], out: &mut Vec<[f32; 2]>) {
        out.clear();
        let n = series.len().max(2);
        out.extend(
            series
                .iter()
                .enumerate()
                .map(|(i, v)| self.place(i as f32 / (n - 1) as f32, 0.0, *v, 0.0)),
        );
    }

    /// Row `age`'s whole polyline at `rise` (nothing cut).
    pub fn line(&self, rows: &Rows, age: usize, rise: Rise, out: &mut Vec<[f32; 2]>) {
        out.clear();
        if age >= rows.len() {
            return;
        }
        let d = self.depth_of(rows, age, rise.arrive);
        let e = self.tilt.row_progress(rise.progress, d);
        let grow = if age == 0 { unit(rise.arrive) } else { 1.0 };
        let n = rows.width();
        out.extend(
            rows.row(age)
                .iter()
                .enumerate()
                .map(|(i, v)| self.place(i as f32 / (n - 1) as f32, d, v * grow, e)),
        );
    }

    /// How much the ring lights the ground point `u` along a row at depth `d`: 1 on the ring, 0 past its band.
    pub fn light(&self, ring: GroundRing, u: f32, d: f32) -> f32 {
        if ring.band <= 0.0 {
            return 0.0;
        }
        let (gx, gz) = (u - 0.5, d * self.tilt.deep);
        let dist = (gx * gx + gz * gz).sqrt();
        (1.0 - (dist - ring.radius).abs() / ring.band).max(0.0)
    }

    /// The frame at `rise`: every row's line cut where nearer rows hide it, the ring's lit pieces and the iso lines
    /// at `levels`, in painter's order, into `out`.
    pub fn frame(
        &self,
        rows: &Rows,
        rise: Rise,
        ring: Option<GroundRing>,
        levels: &[f32],
        out: &mut Landscape,
    ) {
        out.points.clear();
        out.runs.clear();
        out.horizon.clear();
        let mut line = std::mem::take(&mut out.line);
        for age in 0..rows.len() {
            self.line(rows, age, rise, &mut line);
            let d = self.depth_of(rows, age, rise.arrive);
            let e = self.tilt.row_progress(rise.progress, d);
            let first = out.runs.len();
            let pen = Pen {
                kind: RunKind::Line,
                age,
                d,
            };
            out.next.clear();
            {
                let (points, runs) = (&mut out.points, &mut out.runs);
                let mut emit = |a: [f32; 2], b: [f32; 2], shown: bool| {
                    pen.piece(points, runs, (a, b), !shown, 0.0)
                };
                sweep(&line, &out.horizon, &mut emit, Some(&mut out.next));
            }
            std::mem::swap(&mut out.horizon, &mut out.next);
            let lines = out.runs.len() - first;
            if let Some(ring) = ring {
                self.light_runs(ring, (age, d, e), first, out);
            }
            // lit before line here, so the reversal below puts each row's line under its light
            out.runs[first..].rotate_left(lines);
            if age + 1 < rows.len() && !levels.is_empty() {
                self.iso_band(rows, age, rise, levels, out);
            }
        }
        out.line = line;
        out.runs.reverse();
    }

    /// The ring's light on row `age`'s shown runs from `first` on: each segment with any light becomes a lit piece.
    fn light_runs(
        &self,
        ring: GroundRing,
        (age, d, e): (usize, f32, f32),
        first: usize,
        out: &mut Landscape,
    ) {
        let PlotRect { x, w, .. } = self.plot;
        let s = 1.0 - (1.0 - self.tilt.far) * d;
        let (den, off) = (1.0 - e + s * e, 0.5 * e * (1.0 - s));
        let u_of = |px: f32| ((px - x) / w - off) / den;
        let pen = Pen {
            kind: RunKind::Lit,
            age,
            d,
        };
        let end = out.runs.len();
        for k in first..end {
            let r = out.runs[k];
            if r.hidden {
                continue;
            }
            for i in r.start..r.end - 1 {
                let (a, b) = (out.points[i], out.points[i + 1]);
                let g = self
                    .light(ring, u_of(a[0]), d)
                    .max(self.light(ring, u_of(b[0]), d));
                if g > 0.0 {
                    pen.piece(&mut out.points, &mut out.runs, (a, b), false, g);
                }
            }
        }
    }

    /// The iso lines between row `age` and the row behind it, cut by the horizon of the rows up to `age`.
    fn iso_band(&self, rows: &Rows, age: usize, rise: Rise, levels: &[f32], out: &mut Landscape) {
        let (near, far) = (rows.row(age), rows.row(age + 1));
        let grow = if age == 0 { unit(rise.arrive) } else { 1.0 };
        let (d0, d1) = (
            self.depth_of(rows, age, rise.arrive),
            self.depth_of(rows, age + 1, rise.arrive),
        );
        let n = rows.width();
        let at = |u: f32, f: f32, level: f32| {
            let d = d0 + (d1 - d0) * f;
            self.place(u, d, level, self.tilt.row_progress(rise.progress, d))
        };
        for (li, &level) in levels.iter().enumerate() {
            let pen = Pen {
                kind: RunKind::Iso(li),
                age,
                d: d0,
            };
            for i in 0..n - 1 {
                let (u0, u1) = (i as f32 / (n - 1) as f32, (i + 1) as f32 / (n - 1) as f32);
                // the cell's corners round it: near left, near right, far right, far left
                let v = [near[i] * grow, near[i + 1] * grow, far[i + 1], far[i]];
                let above = v.map(|c| c >= level);
                if above.iter().all(|a| *a) || above.iter().all(|a| !*a) {
                    continue;
                }
                // each edge's crossing, worked from its near or left end so a shared edge crosses at one point
                let cross = |p: usize, q: usize| -> [f32; 2] {
                    let t = (level - v[p]) / (v[q] - v[p]);
                    match (p, q) {
                        (0, 1) => [u0 + (u1 - u0) * t, 0.0],
                        (1, 2) => [u1, t],
                        (3, 2) => [u0 + (u1 - u0) * t, 1.0],
                        _ => [u0, t],
                    }
                };
                let mut hits = [[0.0f32; 2]; 4];
                let mut k = 0;
                for (p, q) in [(0, 1), (1, 2), (3, 2), (0, 3)] {
                    if above[p] != above[q] {
                        hits[k] = cross(p, q);
                        k += 1;
                    }
                }
                let mut segs = [(0, 1), (2, 3)];
                if k == 4 {
                    let centre = v.iter().sum::<f32>() * 0.25 >= level;
                    if centre != above[0] {
                        segs = [(3, 0), (1, 2)];
                    }
                }
                for &(a, b) in segs.iter().take(k / 2) {
                    let (pa, pb) = (
                        at(hits[a][0], hits[a][1], level),
                        at(hits[b][0], hits[b][1], level),
                    );
                    let seg = if pa[0] <= pb[0] { [pa, pb] } else { [pb, pa] };
                    let (points, runs) = (&mut out.points, &mut out.runs);
                    let mut emit = |a: [f32; 2], b: [f32; 2], shown: bool| {
                        if shown {
                            pen.piece(points, runs, (a, b), false, 0.0);
                        }
                    };
                    sweep(&seg, &out.horizon, &mut emit, None);
                }
            }
        }
    }
}
