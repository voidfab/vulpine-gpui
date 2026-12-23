//! Character-cell water. Port of ascii-pond's src/pond.ts (Copyright 2026
//! Jerry Xiao, Apache-2.0; see LICENSE-APACHE). Changed: bounded allocations,
//! a fixed-size queue, explicit sleep, no browser or animation callback.

const CAPACITY: usize = 64;
const TICK_MS: f64 = 33.;
const CALM: f32 = 0.07;

/// Coverage index into a five-glyph palette. Sign chooses the ink, not the glyph.
pub fn bucket(height: f32) -> u8 {
    match height.abs() {
        h if h > 0.6 => 4,
        h if h > 0.32 => 3,
        h if h > 0.16 => 2,
        h if h >= CALM => 1,
        _ => 0,
    }
}

/// Heights in row order. One row is two columns high. The outer cells stay fixed.
#[derive(Debug)]
pub struct Pond {
    cols: usize,
    rows: usize,
    current: Vec<f32>,
    previous: Vec<f32>,
    queue: Vec<(usize, f32)>,
    remainder: f64,
    moving: bool,
    pointer: Option<[f64; 2]>,
}

impl Pond {
    /// At least one interior cell and at most 2048 cells per axis. Query
    /// [`Self::size`] for the actual stride after a window resize.
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.clamp(3, 2048);
        let rows = rows.clamp(3, 2048);
        Self {
            cols,
            rows,
            current: vec![0.; cols * rows],
            previous: vec![0.; cols * rows],
            queue: Vec::with_capacity(CAPACITY),
            remainder: 0.,
            moving: false,
            pointer: None,
        }
    }

    pub fn size(&self) -> [usize; 2] {
        [self.cols, self.rows]
    }

    pub fn field(&self) -> &[f32] {
        &self.current
    }

    pub fn moving(&self) -> bool {
        self.moving || !self.queue.is_empty()
    }

    /// Clear the pointer on exit. Its position and splashes are in cells.
    pub fn set_pointer(&mut self, at: Option<[f64; 2]>) {
        self.pointer = at.filter(|[x, y]| x.is_finite() && y.is_finite());
    }

    pub(crate) fn pointer(&self) -> Option<[f64; 2]> {
        self.pointer
    }

    fn index(&self, x: f64, y: f64) -> Option<usize> {
        let (x, y) = (x.round() as usize, y.round() as usize);
        if (1..self.cols - 1).contains(&x) && (1..self.rows - 1).contains(&y) {
            Some(y * self.cols + x)
        } else {
            None
        }
    }

    /// Queue a press (typically 6) or a passing ripple (2.2). A burst
    /// between steps cannot accumulate an unbounded number of impulses.
    pub fn splash(&mut self, x: f64, y: f64, amplitude: f32) {
        if self.queue.len() < CAPACITY
            && amplitude.is_finite()
            && amplitude != 0.
            && let Some(index) = self.index(x, y)
        {
            self.queue.push((index, amplitude.clamp(-16., 16.)));
        }
    }

    /// Immediate wake, unlike a queued pointer impulse.
    pub fn disturb(&mut self, x: f64, y: f64, amplitude: f32) {
        if amplitude.is_finite()
            && amplitude != 0.
            && let Some(index) = self.index(x, y)
        {
            self.current[index] -= amplitude.clamp(-16., 16.);
            self.moving = true;
        }
    }

    /// The host can stop scheduling as soon as this returns false.
    pub fn step(&mut self, dt_ms: f64) -> bool {
        if !self.moving() {
            return false;
        }
        self.advance(dt_ms, |_| {})
    }

    pub(crate) fn advance(&mut self, dt_ms: f64, mut wakes: impl FnMut(&mut Self)) -> bool {
        if dt_ms.is_finite() {
            self.remainder += dt_ms.clamp(0., 100.);
        }
        let ticks = (self.remainder / TICK_MS) as usize;
        self.remainder %= TICK_MS;
        for _ in 0..ticks.min(4) {
            if self.moving {
                self.propagate();
            }
            for (i, amplitude) in self.queue.drain(..) {
                self.current[i] -= amplitude;
                self.moving = true;
            }
            wakes(self);
            if self.moving && self.current.iter().all(|h| h.abs() < CALM) {
                // A later pointer press must not resurrect the last ripple.
                self.current.fill(0.);
                self.previous.fill(0.);
                self.moving = false;
            }
        }
        self.moving()
    }

    fn propagate(&mut self) {
        let w = self.cols;
        let cur = &self.current;
        for y in 1..self.rows - 1 {
            for x in 1..w - 1 {
                let i = y * w + x;
                self.previous[i] = 0.93
                    * (0.75 * cur[i] - self.previous[i]
                        + 0.5 * (cur[i - 1] + cur[i + 1])
                        + 0.125 * (cur[i - w] + cur[i + w]));
            }
        }
        std::mem::swap(&mut self.current, &mut self.previous);
    }
}
