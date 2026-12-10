//! The dither family side by side: the techniques one sheet compares on the same picture, as rules with CPU twins. Pure
//! and library-shaped: no window, no device, nothing of vulpine's; `passes::dither_sheet` runs the same rules in WGSL
//! and its tests hold the GPU to these twins.
//!
//! - **Ordered** ([`Technique::Bayer2`], [`Technique::Bayer4`], [`Technique::Bayer8`]): [`crate::dither::bayer`]'s
//!   closed form, the crosshatch every retro screen knows.
//! - **Blue noise** ([`Technique::BlueNoise`]): [`crate::dither::blue_noise`]'s 64x64 void-and-cluster tile, made in
//!   code (redistributable: nothing ships but the generator).
//! - **Clustered-dot halftone at 45°** ([`Technique::Halftone`]): an 8x8 threshold tile holding two dots on a 45°
//!   screen, ranked by the cosine ("round") spot function `cos 2πu + cos 2πv` on the rotated axes (not
//!   Adobe's piecewise Euclidean spot, which switches to inverted dots past half) ([`halftone_ranks`]):
//!   ink grows as round dots from the dot centres, meets as a checkerboard at half, then leaves round holes. AM
//!   halftone as print does it, ordered so a flat tone takes the right share.
//! - **Atkinson error diffusion** ([`Technique::Atkinson`]): each cell takes its nearest palette color and hands 1/8
//!   of its error to six neighbours (two right, three below, one two rows down; 2/8 is dropped, so highlights and
//!   shadows stay clean: Bill Atkinson's MacPaint rule). The GPU runs it as a wavefront ([`atkinson`]'s order): a
//!   cell at (x, y) waits for step `x + 2y`, by which every cell it gathers from is done.
//!
//! Every technique picks between a color's two nearest palette entries in OKLab ([`crate::dither::pick`]), so the
//! panels differ only in the threshold (or, for Atkinson, the carried error).

use std::sync::OnceLock;

use crate::color::Oklab;
use crate::dither::{self, nearest, pick, BLUE_SIDE};

/// The halftone tile's side, cells.
pub const HALFTONE_SIDE: usize = 8;

/// One way to dither, as a sheet's panel shows it. The default is blue noise (a window's dither look before a pattern
/// is picked).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Technique {
    /// The source as drawn, no dither (the reference panel).
    Source,
    Bayer2,
    Bayer4,
    Bayer8,
    #[default]
    BlueNoise,
    /// The clustered-dot halftone on a 45° screen.
    Halftone,
    /// Atkinson's error diffusion.
    Atkinson,
}

impl Technique {
    /// The family in the order a sheet shows it.
    pub const ALL: [Technique; 7] = [
        Technique::Source,
        Technique::Bayer2,
        Technique::Bayer4,
        Technique::Bayer8,
        Technique::BlueNoise,
        Technique::Halftone,
        Technique::Atkinson,
    ];

    /// The technique in words (a caption).
    pub fn word(self) -> &'static str {
        match self {
            Technique::Source => "source",
            Technique::Bayer2 => "Bayer 2",
            Technique::Bayer4 => "Bayer 4",
            Technique::Bayer8 => "Bayer 8",
            Technique::BlueNoise => "blue noise 64",
            Technique::Halftone => "halftone 45°",
            Technique::Atkinson => "Atkinson",
        }
    }

    /// The technique as a flag's word.
    pub fn id(self) -> &'static str {
        match self {
            Technique::Source => "source",
            Technique::Bayer2 => "bayer2",
            Technique::Bayer4 => "bayer4",
            Technique::Bayer8 => "bayer8",
            Technique::BlueNoise => "blue",
            Technique::Halftone => "halftone",
            Technique::Atkinson => "atkinson",
        }
    }

    pub fn parse(word: &str) -> Option<Technique> {
        Technique::ALL.into_iter().find(|t| t.id() == word)
    }

    /// The shader's code: 0 source, 1..3 Bayer 2^k, 4 blue noise, 5 halftone, 6 Atkinson.
    pub fn code(self) -> u32 {
        match self {
            Technique::Source => 0,
            Technique::Bayer2 => 1,
            Technique::Bayer4 => 2,
            Technique::Bayer8 => 3,
            Technique::BlueNoise => 4,
            Technique::Halftone => 5,
            Technique::Atkinson => 6,
        }
    }

    /// The threshold (0..1, exclusive) of cell (x, y) for an ordered technique; `None` for the source and Atkinson.
    pub fn threshold(self, x: u32, y: u32) -> Option<f32> {
        match self {
            Technique::Source | Technique::Atkinson => None,
            Technique::Bayer2 | Technique::Bayer4 | Technique::Bayer8 => {
                let k = self.code();
                Some((dither::bayer(k, x, y) as f32 + 0.5) / (1u32 << (2 * k)) as f32)
            }
            Technique::BlueNoise => {
                let side = BLUE_SIDE as u32;
                let rank = dither::blue_noise()[((y % side) * side + x % side) as usize];
                Some((f32::from(rank) + 0.5) / (BLUE_SIDE * BLUE_SIDE) as f32)
            }
            Technique::Halftone => {
                let side = HALFTONE_SIDE as u32;
                let rank = halftone_ranks()[((y % side) * side + x % side) as usize];
                Some((f32::from(rank) + 0.5) / (HALFTONE_SIDE * HALFTONE_SIDE) as f32)
            }
        }
    }
}

/// The halftone tile's ranks (each of 0..64 once), row after row: cells sorted by the cosine ("round") spot function on the
/// 45° axes, highest first (a dot's centre ranks lowest, so ink grows outward from it); a tie goes to the lower index.
pub fn halftone_ranks() -> &'static [u8; HALFTONE_SIDE * HALFTONE_SIDE] {
    static RANKS: OnceLock<[u8; HALFTONE_SIDE * HALFTONE_SIDE]> = OnceLock::new();
    RANKS.get_or_init(|| {
        let n = HALFTONE_SIDE as f64;
        let spot = |i: usize| {
            let (x, y) = (
                (i % HALFTONE_SIDE) as f64 + 0.5,
                (i / HALFTONE_SIDE) as f64 + 0.5,
            );
            let (u, v) = ((x + y) / n, (x - y) / n);
            let tau = std::f64::consts::TAU;
            (tau * u).cos() + (tau * v).cos()
        };
        let mut order: Vec<usize> = (0..HALFTONE_SIDE * HALFTONE_SIDE).collect();
        // Rounded so a symmetric pair ties exactly (the lower index first), whatever the last bits of cos say.
        order.sort_by_key(|i| (-(spot(*i) * 1e6).round() as i64, *i));
        let mut ranks = [0u8; HALFTONE_SIDE * HALFTONE_SIDE];
        for (rank, i) in order.into_iter().enumerate() {
            ranks[i] = rank as u8;
        }
        ranks
    })
}

/// The palette entry cell (x, y) of color `c` (OKLab) takes under an ordered technique; the nearest entry for the
/// source and for Atkinson (whose cells need their neighbours: [`atkinson`]).
pub fn shade(technique: Technique, c: Oklab, x: u32, y: u32, palette: &[Oklab]) -> usize {
    match technique.threshold(x, y) {
        Some(t) => pick(c, t, palette),
        None => nearest(c, palette),
    }
}

/// The share of an Atkinson cell's error each of its six neighbours gets.
pub const ATKINSON_SHARE: f32 = 1.0 / 8.0;

/// The cells an Atkinson cell gathers its error from, as (dx, dy) back to them: the same six it would hand to, read
/// from the other side (so the GPU's wavefront needs no atomics).
pub const ATKINSON_FROM: [(i32, i32); 6] = [(-1, 0), (-2, 0), (1, -1), (0, -1), (-1, -1), (0, -2)];

/// Atkinson's error diffusion over a `w` x `h` grid of cells (OKLab, row after row) into `palette`: each cell's
/// palette entry. The CPU twin of the sheet's compute pass, gathering in the same order.
pub fn atkinson(cells: &[Oklab], w: usize, h: usize, palette: &[Oklab]) -> Vec<usize> {
    atkinson_where(cells, w, h, palette, |_| true)
}

/// [`atkinson`] over the cells `free(index)` names only: a fixed cell takes its nearest entry and neither hands nor
/// carries error, so the free cells' picks do not depend on what the fixed ones hold (a chart's solid edge and the
/// empty ground around its area).
pub fn atkinson_where(
    cells: &[Oklab],
    w: usize,
    h: usize,
    palette: &[Oklab],
    free: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let mut picked = vec![0usize; w * h];
    let mut error = vec![[0f32; 3]; w * h];
    // The wavefront order: step x + 2y. Any order that finishes a cell's six sources before it gives the same picks.
    for y in 0..h {
        for x in 0..w {
            let at = y * w + x;
            if !free(at) {
                picked[at] = nearest(cells[at], palette);
                continue;
            }
            let mut carried = [0f32; 3];
            for (dx, dy) in ATKINSON_FROM {
                let (sx, sy) = (x as i32 + dx, y as i32 + dy);
                if sx < 0 || sy < 0 || sx >= w as i32 {
                    continue;
                }
                let e = error[sy as usize * w + sx as usize];
                for c in 0..3 {
                    carried[c] += e[c] * ATKINSON_SHARE;
                }
            }
            let c = cells[at];
            let want = Oklab {
                l: c.l + carried[0],
                a: c.a + carried[1],
                b: c.b + carried[2],
            };
            let k = nearest(want, palette);
            picked[at] = k;
            let p = palette[k];
            error[at] = [want.l - p.l, want.a - p.a, want.b - p.b];
        }
    }
    picked
}

#[cfg(test)]
#[path = "dither_family_tests.rs"]
mod tests;
