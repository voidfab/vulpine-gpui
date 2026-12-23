//! A vector map's camera and its level of detail: numbers in, polylines out, no data source inside.
//!
//! - [`Camera`]: a center in world units and a zoom as a power of two (`2^zoom` screen px a world unit), world to screen
//!   and back, zoom about a screen point, the world rectangle in view.
//! - [`MapView`]: the camera that moves. Scroll zooms about the pointer on a spring on the zoom's logarithm (the world
//!   point under the pointer stays under the same pixel all the way); a drag holds the world point under the hand; let
//!   go and it coasts on vulpine-gpui-motion's [`Coast`] and settles exactly, after which it asks no frame.
//! - [`DetailLevels`]: each feature (a coast, a river, a road) simplified once per level (Douglas-Peucker at a fraction of a
//!   pixel), cut into short runs and filed in a coarse grid; [`DetailLevels::visible`] picks the level for the zoom, culls by
//!   the grid, keeps a feature only from its first zoom on, holds every stroke at its width in pixels and never returns
//!   more segments than the cap (features earlier in the list are kept first).
//! - [`place_labels`]: names placed above their points, dropped when they would collide with a name already placed.
//! - [`LabelDodger`]: names that dodge: eight seats round each point, a seat kept while it fits, a slide round the point
//!   to another when it does not, a fade when there is none.
//! - [`RestCache`]: what was built for a resting camera (stroked paths), kept until the camera, level, size or data
//!   changes, with a count of what was built.
//! - [`island`]: an invented island grown from a seed (a height field, the coast its zero line, rivers, roads, a few
//!   contours, invented names), the map's sample data and a terrain source a relief can share.
//!
//! Pure: no GPUI, no vulpine type. MIT OR Apache-2.0.

use std::collections::VecDeque;

use vulpine_gpui_motion::coast::{Coast, Throw};
use vulpine_gpui_motion::{Spring, SpringConfig};

#[path = "map_view/island.rs"]
pub mod island;
#[path = "map_view/labels.rs"]
mod labels;
#[path = "map_view/rest_cache.rs"]
mod rest_cache;

pub use labels::{LabelDodger, LabelKeepOut, DODGE_SECS, HOLD_GAP, LABEL_SEATS, NAME_FADE_SECS};
pub use rest_cache::{RestCache, StrokedView};

/// A point: world units, or screen px from the map's top-left corner.
pub type P2 = [f64; 2];

/// An axis-aligned rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldBox {
    pub min: P2,
    pub max: P2,
}

impl WorldBox {
    pub const fn new(min: P2, max: P2) -> WorldBox {
        WorldBox { min, max }
    }

    /// The smallest rectangle round `points` (an empty slice gives an empty rectangle at the origin).
    pub fn of_points(points: &[P2]) -> WorldBox {
        let Some(first) = points.first() else {
            return WorldBox::new([0.0; 2], [0.0; 2]);
        };
        points.iter().fold(WorldBox::new(*first, *first), |r, p| {
            WorldBox::new(
                [r.min[0].min(p[0]), r.min[1].min(p[1])],
                [r.max[0].max(p[0]), r.max[1].max(p[1])],
            )
        })
    }

    pub fn width(&self) -> f64 {
        self.max[0] - self.min[0]
    }

    pub fn height(&self) -> f64 {
        self.max[1] - self.min[1]
    }

    pub fn centre(&self) -> P2 {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
        ]
    }

    pub fn contains(&self, p: P2) -> bool {
        (self.min[0]..=self.max[0]).contains(&p[0]) && (self.min[1]..=self.max[1]).contains(&p[1])
    }

    /// How much of the line from `a` to `b` lies in here.
    fn length_of(&self, [a, b]: [P2; 2]) -> f64 {
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for k in 0..2 {
            let d = b[k] - a[k];
            if d.abs() < 1e-12 {
                if a[k] < self.min[k] || a[k] > self.max[k] {
                    return 0.0;
                }
                continue;
            }
            let (u, v) = ((self.min[k] - a[k]) / d, (self.max[k] - a[k]) / d);
            from = from.max(u.min(v));
            to = to.min(u.max(v));
        }
        (to - from).max(0.0) * (b[0] - a[0]).hypot(b[1] - a[1])
    }

    pub fn intersects(&self, o: &WorldBox) -> bool {
        self.min[0] <= o.max[0]
            && o.min[0] <= self.max[0]
            && self.min[1] <= o.max[1]
            && o.min[1] <= self.max[1]
    }

    /// The rectangle grown by `d` on every side.
    pub fn grow(&self, d: f64) -> WorldBox {
        WorldBox::new(
            [self.min[0] - d, self.min[1] - d],
            [self.max[0] + d, self.max[1] + d],
        )
    }
}

/// Where the map looks: `centre` (world units) sits at the middle of a `size` (px) screen, at `2^zoom` px a unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub centre: P2,
    pub zoom: f64,
    pub size: P2,
}

impl Camera {
    pub const fn new(centre: P2, zoom: f64, size: P2) -> Camera {
        Camera { centre, zoom, size }
    }

    /// The camera that fits `rect` in a `size` screen with `margin` px round it.
    pub fn fit(rect: WorldBox, size: P2, margin: f64) -> Camera {
        let w = (size[0] - 2.0 * margin).max(1.0) / rect.width().max(1e-9);
        let h = (size[1] - 2.0 * margin).max(1.0) / rect.height().max(1e-9);
        Camera::new(rect.centre(), w.min(h).log2(), size)
    }

    /// Screen px a world unit.
    pub fn scale(&self) -> f64 {
        self.zoom.exp2()
    }

    pub fn to_screen(&self, w: P2) -> P2 {
        let s = self.scale();
        [
            (w[0] - self.centre[0]) * s + self.size[0] * 0.5,
            (w[1] - self.centre[1]) * s + self.size[1] * 0.5,
        ]
    }

    pub fn to_world(&self, p: P2) -> P2 {
        let s = self.scale();
        [
            (p[0] - self.size[0] * 0.5) / s + self.centre[0],
            (p[1] - self.size[1] * 0.5) / s + self.centre[1],
        ]
    }

    /// The camera at `zoom` that keeps the world point under the screen point `at` where it is.
    pub fn about(&self, at: P2, zoom: f64) -> Camera {
        let w = self.to_world(at);
        Camera::pinned(w, at, zoom, self.size)
    }

    /// The camera at `zoom` that puts the world point `world` under the screen point `at`.
    pub fn pinned(world: P2, at: P2, zoom: f64, size: P2) -> Camera {
        let s = zoom.exp2();
        Camera::new(
            [
                world[0] - (at[0] - size[0] * 0.5) / s,
                world[1] - (at[1] - size[1] * 0.5) / s,
            ],
            zoom,
            size,
        )
    }

    /// The world rectangle in view.
    pub fn view(&self) -> WorldBox {
        WorldBox::new(self.to_world([0.0, 0.0]), self.to_world(self.size))
    }
}

/// How far the map may zoom, and the rectangle its center stays inside after a fling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewBounds {
    pub min_zoom: f64,
    pub max_zoom: f64,
    pub bounds: WorldBox,
}

impl ViewBounds {
    /// The limits with the least zoom first; one that is no number is the other, and 0 when neither is.
    fn ordered(self) -> ViewBounds {
        let (a, b) = (self.min_zoom, self.max_zoom);
        let (lo, hi) = (a.min(b), a.max(b));
        if lo.is_nan() {
            return ViewBounds {
                min_zoom: 0.0,
                max_zoom: 0.0,
                ..self
            };
        }
        ViewBounds {
            min_zoom: lo,
            max_zoom: hi,
            ..self
        }
    }
}

/// The zoom's spring: near critical, settled within a thousandth of a zoom step.
pub const ZOOM_SPRING: SpringConfig = SpringConfig {
    rest_delta: 0.001,
    rest_speed: 0.01,
    ..SpringConfig::DEFAULT
};
/// A fling's glide: its speed falls to a third every 0.35 s.
pub const FLING_SECONDS: f64 = 0.35;
/// The drag samples a release reads its speed from, seconds back.
const VELOCITY_WINDOW: f64 = 0.1;
/// A hand still this long before it lets go throws nothing, seconds.
const STILL_RELEASE: f64 = 0.08;

#[derive(Clone, Copy, Debug)]
struct Fling {
    x: Throw,
    y: Throw,
    /// The pinned screen point at the release, before the glide's offset.
    from: P2,
}

impl Fling {
    fn offset(&self, t: f64) -> P2 {
        [self.x.position(t), self.y.position(t)]
    }

    fn settled(&self, t: f64) -> bool {
        self.x.is_settled(t) && self.y.is_settled(t)
    }
}

/// The camera that moves: zoom about a point on a spring, drag, fling and coast.
///
/// One world point is pinned to one screen point; the zoom's spring changes the scale about that pin, a drag moves the
/// pin with the hand and a fling glides it. Times are seconds on the caller's clock.
#[derive(Clone, Debug)]
pub struct MapView {
    size: P2,
    limits: ViewBounds,
    zoom: f64,
    spring: Option<Spring>,
    pin_world: P2,
    pin_screen: P2,
    fling: Option<Fling>,
    drag: Option<VecDeque<(f64, P2)>>,
    coast: Coast,
}

impl MapView {
    /// A view showing `camera`, its zoom held inside `limits` (put in order when they are the wrong way round).
    pub fn new(camera: Camera, limits: ViewBounds) -> MapView {
        let limits = limits.ordered();
        let zoom = camera.zoom.clamp(limits.min_zoom, limits.max_zoom);
        MapView {
            size: camera.size,
            limits,
            zoom,
            spring: None,
            pin_world: camera.centre,
            pin_screen: [camera.size[0] * 0.5, camera.size[1] * 0.5],
            fling: None,
            drag: None,
            coast: Coast::new(FLING_SECONDS).unwrap_or(Coast::SLOW),
        }
    }

    pub fn limits(&self) -> ViewBounds {
        self.limits
    }

    fn zoom_at(&self, t: f64) -> f64 {
        match &self.spring {
            Some(s) if s.is_settled(t) => s.target(),
            Some(s) => s.position(t),
            None => self.zoom,
        }
    }

    fn pin_at(&self, t: f64) -> P2 {
        match &self.fling {
            Some(f) => {
                let o = f.offset(t);
                [f.from[0] + o[0], f.from[1] + o[1]]
            }
            None => self.pin_screen,
        }
    }

    /// The camera at `t`.
    pub fn camera(&self, t: f64) -> Camera {
        Camera::pinned(self.pin_world, self.pin_at(t), self.zoom_at(t), self.size)
    }

    /// Where the zoom is heading.
    pub fn zoom_target(&self) -> f64 {
        self.spring.as_ref().map_or(self.zoom, Spring::target)
    }

    /// The zoom or the glide still moves at `t` (a held drag asks no frame: the hand's events draw it).
    pub fn needs_frame(&self, t: f64) -> bool {
        self.spring.as_ref().is_some_and(|s| !s.is_settled(t))
            || self.fling.as_ref().is_some_and(|f| !f.settled(t))
    }

    /// Nothing moves and no hand holds the map: the time to snap lines to the pixel grid.
    pub fn at_rest(&self, t: f64) -> bool {
        self.drag.is_none() && !self.needs_frame(t)
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Folds what has finished by `t` into the resting state (exactly where it settled).
    pub fn step(&mut self, t: f64) {
        if self.spring.as_ref().is_some_and(|s| s.is_settled(t)) {
            self.zoom = self.zoom_at(t);
            self.spring = None;
        }
        if self.fling.as_ref().is_some_and(|f| f.settled(t)) {
            self.pin_screen = self.pin_at(t);
            self.fling = None;
        }
    }

    /// Pins the world point under the screen point `at` (the glide, if any, carries on from there).
    fn repin(&mut self, at: P2, t: f64) {
        let cam = self.camera(t);
        self.pin_world = cam.to_world(at);
        self.pin_screen = at;
        if let Some(f) = self.fling.as_mut() {
            let o = f.offset(t);
            f.from = [at[0] - o[0], at[1] - o[1]];
        }
    }

    /// Zooms by `steps` (powers of two, either sign) about the screen point `at`, on the spring.
    pub fn scroll(&mut self, at: P2, steps: f64, t: f64) {
        if !steps.is_finite() {
            return;
        }
        self.repin(at, t);
        let target = (self.zoom_target() + steps).clamp(self.limits.min_zoom, self.limits.max_zoom);
        let now = self.zoom_at(t);
        self.spring = match self.spring.take() {
            Some(mut s) if !s.is_settled(t) => {
                s.retarget(target, t);
                Some(s)
            }
            _ => Some(Spring::new(now, target, 0.0, ZOOM_SPRING, t)),
        };
        self.zoom = now;
    }

    /// A double-click: one zoom step in about `at`.
    pub fn step_in(&mut self, at: P2, t: f64) {
        self.scroll(at, 1.0, t);
    }

    /// The hand takes the map at `at`: the world point there follows it; a glide stops.
    pub fn grab(&mut self, at: P2, t: f64) {
        self.repin(at, t);
        self.fling = None;
        self.pin_screen = at;
        self.drag = Some(VecDeque::from([(t, at)]));
    }

    /// The hand moves to `at`.
    pub fn drag_to(&mut self, at: P2, t: f64) {
        let Some(samples) = self.drag.as_mut() else {
            return;
        };
        self.pin_screen = at;
        samples.push_back((t, at));
        while samples.len() > 2
            && samples
                .front()
                .is_some_and(|(s, _)| t - s > VELOCITY_WINDOW)
        {
            samples.pop_front();
        }
    }

    /// The hand's speed over the last tenth of a second, px a second (none if it was still before `t`).
    fn hand_speed(samples: &VecDeque<(f64, P2)>, t: f64) -> P2 {
        let (Some(a), Some(b)) = (samples.front(), samples.back()) else {
            return [0.0; 2];
        };
        let dt = b.0 - a.0;
        if dt <= 1e-6 || t - b.0 > STILL_RELEASE {
            return [0.0; 2];
        }
        [(b.1[0] - a.1[0]) / dt, (b.1[1] - a.1[1]) / dt]
    }

    /// The hand lets go at `t`: the map coasts on with the hand's speed, kept (or sprung back) inside the bounds.
    /// Returns whether it moves on.
    pub fn release(&mut self, t: f64) -> bool {
        let Some(samples) = self.drag.take() else {
            return false;
        };
        let v = Self::hand_speed(&samples, t);
        let s = self.zoom_target().exp2();
        let half = [self.size[0] * 0.5, self.size[1] * 0.5];
        let b = self.limits.bounds;
        // center = pin_world - (pin_screen + offset - half) / s, held inside the bounds
        let axis = |i: usize| {
            let base = self.pin_world[i] * s - (self.pin_screen[i] - half[i]);
            let lo = base - b.max[i] * s;
            let hi = base - b.min[i] * s;
            self.coast.release_within(0.0, v[i], lo, hi, t)
        };
        let fling = Fling {
            x: axis(0),
            y: axis(1),
            from: self.pin_screen,
        };
        if fling.settled(t) && fling.offset(t) == [0.0, 0.0] {
            return false;
        }
        self.fling = Some(fling);
        true
    }

    /// The map's box changed size: the world point at its middle stays at its middle.
    pub fn resize(&mut self, size: P2, t: f64) {
        if size == self.size {
            return;
        }
        let cam = self.camera(t);
        self.step(t);
        self.fling = None;
        self.drag = None;
        self.size = size;
        self.pin_world = cam.centre;
        self.pin_screen = [size[0] * 0.5, size[1] * 0.5];
    }

    /// Jumps to `camera` at once (a film's cut, a reset), every motion dropped.
    pub fn set(&mut self, camera: Camera) {
        *self = MapView::new(camera, self.limits);
    }
}

/// One feature of the map: a polyline in world units, drawn from `first_zoom` on at `width_px` px.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    /// The caller's kind (coast, river, road ...): the map hands it back to choose an ink.
    pub class: u8,
    pub first_zoom: f64,
    pub width_px: f32,
    pub points: Vec<P2>,
}

/// A visible piece of a feature, in screen px from the map's top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline {
    pub feature: u32,
    pub class: u8,
    pub width_px: f32,
    pub points: Vec<[f32; 2]>,
}

/// What [`DetailLevels::visible`] found for one camera.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visible {
    pub level: i32,
    pub lines: Vec<Polyline>,
    /// Segments drawn (never over the cap).
    pub segments: usize,
    /// Segments left out by the cap.
    pub cut: usize,
}

impl Visible {
    /// The features drawn.
    pub fn features(&self) -> Vec<u32> {
        let mut f: Vec<u32> = self.lines.iter().map(|l| l.feature).collect();
        f.dedup();
        f
    }
}

/// Simplification tolerance, screen px at a level's own scale.
pub const TOLERANCE_PX: f64 = 0.6;
/// The most segments in one filed run.
pub const RUN: usize = 24;
/// Cells a side in each level's grid.
pub const GRID: usize = 64;
/// The visible-segment cap the page draws at.
pub const CAP: usize = 1500;

#[derive(Clone, Debug)]
struct Run {
    feature: u32,
    bbox: WorldBox,
    points: Vec<P2>,
}

#[derive(Clone, Debug)]
struct Level {
    runs: Vec<Run>,
    cells: Vec<Vec<u32>>,
}

#[derive(Clone, Copy, Debug)]
struct Meta {
    class: u8,
    first_zoom: f64,
    width_px: f32,
}

/// Every feature simplified once per level (a small pyramid), cut into runs and filed in a coarse grid.
#[derive(Clone, Debug)]
pub struct DetailLevels {
    min_level: i32,
    bounds: WorldBox,
    meta: Vec<Meta>,
    levels: Vec<Level>,
}

/// Douglas-Peucker: the points of `pts` kept within `tol` of the line (the ends always kept).
pub fn simplify(pts: &[P2], tol: f64) -> Vec<P2> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (pa, pb) = (pts[a], pts[b]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let len2 = dx * dx + dy * dy;
        let mut far = (0.0, a);
        for (i, p) in pts.iter().enumerate().take(b).skip(a + 1) {
            let d2 = if len2 <= 1e-18 {
                (p[0] - pa[0]).powi(2) + (p[1] - pa[1]).powi(2)
            } else {
                let cross = (p[0] - pa[0]) * dy - (p[1] - pa[1]) * dx;
                cross * cross / len2
            };
            if d2 > far.0 {
                far = (d2, i);
            }
        }
        if far.0 > tol * tol {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    pts.iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(p, _)| *p)
        .collect()
}

impl DetailLevels {
    /// Builds every level from `min_level` to `max_level` (zoom steps) once. The order of `features` is their order
    /// under the cap: earlier ones are kept first.
    pub fn build(features: &[Feature], min_level: i32, max_level: i32) -> DetailLevels {
        let max_level = max_level.max(min_level);
        let all: Vec<P2> = features
            .iter()
            .flat_map(|f| f.points.iter().copied())
            .collect();
        let bounds = WorldBox::of_points(&all).grow(1.0);
        let meta = features
            .iter()
            .map(|f| Meta {
                class: f.class,
                first_zoom: f.first_zoom,
                width_px: f.width_px,
            })
            .collect();
        let levels = (min_level..=max_level)
            .map(|l| {
                let tol = TOLERANCE_PX / f64::from(l).exp2();
                let mut runs = Vec::new();
                for (i, f) in features.iter().enumerate() {
                    let pts = simplify(&f.points, tol);
                    if pts.len() < 2 {
                        continue;
                    }
                    let mut start = 0;
                    while start + 1 < pts.len() {
                        let end = (start + RUN).min(pts.len() - 1);
                        let points = pts[start..=end].to_vec();
                        runs.push(Run {
                            feature: i as u32,
                            bbox: WorldBox::of_points(&points),
                            points,
                        });
                        start = end;
                    }
                }
                let mut cells = vec![Vec::new(); GRID * GRID];
                for (r, run) in runs.iter().enumerate() {
                    let (c0, c1) = Self::cell_range(bounds, run.bbox);
                    for cy in c0[1]..=c1[1] {
                        for cx in c0[0]..=c1[0] {
                            cells[cy * GRID + cx].push(r as u32);
                        }
                    }
                }
                Level { runs, cells }
            })
            .collect();
        DetailLevels {
            min_level,
            bounds,
            meta,
            levels,
        }
    }

    fn cell_range(bounds: WorldBox, r: WorldBox) -> ([usize; 2], [usize; 2]) {
        let cell = |v: f64, lo: f64, span: f64| -> usize {
            (((v - lo) / span.max(1e-9) * GRID as f64).floor()).clamp(0.0, (GRID - 1) as f64)
                as usize
        };
        let (w, h) = (bounds.width(), bounds.height());
        (
            [
                cell(r.min[0], bounds.min[0], w),
                cell(r.min[1], bounds.min[1], h),
            ],
            [
                cell(r.max[0], bounds.min[0], w),
                cell(r.max[1], bounds.min[1], h),
            ],
        )
    }

    /// The world rectangle round every feature.
    pub fn bounds(&self) -> WorldBox {
        self.bounds
    }

    pub fn levels(&self) -> std::ops::RangeInclusive<i32> {
        self.min_level..=self.min_level + self.levels.len() as i32 - 1
    }

    /// The level drawn at `zoom`: the first at least as fine as the screen (simplified to under a pixel there).
    pub fn level_for(&self, zoom: f64) -> i32 {
        let r = self.levels();
        (zoom.ceil() as i32).clamp(*r.start(), *r.end())
    }

    /// Segments filed at `level`, every feature counted.
    pub fn segments_at(&self, level: i32) -> usize {
        let i = (level - self.min_level).clamp(0, self.levels.len() as i32 - 1) as usize;
        self.levels[i].runs.iter().map(|r| r.points.len() - 1).sum()
    }

    /// Whether feature `f` is drawn at `zoom` at all (its first zoom reached), whatever is in view.
    pub fn shows(&self, f: u32, zoom: f64) -> bool {
        self.meta
            .get(f as usize)
            .is_some_and(|m| zoom >= m.first_zoom)
    }

    /// How many screen px of the lines drawn at `cam`'s zoom, of the classes `of` says, lie under `rect` (x, y, w, h).
    pub fn length_under(&self, cam: &Camera, rect: [f32; 4], of: impl Fn(u8) -> bool) -> f32 {
        let lv = &self.levels[(self.level_for(cam.zoom) - self.min_level) as usize];
        let at = |x: f32, y: f32| cam.to_world([f64::from(x), f64::from(y)]);
        let view = WorldBox::new(
            at(rect[0], rect[1]),
            at(rect[0] + rect[2], rect[1] + rect[3]),
        );
        if !view.intersects(&self.bounds) {
            return 0.0;
        }
        let (c0, c1) = Self::cell_range(self.bounds, view);
        let mut ids: Vec<u32> = (c0[1]..=c1[1])
            .flat_map(|cy| (c0[0]..=c1[0]).flat_map(move |cx| &lv.cells[cy * GRID + cx]))
            .copied()
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let mut long = 0.0;
        for id in ids {
            let run = &lv.runs[id as usize];
            let m = self.meta[run.feature as usize];
            if cam.zoom < m.first_zoom || !of(m.class) || !run.bbox.intersects(&view) {
                continue;
            }
            long += run
                .points
                .windows(2)
                .map(|w| view.length_of([w[0], w[1]]))
                .sum::<f64>();
        }
        (long * cam.scale()) as f32
    }

    /// The lines in view of `cam`, at most `cap` segments, earlier features first. `snap`: the display's device px a
    /// screen px, to put each vertex on the pixel grid (only for a camera at rest: a moving line would shimmer).
    pub fn visible(&self, cam: &Camera, cap: usize, snap: Option<f64>) -> Visible {
        let level = self.level_for(cam.zoom);
        let lv = &self.levels[(level - self.min_level) as usize];
        let s = cam.scale();
        let widest = self.meta.iter().map(|m| m.width_px).fold(0.0f32, f32::max);
        let view = cam.view().grow(f64::from(widest) / s);
        let mut out = Visible {
            level,
            ..Visible::default()
        };
        if !view.intersects(&self.bounds) {
            return out;
        }
        let (c0, c1) = Self::cell_range(self.bounds, view);
        let mut ids: Vec<u32> = Vec::new();
        for cy in c0[1]..=c1[1] {
            for cx in c0[0]..=c1[0] {
                ids.extend_from_slice(&lv.cells[cy * GRID + cx]);
            }
        }
        // runs are filed in feature order, so their ids sorted are the cap's order
        ids.sort_unstable();
        ids.dedup();
        let mut full = false;
        for id in ids {
            let run = &lv.runs[id as usize];
            let m = self.meta[run.feature as usize];
            if cam.zoom < m.first_zoom || !run.bbox.intersects(&view) {
                continue;
            }
            let n = run.points.len() - 1;
            if full || out.segments + n > cap {
                full = true;
                out.cut += n;
                continue;
            }
            let mut points: Vec<[f32; 2]> = run
                .points
                .iter()
                .map(|p| {
                    let q = cam.to_screen(*p);
                    [q[0] as f32, q[1] as f32]
                })
                .collect();
            if let Some(ds) = snap {
                snap_points(&mut points, m.width_px, ds as f32);
            }
            if points.len() < 2 {
                continue;
            }
            out.segments += points.len() - 1;
            match out.lines.last_mut() {
                // a run that carries on from the last one joins it
                Some(last)
                    if last.feature == run.feature && last.points.last() == points.first() =>
                {
                    last.points.extend_from_slice(&points[1..]);
                }
                _ => out.lines.push(Polyline {
                    feature: run.feature,
                    class: m.class,
                    width_px: m.width_px,
                    points,
                }),
            }
        }
        out
    }
}

/// Puts each vertex on the device pixel grid (a line an odd number of device px wide on pixel centers, an even one on
/// pixel edges) and drops the repeats that leaves.
pub fn snap_points(points: &mut Vec<[f32; 2]>, width_px: f32, device: f32) {
    let ds = device.max(0.01);
    let odd = ((width_px * ds).round() as i64).rem_euclid(2) == 1;
    let half = if odd { 0.5 } else { 0.0 };
    for p in points.iter_mut() {
        for v in p.iter_mut() {
            *v = (((*v * ds) - half).round() + half) / ds;
        }
    }
    points.dedup();
}

/// A name on the map: drawn from `first_zoom` up to `last_zoom`, a `size_px` box (the caller's measure of the text),
/// `rank` 0 first.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub at: P2,
    pub first_zoom: f64,
    pub last_zoom: f64,
    pub rank: u8,
    pub size_px: [f32; 2],
}

/// A name placed: its point on screen, its box (x, y, w, h in screen px) and how far it has faded in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NamePlate {
    pub place: u32,
    pub at: [f32; 2],
    pub rect: [f32; 4],
    pub alpha: f32,
    /// It has lost its place and fades out where it stood (never set by [`place_labels`]).
    pub leaving: bool,
}

/// Zoom steps a name takes to fade in past its first zoom (and out before its last).
pub const LABEL_FADE: f64 = 0.35;
/// Px between a name's box and its point, and kept clear round each box.
pub const LABEL_GAP: f32 = 4.0;

fn overlap(a: [f32; 4], b: [f32; 4], gap: f32) -> bool {
    a[0] < b[0] + b[2] + gap
        && b[0] < a[0] + a[2] + gap
        && a[1] < b[1] + b[3] + gap
        && b[1] < a[1] + a[3] + gap
}

/// The names `cam`'s zoom shows, in the order they take their places: rank first, then the earliest first zoom, then
/// list order.
fn in_rank_order(cam: &Camera, places: &[Place]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..places.len())
        .filter(|&i| (places[i].first_zoom..=places[i].last_zoom).contains(&cam.zoom))
        .collect();
    order.sort_by(|&a, &b| {
        let (pa, pb) = (&places[a], &places[b]);
        pa.rank
            .cmp(&pb.rank)
            .then(pa.first_zoom.total_cmp(&pb.first_zoom))
            .then(a.cmp(&b))
    });
    order
}

/// How far the zoom has faded `p` in past its first zoom (and out before its last), eased, 0..1.
fn zoom_alpha(cam: &Camera, p: &Place) -> f32 {
    let u =
        ((cam.zoom - p.first_zoom).min(p.last_zoom - cam.zoom) / LABEL_FADE).clamp(0.0, 1.0) as f32;
    u * u * (3.0 - 2.0 * u)
}

/// Places names over their points, rank first (then the earliest first zoom, then list order): each box sits centered
/// above its point, wholly inside the view, and a name whose box would touch one already placed is dropped. At most
/// `max` names. It holds no state: [`LabelDodger`] places more of them, and this is what to fall back on.
pub fn place_labels(cam: &Camera, places: &[Place], max: usize) -> Vec<NamePlate> {
    let order = in_rank_order(cam, places);
    let (w, h) = (cam.size[0] as f32, cam.size[1] as f32);
    let mut out: Vec<NamePlate> = Vec::new();
    for i in order {
        if out.len() >= max {
            break;
        }
        let p = &places[i];
        let s = cam.to_screen(p.at);
        let at = [s[0] as f32, s[1] as f32];
        let rect = [
            at[0] - p.size_px[0] * 0.5,
            at[1] - p.size_px[1] - LABEL_GAP,
            p.size_px[0],
            p.size_px[1],
        ];
        if rect[0] < 0.0 || rect[1] < 0.0 || rect[0] + rect[2] > w || at[1] > h {
            continue;
        }
        if out.iter().any(|q| overlap(q.rect, rect, LABEL_GAP)) {
            continue;
        }
        out.push(NamePlate {
            place: i as u32,
            at,
            rect,
            alpha: zoom_alpha(cam, p),
            leaving: false,
        });
    }
    out
}

#[cfg(test)]
#[path = "map_view_tests.rs"]
mod tests;
