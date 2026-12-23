//! The land rises: a flat map's ground lifted off the page, first as a stack of flat slabs cut along the map's height
//! lines, then eased into the smooth land between them.
//!
//! - [`LiftMesh`]: a height grid cut along a ladder of levels. Each piece of ground carries two heights, its slab's
//!   level and the field's own, so one mesh is the flat map, the terraces and the smooth land. Where two slabs meet
//!   stands a wall, and its top edge is the height line itself.
//! - [`rise`]: a point's height for one progress: 0 flat, [`TERRACED`] every slab at its level, 1 the height field.
//!   The slabs go up as one sheet and each stops at its own level, the lowest first; then the steps fill in, and a wall
//!   closes to nothing on its height line, which never moves again.
//! - [`LiftSpec::camera`] and [`LiftCamera`]: the same progress tips the camera from straight down (where it is
//!   [`Camera`], the flat map's, exactly) and moves it in toward a focus.
//! - [`LiftMesh::surface_point`] and [`LiftMesh::drape`]: a map position, or a road, on the drawn ground.
//! - [`TerrainLift`]: the three stops on one critically damped spring, and the hand that turns the land. At rest it asks
//!   for no frame.
//!
//! World axes are the map's (x right, y down) with z up. Numbers in, numbers out: no GPUI, no renderer, no vulpine
//! type. MIT OR Apache-2.0.

use std::collections::{HashMap, VecDeque};

use vulpine_gpui_motion::easing::smoothstep_f64;
use vulpine_gpui_motion::{Spring, SpringConfig};

use crate::isolines::{nudge, HeightGrid, LevelLadder, RUNGS_MAX};
use crate::map_view::{Camera, P2};

/// A world point: the map's x and y, and z up.
pub type LiftPoint = [f64; 3];

/// The progress at which every slab stands at its level.
pub const TERRACED: f64 = 0.5;

/// The most points one stretch of a draped line is cut into.
const DRAPE_MAX: f64 = 10_000.0;

/// Where the land rests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LiftStop {
    #[default]
    Flat,
    Terraced,
    Smooth,
}

impl LiftStop {
    pub const fn progress(self) -> f64 {
        match self {
            LiftStop::Flat => 0.0,
            LiftStop::Terraced => TERRACED,
            LiftStop::Smooth => 1.0,
        }
    }

    /// The stop after this one: flat, terraced, smooth, flat.
    pub const fn next(self) -> LiftStop {
        match self {
            LiftStop::Flat => LiftStop::Terraced,
            LiftStop::Terraced => LiftStop::Smooth,
            LiftStop::Smooth => LiftStop::Flat,
        }
    }
}

/// A point of the ground: its slab (-1 below the base), its slab's level and the field's height there, height units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiftVertex {
    pub at: [f32; 2],
    pub band: i32,
    pub level: f32,
    pub height: f32,
}

/// The ground as triangles, cut along every level of a ladder.
#[derive(Clone, Debug)]
pub struct LiftMesh {
    pub vertices: Vec<LiftVertex>,
    /// The slabs' tops.
    pub tops: Vec<[u32; 3]>,
    /// The walls between slabs.
    pub walls: Vec<[u32; 3]>,
    /// The walls' top edges: the height lines, piece by piece.
    pub edges: Vec<[u32; 2]>,
    /// The highest slab's level.
    pub top: f32,
    pub ladder: LevelLadder,
    w: usize,
    h: usize,
    cell: f64,
    values: Vec<f32>,
}

/// A slab goes up with the sheet until this near its level (as a share of it), then eases onto it.
const EASE_FROM: f64 = 0.8;
const EASE_TO: f64 = 2.0 - EASE_FROM;

/// How high a slab bound for `level` stands when the sheet stands at `sheet`: on the sheet, then a soft landing. Worked
/// from the sheet itself, so slabs still on it stand at one height to the last bit.
fn landed(sheet: f64, level: f64) -> f64 {
    let from = EASE_FROM * level;
    if sheet <= from {
        sheet.max(0.0)
    } else if sheet < EASE_TO * level {
        sheet - (sheet - from).powi(2) / (2.0 * (EASE_TO - EASE_FROM) * level)
    } else {
        level
    }
}

/// The height (height units over the ladder's base) of a point whose slab stands at `level` and whose field height is
/// `height`, both over the base, at progress `p`; `top` is the highest slab's level.
pub fn rise(level: f32, height: f32, top: f32, p: f64) -> f32 {
    if p >= 1.0 {
        height
    } else if p >= TERRACED {
        let s = smoothstep_f64(0.0, 1.0, (p - TERRACED) / (1.0 - TERRACED));
        level + (height - level) * s as f32
    } else if level > 0.0 {
        let sheet = p / TERRACED * EASE_TO * f64::from(top);
        landed(sheet, f64::from(level)) as f32
    } else {
        0.0
    }
}

/// A corner of a grid triangle, or a point of one of its cut edges.
#[derive(Clone, Copy)]
struct Corner {
    at: P2,
    h: f32,
}

/// Where the edge `a`-`b` crosses `level`: worked from its lower end, so both triangles of an edge find the same point.
fn cross(a: Corner, b: Corner, level: f32) -> Corner {
    let (lo, hi) = if a.h <= b.h { (a, b) } else { (b, a) };
    let t = f64::from((level - lo.h) / (hi.h - lo.h));
    Corner {
        at: [
            lo.at[0] + (hi.at[0] - lo.at[0]) * t,
            lo.at[1] + (hi.at[1] - lo.at[1]) * t,
        ],
        h: level,
    }
}

/// The part of a convex piece over `level` (`over`), or the part that is not, and the points where it was cut.
fn cut(piece: &[Corner], level: f32, over: bool) -> (Vec<Corner>, Vec<Corner>) {
    let mut out = Vec::with_capacity(piece.len() + 2);
    let mut crossed = Vec::with_capacity(2);
    for (i, a) in piece.iter().enumerate() {
        let b = piece[(i + 1) % piece.len()];
        if (a.h > level) == over {
            out.push(*a);
        }
        if (a.h > level) != (b.h > level) {
            let c = cross(*a, b, level);
            out.push(c);
            crossed.push(c);
        }
    }
    (out, crossed)
}

/// The vertices made so far, one for each place in each slab.
#[derive(Default)]
struct Welded {
    vertices: Vec<LiftVertex>,
    seen: HashMap<(i32, [u32; 2]), u32>,
}

impl Welded {
    fn put(&mut self, c: Corner, band: i32, ladder: &LevelLadder) -> u32 {
        let at = [c.at[0] as f32, c.at[1] as f32];
        *self
            .seen
            .entry((band, at.map(f32::to_bits)))
            .or_insert_with(|| {
                self.vertices.push(ground(at, band, c.h, ladder));
                (self.vertices.len() - 1) as u32
            })
    }
}

fn ground(at: [f32; 2], band: i32, h: f32, ladder: &LevelLadder) -> LiftVertex {
    LiftVertex {
        at,
        band,
        level: ladder.level(i64::from(band.max(0))),
        height: h.max(ladder.base),
    }
}

/// The slab a height belongs to: the highest level under it (-1 at the base and below), the ladder's 10,000th at most.
fn band_of(ladder: &LevelLadder, h: f32) -> i32 {
    if h <= ladder.base {
        return -1;
    }
    let near = ladder.rung(h).clamp(-1, RUNGS_MAX);
    let under = nudge(near, -1, |k| ladder.level(k) >= h).unwrap_or(near);
    let k = nudge(under, 1, |k| k < RUNGS_MAX && ladder.level(k + 1) < h).unwrap_or(under);
    k.clamp(-1, RUNGS_MAX) as i32
}

impl LiftMesh {
    /// Cuts `grid` along `ladder`; ground below the ladder's base (and a NaN) is held flat at the base.
    ///
    /// # Panics
    ///
    /// When the ladder's step is not positive, or the grid's `values` do not fill it ([`HeightGrid::new`] refuses such
    /// a grid).
    pub fn build(grid: &HeightGrid, ladder: LevelLadder) -> LiftMesh {
        assert!(ladder.step > 0.0, "a ladder climbs");
        assert!(
            grid.is_sound(),
            "{} values do not fill a {} by {} grid",
            grid.values.len(),
            grid.w,
            grid.h
        );
        let values: Vec<f32> = grid
            .values
            .iter()
            .map(|v| if v.is_finite() { *v } else { ladder.base })
            .collect();
        let corner = |i: usize, j: usize| Corner {
            at: [i as f64 * grid.cell, j as f64 * grid.cell],
            h: values[j * grid.w + i],
        };
        let mut made = Welded::default();
        let (mut tops, mut walls, mut edges) = (vec![], vec![], vec![]);
        for j in 0..grid.h - 1 {
            for i in 0..grid.w - 1 {
                let (a, b) = (corner(i, j), corner(i + 1, j));
                let (c, d) = (corner(i + 1, j + 1), corner(i, j + 1));
                for tri in [[a, c, b], [a, d, c]] {
                    let of = tri.map(|c| band_of(&ladder, c.h));
                    let lo = of[0].min(of[1]).min(of[2]);
                    let hi = of[0].max(of[1]).max(of[2]);
                    let mut rest = tri.to_vec();
                    for band in lo..=hi {
                        // this slab's piece is what is left under the next level
                        let next = ladder.level(i64::from(band) + 1);
                        let (piece, above, foot) = if band < hi {
                            let (above, foot) = cut(&rest, next, true);
                            (cut(&rest, next, false).0, above, foot)
                        } else {
                            (std::mem::take(&mut rest), vec![], vec![])
                        };
                        let ids: Vec<u32> =
                            piece.iter().map(|c| made.put(*c, band, &ladder)).collect();
                        for k in 1..ids.len().saturating_sub(1) {
                            let t = [ids[0], ids[k], ids[k + 1]];
                            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                                tops.push(t);
                            }
                        }
                        // the shore is no wall: the lowest slab lies at the sea's level
                        if let ([p, q], true) = (foot.as_slice(), band >= 0) {
                            let [pf, qf] = [*p, *q].map(|c| made.put(c, band, &ladder));
                            let [pt, qt] = [*p, *q].map(|c| made.put(c, band + 1, &ladder));
                            if pt != qt {
                                walls.push([pf, qf, qt]);
                                walls.push([pf, qt, pt]);
                                edges.push([pt, qt]);
                            }
                        }
                        rest = above;
                    }
                }
            }
        }
        let top = made
            .vertices
            .iter()
            .fold(ladder.base, |t, v| t.max(v.level));
        LiftMesh {
            vertices: made.vertices,
            tops,
            walls,
            edges,
            top,
            ladder,
            w: grid.w,
            h: grid.h,
            cell: grid.cell,
            values,
        }
    }

    /// Vertex `v`'s z at progress `p`, height units over the base.
    pub fn z(&self, v: &LiftVertex, p: f64) -> f32 {
        let b = self.ladder.base;
        rise(v.level - b, v.height - b, self.top - b, p)
    }

    /// The ground under the map point `at`; `None` off the grid.
    pub fn surface(&self, at: P2) -> Option<LiftVertex> {
        let (x, y) = (at[0] / self.cell, at[1] / self.cell);
        if !(x >= 0.0 && y >= 0.0 && x <= (self.w - 1) as f64 && y <= (self.h - 1) as f64) {
            return None;
        }
        let i = (x.floor() as usize).min(self.w - 2);
        let j = (y.floor() as usize).min(self.h - 2);
        let (tx, ty) = (x - i as f64, y - j as f64);
        let v = |i: usize, j: usize| f64::from(self.values[j * self.w + i]);
        let (a, b, c, d) = (v(i, j), v(i + 1, j), v(i + 1, j + 1), v(i, j + 1));
        // the cell's diagonal runs from its first corner to its last
        let h = if tx >= ty {
            a + (b - a) * tx + (c - b) * ty
        } else {
            a + (d - a) * ty + (c - d) * tx
        } as f32;
        Some(ground(
            [at[0] as f32, at[1] as f32],
            band_of(&self.ladder, h),
            h,
            &self.ladder,
        ))
    }

    /// The world point of the drawn ground under `at` at progress `p`, `z_scale` world units a height unit.
    pub fn surface_point(&self, at: P2, p: f64, z_scale: f64) -> Option<LiftPoint> {
        let v = self.surface(at)?;
        Some([at[0], at[1], f64::from(self.z(&v, p)) * z_scale])
    }

    /// A map line laid on the ground: points no more than `step` apart, two where it crosses a wall (its foot, its top).
    /// What runs off the grid is left out. Empty for a `step` that is not above zero; a stretch is cut into 10,000
    /// points at most.
    pub fn drape(&self, line: &[P2], step: f64) -> Vec<LiftVertex> {
        let mut out: Vec<LiftVertex> = vec![];
        if step.is_nan() || step <= 0.0 {
            return out;
        }
        let mix = |a: P2, b: P2, u: f64| [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
        for w in line.windows(2) {
            let (a, b) = (w[0], w[1]);
            let long = (b[0] - a[0]).hypot(b[1] - a[1]);
            if !long.is_finite() {
                continue;
            }
            let n = (long / step).ceil().clamp(1.0, DRAPE_MAX);
            for k in 0..=n as usize {
                if k == 0 && !out.is_empty() {
                    continue;
                }
                let u = k as f64 / n;
                let Some(v) = self.surface(mix(a, b, u)) else {
                    continue;
                };
                // the walls between the last point and this one, each found by halving
                let mut from = (k.max(1) - 1) as f64 / n;
                while let Some(was) = out.last().map(|l| l.band.max(0))
                    && was != v.band.max(0)
                {
                    let (mut lo, mut hi) = (from, u);
                    for _ in 0..24 {
                        let mid = (lo + hi) * 0.5;
                        match self.surface(mix(a, b, mid)) {
                            Some(m) if m.band.max(0) == was => lo = mid,
                            _ => hi = mid,
                        }
                    }
                    let (Some(foot), Some(top)) =
                        (self.surface(mix(a, b, lo)), self.surface(mix(a, b, hi)))
                    else {
                        break;
                    };
                    if foot.band.max(0) == was {
                        out.push(foot);
                    }
                    out.push(top);
                    if top.band.max(0) == was {
                        break;
                    }
                    from = hi;
                }
                out.push(v);
            }
        }
        out
    }
}

/// A perspective camera over the map: it looks at `focus` from `distance`, `pitch` back from straight down and turned
/// by `yaw`, radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiftCamera {
    pub focus: LiftPoint,
    pub distance: f64,
    pub pitch: f64,
    pub yaw: f64,
    /// The vertical field of view, radians.
    pub fov: f64,
    pub size: P2,
}

fn dot(a: LiftPoint, b: LiftPoint) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl LiftCamera {
    /// From the focus to the eye, a unit vector: up from the map, leaning to the screen's foot as it tips.
    fn back(&self) -> LiftPoint {
        let ((sp, cp), (sy, cy)) = (self.pitch.sin_cos(), self.yaw.sin_cos());
        [sp * sy, sp * cy, cp]
    }

    fn right(&self) -> LiftPoint {
        let (s, c) = self.yaw.sin_cos();
        [c, -s, 0.0]
    }

    pub fn eye(&self) -> LiftPoint {
        let b = self.back();
        std::array::from_fn(|i| self.focus[i] + b[i] * self.distance)
    }

    /// The screen's up, a world direction.
    pub fn up(&self) -> LiftPoint {
        let ((sp, cp), (sy, cy)) = (self.pitch.sin_cos(), self.yaw.sin_cos());
        [-cp * sy, -cp * cy, sp]
    }

    /// The screen point (px from the top-left corner) of a world point; `None` behind the eye.
    pub fn project(&self, p: LiftPoint) -> Option<P2> {
        let e = self.eye();
        let r: LiftPoint = std::array::from_fn(|i| p[i] - e[i]);
        let depth = -dot(r, self.back());
        if depth <= 1e-6 {
            return None;
        }
        let f = self.size[1] * 0.5 / (self.fov * 0.5).tan() / depth;
        Some([
            self.size[0] * 0.5 + dot(r, self.right()) * f,
            self.size[1] * 0.5 - dot(r, self.up()) * f,
        ])
    }
}

/// How the camera follows the progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiftSpec {
    /// World units a height unit.
    pub z_scale: f64,
    /// The pitch at progress 1, radians.
    pub pitch: f64,
    /// Zoom steps (powers of two) moved in by progress 1.
    pub zoom_in: f64,
    /// Zoom steps given back when the land is turned side-on, so one longer than it is deep keeps its near end in view.
    pub turn_out: f64,
    /// The vertical field of view, radians.
    pub fov: f64,
    /// Where the camera looks at progress 1; the flat map's center when none.
    pub focus: Option<LiftPoint>,
}

/// How far the hand may tip the land from the camera's own pitch, and the pitch it never passes, radians.
const TIP: f64 = 0.35;
const MAX_PITCH: f64 = 1.4;

impl LiftSpec {
    pub const DEFAULT: LiftSpec = LiftSpec {
        z_scale: 100.0,
        pitch: 1.0,
        zoom_in: 0.6,
        turn_out: 0.0,
        fov: 0.5,
        focus: None,
    };

    /// The camera's share of its move at progress `p`: quick off the flat map, three quarters done at the terraces.
    fn eased(p: f64) -> f64 {
        let p = p.clamp(0.0, 1.0);
        p * (2.0 - p)
    }

    /// The pitch at progress `p`.
    pub fn pitch_at(&self, p: f64) -> f64 {
        self.pitch * LiftSpec::eased(p)
    }

    /// The camera at progress `p` over the flat map's `map`, the hand having turned it by `orbit` (yaw, pitch).
    pub fn camera(&self, map: &Camera, p: f64, orbit: P2) -> LiftCamera {
        let e = LiftSpec::eased(p);
        // the turn comes in with the first half, so a flat map is never turned
        let turned = smoothstep_f64(0.0, 1.0, p / TERRACED);
        let flat = [map.centre[0], map.centre[1], 0.0];
        let to = self.focus.unwrap_or(flat);
        let yaw = orbit[0] * turned;
        // smooth through 0, and most of the way out by an eighth of a turn
        let side = yaw.sin().powi(2);
        let zoom = map.zoom + self.zoom_in * e - self.turn_out * side * (2.0 - side);
        LiftCamera {
            focus: std::array::from_fn(|i| flat[i] + (to[i] - flat[i]) * e),
            distance: map.size[1] * 0.5 / (self.fov * 0.5).tan() / zoom.exp2(),
            pitch: (self.pitch_at(p) + orbit[1] * turned).clamp(0.0, MAX_PITCH),
            yaw,
            fov: self.fov,
            size: map.size,
        }
    }
}

/// The lift's spring: critically damped, about two seconds a stop.
pub const LIFT_SPRING: SpringConfig = SpringConfig {
    stiffness: 12.25,
    damping: 7.0,
    mass: 1.0,
    rest_delta: 0.0004,
    rest_speed: 0.002,
};
/// Radians of turn a px of drag, and of tip.
const TURN_A_PX: f64 = 0.006;
const TIP_A_PX: f64 = 0.004;
/// A let-go turn's glide: its speed falls to a third every this many seconds.
const TURN_GLIDE: f64 = 0.45;
/// The turn is still once it is within this of where it settles, radians.
const TURN_REST: f64 = 0.0005;
/// The drag samples a let-go reads its speed from, seconds back; a hand still this long throws nothing.
const HAND_WINDOW: f64 = 0.1;
const HAND_STILL: f64 = 0.08;

/// The lift that moves: the stops on one spring, and the hand's turn. Times are seconds on the caller's clock.
#[derive(Clone, Debug)]
pub struct TerrainLift {
    pub spec: LiftSpec,
    stop: LiftStop,
    spring: Option<Spring>,
    /// The turn (yaw, pitch) as the hand left it, and the yaw's glide since: its speed and when it was let go.
    turn: P2,
    glide: Option<(f64, f64)>,
    hand: Option<VecDeque<(f64, P2)>>,
}

impl TerrainLift {
    pub fn new(spec: LiftSpec) -> TerrainLift {
        TerrainLift {
            spec,
            stop: LiftStop::Flat,
            spring: None,
            turn: [0.0; 2],
            glide: None,
            hand: None,
        }
    }

    /// Where it rests, or heads.
    pub fn stop(&self) -> LiftStop {
        self.stop
    }

    /// Heads for `stop` with the speed it has.
    pub fn go(&mut self, stop: LiftStop, t: f64) {
        if stop == self.stop {
            return;
        }
        let (at, speed) = (self.progress(t), self.speed(t));
        self.hand = None;
        if self.is_flat(t) {
            // from the flat map the land rises unturned
            self.turn = [0.0; 2];
            self.glide = None;
        } else if at >= TERRACED {
            // whole turns are dropped while they do not show, so going flat unwinds half a turn at most
            let turns = (self.orbit(t)[0] / std::f64::consts::TAU).round();
            self.turn[0] -= turns * std::f64::consts::TAU;
        }
        self.spring = Some(Spring::new(at, stop.progress(), speed, LIFT_SPRING, t));
        self.stop = stop;
    }

    fn moving(&self, t: f64) -> Option<&Spring> {
        self.spring.as_ref().filter(|s| !s.is_settled(t))
    }

    pub fn progress(&self, t: f64) -> f64 {
        self.moving(t)
            .map_or(self.stop.progress(), |s| s.position(t))
    }

    /// The progress's speed, a second.
    pub fn speed(&self, t: f64) -> f64 {
        self.moving(t).map_or(0.0, |s| s.velocity(t))
    }

    /// Flat and still: the map itself is on show.
    pub fn is_flat(&self, t: f64) -> bool {
        self.stop == LiftStop::Flat && self.moving(t).is_none()
    }

    /// How long a glide let go at `speed` takes to settle.
    fn glide_secs(speed: f64) -> f64 {
        TURN_GLIDE * (speed.abs() * TURN_GLIDE / TURN_REST).max(1.0).ln()
    }

    /// The lift or the turn's glide moves at `t` (a held drag asks no frame: the hand's events draw it).
    pub fn needs_frame(&self, t: f64) -> bool {
        self.moving(t).is_some()
            || !self.is_flat(t)
                && self
                    .glide
                    .is_some_and(|(v, at)| t - at < TerrainLift::glide_secs(v))
    }

    /// The hand's turn (yaw, pitch) at `t`, radians.
    pub fn orbit(&self, t: f64) -> P2 {
        let glided = self.glide.map_or(0.0, |(v, at)| {
            let since = (t - at).clamp(0.0, TerrainLift::glide_secs(v));
            v * TURN_GLIDE * (1.0 - (-since / TURN_GLIDE).exp())
        });
        [self.turn[0] + glided, self.turn[1]]
    }

    pub fn camera(&self, map: &Camera, t: f64) -> LiftCamera {
        self.spec.camera(map, self.progress(t), self.orbit(t))
    }

    /// The hand takes the land at the screen point `at`; a glide stops. Flat, there is nothing to turn.
    pub fn grab(&mut self, at: P2, t: f64) {
        if self.stop == LiftStop::Flat {
            return;
        }
        self.turn = self.orbit(t);
        self.glide = None;
        self.hand = Some(VecDeque::from([(t, at)]));
    }

    pub fn drag_to(&mut self, at: P2, t: f64) {
        let Some(hand) = self.hand.as_mut() else {
            return;
        };
        if let Some((_, last)) = hand.back() {
            self.turn[0] -= (at[0] - last[0]) * TURN_A_PX;
            self.turn[1] = (self.turn[1] - (at[1] - last[1]) * TIP_A_PX).clamp(-TIP, TIP);
        }
        hand.push_back((t, at));
        while hand.len() > 2 && hand.front().is_some_and(|(s, _)| t - s > HAND_WINDOW) {
            hand.pop_front();
        }
    }

    /// The hand lets go: the turn glides on and settles. Returns whether it moves on.
    pub fn release(&mut self, t: f64) -> bool {
        let Some(hand) = self.hand.take() else {
            return false;
        };
        let (Some(a), Some(b)) = (hand.front(), hand.back()) else {
            return false;
        };
        let dt = b.0 - a.0;
        if dt <= 1e-6 || t - b.0 > HAND_STILL {
            return false;
        }
        let speed = -(b.1[0] - a.1[0]) / dt * TURN_A_PX;
        self.glide = (speed.abs() * TURN_GLIDE > TURN_REST).then_some((speed, t));
        self.glide.is_some()
    }

    pub fn dragging(&self) -> bool {
        self.hand.is_some()
    }
}

#[cfg(test)]
#[path = "terrain_lift_tests.rs"]
mod tests;
