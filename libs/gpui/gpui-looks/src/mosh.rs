//! The datamosh hand-over's rules: a software block codec that keeps decoding motion onto the old picture, so the
//! outgoing look's texture is dragged along the incoming look's shapes until each block heals back to the clean frame.
//! Pure and library-shaped: no window, no device, nothing of vulpine's; `passes::mosh` runs the same rules in WGSL
//! (`wgsl/mosh.wgsl`) over the previous-frame buffer (`passes::history`), and [`Twin`] is their CPU twin the tests hold
//! the GPU to.
//!
//! Per frame of a hand-over at `progress` (0 to 1):
//!
//! - **Motion.** For each [`Mosh::block`]-pixel block of the incoming frame, block matching against the outgoing frame
//!   (held still for the whole hand-over, the reference): nine taps a block, a sum of absolute differences per
//!   candidate over ±[`Mosh::search`] steps of [`Mosh::step`] pixels, plus a small bias for length so a flat block
//!   keeps a zero vector. The best candidate is the block's motion; its mean difference per channel is its error.
//! - **Decode.** A block that has not healed is predicted from the held accumulator at the pixel plus its motion (pure
//!   motion, no residual: the mosh), so the outgoing look's texture is redrawn in the incoming look's arrangement and
//!   drifts further each frame. A healed block is the incoming frame itself.
//! - **Drift.** Two looks of one still picture match with no motion, so an unhealed block is also pushed along a slow
//!   field of directions ([`drift_direction`], [`Mosh::drift_step`]): the held picture melts in sheets, fading to
//!   still by the end, as a moshed clip's held frame smears under the new clip's motion.
//! - **Heal.** A block heals when its own threshold (a hash of the block, the same every frame) falls under
//!   [`Mosh::heal_at`]: a trickle in the first half ([`Mosh::heal_rate`]), every block by [`HEAL_ALL`]. From the middle
//!   on, a block whose best match is poorer than [`Mosh::heal_threshold`] heals at once (an encoder falling back to
//!   intra). A heal is latched: once a block has healed it stays healed, whatever its match error on a later frame
//!   (the incoming scene may move). At progress 1 every block is clean: the frame is the incoming look's.
//!
//! The motion estimation ([`Twin::estimate`] and the shader's `fs_me`) is ported from vfx-js's datamosh effect (MIT,
//! Copyright (c) 2020-present The VFX-JS developers, packages/effects/src/datamosh.ts FRAG_ME: one fragment per block,
//! nine cached taps, SAD with a 0.0025 length bias, the error over 27); the notice is `LICENSE-vfx-js` beside this crate.
//! The decode is this crate's own: the reference is the outgoing look held still (not the last frame), a block's heal is
//! latched (once healed it stays healed, whatever its later match error), a drift field, no residual and no 4:2:0
//! chroma path.

/// The share of the hand-over by which every block has healed (the last frames are the clean incoming look).
pub const HEAL_ALL: f32 = 0.9;
/// Where the trickle of early heals gives way to the sweep to [`HEAL_ALL`].
pub const HEAL_FROM: f32 = 0.45;
/// The length bias per pixel of motion (vfx-js's tie-breaker, per summed channel).
pub const LENGTH_BIAS: f32 = 0.0025;
/// How long a hand-over takes unless the host says otherwise, seconds (the block codec needs a few dozen frames to read
/// as a smear and heal).
pub const DURATION: f64 = 0.9;
/// The taps a block is matched with: three by three, at the sixths of the block.
pub const TAPS: u32 = 3;

/// One mosh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mosh {
    /// The block size, pixels.
    pub block: u32,
    /// The search radius, steps (the candidates are (2 search + 1)²).
    pub search: u32,
    /// Pixels a step (the search covers ±search × step pixels).
    pub step: u32,
    /// The share of blocks healed by [`HEAL_FROM`] (the trickle).
    pub heal_rate: f32,
    /// From the middle on, a block whose mean difference per channel is over this heals at once.
    pub heal_threshold: f32,
    /// The drift, pixels a frame at the start (fading to none by [`HEAL_ALL`]): an unhealed block is also pushed
    /// along a slow field of directions, so a held picture over a still subject (two looks of one picture match with
    /// no motion) still melts and smears as a moshed clip does. 0: pure block motion.
    pub drift: f32,
}

impl Mosh {
    /// The hand-over's mosh: 16-pixel blocks, ±16 pixels of search in 4-pixel steps, an 8 % trickle.
    pub const HANDOVER: Mosh = Mosh {
        block: 16,
        search: 4,
        step: 4,
        heal_rate: 0.08,
        heal_threshold: 0.3,
        drift: 2.0,
    };

    /// The blocks over a frame of `size` pixels (a partial block at an edge counts).
    pub fn blocks(&self, size: (u32, u32)) -> (u32, u32) {
        let b = self.block.max(1);
        (size.0.div_ceil(b).max(1), size.1.div_ceil(b).max(1))
    }

    /// The share of blocks healed at `progress`: [`Mosh::heal_rate`] rising linearly to it by [`HEAL_FROM`], then to 1
    /// by [`HEAL_ALL`].
    pub fn heal_at(&self, progress: f32) -> f32 {
        let p = progress.clamp(0.0, 1.0);
        let rate = self.heal_rate.clamp(0.0, 1.0);
        if p <= HEAL_FROM {
            rate * p / HEAL_FROM
        } else if p >= HEAL_ALL {
            1.0
        } else {
            rate + (1.0 - rate) * (p - HEAL_FROM) / (HEAL_ALL - HEAL_FROM)
        }
    }

    /// The drift's step at `progress`, whole pixels: [`Mosh::drift`] fading linearly to 0 by [`HEAL_ALL`].
    pub fn drift_step(&self, progress: f32) -> i32 {
        let left = (1.0 - progress.clamp(0.0, 1.0) / HEAL_ALL).max(0.0);
        (self.drift.max(0.0) * left).round() as i32
    }

    /// Whether block (`bx`, `by`) shows the clean incoming frame at `progress`, given its match error.
    pub fn healed(&self, bx: u32, by: u32, err: f32, progress: f32) -> bool {
        let p = progress.clamp(0.0, 1.0);
        if p >= HEAL_ALL {
            return true;
        }
        block_hash(bx, by) < self.heal_at(p) || (p >= 0.5 && err > self.heal_threshold)
    }
}

/// A block's heal threshold in 0..1: lowbias32 (public domain) of its two coordinates, the same every frame. The shader
/// runs the same integer steps.
pub fn block_hash(bx: u32, by: u32) -> f32 {
    let mut x = bx.wrapping_mul(0x9e37_79b1) ^ by.wrapping_mul(0x85eb_ca77);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x >> 8) as f32 / 16_777_216.0
}

/// The eight directions the drift takes, whole pixels.
pub const DRIFT_DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// Block (`bx`, `by`)'s drift direction: one of [`DRIFT_DIRECTIONS`], the same over each four-by-four patch of
/// blocks (so the smear flows in sheets, not per block), picked by the patch's hash.
pub fn drift_direction(bx: u32, by: u32) -> (i32, i32) {
    let h = block_hash((bx / 4).wrapping_add(1013), (by / 4).wrapping_add(7919));
    DRIFT_DIRECTIONS[((h * 8.0) as usize).min(7)]
}

/// A block's motion: where in the reference it matched best (pixels) and the mean difference per channel there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionVector {
    pub dx: i32,
    pub dy: i32,
    pub err: f32,
}

/// A picture the twin reads: RGBA in 0..1, row after row.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatImage {
    pub width: u32,
    pub height: u32,
    pub px: Vec<[f32; 4]>,
}

impl FloatImage {
    /// A `width` x `height` picture filled by `f(x, y)`.
    pub fn from_fn(width: u32, height: u32, f: impl Fn(u32, u32) -> [f32; 4]) -> FloatImage {
        let px = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect();
        FloatImage { width, height, px }
    }

    /// The pixel at (`x`, `y`), clamped to the edges (the shader's `textureLoad` of a clamped coordinate).
    pub fn at(&self, x: i32, y: i32) -> [f32; 4] {
        let x = x.clamp(0, self.width as i32 - 1) as u32;
        let y = y.clamp(0, self.height as i32 - 1) as u32;
        self.px[(y * self.width + x) as usize]
    }
}

/// The CPU twin of the pass: the same motion estimation and decode on small pictures, with the same heal latch.
#[derive(Clone, Debug, PartialEq)]
pub struct Twin {
    pub mosh: Mosh,
    /// Each block's latch: healed on some frame so far (the pass keeps it in the motion target's fourth channel).
    latched: Vec<bool>,
}

impl Twin {
    /// A twin at the start of a hand-over (no block healed).
    pub fn new(mosh: Mosh) -> Twin {
        Twin {
            mosh,
            latched: Vec::new(),
        }
    }

    /// Each block's latch after the frames decoded so far, row by row.
    pub fn latched(&self) -> &[bool] {
        &self.latched
    }

    /// Block (`bx`, `by`)'s motion from `cur` into `reference`.
    pub fn estimate(
        &self,
        cur: &FloatImage,
        reference: &FloatImage,
        bx: u32,
        by: u32,
    ) -> MotionVector {
        let m = self.mosh;
        let block = m.block.max(1) as f32;
        let base = ((bx * m.block) as f32, (by * m.block) as f32);
        let taps: Vec<(i32, i32)> = (0..TAPS)
            .flat_map(|i| (0..TAPS).map(move |j| (i, j)))
            .map(|(i, j)| {
                let ox = (1 + 2 * i) as f32 / 6.0 * block;
                let oy = (1 + 2 * j) as f32 / 6.0 * block;
                ((base.0 + ox) as i32, (base.1 + oy) as i32)
            })
            .collect();
        let s = m.search as i32;
        let step = m.step.max(1) as i32;
        let mut best = (f32::MAX, 0.0f32, 0i32, 0i32);
        for cy in -s..=s {
            for cx in -s..=s {
                let (dx, dy) = (cx * step, cy * step);
                let raw: f32 = taps
                    .iter()
                    .map(|&(x, y)| {
                        let a = cur.at(x, y);
                        let b = reference.at(x + dx, y + dy);
                        (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()
                    })
                    .sum();
                let biased = raw + ((dx * dx + dy * dy) as f32).sqrt() * LENGTH_BIAS;
                if biased < best.0 {
                    best = (biased, raw, dx, dy);
                }
            }
        }
        MotionVector {
            dx: best.2,
            dy: best.3,
            err: best.1 / (3.0 * (TAPS * TAPS) as f32),
        }
    }

    /// One decoded frame at `progress`: the held `acc` dragged along the motion of `cur` into `reference` and the
    /// drift, a healed block (this frame's rule, or latched on an earlier frame) the clean `cur`.
    pub fn decode(
        &mut self,
        acc: &FloatImage,
        cur: &FloatImage,
        reference: &FloatImage,
        progress: f32,
    ) -> FloatImage {
        let (cols, rows) = self.mosh.blocks((cur.width, cur.height));
        let n = (cols * rows) as usize;
        if self.latched.len() != n {
            self.latched = vec![false; n];
        }
        let mut motion = Vec::with_capacity(n);
        for by in 0..rows {
            for bx in 0..cols {
                let mv = self.estimate(cur, reference, bx, by);
                let i = (by * cols + bx) as usize;
                self.latched[i] = self.latched[i] || self.mosh.healed(bx, by, mv.err, progress);
                motion.push(mv);
            }
        }
        let b = self.mosh.block.max(1);
        let step = self.mosh.drift_step(progress);
        let latched = &self.latched;
        FloatImage::from_fn(cur.width, cur.height, |x, y| {
            let (bx, by) = (x / b, y / b);
            let i = (by * cols + bx) as usize;
            if latched[i] {
                cur.at(x as i32, y as i32)
            } else {
                let mv = motion[i];
                let (ux, uy) = drift_direction(bx, by);
                acc.at(x as i32 + mv.dx + ux * step, y as i32 + mv.dy + uy * step)
            }
        })
    }
}

#[cfg(test)]
#[path = "mosh_tests.rs"]
mod tests;
