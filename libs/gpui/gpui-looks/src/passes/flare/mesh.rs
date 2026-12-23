//! The flare baked as a mesh. [`super::bake`] splats one point a ray, so a ghost that is thrown wide (most of them) is
//! a cloud of dots the soften pass cannot close: grain. Here each ghost's pupil grid is carried to the sensor corner by
//! corner and every cell of it is filled as two triangles, its light spread over the area it lands on. A ghost is then
//! what it is in a photograph: a smooth disc (or the iris's polygon, [`super::Iris`]) with an edge, bright where the
//! grid folds on itself, colored at its rim where the three wavelengths part.
//!
//! - The same rays and weights as the point bake ([`super::trace_ghost`]): a cell's light is its share of the pupil
//!   times the mean weight of its corners, over the triangle's area in pixels. A triangle under half a pixel is one
//!   bilinear splat, so a ghost in focus keeps all its light.
//! - A cell with a corner clipped (the iris's edge, an element's rim) lies on the ghost's edge: it is traced again as
//!   smaller cells ([`MeshOptions::edge`] a side), and a small cell with one corner clipped is filled as the triangle
//!   of the other three. An edge is cut far finer than the grid, while the ghost's inside is traced no finer.
//! - On [`super::BANDS`] threads, a ghost pair to a thread in turn, summed in band order: the same sprite every run and
//!   on every machine.
//!
//! After Hullin, Eisemann, Seidel and Lee, "Physically-Based Real-Time Lens Flare Rendering" (2011), the idea only: a
//! ghost as a deformed pupil grid. Written here on the CPU from that idea; no code of theirs.

use super::{
    add, normalize, pack, scale, splat, trace_ghost_iris, FlareSprite, Iris, Lens, LensError, Ray,
    BANDS, WAVELENGTHS,
};

/// How a mesh bake samples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshOptions {
    /// Pupil cells a side (the grid has one more corner a side).
    pub grid: u32,
    /// Half the sensor square the sprite covers, mm.
    pub sensor_half: f32,
    /// Overall gain ([`super::BakeOptions::gain`]'s).
    pub gain: f32,
    /// A box blur's radius (px), run twice: a mesh needs little (1 takes the stair off an edge; 0: none).
    pub soften: u32,
    /// The stop's opening.
    pub iris: Iris,
    /// How many cells a side a grid cell on a ghost's edge is cut into (1: not cut; 4 while a light moves, 8 for a
    /// still, where a ghost's rim is looked at).
    pub edge: u32,
    /// The widest ghost kept, as a share of the sprite's area (its bounding box's). A lens throws most of its ghosts
    /// far wider than the frame: together they are an even veil that lifts the dark and hides the ghosts with a shape.
    /// A ghost fades out from six tenths of this share and is gone at it. `f32::INFINITY` keeps every ghost (the
    /// lens's whole light, as [`super::bake`] has it).
    pub widest: f32,
}

impl Default for MeshOptions {
    /// 48 cells a side over a 36 mm square, softened by 1 px, the round stop wide open, every ghost kept.
    fn default() -> Self {
        MeshOptions {
            grid: 48,
            sensor_half: 18.0,
            gain: 10_000.0,
            soften: 1,
            iris: Iris::ROUND,
            edge: 4,
            widest: f32::INFINITY,
        }
    }
}

/// A corner of a ghost's grid on the sprite: pixels (a pixel's middle at whole numbers) and the ray's weight.
type Corner = Option<([f32; 2], f32)>;

/// The narrowest box (pixels) whose rows are worth solving for their ends: a smaller one is walked.
const SPAN_FROM: i64 = 8;

/// Adds `energy` over the triangle `p` (pixels) to `channel` of `acc` (`px` square), evenly: every pixel whose middle
/// the triangle covers takes `energy / area`. A triangle under half a pixel, or thinner than a pixel, is one bilinear
/// splat at its middle.
fn fill(acc: &mut [[f32; 3]], px: u32, p: [[f32; 2]; 3], channel: usize, energy: f32) {
    if energy <= 0.0 || !p.iter().flatten().all(|v| v.is_finite()) {
        return;
    }
    let min = |k: usize| p[0][k].min(p[1][k]).min(p[2][k]);
    let max = |k: usize| p[0][k].max(p[1][k]).max(p[2][k]);
    let (x_lo, x_hi, y_lo, y_hi) = (min(0), max(0), min(1), max(1));
    let side = px as f32;
    if x_hi < -0.5 || y_hi < -0.5 || x_lo > side - 0.5 || y_lo > side - 0.5 {
        return;
    }
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let doubled = cross(p[0], p[1], p[2]);
    let area = doubled.abs() * 0.5;
    if area < 0.5 || x_hi - x_lo < 1.0 || y_hi - y_lo < 1.0 {
        let middle = [
            (p[0][0] + p[1][0] + p[2][0]) / 3.0,
            (p[0][1] + p[1][1] + p[2][1]) / 3.0,
        ];
        splat(acc, px, middle[0], middle[1], channel, energy);
        return;
    }
    let level = energy / area;
    let turn = doubled.signum();
    let last = px as i64 - 1;
    let (x0, x1) = ((x_lo.ceil() as i64).max(0), (x_hi.floor() as i64).min(last));
    let (y0, y1) = ((y_lo.ceil() as i64).max(0), (y_hi.floor() as i64).min(last));
    let edges = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
    let inside = |x: i64, y: f32| {
        let at = [x as f32, y];
        edges.iter().all(|&(a, b)| cross(a, b, at) * turn >= 0.0)
    };
    for y in y0..=y1 {
        let row = y as usize * px as usize;
        let line = y as f32;
        let (mut from, mut to) = (x0, x1);
        if x1 - x0 >= SPAN_FROM {
            // where the three edges cross this row, a pixel wider each way for the division's rounding
            let (mut lo, mut hi) = (x0 as f32, x1 as f32);
            for &(a, b) in &edges {
                let rise = (b[1] - a[1]) * turn;
                if rise != 0.0 {
                    let x = a[0] + (b[0] - a[0]) * turn * (line - a[1]) / rise;
                    if rise > 0.0 {
                        hi = hi.min(x + 1.0);
                    } else {
                        lo = lo.max(x - 1.0);
                    }
                }
            }
            (from, to) = (from.max(lo.floor() as i64), to.min(hi.ceil() as i64));
        }
        // a row of a triangle is one run of pixels: find its two ends with the exact test, fill between them
        while from <= to && !inside(from, line) {
            from += 1;
        }
        while to >= from && !inside(to, line) {
            to -= 1;
        }
        if from <= to {
            for pixel in &mut acc[row + from as usize..=row + to as usize] {
                pixel[channel] += level;
            }
        }
    }
}

/// The cell whose corners are `cell` (in order round it: 00, 10, 11, 01), each of its triangles carrying `half`:
/// all four corners, two triangles; one corner clipped, the triangle of the other three.
fn fill_cell(acc: &mut [[f32; 3]], px: u32, cell: [Corner; 4], channel: usize, half: f32) {
    let mut tri = |a: usize, b: usize, c: usize| {
        if let (Some((pa, wa)), Some((pb, wb)), Some((pc, wc))) = (cell[a], cell[b], cell[c]) {
            fill(acc, px, [pa, pb, pc], channel, half * (wa + wb + wc) / 3.0);
        }
    };
    match cell.iter().filter(|c| c.is_some()).count() {
        4 => {
            tri(0, 1, 2);
            tri(0, 2, 3);
        }
        3 => {
            let gone = cell.iter().position(Option::is_none).unwrap_or(0);
            tri((gone + 1) % 4, (gone + 2) % 4, (gone + 3) % 4);
        }
        _ => {}
    }
}

/// How much of a ghost whose grid lands at `corners` is kept under [`MeshOptions::widest`]: all of it while it is
/// spread over less than six tenths of the widest share of the sprite, none at the widest, eased between. How wide a
/// ghost is spread is read from the middle eight tenths of its corners each way (scaled back up to the whole), so a
/// few rays thrown far by a fold do not make a compact ghost count as wide.
fn keep(corners: &[Corner], px: u32, widest: f32) -> f32 {
    if !widest.is_finite() {
        return 1.0;
    }
    // a few hundred corners say how wide it is as well as all of them
    let stride = (corners.len() / 400).max(1);
    let mut xs: Vec<f32> = Vec::new();
    let mut ys: Vec<f32> = Vec::new();
    for (p, _) in corners.iter().step_by(stride).flatten() {
        if p[0].is_finite() && p[1].is_finite() {
            xs.push(p[0]);
            ys.push(p[1]);
        }
    }
    if xs.is_empty() {
        return 0.0;
    }
    let middle = |v: &mut [f32]| {
        let last = v.len() - 1;
        let lo = *v.select_nth_unstable_by(last / 10, f32::total_cmp).1;
        let hi = *v.select_nth_unstable_by(last - last / 10, f32::total_cmp).1;
        // eight tenths of an even spread, back up to the whole
        (hi - lo) / 0.8
    };
    let share = middle(&mut xs) * middle(&mut ys) / (px as f32 * px as f32);
    let t = ((share - 0.6 * widest) / (0.4 * widest).max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// One ghost pair's three wavelengths filled into `acc`. A cell of the pupil grid some of whose corners are clipped
/// (the iris's edge, an element's rim, the pupil's own) lies on the ghost's edge: it is traced again as
/// [`MeshOptions::edge`] by `edge` smaller cells, so the edge is cut that many times as finely as the grid without
/// tracing the ghost's inside any finer.
fn ghost(
    lens: &Lens,
    src_dir: [f32; 2],
    pair: (usize, usize),
    px: u32,
    opts: &MeshOptions,
    acc: &mut [[f32; 3]],
    corners: &mut Vec<Corner>,
) {
    let Some(first) = lens.surfaces.first() else {
        return;
    };
    let (at, sensor) = lens.vertices();
    let dir = normalize([src_dir[0].tan(), src_dir[1].tan(), 1.0]);
    let front = first.semi_aperture;
    let n = opts.grid.max(1) as usize;
    // a cell carries its share of the pupil's light; a triangle half of it
    let mut half_cell = opts.gain / (n * n) as f32 * 0.5;
    let to_px = px as f32 / (2.0 * opts.sensor_half);
    let fine = opts.edge.clamp(1, 16) as usize;
    let mut edge: Vec<Corner> = Vec::with_capacity((fine + 1) * (fine + 1));
    for (channel, &lambda) in WAVELENGTHS.iter().enumerate() {
        // where the ray through the pupil at (u, v) in -1..1 lands
        let trace = |u: f32, v: f32| -> Corner {
            // the pupil's rim is the front element's: corners sit just inside it, never on it
            if u * u + v * v > 1.0 {
                return None;
            }
            let origin = add(
                [u * front * 0.999, v * front * 0.999, 0.0],
                scale(dir, -5.0 / dir[2]),
            );
            let ray = Ray { origin, dir };
            trace_ghost_iris(lens, &at, sensor, ray, pair, lambda, &opts.iris).map(|h| {
                (
                    [
                        (h.x + opts.sensor_half) * to_px - 0.5,
                        (opts.sensor_half - h.y) * to_px - 0.5,
                    ],
                    h.weight,
                )
            })
        };
        let at_grid = |k: usize| k as f32 / n as f32 * 2.0 - 1.0;
        corners.clear();
        for j in 0..=n {
            for i in 0..=n {
                corners.push(trace(at_grid(i), at_grid(j)));
            }
        }
        if channel == 0 {
            // how wide this ghost lands, judged once (on the first wavelength, so its three colors fade as one)
            let kept = keep(corners, px, opts.widest);
            if kept <= 0.0 {
                return;
            }
            half_cell *= kept;
        }
        for j in 0..n {
            for i in 0..n {
                let k = j * (n + 1) + i;
                let cell = [
                    corners[k],
                    corners[k + 1],
                    corners[k + n + 2],
                    corners[k + n + 1],
                ];
                match cell.iter().filter(|c| c.is_some()).count() {
                    4 => fill_cell(acc, px, cell, channel, half_cell),
                    0 => {}
                    _ => {
                        // on the edge: the same cell as smaller cells
                        let step = 2.0 / n as f32 / fine as f32;
                        let (u0, v0) = (at_grid(i), at_grid(j));
                        edge.clear();
                        for b in 0..=fine {
                            for a in 0..=fine {
                                edge.push(trace(u0 + a as f32 * step, v0 + b as f32 * step));
                            }
                        }
                        let small = half_cell / (fine * fine) as f32;
                        for b in 0..fine {
                            for a in 0..fine {
                                let e = b * (fine + 1) + a;
                                let cut =
                                    [edge[e], edge[e + 1], edge[e + fine + 2], edge[e + fine + 1]];
                                fill_cell(acc, px, cut, channel, small);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Every ghost pair of `lens` for a source at `src_dir` (its angles off the axis, radians, across and up), filled as
/// meshes into a `px` square sprite.
pub fn bake_mesh(
    lens: &Lens,
    src_dir: [f32; 2],
    px: u32,
    opts: MeshOptions,
) -> Result<FlareSprite, LensError> {
    if lens.surfaces.is_empty() {
        return Err(LensError::Empty);
    }
    let px = px.max(1);
    let cells = (px * px) as usize;
    let pairs = lens.pairs();
    let bands: Vec<Vec<[f32; 3]>> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..BANDS as usize)
            .map(|band| {
                let (pairs, opts) = (&pairs, &opts);
                scope.spawn(move || {
                    let mut acc = vec![[0.0_f32; 3]; cells];
                    let mut corners = Vec::new();
                    for pair in pairs.iter().skip(band).step_by(BANDS as usize) {
                        ghost(lens, src_dir, *pair, px, opts, &mut acc, &mut corners);
                    }
                    acc
                })
            })
            .collect();
        hands
            .into_iter()
            .map(|hand| hand.join().unwrap_or_else(|_| vec![[0.0; 3]; cells]))
            .collect()
    });
    let mut acc = vec![[0.0_f32; 3]; cells];
    for band in &bands {
        for (sum, part) in acc.iter_mut().zip(band) {
            for c in 0..3 {
                sum[c] += part[c];
            }
        }
    }
    Ok(pack(acc, px, opts.soften))
}

#[cfg(test)]
#[path = "mesh_tests.rs"]
mod tests;
