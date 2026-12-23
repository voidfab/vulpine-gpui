//! An append-only series for live plots: samples kept in x order with a pyramid of min/max summaries over them, so a
//! plot of a million samples is decimated to its pixel width without reading every sample, and every peak and trough
//! survives at any zoom. After iced-liveplot's summary levels and min/max decimation (MIT; the technique, re-derived
//! here: the pyramid holds sample indices, and a range query takes the largest whole blocks it can and reads raw
//! samples only at its two ragged ends).
//!
//! - [`Stream::push`]: one sample, amortised O(1): every [`BASE`] samples seal a level-0 block, and two sealed blocks of
//!   one level seal one of the next.
//! - [`Stream::extent`]: the lowest and highest sample of an index range, in O(BASE + levels) reads.
//! - [`Stream::decimate`]: an x range cut into equal buckets, each bucket's lowest and highest sample in x order,
//!   so a polyline through them keeps every extreme ([`Stream::series`] makes it a [`Series`] for [`super::Plot`]).
//!
//! Plain numbers in, nothing about what they mean; no window needed to test it.

use gpui::Rgba;

use super::Series;

/// Samples per level-0 block.
pub const BASE: usize = 64;

/// The indices of a range's lowest and highest sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub min: usize,
    pub max: usize,
}

/// An append-only series: x never goes back.
#[derive(Clone, Debug, Default)]
pub struct Stream {
    x: Vec<f64>,
    y: Vec<f32>,
    /// `levels[k][j]` is the extent of samples `j * (BASE << k)..(j + 1) * (BASE << k)`, sealed blocks only.
    levels: Vec<Vec<Extent>>,
    /// First sample after each explicitly missing interval. Never infer a gap
    /// from an irregular sampling rate or treat a missing value as zero.
    breaks: Vec<usize>,
}

impl Stream {
    pub fn new() -> Self {
        Self::default()
    }

    /// Room for `n` samples before the first reallocation.
    pub fn with_capacity(n: usize) -> Self {
        Stream {
            x: Vec::with_capacity(n),
            y: Vec::with_capacity(n),
            levels: Vec::new(),
            breaks: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.y.len()
    }

    pub fn is_empty(&self) -> bool {
        self.y.is_empty()
    }

    /// Sample `i`.
    pub fn get(&self, i: usize) -> Option<(f64, f32)> {
        Some((*self.x.get(i)?, *self.y.get(i)?))
    }

    /// The first and last x, once there is a sample.
    pub fn x_range(&self) -> Option<(f64, f64)> {
        Some((*self.x.first()?, *self.x.last()?))
    }

    /// The lowest and highest y over every sample.
    pub fn y_range(&self) -> Option<(f32, f32)> {
        let e = self.extent(0, self.len())?;
        Some((self.y[e.min], self.y[e.max]))
    }

    /// How many summary levels there are (a million samples at [`BASE`] 64 make 14).
    pub fn levels(&self) -> usize {
        self.levels.len()
    }

    /// Appends a sample. Refused (false) when either number is not finite or `x` is before the last sample's.
    pub fn push(&mut self, x: f64, y: f32) -> bool {
        if !(x.is_finite() && y.is_finite()) || self.x.last().is_some_and(|&last| x < last) {
            return false;
        }
        self.x.push(x);
        self.y.push(y);
        let n = self.y.len();
        if n.is_multiple_of(BASE) {
            let block = self.scan(n - BASE, n).expect("a full block");
            self.seal(0, block);
        }
        true
    }

    /// Append a reading without joining it to its predecessor. A rejected
    /// reading changes neither the summaries nor the set of breaks.
    pub fn push_after_gap(&mut self, x: f64, y: f32) -> bool {
        let at = self.len();
        if !self.push(x, y) {
            return false;
        }
        if at > 0 {
            self.breaks.push(at);
        }
        true
    }

    /// Number of interruptions between measured runs.
    pub fn gaps(&self) -> usize {
        self.breaks.len()
    }

    fn seal(&mut self, level: usize, block: Extent) {
        if self.levels.len() <= level {
            self.levels.push(Vec::new());
        }
        self.levels[level].push(block);
        let blocks = &self.levels[level];
        if blocks.len().is_multiple_of(2) {
            let pair = self.merge(Some(blocks[blocks.len() - 2]), blocks[blocks.len() - 1]);
            self.seal(level + 1, pair);
        }
    }

    /// The two extents as one: the lower min and the higher max, the earlier sample on a tie.
    fn merge(&self, a: Option<Extent>, b: Extent) -> Extent {
        let Some(a) = a else {
            return b;
        };
        let pick = |i: usize, j: usize, lower: bool| {
            let (yi, yj) = (self.y[i], self.y[j]);
            let better = if lower { yj < yi } else { yj > yi };
            if better || (yj == yi && j < i) {
                j
            } else {
                i
            }
        };
        Extent {
            min: pick(a.min, b.min, true),
            max: pick(a.max, b.max, false),
        }
    }

    /// Every sample of `a..b` read once (the reference the pyramid is checked against).
    pub fn scan(&self, a: usize, b: usize) -> Option<Extent> {
        let b = b.min(self.len());
        (a..b).fold(None, |acc, i| {
            Some(self.merge(acc, Extent { min: i, max: i }))
        })
    }

    /// The extent of samples `a..b` from the pyramid: the largest sealed blocks that fit, raw samples between.
    pub fn extent(&self, a: usize, b: usize) -> Option<Extent> {
        self.walk(a, b).0
    }

    /// [`Stream::extent`] and how many blocks and samples it read.
    fn walk(&self, a: usize, b: usize) -> (Option<Extent>, usize) {
        let b = b.min(self.len());
        let mut acc = None;
        let mut reads = 0;
        let mut i = a;
        while i < b {
            reads += 1;
            let block = (0..self.levels.len()).rev().find_map(|k| {
                let size = BASE << k;
                let j = i / size;
                (i.is_multiple_of(size) && i + size <= b && j < self.levels[k].len())
                    .then(|| (self.levels[k][j], size))
            });
            let (e, step) = block.unwrap_or((Extent { min: i, max: i }, 1));
            acc = Some(self.merge(acc, e));
            i += step;
        }
        (acc, reads)
    }

    /// The first sample at or after `x`.
    fn index_at(&self, x: f64) -> usize {
        self.x.partition_point(|&v| v < x)
    }

    /// The bucket index ranges of `x` cut into `buckets` equal spans (the last span includes its right end).
    pub fn buckets(&self, (lo, hi): (f64, f64), buckets: usize) -> Vec<(usize, usize)> {
        if buckets == 0 || !(lo.is_finite() && hi.is_finite()) || hi < lo {
            return Vec::new();
        }
        let span = hi - lo;
        let edge = |k: usize| lo + span * k as f64 / buckets as f64;
        let end = self.x.partition_point(|&v| v <= hi);
        (0..buckets)
            .map(|k| {
                let a = self.index_at(edge(k));
                let b = if k + 1 == buckets {
                    end
                } else {
                    self.index_at(edge(k + 1))
                };
                (a, b.max(a))
            })
            .collect()
    }

    /// `x` cut into `buckets` equal spans, each span's lowest and highest sample in x order (one when they are the
    /// same sample; none for an empty span).
    pub fn decimate(&self, x: (f64, f64), buckets: usize) -> Vec<(f64, f32)> {
        let mut out = Vec::with_capacity(buckets * 2);
        self.visit_extrema(x, buckets, |i| out.push((self.x[i], self.y[i])));
        out
    }

    fn visit_extrema(&self, x: (f64, f64), buckets: usize, mut visit: impl FnMut(usize)) {
        for (a, b) in self.buckets(x, buckets) {
            let Some(e) = self.extent(a, b) else {
                continue;
            };
            let (first, second) = if e.min <= e.max {
                (e.min, e.max)
            } else {
                (e.max, e.min)
            };
            visit(first);
            if second != first {
                visit(second);
            }
        }
    }

    /// [`Stream::decimate`] at one bucket per `px_per_bucket` px of a `width_px` plot (2 px keeps a min and a max a
    /// pixel each).
    pub fn decimate_px(&self, x: (f64, f64), width_px: f32, px_per_bucket: f32) -> Vec<(f64, f32)> {
        self.decimate(x, Self::bucket_count(width_px, px_per_bucket))
    }

    fn bucket_count(width_px: f32, px_per_bucket: f32) -> usize {
        let per = if px_per_bucket.is_finite() && px_per_bucket > 0.0 {
            px_per_bucket
        } else {
            2.0
        };
        let buckets = if width_px.is_finite() && width_px > 0.0 {
            (width_px / per).ceil() as usize
        } else {
            0
        };
        buckets.max(1)
    }

    /// The decimated range as a plot line, x relative to the range's start (f32 holds an offset where it would lose
    /// a large absolute time).
    pub fn series(&self, x: (f64, f64), width_px: f32, color: Rgba, width: f32) -> Series {
        Series {
            points: self
                .decimate_px(x, width_px, 2.0)
                .into_iter()
                .map(|(px, py)| ((px - x.0) as f32, py))
                .collect(),
            color,
            width,
        }
    }

    /// Like [`Self::series`], but split the visible stroke at each explicit gap.
    /// Decimate once across the viewport, not once per run: even alternating
    /// missing samples cannot grow the output beyond two points per bucket.
    pub fn runs(&self, x: (f64, f64), width_px: f32, color: Rgba, width: f32) -> Vec<Series> {
        if self.breaks.is_empty() {
            return vec![self.series(x, width_px, color, width)];
        }
        let mut runs = Vec::new();
        let mut points = Vec::new();
        let mut previous = None;
        self.visit_extrema(x, Self::bucket_count(width_px, 2.), |i| {
            let run = self.breaks.partition_point(|&start| start <= i);
            if previous.replace(run).is_some_and(|p| p != run) {
                runs.push(Series {
                    points: std::mem::take(&mut points),
                    color,
                    width,
                });
            }
            points.push(((self.x[i] - x.0) as f32, self.y[i]));
        });
        if !points.is_empty() {
            runs.push(Series {
                points,
                color,
                width,
            });
        }
        runs
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
