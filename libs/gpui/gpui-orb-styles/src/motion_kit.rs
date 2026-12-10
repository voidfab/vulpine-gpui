//! The shared motion-test kit. Picture measures a look's test calls to say "it moves, and it does not pulse" in a few
//! lines, in place of a copy of Mercury's motion tests (the `mercury_motion_tests.rs`, which these are factored from).
//!
//! Every measure reads RGBA8 pictures as drawn (premultiplied, over black) at any side, and works on luma (Rec. 709
//! weights, 0..255):
//!
//! - [`Lattice`]: the blob-scale picture, a box average an eighth of the side across at lattice points a sixteenth of
//!   the side apart, inside a circle about the centre (the `blob_cells`, its 128 px numbers scaled);
//! - [`correlation`]: Pearson's, 1 for the same picture, near 0 for unrelated ones;
//! - [`blob_change`]: the mean blob-scale change, in levels of 255;
//! - [`together`]: the share of a change that is global (1 a pure pulse, 0 light only moving about);
//! - [`best_turn`]: the best correlation under a turn of the earlier picture (a pinwheel is given back whole by one);
//! - [`pixels_moved`]: the share of covered pixels whose channels moved by more than a few levels (fine motion that a
//!   box average hides: a grain, a twinkle);
//! - [`light_steps`]: the mean light's largest step and its whole wander;
//! - [`deepest_period`]: the deepest periodic part of a series in a band (a breath).
//!
//! CPU only: the GPU is the caller's (`render::picture`).

/// Luma of an RGBA8 pixel (Rec. 709 weights on the stored values, 0..255).
pub(crate) fn luma(p: &[u8; 4]) -> f64 {
    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
}

/// A picture's luma, pixel by pixel (row-major).
pub(crate) fn luma_grid(rgba: &[u8]) -> Vec<f64> {
    rgba.as_chunks::<4>().0.iter().map(luma).collect()
}

/// The mean luma inside the circle of `radius` px about the centre.
pub(crate) fn mean_light(luma: &[f64], side: u32, radius: f64) -> f64 {
    let s = side as usize;
    let mid = f64::from(side) / 2.0 - 0.5;
    let (mut sum, mut n) = (0.0, 0.0);
    for (i, v) in luma.iter().enumerate() {
        let (x, y) = ((i % s) as f64 - mid, (i / s) as f64 - mid);
        if x * x + y * y <= radius * radius {
            sum += v;
            n += 1.0;
        }
    }
    sum / f64::max(n, 1.0)
}

/// The blob-scale lattice for a picture `side` px square: boxes `side / 8` across at points `side / 16` apart, those
/// whose box sits inside `radius` px of the centre.
#[derive(Clone, Debug)]
pub(crate) struct Lattice {
    side: u32,
    points: Vec<(f64, f64)>,
    half: i32,
}

impl Lattice {
    /// The lattice at 128 px is `Lattice::new(128, 46.0)` (16 px boxes, 8 px apart, inside the liquid).
    pub(crate) fn new(side: u32, radius: f64) -> Lattice {
        let step = (side / 16).max(1) as i32;
        let half = (side / 16).max(1) as i32;
        let reach = radius - f64::from(half);
        let mut points = Vec::new();
        let n = (reach / f64::from(step)).floor() as i32;
        for gy in -n..=n {
            for gx in -n..=n {
                let (x, y) = (f64::from(gx * step), f64::from(gy * step));
                if x * x + y * y <= reach * reach {
                    points.push((x, y));
                }
            }
        }
        Lattice { side, points, half }
    }

    pub(crate) fn len(&self) -> usize {
        self.points.len()
    }

    /// The box means at every point, the lattice turned by `turn` radians about the centre first (0: as drawn).
    pub(crate) fn cells(&self, luma: &[f64], turn: f64) -> Vec<f64> {
        let side = self.side as i32;
        let mid = f64::from(self.side) / 2.0;
        let (sn, cs) = turn.sin_cos();
        let h = self.half;
        let area = f64::from(4 * h * h);
        self.points
            .iter()
            .map(|&(x, y)| {
                let cx = (mid + cs * x - sn * y).round() as i32;
                let cy = (mid + sn * x + cs * y).round() as i32;
                let mut sum = 0.0;
                for j in -h..h {
                    for i in -h..h {
                        let (px, py) = ((cx + i).clamp(0, side - 1), (cy + j).clamp(0, side - 1));
                        sum += luma[(py * side + px) as usize];
                    }
                }
                sum / area
            })
            .collect()
    }
}

/// Pearson's correlation of two cell lists (1 the same picture, 0 unrelated; 1 for two flat lists, which cannot be
/// told apart).
pub(crate) fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma) * (x - ma);
        bb += (y - mb) * (y - mb);
    }
    if aa * bb < 1e-12 {
        return 1.0;
    }
    ab / (aa * bb).sqrt()
}

/// The mean absolute blob-scale change between two cell lists, levels of 255.
pub(crate) fn blob_change(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (y - x).abs()).sum::<f64>() / a.len().max(1) as f64
}

/// Together-ness: the mean cell's signed change over the mean cell's absolute change. 1 is a pure pulse (the whole
/// picture brightening or dimming together), 0 light only moving from place to place; `None` when nothing changed.
pub(crate) fn together(a: &[f64], b: &[f64]) -> Option<f64> {
    let signed = a.iter().zip(b).map(|(x, y)| y - x).sum::<f64>();
    let absolute = a.iter().zip(b).map(|(x, y)| (y - x).abs()).sum::<f64>();
    (absolute > 1e-6 * a.len() as f64).then(|| signed.abs() / absolute)
}

/// The best correlation of `later` with `earlier` turned by any of `steps` turns each way of `every` radians (a
/// wheel going round is given back whole by one of them).
pub(crate) fn best_turn(
    lattice: &Lattice,
    earlier: &[f64],
    later: &[f64],
    steps: i32,
    every: f64,
) -> f64 {
    (-steps..=steps)
        .map(|k| correlation(&lattice.cells(earlier, f64::from(k) * every), later))
        .fold(f64::MIN, f64::max)
}

/// The share of covered pixels (alpha at least half in either) where any colour channel moved by more than `delta`
/// levels.
pub(crate) fn pixels_moved(a: &[u8], b: &[u8], delta: u8) -> f64 {
    let (mut covered, mut moved) = (0usize, 0usize);
    for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        if p[3] < 128 && q[3] < 128 {
            continue;
        }
        covered += 1;
        if (0..3).any(|c| p[c].abs_diff(q[c]) > delta) {
            moved += 1;
        }
    }
    moved as f64 / covered.max(1) as f64
}

/// The mean light's largest step from one sample to the next and its whole wander (highest less lowest), both as
/// shares of its mean.
pub(crate) fn light_steps(series: &[f64]) -> (f64, f64) {
    let mean = series.iter().sum::<f64>() / series.len().max(1) as f64;
    if mean <= 0.0 {
        return (0.0, 0.0);
    }
    let step = series
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f64::max);
    let (lo, hi) = series
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    (step / mean, (hi - lo) / mean)
}

/// The deepest periodic part of `series` (sampled `rate` times a second) between `low` and `high` Hz, as a share of its
/// mean, and where: the straight-line trend is taken off, the rest is weighed by a Hann window and read at every whole
/// number of cycles in the run that falls in the band (a pure sine of amplitude a reads a). The breath guard.
pub(crate) fn deepest_period(series: &[f64], rate: f64, low: f64, high: f64) -> (f64, f64) {
    let n = series.len() as f64;
    let mean = series.iter().sum::<f64>() / n;
    let mid = (n - 1.0) / 2.0;
    let (mut num, mut den) = (0.0, 0.0);
    for (i, v) in series.iter().enumerate() {
        num += (i as f64 - mid) * (v - mean);
        den += (i as f64 - mid) * (i as f64 - mid);
    }
    let slope = num / den;
    let tau = std::f64::consts::TAU;
    let (mut best, mut at) = (0.0, 0.0);
    let mut cycles = 1.0;
    while cycles * rate / n <= high {
        let hz = cycles * rate / n;
        if hz >= low {
            let (mut re, mut im, mut weight) = (0.0, 0.0, 0.0);
            for (i, v) in series.iter().enumerate() {
                let i = i as f64;
                let hann = 0.5 - 0.5 * (tau * i / (n - 1.0)).cos();
                let x = v - mean - slope * (i - mid);
                re += hann * x * (tau * cycles * i / n).cos();
                im += hann * x * (tau * cycles * i / n).sin();
                weight += hann;
            }
            let depth = 2.0 * (re * re + im * im).sqrt() / weight / mean;
            if depth > best {
                (best, at) = (depth, hz);
            }
        }
        cycles += 1.0;
    }
    (best, at)
}

#[cfg(test)]
#[path = "motion_kit_tests.rs"]
mod tests;
