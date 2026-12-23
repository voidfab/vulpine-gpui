//! Where a reticle goes: the frames laid out round the target's box, and the place its readout takes, clear of the
//! boxes it is told to keep off.

use std::f32::consts::FRAC_PI_4;

use super::{ReticleSpec, GAP, TICK_LEN};

/// The stem: where it leaves the ring (radians off the horizontal), its diagonal run and its level run, px.
const STEM_ANGLE: f32 = 0.7;
const STEM_DIAG: f32 = 14.0;
const STEM_RUN: f32 = 16.0;
/// The label's gap from the stem's end, px.
const LABEL_GAP: f32 = 4.0;

/// A reticle laid out round one target: everything [`PiecePose::outline`] needs, in the host's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReticleFit {
    /// The target's box, `[x, y, w, h]`.
    pub target: [f32; 4],
    pub centre: [f32; 2],
    /// The brackets' corners' half extents.
    pub brackets: [f32; 2],
    /// The hexagon's box half extents, and how far its points stand past the box's ends.
    pub hexagon: [f32; 2],
    pub tip: f32,
    /// The ring's semi-axes.
    pub ring: [f32; 2],
    /// The stem's quadrant: `+1` right or down, `-1` left or up.
    pub side: [f32; 2],
    /// The stem's three points (on the ring, the elbow, the end) and the label's box.
    pub stem: [[f32; 2]; 3],
    pub label: [f32; 4],
    /// The bracket length, px.
    pub arm: f32,
    /// The margins were cut (1 none, 0.5 the least) to keep the frames inside the bounds.
    pub squeeze: f32,
    /// How far the stem runs: 1 its usual run, more when only a longer one clears the boxes to avoid.
    pub reach: f32,
    /// The area of the label's box over the boxes to avoid (0: clear of them all).
    pub overlap: f32,
    /// The ring, the arc, the stem and the label are all inside the bounds.
    pub in_bounds: bool,
}

impl ReticleFit {
    /// The box everything at home covers, `[x0, y0, x1, y1]`.
    pub fn extent(&self) -> [f32; 4] {
        let [cx, cy] = self.centre;
        let r = [
            self.ring[0] + GAP * 0.5 + TICK_LEN,
            self.ring[1] + GAP * 0.5 + TICK_LEN,
        ];
        let mut e = [cx - r[0], cy - r[1], cx + r[0], cy + r[1]];
        let l = self.label;
        e[0] = e[0].min(l[0]);
        e[1] = e[1].min(l[1]);
        e[2] = e[2].max(l[0] + l[2]);
        e[3] = e[3].max(l[1] + l[3]);
        for p in self.stem {
            e[0] = e[0].min(p[0]);
            e[1] = e[1].min(p[1]);
            e[2] = e[2].max(p[0]);
            e[3] = e[3].max(p[1]);
        }
        e
    }
}

/// The stem's runs, shortest first: a longer one is taken only when no side clears the boxes with a shorter.
const REACHES: [f32; 3] = [1.0, 1.7, 2.4];
/// The stem's sides in the order they are tried: up-right, down-right, up-left, down-left.
const STEM_SIDES: [[f32; 2]; 4] = [[1.0, -1.0], [1.0, 1.0], [-1.0, -1.0], [-1.0, 1.0]];
/// The room a new place for the label has round it, px, when some place has it.
const CLEARANCE: f32 = 5.0;
/// With no clear place, another takes over only when it covers this share of the held one's area or less, and is less
/// by this area.
const BETTER: f32 = 0.75;
const BETTER_AREA: f32 = 40.0;
/// The most the frames' margins are cut to stay inside the bounds.
const LEAST_SQUEEZE: f32 = 0.5;

/// The frame that clears `target` (`[x, y, w, h]`) by `spec`'s margin and stays inside `bounds`: the margins are cut
/// (to half at most) just as far as the frames need, and the stem takes the first of up-right, down-right, up-left,
/// down-left that keeps its label inside. When none does, the label is moved inside the bounds along with the stem's
/// end; `in_bounds` says whether everything fits.
pub fn fit(target: [f32; 4], bounds: [f32; 4], spec: &ReticleSpec) -> ReticleFit {
    fit_clear(target, bounds, spec, &[], None)
}

/// [`fit`], with the label kept off `avoid` (`[x, y, w, h]` each): it takes the first side that covers none of them (a
/// longer stem when only that clears), else the place that covers the least. With the fit it `held` last, it stays on
/// that side while the label is clear there, and with no clear side until another covers plainly less, so a target
/// trembling on a boundary never flickers its label from side to side.
pub fn fit_clear(
    target: [f32; 4],
    bounds: [f32; 4],
    spec: &ReticleSpec,
    avoid: &[[f32; 4]],
    held: Option<&ReticleFit>,
) -> ReticleFit {
    let held = held.map(|h| (h.side, h.reach));
    place(target, bounds, spec, avoid, held)
}

/// A place for the stem and its label: the side and the stem's run.
pub(super) type Seat = ([f32; 2], f32);

/// How good a place is: its class, and within a class the lower number.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(super) enum Merit {
    /// Clear of every box with room round the label, the stem clear too.
    Roomy,
    Clear,
    /// The area covered.
    Covers(f32),
    /// The label had to be moved this far to be inside the bounds.
    Moved(f32),
}

pub(super) fn place(
    target: [f32; 4],
    bounds: [f32; 4],
    spec: &ReticleSpec,
    avoid: &[[f32; 4]],
    held: Option<Seat>,
) -> ReticleFit {
    let squeeze = squeeze_for(target, bounds, spec);
    let at = |seat| seated(target, bounds, spec, avoid, squeeze, seat);
    let mut best: Option<(Merit, ReticleFit)> = None;
    'tries: for reach in REACHES {
        for side in STEM_SIDES {
            let (m, f) = at((side, reach));
            if best.as_ref().is_none_or(|(b, _)| m < *b) {
                best = Some((m, f));
            }
            if m == Merit::Roomy {
                break 'tries;
            }
        }
    }
    let (best_merit, best_fit) = best.expect("twelve places tried");
    let Some((merit, fit)) = held.map(at) else {
        return best_fit;
    };
    let holds = match (merit, best_merit) {
        (Merit::Roomy | Merit::Clear, _) => true,
        (Merit::Covers(h), Merit::Covers(b)) => b > h * BETTER || h - b < BETTER_AREA,
        (Merit::Moved(h), Merit::Moved(b)) => h - b < CLEARANCE,
        _ => false,
    };
    if holds {
        fit
    } else {
        best_fit
    }
}

/// How far the margins are cut (1 none) so the ring and its ticks stay inside `bounds`: a continuous function of where
/// the target is, so the frames never pop as it nears an edge.
pub(super) fn squeeze_for(target: [f32; 4], bounds: [f32; 4], spec: &ReticleSpec) -> f32 {
    let root2 = std::f32::consts::SQRT_2;
    let half = [target[2].max(0.0) * 0.5, target[3].max(0.0) * 0.5];
    let mut s: f32 = 1.0;
    for i in 0..2 {
        let c = target[i] + half[i];
        let room = (c - bounds[i]).min(bounds[i] + bounds[i + 2] - c);
        // the layout's own sum: root2 (half + margin s + GAP s) + GAP s, then the ticks
        let fixed = root2 * half[i] + GAP * 0.5 + TICK_LEN;
        let per = root2 * (spec.margin.max(spec.line) + GAP) + GAP;
        // a hair under, so rounding never leaves the ring a sliver outside
        s = s.min((room - fixed) / per - 1e-3);
    }
    s.max(LEAST_SQUEEZE)
}

/// The layout at one place: the label moved inside the bounds if it must be, its cover counted, and its merit.
pub(super) fn seated(
    target: [f32; 4],
    bounds: [f32; 4],
    spec: &ReticleSpec,
    avoid: &[[f32; 4]],
    squeeze: f32,
    (side, reach): Seat,
) -> (Merit, ReticleFit) {
    let mut f = layout(target, spec, squeeze, side, reach);
    let l = f.label;
    // the label (and the stem's end with it) moved inside the bounds
    let nx = l[0].clamp(bounds[0], (bounds[0] + bounds[2] - l[2]).max(bounds[0]));
    let ny = l[1].clamp(bounds[1], (bounds[1] + bounds[3] - l[3]).max(bounds[1]));
    let (dx, dy) = (nx - l[0], ny - l[1]);
    let moved = dx.abs() + dy.abs();
    if moved > 0.0 {
        f.label = [nx, ny, l[2], l[3]];
        f.stem[2] = [f.stem[2][0] + dx, f.stem[2][1] + dy];
    }
    f.overlap = avoid.iter().map(|b| shared_area(f.label, *b)).sum();
    let e = f.extent();
    f.in_bounds = moved == 0.0
        && e[0] >= bounds[0]
        && e[1] >= bounds[1]
        && e[2] <= bounds[0] + bounds[2]
        && e[3] <= bounds[1] + bounds[3];
    let merit = if moved > 0.0 {
        Merit::Moved(moved)
    } else if f.overlap > 0.0 {
        Merit::Covers(f.overlap)
    } else {
        let [x, y, w, h] = f.label;
        let c = CLEARANCE;
        let roomy = [x - c, y - c, w + 2.0 * c, h + 2.0 * c];
        let tight = avoid.iter().any(|b| {
            shared_area(roomy, *b) > 0.0
                || segment_meets(f.stem[0], f.stem[1], *b)
                || segment_meets(f.stem[1], f.stem[2], *b)
        });
        if tight {
            Merit::Clear
        } else {
            Merit::Roomy
        }
    };
    (merit, f)
}

/// The area two `[x, y, w, h]` boxes share.
fn shared_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    w.max(0.0) * h.max(0.0)
}

/// Whether the segment `a`-`b` meets the box `[x, y, w, h]` (clipped against its four edges).
fn segment_meets(a: [f32; 2], b: [f32; 2], bx: [f32; 4]) -> bool {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for i in 0..2 {
        let d = b[i] - a[i];
        let (lo, hi) = (bx[i] - a[i], bx[i] + bx[i + 2] - a[i]);
        if d == 0.0 {
            if lo > 0.0 || hi < 0.0 {
                return false;
            }
        } else {
            t0 = t0.max((lo / d).min(hi / d));
            t1 = t1.min((lo / d).max(hi / d));
        }
    }
    t0 <= t1
}

pub(super) fn layout(
    target: [f32; 4],
    spec: &ReticleSpec,
    squeeze: f32,
    side: [f32; 2],
    reach: f32,
) -> ReticleFit {
    let [x, y, w, h] = target;
    let (a, b) = (w.max(0.0) * 0.5, h.max(0.0) * 0.5);
    let centre = [x + a, y + b];
    let m = spec.margin.max(spec.line) * squeeze;
    let brackets = [a + m, b + m];
    let hexagon = [brackets[0] + GAP * squeeze, brackets[1] + GAP * squeeze];
    // the points stand out at most 0.4 of the half width, so the ring through the box's corners still holds them
    let tip = (0.4 * hexagon[0]).min(0.6 * hexagon[1]);
    let ring = [
        hexagon[0] * std::f32::consts::SQRT_2 + GAP * squeeze,
        hexagon[1] * std::f32::consts::SQRT_2 + GAP * squeeze,
    ];
    let arm = (0.45 * brackets[0].min(brackets[1])).clamp(3.0, 14.0);
    // the stem leaves the ring at STEM_ANGLE off the horizontal on its side, runs out on the diagonal, then level
    let s0 = [
        centre[0] + side[0] * ring[0] * STEM_ANGLE.cos(),
        centre[1] + side[1] * ring[1] * STEM_ANGLE.sin(),
    ];
    let s1 = [
        s0[0] + side[0] * reach * STEM_DIAG * FRAC_PI_4.cos(),
        s0[1] + side[1] * reach * STEM_DIAG * FRAC_PI_4.sin(),
    ];
    let s2 = [s1[0] + side[0] * STEM_RUN, s1[1]];
    let [lw, lh] = spec.label;
    let lx = if side[0] > 0.0 {
        s2[0] + LABEL_GAP
    } else {
        s2[0] - LABEL_GAP - lw
    };
    ReticleFit {
        target,
        centre,
        brackets,
        hexagon,
        tip,
        ring,
        side,
        stem: [s0, s1, s2],
        label: [lx, s2[1] - lh * 0.5, lw, lh],
        arm,
        squeeze,
        reach,
        overlap: 0.0,
        in_bounds: false,
    }
}
