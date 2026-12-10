//! The played voice remembered for a moment: what the Ripple and the Spectrogram strip looks need and a
//! stateless fragment cannot hold, the last few seconds of the voice.
//!
//! The face already reads the voice it follows (the mic while the user speaks, the reply while the agent does) and the
//! eased pitch of it. This module keeps two small ledgers of that and pins them as params, packed into whole numbers a
//! 32-bit float holds exactly (under 2^24), because a style's params are floats and nothing else reaches the fragment:
//!
//! - [`Rings`]: one ring per syllable onset (the rise of the onset envelope, `face::KICK`). A ring is its age, the
//!   level the voice had when it began and its pitch, in `ring0..ring3`: `((age + 1) << 14) | (level << 7) | pitch`, age
//!   in 1/128 s (a ring older than [`RING_LIFE`] is dropped, and a slot with none is 0), level and pitch in 7 bits.
//! - [`Strip`]: one column of band energies ([`crate::bands`], 16 log-spaced bands) every [`COLUMN`] seconds,
//!   [`COLUMNS`] in all, newest last, each band the loudest it was in the column, in 3 bits (0..7). A column is two
//!   params, `col{2c}` the lower eight bands and `col{2c+1}` the upper eight, band `b` of the eight in bits `3b..3b+3`
//!   (so a param is under 2^24); and `slide` (0..1, how far the next column has come).
//!
//! Both are at rest when empty, and both are empty under Reduce Motion. They cost a few array writes a frame; the
//! face asks for frames only while they hold something.

use crate::bands::BANDS;

/// The most rings alive at once (the style declares `ring0..ring3`).
pub const RINGS: usize = 4;
/// How long a ring lives, seconds.
pub const RING_LIFE: f64 = 3.2;
/// The params a style declares to take the rings, in slot order.
pub const RING_KEYS: [&str; RINGS] = ["ring0", "ring1", "ring2", "ring3"];

/// The columns the strip holds, and the seconds each one spans (a column an eighth of a second, two seconds in all).
pub const COLUMNS: usize = 16;
pub const COLUMN: f64 = 1.0 / 8.0;
/// The bands to a packed param (eight, 3 bits each), and the params a column takes.
pub const BANDS_PER_PARAM: usize = 8;
pub const PARAMS_PER_COLUMN: usize = BANDS / BANDS_PER_PARAM;
/// The params a style declares to take the strip: two to a column, oldest column first.
pub const STRIP_KEYS: [&str; COLUMNS * PARAMS_PER_COLUMN] = [
    "col0", "col1", "col2", "col3", "col4", "col5", "col6", "col7", "col8", "col9", "col10",
    "col11", "col12", "col13", "col14", "col15", "col16", "col17", "col18", "col19", "col20",
    "col21", "col22", "col23", "col24", "col25", "col26", "col27", "col28", "col29", "col30",
    "col31",
];
/// The param a style declares to take how far the next column has come, 0..1.
pub const SLIDE: &str = "slide";

/// Whether `key` is a param the face fills from the voice's trail: packed whole numbers that start, age and end by
/// design (a ring is born at an onset), so they are the second value, beside the onset kick, that is not asked to glide.
pub fn is_ledger(key: &str) -> bool {
    RING_KEYS.contains(&key) || STRIP_KEYS.contains(&key) || key == SLIDE
}

/// A level or pitch quantized to `bits` (a 0..1 value into 0..2^bits - 1).
fn quant(x: f64, bits: u32) -> u32 {
    let top = (1u32 << bits) - 1;
    ((x.clamp(0.0, 1.0) * f64::from(top)).round() as u32).min(top)
}

/// A pinned ring (see the module docs): `age` seconds, `level` and `pitch` 0..1.
pub fn pack_ring(age: f64, level: f64, pitch: f64) -> f32 {
    let ticks = ((age.max(0.0) * 128.0) as u32 + 1).min((1 << 9) - 1);
    ((ticks << 14) | (quant(level, 7) << 7) | quant(pitch, 7)) as f32
}

/// One strip column's band energies (0..1 each) as 3-bit levels, 0..7.
pub fn quant_bands(bands: &[f32; BANDS]) -> [u8; BANDS] {
    bands.map(|b| quant(f64::from(b), 3) as u8)
}

/// Eight 3-bit levels packed into a param's whole number (band `b` in bits `3b..3b+3`).
pub fn pack_levels(levels: &[u8]) -> f32 {
    levels
        .iter()
        .enumerate()
        .fold(0u32, |w, (b, l)| w | (u32::from(*l & 7) << (3 * b))) as f32
}

#[derive(Clone, Copy, Debug)]
struct Ring {
    age: f64,
    level: f64,
    pitch: f64,
}

/// One ring per syllable (see the module docs).
#[derive(Clone, Debug, Default)]
pub struct Rings {
    rings: Vec<Ring>,
    last_kick: f32,
}

impl Rings {
    /// Ages the rings by `dt`, starts one when the onset envelope `kick` jumped, and returns the slots to pin.
    /// `level` is the voice now, `pitch` its 0..1 position; `still` drops everything (Reduce Motion).
    pub fn step(
        &mut self,
        dt: f64,
        kick: f32,
        level: f64,
        pitch: f64,
        still: bool,
    ) -> [f32; RINGS] {
        if still {
            self.rings.clear();
            self.last_kick = 0.0;
            return [0.0; RINGS];
        }
        for r in &mut self.rings {
            r.age += dt;
        }
        self.rings.retain(|r| r.age < RING_LIFE);
        // The envelope only ever jumps on an onset and decays otherwise: a rise is a syllable.
        if kick > self.last_kick + 0.05 {
            if self.rings.len() == RINGS {
                self.rings.remove(0);
            }
            self.rings.push(Ring {
                age: 0.0,
                level,
                pitch,
            });
        }
        self.last_kick = kick;
        let mut out = [0.0; RINGS];
        // newest first, so slot 0 is the youngest
        for (slot, r) in out.iter_mut().zip(self.rings.iter().rev()) {
            *slot = pack_ring(r.age, r.level, r.pitch);
        }
        out
    }

    /// Whether no ring is alive.
    pub fn at_rest(&self) -> bool {
        self.rings.is_empty()
    }
}

/// The scrolling band history (see the module docs).
#[derive(Clone, Debug)]
pub struct Strip {
    /// Oldest first; `COLUMNS` long, each band's level 0..7.
    cols: [[u8; BANDS]; COLUMNS],
    /// Seconds into the column being built.
    since: f64,
    /// The loudest each band has been in the column being built.
    peak: [f32; BANDS],
}

impl Default for Strip {
    fn default() -> Self {
        Strip {
            cols: [[0; BANDS]; COLUMNS],
            since: 0.0,
            peak: [0.0; BANDS],
        }
    }
}

impl Strip {
    /// Advances by `dt` with the band energies `bands` heard now, and returns the packed params and the slide to pin.
    /// `still` empties it (Reduce Motion).
    pub fn step(
        &mut self,
        dt: f64,
        bands: &[f32; BANDS],
        still: bool,
    ) -> ([f32; COLUMNS * PARAMS_PER_COLUMN], f32) {
        if still {
            *self = Strip::default();
            return ([0.0; COLUMNS * PARAMS_PER_COLUMN], 0.0);
        }
        for (p, b) in self.peak.iter_mut().zip(bands) {
            *p = p.max(*b);
        }
        self.since += dt;
        // a frame longer than a column (a stalled host) pushes the columns it covered
        while self.since >= COLUMN {
            self.since -= COLUMN;
            self.cols.rotate_left(1);
            self.cols[COLUMNS - 1] = quant_bands(&self.peak);
            self.peak = *bands;
        }
        let mut out = [0.0; COLUMNS * PARAMS_PER_COLUMN];
        for (c, col) in self.cols.iter().enumerate() {
            for h in 0..PARAMS_PER_COLUMN {
                out[c * PARAMS_PER_COLUMN + h] =
                    pack_levels(&col[h * BANDS_PER_PARAM..(h + 1) * BANDS_PER_PARAM]);
            }
        }
        // an empty band has nothing to slide: it rests with every pin at 0
        let slide = if self.at_rest() {
            0.0
        } else {
            (self.since / COLUMN) as f32
        };
        (out, slide)
    }

    /// Whether every column is silent and no voice is being gathered.
    pub fn at_rest(&self) -> bool {
        self.peak.iter().all(|p| *p <= 0.0) && self.cols.iter().all(|c| c.iter().all(|l| *l == 0))
    }
}

#[cfg(test)]
#[path = "trail_tests.rs"]
mod tests;
