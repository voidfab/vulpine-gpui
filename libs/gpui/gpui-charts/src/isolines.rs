//! Height lines over a grid (isolines, marching squares): a grid of values and a level in, stitched polylines out.
//!
//! - [`trace`]: the lines where the field crosses one level. Each cell's corners are cut against the level; a crossing
//!   sits on a cell edge where the field, read linearly along that edge, equals the level. The pieces are stitched
//!   into long lines, each either closed (it ends where it began) or running from the grid's border to its border.
//!   The two saddle cells are settled by the cell's mean, the same way at every level, so lines of different levels
//!   never cross. Every line keeps the higher ground on its right (x right, y down).
//! - [`LevelLadder`] and [`LevelSet`]: a ladder of levels (a base, a step, every fifth one heavy) traced once and kept, the
//!   set a map draws and caches; a live level (a water line) is one [`trace`] a frame.
//! - [`LevelSet::anchors`] and [`place_along`]: where a heavy line's height is written: points along it where it is
//!   straightest, with the angle the text runs at (upright) and the way uphill. Positions and angles only; the caller
//!   draws the text.
//!
//! Numbers in, numbers out: no GPUI, no vulpine type. MIT OR Apache-2.0.

/// A point in world units: `cell` units between grid samples, the first sample at the origin, x right and y down.
type P2 = [f64; 2];

/// Values on a `w` by `h` grid, row by row (`values[j * w + i]`), `cell` world units apart. A NaN reads as below every
/// level.
#[derive(Clone, Copy, Debug)]
pub struct HeightGrid<'a> {
    pub w: usize,
    pub h: usize,
    pub values: &'a [f32],
    pub cell: f64,
}

/// The most rungs [`LevelLadder::rungs`] answers: past this a ladder is finer than anything drawn from it.
pub(crate) const RUNGS_MAX: i64 = 10_000;

/// The most places tried along one line for its heights: past this the text is far smaller than its line.
const PLACES_MAX: f64 = 50_000.0;

/// How far a rung found by division may be off, in rungs, before the numbers cannot hold the ladder.
const RUNG_NUDGES: usize = 64;

/// `rung` moved by `by` while `off` says so; `None` when [`RUNG_NUDGES`] moves do not settle it (a step too small for
/// the heights: adding it changes nothing).
pub(crate) fn nudge(mut rung: i64, by: i64, off: impl Fn(i64) -> bool) -> Option<i64> {
    for _ in 0..RUNG_NUDGES {
        if !off(rung) {
            return Some(rung);
        }
        rung = rung.saturating_add(by);
    }
    (!off(rung)).then_some(rung)
}

impl<'a> HeightGrid<'a> {
    /// The grid, if `values` holds `w * h` samples and the grid has at least one cell.
    pub fn new(w: usize, h: usize, values: &'a [f32], cell: f64) -> Option<HeightGrid<'a>> {
        (w >= 2 && h >= 2 && values.len() == w * h && cell > 0.0).then_some(HeightGrid {
            w,
            h,
            values,
            cell,
        })
    }

    /// Whether the fields add up, as [`HeightGrid::new`] checks: a grid built by hand may not.
    pub(crate) fn is_sound(&self) -> bool {
        self.w >= 2
            && self.h >= 2
            && self
                .w
                .checked_mul(self.h)
                .is_some_and(|n| self.values.len() >= n)
    }

    pub fn at(&self, i: usize, j: usize) -> f32 {
        self.values[j * self.w + i]
    }

    /// The world rectangle the grid spans: its far corner.
    pub fn extent(&self) -> P2 {
        [
            self.w.saturating_sub(1) as f64 * self.cell,
            self.h.saturating_sub(1) as f64 * self.cell,
        ]
    }

    /// The value at a world point, read bilinearly; `None` outside the grid, and for a grid whose `values`
    /// do not fill it.
    pub fn sample(&self, p: P2) -> Option<f32> {
        if !self.is_sound() {
            return None;
        }
        let (fx, fy) = (p[0] / self.cell, p[1] / self.cell);
        if !(fx >= 0.0 && fy >= 0.0 && fx <= (self.w - 1) as f64 && fy <= (self.h - 1) as f64) {
            return None;
        }
        let i = (fx.floor() as usize).min(self.w - 2);
        let j = (fy.floor() as usize).min(self.h - 2);
        let (tx, ty) = ((fx - i as f64) as f32, (fy - j as f64) as f32);
        let (a, b, c, d) = (
            self.at(i, j),
            self.at(i + 1, j),
            self.at(i, j + 1),
            self.at(i + 1, j + 1),
        );
        Some(a + (b - a) * tx + (c - a) * ty + (a - b - c + d) * tx * ty)
    }

    /// The lowest and highest finite values.
    pub fn range(&self) -> (f32, f32) {
        self.values
            .iter()
            .filter(|v| v.is_finite())
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(*v), hi.max(*v))
            })
    }
}

/// One height line: closed (its last point is its first) or running from the border to the border.
#[derive(Clone, Debug, PartialEq)]
pub struct Isoline {
    pub level: f32,
    pub closed: bool,
    pub points: Vec<P2>,
}

impl Isoline {
    /// The line's length, world units.
    pub fn length(&self) -> f64 {
        self.points.windows(2).map(|w| dist(w[0], w[1])).sum()
    }
}

fn dist(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// No edge.
const NONE: u32 = u32::MAX;

/// The lines where the field crosses `level`, stitched (none for a grid whose `values` do not fill it).
pub fn trace(grid: &HeightGrid, level: f32) -> Vec<Isoline> {
    if !grid.is_sound() {
        return Vec::new();
    }
    let (w, h, v) = (grid.w, grid.h, grid.values);
    let n = 2 * w * h;
    // a crossing lies on a grid edge: across (i, j)-(i+1, j) is 2(j w + i), down (i, j)-(i, j+1) one more. Each piece
    // runs from one crossed edge to another with the higher corners on its right, so every crossed edge inside the
    // grid is left by one piece and entered by one: `next` is the edge each piece leaves for
    let mut next = vec![NONE; n];
    let mut entered = vec![false; n];
    let mut link = |from: usize, to: usize| {
        next[from] = to as u32;
        entered[to] = true;
    };
    for j in 0..h - 1 {
        for i in 0..w - 1 {
            let k = j * w + i;
            let (a, b, c, d) = (v[k], v[k + 1], v[k + w + 1], v[k + w]);
            let case = usize::from(a > level)
                | usize::from(b > level) << 1
                | usize::from(c > level) << 2
                | usize::from(d > level) << 3;
            if case == 0 || case == 15 {
                continue;
            }
            let (t, r, btm, l) = (2 * k, 2 * (k + 1) + 1, 2 * (k + w), 2 * k + 1);
            // a saddle is settled by the cell's mean, the same way at every level
            let middle = (a + b + c + d) * 0.25 > level;
            match case {
                1 => link(t, l),
                2 => link(r, t),
                3 => link(r, l),
                4 => link(btm, r),
                5 if middle => {
                    link(t, r);
                    link(btm, l);
                }
                5 => {
                    link(t, l);
                    link(btm, r);
                }
                6 => link(btm, t),
                7 => link(btm, l),
                8 => link(l, btm),
                9 => link(t, btm),
                10 if middle => {
                    link(l, t);
                    link(r, btm);
                }
                10 => {
                    link(r, t);
                    link(l, btm);
                }
                11 => link(r, btm),
                12 => link(l, r),
                13 => link(t, r),
                _ => link(l, t),
            }
        }
    }
    let lv = f64::from(level);
    let point = |e: usize| -> P2 {
        let (k, down) = (e / 2, e % 2 == 1);
        let (i, j) = ((k % w) as f64, (k / w) as f64);
        let (a, b) = (
            f64::from(v[k]),
            f64::from(v[if down { k + w } else { k + 1 }]),
        );
        let t = (lv - a) / (b - a);
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.5
        };
        if down {
            [i * grid.cell, (j + t) * grid.cell]
        } else {
            [(i + t) * grid.cell, j * grid.cell]
        }
    };
    // follow a line from `start`, using up its pieces
    let follow = |start: usize, next: &mut [u32]| -> Isoline {
        let mut points = vec![point(start)];
        let (mut at, mut closed) = (start, false);
        loop {
            let to = next[at];
            next[at] = NONE;
            if to == NONE {
                break;
            }
            let to = to as usize;
            points.push(point(to));
            if to == start {
                closed = true;
                break;
            }
            at = to;
        }
        Isoline {
            level,
            closed,
            points,
        }
    };
    let mut lines = Vec::new();
    // the runs that start on the border (an edge left and never entered), then the rings
    for e in 0..n {
        if next[e] != NONE && !entered[e] {
            lines.push(follow(e, &mut next));
        }
    }
    for e in 0..n {
        if next[e] != NONE {
            lines.push(follow(e, &mut next));
        }
    }
    lines
}

/// A ladder of levels: `base + k * step` for whole `k`, every `heavy_every`th one (counting from `base`) heavy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelLadder {
    pub base: f32,
    pub step: f32,
    pub heavy_every: u32,
}

impl LevelLadder {
    /// The rung `k` of a level (`(level - base) / step`, rounded).
    pub fn rung(&self, level: f32) -> i64 {
        ((level - self.base) / self.step).round() as i64
    }

    pub fn level(&self, rung: i64) -> f32 {
        self.base + rung as f32 * self.step
    }

    pub fn is_heavy(&self, rung: i64) -> bool {
        self.heavy_every > 0 && rung.rem_euclid(i64::from(self.heavy_every)) == 0
    }

    /// The rungs strictly between `lo` and `hi`, the lowest 10,000 of them at most; none when the step is too small for
    /// the heights to tell one rung from the next.
    pub fn rungs(&self, lo: f32, hi: f32) -> std::ops::RangeInclusive<i64> {
        self.rungs_between(lo, hi)
            .unwrap_or(std::ops::RangeInclusive::new(1, 0))
    }

    fn rungs_between(&self, lo: f32, hi: f32) -> Option<std::ops::RangeInclusive<i64>> {
        let sound = self.step > 0.0
            && [self.base, self.step, lo, hi].iter().all(|v| v.is_finite())
            && lo < hi;
        if !sound {
            return None;
        }
        let first = ((lo - self.base) / self.step).floor() as i64;
        let first = nudge(first, 1, |k| self.level(k) <= lo)?;
        let first = nudge(first, -1, |k| self.level(k.saturating_sub(1)) > lo)?;
        let last = ((hi - self.base) / self.step).ceil() as i64;
        let last = nudge(last, -1, |k| self.level(k) >= hi)?;
        let last = nudge(last, 1, |k| self.level(k.saturating_add(1)) < hi)?;
        Some(first..=last.min(first.saturating_add(RUNGS_MAX - 1)))
    }
}

/// One level of a [`LevelSet`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsoLevel {
    pub value: f32,
    /// Its rung on the ladder.
    pub rung: i64,
    pub heavy: bool,
}

/// A line of a [`LevelSet`], with the index of its level.
#[derive(Clone, Debug, PartialEq)]
pub struct SetLine {
    pub level: u32,
    pub line: Isoline,
}

/// Every level of a ladder that the field crosses, traced once: the set a map keeps and draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelSet {
    pub levels: Vec<IsoLevel>,
    /// The lines, level by level from the lowest up.
    pub lines: Vec<SetLine>,
}

/// Where a height is written along a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelRule {
    /// The text's length, world units: the stretch of line it sits on.
    pub span: f64,
    /// Arc length between two heights written on one line, world units.
    pub spacing: f64,
    /// World units kept between any two anchors (of any lines).
    pub clear: f64,
    /// The least straightness (the chord over the stretch's arc, less its widest bend off the chord over the span)
    /// a stretch needs to carry text.
    pub min_straightness: f64,
    pub max_per_line: usize,
}

impl Default for LabelRule {
    fn default() -> LabelRule {
        LabelRule {
            span: 40.0,
            spacing: 400.0,
            clear: 60.0,
            min_straightness: 0.9,
            max_per_line: 3,
        }
    }
}

/// A place along a line to write on: the middle of the straightest stretch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelSpot {
    pub at: P2,
    /// The direction the text runs, radians from +x toward +y, in (-pi/2, pi/2] so it reads upright.
    pub angle: f32,
    /// A unit vector toward the higher ground.
    pub uphill: [f32; 2],
    /// How straight the stretch is, 1 for a straight one.
    pub straightness: f32,
    /// Its arc position along the line, world units.
    pub along: f64,
}

/// A height to write: a [`LabelSpot`] on line `line` (an index into [`LevelSet::lines`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelAnchor {
    pub line: u32,
    pub level: u32,
    pub spot: LabelSpot,
}

/// The straightest stretches of `span` along `points` (a closed line wraps), at most `rule.max_per_line`, each at
/// least `rule.spacing` of arc from the others and `rule.min_straightness` straight; the straightest first. The line
/// keeps the higher ground on its right.
pub fn place_along(points: &[P2], closed: bool, rule: &LabelRule) -> Vec<LabelSpot> {
    if points.len() < 2 || rule.span.is_nan() || rule.span <= 0.0 || rule.max_per_line == 0 {
        return Vec::new();
    }
    let mut cum = Vec::with_capacity(points.len());
    let mut total = 0.0;
    cum.push(0.0);
    for s in points.windows(2) {
        total += dist(s[0], s[1]);
        cum.push(total);
    }
    let half = rule.span * 0.5;
    if !total.is_finite() || total < rule.span * if closed { 1.5 } else { 1.0 } {
        return Vec::new();
    }
    let wrap = |s: f64| {
        if closed {
            s.rem_euclid(total)
        } else {
            s.clamp(0.0, total)
        }
    };
    let at = |s: f64| -> P2 {
        let s = wrap(s);
        let i = cum.partition_point(|c| *c <= s).clamp(1, cum.len() - 1) - 1;
        let seg = (cum[i + 1] - cum[i]).max(1e-12);
        let t = ((s - cum[i]) / seg).clamp(0.0, 1.0);
        let (a, b) = (points[i], points[i + 1]);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };
    // the vertices strictly inside the arc lo..hi (no wrap)
    let inside = |lo: f64, hi: f64| {
        let a = cum.partition_point(|c| *c <= lo);
        let b = cum.partition_point(|c| *c < hi);
        a..b.max(a)
    };
    let score = |s: f64, half: f64| -> (f64, P2, P2) {
        let (a, b) = (at(s - half), at(s + half));
        let chord = dist(a, b);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let off = |p: &P2| ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / chord.max(1e-12);
        let (lo, hi) = (s - half, s + half);
        let mut ranges = vec![inside(lo.max(0.0), hi.min(total))];
        if closed && lo < 0.0 {
            ranges.push(inside(lo + total, total));
        }
        if closed && hi > total {
            ranges.push(inside(0.0, hi - total));
        }
        let bend = ranges
            .into_iter()
            .flatten()
            .map(|i| off(&points[i]))
            .fold(0.0, f64::max);
        ((chord - bend) / (2.0 * half), a, b)
    };
    let step = (rule.span / 8.0).max(total / PLACES_MAX);
    let (from, to) = if closed {
        (0.0, total)
    } else {
        (half, total - half)
    };
    // (straightness, over twice the span, arc position, the stretch's ends)
    let mut candidates: Vec<(f64, f64, f64, P2, P2)> = Vec::new();
    let mut s = from;
    while s <= to + 1e-9 && !(closed && s >= total) {
        let (q, a, b) = score(s, half);
        if q >= rule.min_straightness {
            candidates.push((q, score(s, rule.span).0, s, a, b));
        }
        s += step;
    }
    // the straightest first (to a thousandth); of equals, the one whose wider stretch is straighter, so the text sits
    // inside a straight run rather than at its edge
    let key = |q: f64| (q * 1000.0).round();
    candidates.sort_by(|x, y| {
        key(y.0)
            .total_cmp(&key(x.0))
            .then(y.1.total_cmp(&x.1))
            .then(x.2.total_cmp(&y.2))
    });
    let apart = |x: f64, y: f64| {
        let d = (x - y).abs();
        if closed {
            d.min(total - d)
        } else {
            d
        }
    };
    let mut spots: Vec<LabelSpot> = Vec::new();
    for (q, _, s, a, b) in candidates {
        if spots.len() >= rule.max_per_line {
            break;
        }
        if spots.iter().any(|p| apart(p.along, s) < rule.spacing) {
            continue;
        }
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-12);
        let (tx, ty) = (dx / len, dy / len);
        let mut angle = ty.atan2(tx);
        if angle > std::f64::consts::FRAC_PI_2 {
            angle -= std::f64::consts::PI;
        } else if angle <= -std::f64::consts::FRAC_PI_2 {
            angle += std::f64::consts::PI;
        }
        spots.push(LabelSpot {
            at: at(s),
            angle: angle as f32,
            // the higher ground is on the line's right (x right, y down)
            uphill: [-ty as f32, tx as f32],
            straightness: q as f32,
            along: s,
        });
    }
    spots
}

impl LevelSet {
    /// Traces every rung of `ladder` strictly inside the field's range, lowest first.
    pub fn build(grid: &HeightGrid, ladder: &LevelLadder) -> LevelSet {
        let (lo, hi) = grid.range();
        LevelSet::build_between(grid, ladder, lo, hi)
    }

    /// As [`LevelSet::build`], for the levels strictly between `lo` and `hi` only (a map's land above its sea level,
    /// say): the others are never traced.
    pub fn build_between(grid: &HeightGrid, ladder: &LevelLadder, lo: f32, hi: f32) -> LevelSet {
        let (g_lo, g_hi) = grid.range();
        let levels: Vec<IsoLevel> = ladder
            .rungs(lo.max(g_lo), hi.min(g_hi))
            .map(|rung| IsoLevel {
                value: ladder.level(rung),
                rung,
                heavy: ladder.is_heavy(rung),
            })
            .collect();
        let lines = levels
            .iter()
            .enumerate()
            .flat_map(|(k, l)| {
                trace(grid, l.value).into_iter().map(move |line| SetLine {
                    level: k as u32,
                    line,
                })
            })
            .collect();
        LevelSet { levels, lines }
    }

    /// The heights to write: spots on the heavy lines (`rule`), the longest lines first, none within `rule.clear` of
    /// another.
    pub fn anchors(&self, rule: &LabelRule) -> Vec<LabelAnchor> {
        let mut heavy: Vec<(usize, f64)> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, s)| self.levels.get(s.level as usize).is_some_and(|l| l.heavy))
            .map(|(k, s)| (k, s.line.length()))
            .collect();
        heavy.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut out: Vec<LabelAnchor> = Vec::new();
        for (k, _) in heavy {
            let s = &self.lines[k];
            for spot in place_along(&s.line.points, s.line.closed, rule) {
                if out.iter().all(|a| dist(a.spot.at, spot.at) >= rule.clear) {
                    out.push(LabelAnchor {
                        line: k as u32,
                        level: s.level,
                        spot,
                    });
                }
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "isolines_tests.rs"]
mod tests;
