//! A panel that bends: the surface a GPUI panel's texture sits on, morphing on a spring from a flat page (crisp,
//! facing the camera) to a bent form (a curved screen, a column it wraps round, a banner's wave, a bowl, a desk's tilt,
//! an open book, a twist, a saddle) and from one form to another, plus the camera that orbits it. The pointer still
//! reaches the panel through any of them: the mesh keeps its UVs, so [`crate::panel::pick`] and
//! [`crate::panel::PanelRoute`] work on it as on a quad.
//!
//! - [`PanelForm`] and [`bent`]: the surface as a pure function of the texture point, the bend (0 flat, 1 the whole
//!   form; a spring may overshoot either end), the depth (how far the form goes) and the panel's world size.
//! - [`BendMesh`]: a grid geometry whose positions and normals are rewritten in place from [`bent`] (no new buffers:
//!   the renderer re-uploads the changed attributes), and a strip of it (a trim above or below the page).
//! - [`Damper`]: a damped spring for the bend, the depth, a blend between two forms, a light's turn.
//! - [`Gimbal`]: a camera round a target, dragged by the pointer, sprung to where it was sent.
//! - [`locate`]: the canvas point where a panel point is drawn (the pick's inverse, by sampling), for a film's hand.
//!
//! No vulpine type; three-rs only (MIT).

use std::f64::consts::PI;
use std::rc::Rc;

use three_rs::core::BufferAttribute;
use three_rs::BufferGeometry;

use crate::panel::PanelHit;

/// The forms a panel bends into. Each is flat at bend 0 and keeps the page's lengths along it (mostly): the texture
/// is not stretched, it is carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelForm {
    /// A curved screen: the page wraps the inside of a cylinder whose axis stands in front of it.
    Screen,
    /// A column: the page wraps the outside of a cylinder behind it (most of the way round at full depth).
    Column,
    /// A banner: the page ripples across its width.
    Wave,
    /// A bowl: the page lines the inside of a sphere in front of it.
    Dome,
    /// A desk: the page leans back about its middle.
    Tilt,
    /// An open book: the page folds forward along its middle.
    Fold,
    /// A twist: the page's rows turn about its vertical middle, top against bottom.
    Twist,
    /// A saddle: up along its width, down along its height.
    Saddle,
}

impl PanelForm {
    pub const ALL: [PanelForm; 8] = [
        PanelForm::Screen,
        PanelForm::Column,
        PanelForm::Wave,
        PanelForm::Dome,
        PanelForm::Tilt,
        PanelForm::Fold,
        PanelForm::Twist,
        PanelForm::Saddle,
    ];

    /// The word a control shows.
    pub fn word(self) -> &'static str {
        match self {
            PanelForm::Screen => "Screen",
            PanelForm::Column => "Column",
            PanelForm::Wave => "Wave",
            PanelForm::Dome => "Dome",
            PanelForm::Tilt => "Tilt",
            PanelForm::Fold => "Fold",
            PanelForm::Twist => "Twist",
            PanelForm::Saddle => "Saddle",
        }
    }
}

/// A cylinder's wrap of a length `x` round an arc that turns `angle` over the whole `width`: (along, toward the
/// viewer). The small-angle limit is the flat line, with no division by a vanishing radius.
fn wrap(x: f64, width: f64, angle: f64) -> (f64, f64) {
    if angle.abs() < 1e-6 {
        return (x, 0.0);
    }
    let r = width / angle;
    let theta = x / r;
    (r * theta.sin(), r * (1.0 - theta.cos()))
}

/// The world point at the panel's texture point `uv` (0, 0 its top left, 1, 1 its bottom right; values past either
/// end extend the surface, for a trim), bent by `bend` (0 flat in the z = 0 plane facing +z, centered on the origin, 1
/// the whole form) at `depth` (0..1, how far the form goes), for a panel `size` world units wide and tall.
pub fn bent(form: PanelForm, bend: f64, depth: f64, uv: [f64; 2], size: [f64; 2]) -> [f64; 3] {
    let [w, h] = size;
    let x0 = (uv[0] - 0.5) * w;
    let y0 = (0.5 - uv[1]) * h;
    let k = bend * depth.clamp(0.0, 1.0);
    match form {
        PanelForm::Screen => {
            let (x, z) = wrap(x0, w, k * PI * 1.1);
            [x, y0, z]
        }
        PanelForm::Column => {
            let (x, z) = wrap(x0, w, k * PI * 1.85);
            [x, y0, -z]
        }
        PanelForm::Wave => {
            let z =
                k * 0.075 * w * (2.0 * PI * 1.5 * uv[0]).sin() * (0.6 + 0.4 * (PI * uv[1]).sin());
            [x0, y0, z]
        }
        PanelForm::Dome => {
            let angle = k * PI * 0.95;
            let (x, zx) = wrap(x0, w, angle);
            let (y, zy) = wrap(y0, w, angle);
            [x, y, zx + zy]
        }
        PanelForm::Tilt => {
            let a = k * 1.15;
            [x0, y0 * a.cos(), -y0 * a.sin()]
        }
        PanelForm::Fold => {
            let a = k * 1.0;
            [x0 * a.cos(), y0, x0.abs() * a.sin()]
        }
        PanelForm::Twist => {
            let a = k * 1.1 * (y0 / h) * 2.0;
            [x0 * a.cos(), y0, x0 * a.sin()]
        }
        PanelForm::Saddle => {
            let z = k * 0.55 * w * ((x0 / w).powi(2) * 2.0 - (y0 / h).powi(2) * 1.2);
            [x0, y0, z]
        }
    }
}

/// [`bent`] between two forms: `blend` 0 is all `from`, 1 all `to` (the form a list picked, as a spring carries it).
pub fn bent_between(
    from: PanelForm,
    to: PanelForm,
    blend: f64,
    bend: f64,
    depth: f64,
    uv: [f64; 2],
    size: [f64; 2],
) -> [f64; 3] {
    let a = bent(from, bend, depth, uv, size);
    if from == to {
        return a;
    }
    let b = bent(to, bend, depth, uv, size);
    [
        a[0] + (b[0] - a[0]) * blend,
        a[1] + (b[1] - a[1]) * blend,
        a[2] + (b[2] - a[2]) * blend,
    ]
}

/// Where the panel bends to: two forms and the blend between them, the bend and the depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    pub from: PanelForm,
    pub to: PanelForm,
    pub blend: f64,
    pub bend: f64,
    pub depth: f64,
}

impl Bend {
    /// Flat, on `form`.
    pub fn flat(form: PanelForm, depth: f64) -> Bend {
        Bend {
            from: form,
            to: form,
            blend: 1.0,
            bend: 0.0,
            depth,
        }
    }

    /// The world point at `uv` for a panel `size` world units.
    pub fn at(&self, uv: [f64; 2], size: [f64; 2]) -> [f64; 3] {
        bent_between(
            self.from, self.to, self.blend, self.bend, self.depth, uv, size,
        )
    }
}

/// A grid geometry over a window of the panel's texture (`u0..u1` by `v0..v1`, top-left origin; the page is 0..1 by
/// 0..1, a trim is a thin band past an edge), `cols` by `rows` cells, with a `uv` attribute in three's convention (the
/// texture's top at `v = 1`, as [`crate::panel::PanelTexture`] uploads it), positions and normals rewritten by
/// [`BendMesh::set`].
pub struct BendMesh {
    geometry: Rc<BufferGeometry>,
    cols: usize,
    rows: usize,
    window: [f64; 4],
    size: [f64; 2],
    last: Option<Bend>,
}

impl BendMesh {
    /// The page itself: the whole texture, `size` world units.
    pub fn page(size: [f64; 2], cols: usize, rows: usize) -> BendMesh {
        BendMesh::window(size, [0.0, 0.0, 1.0, 1.0], cols, rows)
    }

    /// A window `[u0, v0, u1, v1]` of the page's surface (it may lie past the page, for a trim).
    pub fn window(size: [f64; 2], window: [f64; 4], cols: usize, rows: usize) -> BendMesh {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let n = (cols + 1) * (rows + 1);
        let mut uv = Vec::with_capacity(n * 2);
        for j in 0..=rows {
            for i in 0..=cols {
                let (u, v) = Self::uv_of(window, cols, rows, i, j);
                uv.push(u as f32);
                uv.push((1.0 - v) as f32);
            }
        }
        let mut index = Vec::with_capacity(cols * rows * 6);
        let at = |i: usize, j: usize| (j * (cols + 1) + i) as u32;
        for j in 0..rows {
            for i in 0..cols {
                let (a, b, c, d) = (at(i, j), at(i, j + 1), at(i + 1, j), at(i + 1, j + 1));
                index.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
        let mut geometry = BufferGeometry::new();
        geometry.set_attribute("position", BufferAttribute::new(vec![0.0; n * 3], 3));
        geometry.set_attribute("normal", BufferAttribute::new(vec![0.0; n * 3], 3));
        geometry.set_attribute("uv", BufferAttribute::new(uv, 2));
        geometry.set_index(&index);
        let mesh = BendMesh {
            geometry: Rc::new(geometry),
            cols,
            rows,
            window,
            size,
            last: None,
        };
        mesh.write(&Bend::flat(PanelForm::Screen, 0.0));
        mesh
    }

    fn uv_of(window: [f64; 4], cols: usize, rows: usize, i: usize, j: usize) -> (f64, f64) {
        let [u0, v0, u1, v1] = window;
        (
            u0 + (u1 - u0) * i as f64 / cols as f64,
            v0 + (v1 - v0) * j as f64 / rows as f64,
        )
    }

    /// The geometry, for a mesh (a handle: the mesh sees every rewrite).
    pub fn geometry(&self) -> Rc<BufferGeometry> {
        self.geometry.clone()
    }

    /// The page's size, world units.
    pub fn size(&self) -> [f64; 2] {
        self.size
    }

    /// Bends the grid to `bend`. Says whether anything was rewritten (an unchanged bend writes nothing, so the
    /// renderer uploads nothing).
    pub fn set(&mut self, bend: &Bend) -> bool {
        if self.last.as_ref() == Some(bend) {
            return false;
        }
        self.write(bend);
        self.last = Some(*bend);
        true
    }

    fn write(&self, bend: &Bend) {
        let (cols, rows) = (self.cols, self.rows);
        let mut points = Vec::with_capacity((cols + 1) * (rows + 1));
        for j in 0..=rows {
            for i in 0..=cols {
                let (u, v) = Self::uv_of(self.window, cols, rows, i, j);
                points.push(bend.at([u, v], self.size));
            }
        }
        let point = |i: usize, j: usize| points[j * (cols + 1) + i];
        let (Some(position), Some(normal)) = (
            self.geometry.get_attribute("position"),
            self.geometry.get_attribute("normal"),
        ) else {
            return;
        };
        {
            let mut p = position.array_mut();
            let mut nrm = normal.array_mut();
            for j in 0..=rows {
                for i in 0..=cols {
                    let k = (j * (cols + 1) + i) * 3;
                    let q = point(i, j);
                    p[k] = q[0] as f32;
                    p[k + 1] = q[1] as f32;
                    p[k + 2] = q[2] as f32;
                    // the normal from the neighbors: right minus left across, up minus down
                    let (l, r) = (point(i.saturating_sub(1), j), point((i + 1).min(cols), j));
                    let (up, dn) = (point(i, j.saturating_sub(1)), point(i, (j + 1).min(rows)));
                    let a = [r[0] - l[0], r[1] - l[1], r[2] - l[2]];
                    let b = [up[0] - dn[0], up[1] - dn[1], up[2] - dn[2]];
                    let c = [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ];
                    let len = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-12);
                    nrm[k] = (c[0] / len) as f32;
                    nrm[k + 1] = (c[1] / len) as f32;
                    nrm[k + 2] = (c[2] / len) as f32;
                }
            }
        }
        position.set_needs_update();
        normal.set_needs_update();
    }
}

/// A damped spring toward a target (semi-implicit Euler, stepped in slices of at most 1/240 s so a long frame does
/// not blow it up). At rest it snaps to the target and says so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Damper {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    /// Stiffness (1/s²) and damping (1/s): 170 and 18 overshoot a little and settle in about half a second.
    pub stiffness: f64,
    pub damping: f64,
}

impl Damper {
    /// The bend's spring: a visible overshoot, settled in about 0.8 s.
    pub const BOUNCY: (f64, f64) = (150.0, 13.0);
    /// A control's follow: no overshoot to speak of.
    pub const FIRM: (f64, f64) = (260.0, 30.0);

    pub fn new(value: f64, (stiffness, damping): (f64, f64)) -> Damper {
        Damper {
            value,
            velocity: 0.0,
            target: value,
            stiffness,
            damping,
        }
    }

    /// Whether it still moves.
    pub fn moving(&self) -> bool {
        (self.value - self.target).abs() > 1e-4 || self.velocity.abs() > 1e-3
    }

    /// Steps `dt` seconds; says whether it still moves (at rest the value is the target exactly).
    pub fn step(&mut self, dt: f64) -> bool {
        if !self.moving() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let mut left = dt.clamp(0.0, 0.25);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let a = self.stiffness * (self.target - self.value) - self.damping * self.velocity;
            self.velocity += a * h;
            self.value += self.velocity * h;
            left -= h;
        }
        if self.moving() {
            true
        } else {
            self.value = self.target;
            self.velocity = 0.0;
            false
        }
    }

    /// Jumps to `value` at rest.
    pub fn snap(&mut self, value: f64) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }
}

/// A camera round a target: azimuth (0 straight on from +z, positive round to the right), elevation (positive
/// above) and distance, each on a spring toward where the pointer or the host sent it. A drag moves the targets; a
/// release flings them a little on.
#[derive(Clone, Copy, Debug)]
pub struct Gimbal {
    pub azimuth: Damper,
    pub elevation: Damper,
    pub distance: Damper,
    pub target: [f64; 3],
    /// The last drag's speed, radians a second (the fling).
    fling: [f64; 2],
}

impl Gimbal {
    /// The elevation's and the distance's limits.
    pub const ELEVATION: (f64, f64) = (-0.35, 1.15);
    pub const DISTANCE: (f64, f64) = (0.9, 6.0);

    pub fn new(azimuth: f64, elevation: f64, distance: f64, target: [f64; 3]) -> Gimbal {
        Gimbal {
            azimuth: Damper::new(azimuth, Damper::FIRM),
            elevation: Damper::new(elevation, Damper::FIRM),
            distance: Damper::new(distance, Damper::FIRM),
            target,
            fling: [0.0, 0.0],
        }
    }

    /// Sends the camera to a pose (sprung there).
    pub fn send(&mut self, azimuth: f64, elevation: f64, distance: f64) {
        self.azimuth.target = azimuth;
        self.elevation.target = elevation.clamp(Self::ELEVATION.0, Self::ELEVATION.1);
        self.distance.target = distance.clamp(Self::DISTANCE.0, Self::DISTANCE.1);
    }

    /// A drag of `by` canvas pixels on a canvas `height` pixels tall, over `dt` seconds: a whole canvas height turns
    /// the camera about 150 degrees.
    pub fn drag(&mut self, by: [f64; 2], height: f64, dt: f64) {
        let per = 2.6 / height.max(1.0);
        let (da, de) = (-by[0] * per, by[1] * per);
        self.azimuth.target += da;
        self.elevation.target =
            (self.elevation.target + de).clamp(Self::ELEVATION.0, Self::ELEVATION.1);
        if dt > 0.0 {
            self.fling = [da / dt, de / dt];
        }
    }

    /// The drag let go: the camera carries on a little the way it was going.
    pub fn release(&mut self) {
        let carry = 0.12;
        self.azimuth.target += (self.fling[0] * carry).clamp(-1.2, 1.2);
        self.elevation.target = (self.elevation.target + (self.fling[1] * carry).clamp(-0.5, 0.5))
            .clamp(Self::ELEVATION.0, Self::ELEVATION.1);
        self.fling = [0.0, 0.0];
    }

    /// The wheel off the panel: `notches` positive comes nearer.
    pub fn zoom(&mut self, notches: f64) {
        self.distance.target = (self.distance.target * (1.0 - 0.08 * notches))
            .clamp(Self::DISTANCE.0, Self::DISTANCE.1);
    }

    /// Steps `dt`; says whether the camera still moves.
    pub fn step(&mut self, dt: f64) -> bool {
        let a = self.azimuth.step(dt);
        let e = self.elevation.step(dt);
        let d = self.distance.step(dt);
        a || e || d
    }

    /// The camera's position now.
    pub fn eye(&self) -> [f64; 3] {
        let (a, e, d) = (
            self.azimuth.value,
            self.elevation.value,
            self.distance.value,
        );
        [
            self.target[0] + d * a.sin() * e.cos(),
            self.target[1] + d * e.sin(),
            self.target[2] + d * a.cos() * e.cos(),
        ]
    }
}

/// The distance at which a camera of vertical field of view `fov` (radians) on a canvas `aspect` wide per tall sees a
/// flat panel `size` world units fill `fill` of the canvas's height (or of its width, if that is the tighter): the
/// flat-on page at its own pixels when `fill` is the panel's share of the window.
pub fn flat_distance(size: [f64; 2], fov: f64, aspect: f64, fill: f64) -> f64 {
    let t = (fov / 2.0).tan();
    let by_height = size[1] / 2.0 / t / fill;
    let by_width = size[0] / 2.0 / (t * aspect.max(1e-3)) / fill;
    by_height.max(by_width)
}

/// Searches a `canvas`-sized picture for where the panel point `target` is drawn (`pick` raycasts a canvas point
/// against the panel): a coarse grid, then finer ones round the best, within `tolerance` panel points.
pub fn locate(
    canvas: (u32, u32),
    target: [f32; 2],
    tolerance: f32,
    mut pick: impl FnMut([f64; 2]) -> Option<PanelHit>,
) -> Option<[f64; 2]> {
    let (w, h) = (f64::from(canvas.0), f64::from(canvas.1));
    let mut best: Option<([f64; 2], f32)> = None;
    let mut centre = [w / 2.0, h / 2.0];
    let mut span = [w, h];
    for _ in 0..5 {
        let steps = 24;
        for i in 0..=steps {
            for j in 0..=steps {
                let at = [
                    (centre[0] - span[0] / 2.0 + span[0] * f64::from(i) / f64::from(steps))
                        .clamp(0.0, w),
                    (centre[1] - span[1] / 2.0 + span[1] * f64::from(j) / f64::from(steps))
                        .clamp(0.0, h),
                ];
                if let Some(hit) = pick(at) {
                    let d =
                        ((hit.at[0] - target[0]).powi(2) + (hit.at[1] - target[1]).powi(2)).sqrt();
                    if best.is_none_or(|(_, b)| d < b) {
                        best = Some((at, d));
                    }
                }
            }
        }
        let (at, _) = best?;
        centre = at;
        span = [span[0] / 8.0, span[1] / 8.0];
    }
    best.filter(|(_, d)| *d <= tolerance).map(|(at, _)| at)
}

#[cfg(test)]
#[path = "panel_bend_tests.rs"]
mod tests;
