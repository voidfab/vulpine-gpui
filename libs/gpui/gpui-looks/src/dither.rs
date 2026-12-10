//! The dither look's math: ordered thresholds, palettes in OKLab and the pick a pixel makes between them. Pure and
//! library-shaped: no window, no device, nothing of vulpine's; the surface3d pass (`surface3d::dither_pass`) runs the
//! same rules in WGSL and its tests hold the GPU to these CPU twins.
//!
//! - **Patterns** ([`Pattern`]): Bayer 2x2, 4x4 and 8x8 by the closed form (each coordinate bit pair is one base-2x2
//!   digit, low coordinate bits the high digits: [`bayer`]), and a 64x64 blue-noise tile ([`blue_noise`]) made here
//!   once by Ulichney's void-and-cluster (1993), so no noise texture ships.
//! - **Palettes** ([`InkSet`]): two colors (terminal ground and an orange ink), sixteen (a terminal ramp), and Vivid
//!   (P3 accents past sRGB, from [`crate::color::oklch`]: they show as they are on a wide-gamut surface and clip per
//!   channel on an 8-bit one).
//! - **The pick** ([`pick`]): a color's two nearest palette entries in OKLab, the color's place along the segment
//!   between them, and the threshold says which of the two this pixel takes, so a flat area mixes the pair in the
//!   right share and a palette color stays itself. With two colors it is classic ordered dithering on the ramp.
//! - **Text stays crisp** ([`Text`]): inside a text run's rectangle a pixel takes its single nearest palette color
//!   at full resolution, with no threshold and no cell, so letters keep their shapes on a calm ground (the
//!   text-aware mask of canvas-ui's RetroDither, re-derived: that source is Commons Clause, technique only).

use std::sync::OnceLock;

use crate::color::{self, Oklab};

/// The blue-noise tile's side, pixels.
pub const BLUE_SIDE: usize = 64;
/// The most colors a palette holds (the pass's uniform array).
pub const MAX_COLORS: usize = 16;
/// The smallest and largest cell, points: a cell is the square of pixels that share one threshold and one color.
pub const CELL_MIN_PT: f32 = 1.0;
pub const CELL_MAX_PT: f32 = 12.0;

/// The threshold a cell is held to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pattern {
    Bayer2,
    #[default]
    Bayer4,
    Bayer8,
    /// Void-and-cluster blue noise, 64x64: no visible grid, grain instead of crosshatch.
    BlueNoise,
}

impl Pattern {
    pub const ALL: [Pattern; 4] = [
        Pattern::Bayer2,
        Pattern::Bayer4,
        Pattern::Bayer8,
        Pattern::BlueNoise,
    ];

    /// The pattern in words (a control's label).
    pub fn word(self) -> &'static str {
        match self {
            Pattern::Bayer2 => "Bayer 2",
            Pattern::Bayer4 => "Bayer 4",
            Pattern::Bayer8 => "Bayer 8",
            Pattern::BlueNoise => "Blue noise",
        }
    }

    /// The pattern as a flag's word.
    pub fn id(self) -> &'static str {
        match self {
            Pattern::Bayer2 => "bayer2",
            Pattern::Bayer4 => "bayer4",
            Pattern::Bayer8 => "bayer8",
            Pattern::BlueNoise => "blue",
        }
    }

    pub fn parse(word: &str) -> Option<Pattern> {
        Pattern::ALL.into_iter().find(|p| p.id() == word)
    }

    /// The shader's code: 1, 2, 3 for Bayer 2, 4, 8 (the matrix's log2 side), 0 for blue noise.
    pub fn code(self) -> u32 {
        match self {
            Pattern::BlueNoise => 0,
            Pattern::Bayer2 => 1,
            Pattern::Bayer4 => 2,
            Pattern::Bayer8 => 3,
        }
    }

    /// The threshold (0..1, exclusive) at cell (x, y).
    pub fn threshold(self, x: u32, y: u32) -> f32 {
        match self {
            Pattern::BlueNoise => {
                let side = BLUE_SIDE as u32;
                let rank = blue_noise()[((y % side) * side + x % side) as usize];
                (f32::from(rank) + 0.5) / (BLUE_SIDE * BLUE_SIDE) as f32
            }
            bayer_pattern => {
                let k = bayer_pattern.code();
                (bayer(k, x, y) as f32 + 0.5) / (1u32 << (2 * k)) as f32
            }
        }
    }
}

/// The Bayer matrix of side `2^k` at (x, y): its rank, 0..4^k. Closed form: each coordinate bit pair (x_i, y_i) is
/// one digit of the 2x2 base matrix [[0, 2], [3, 1]] (2(x^y) + y), the lowest coordinate bits the highest digits.
pub fn bayer(k: u32, x: u32, y: u32) -> u32 {
    let mut v = 0;
    for i in 0..k {
        let (xb, yb) = ((x >> i) & 1, (y >> i) & 1);
        v = (v << 2) | (((xb ^ yb) << 1) | yb);
    }
    v
}

/// The 64x64 blue-noise tile as ranks (each of 0..4096 once), row after row; made once, on first use (about 20 ms).
pub fn blue_noise() -> &'static [u16] {
    static TILE: OnceLock<Vec<u16>> = OnceLock::new();
    TILE.get_or_init(void_and_cluster)
}

/// The tile's thresholds, (rank + 0.5) / 4096, for a texture.
pub fn blue_noise_thresholds() -> Vec<f32> {
    let n = (BLUE_SIDE * BLUE_SIDE) as f32;
    blue_noise()
        .iter()
        .map(|r| (f32::from(*r) + 0.5) / n)
        .collect()
}

/// The void-and-cluster energy filter's spread, pixels (Ulichney's 1.5).
const SIGMA: f32 = 1.5;

/// A binary pattern on the torus and each pixel's energy (the Gaussian-weighted count of set pixels around it).
struct Field {
    on: Vec<bool>,
    energy: Vec<f32>,
    /// The filter by toroidal offset (dy * side + dx).
    kernel: Vec<f32>,
}

impl Field {
    fn new() -> Field {
        let side = BLUE_SIDE;
        let mut kernel = vec![0.0; side * side];
        for dy in 0..side {
            for dx in 0..side {
                let fx = dx.min(side - dx) as f32;
                let fy = dy.min(side - dy) as f32;
                kernel[dy * side + dx] = (-(fx * fx + fy * fy) / (2.0 * SIGMA * SIGMA)).exp();
            }
        }
        Field {
            on: vec![false; side * side],
            energy: vec![0.0; side * side],
            kernel,
        }
    }

    fn set(&mut self, at: usize, on: bool) {
        if self.on[at] == on {
            return;
        }
        self.on[at] = on;
        let side = BLUE_SIDE;
        let sign = if on { 1.0 } else { -1.0 };
        let (ax, ay) = (at % side, at / side);
        for y in 0..side {
            let dy = (y + side - ay) % side;
            for x in 0..side {
                let dx = (x + side - ax) % side;
                self.energy[y * side + x] += sign * self.kernel[dy * side + dx];
            }
        }
    }

    /// The set pixel with the most energy (the tightest cluster); the first on a tie.
    fn tightest(&self) -> Option<usize> {
        self.extreme(true, |a, b| a > b)
    }

    /// The clear pixel with the least energy (the largest void); the first on a tie.
    fn largest_void(&self) -> Option<usize> {
        self.extreme(false, |a, b| a < b)
    }

    fn extreme(&self, on: bool, better: impl Fn(f32, f32) -> bool) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, e) in self.energy.iter().enumerate() {
            if self.on[i] == on && best.is_none_or(|b| better(*e, self.energy[b])) {
                best = Some(i);
            }
        }
        best
    }
}

/// Ulichney's void-and-cluster: a seeded 10 % pattern relaxed until its tightest cluster is its largest void, then
/// ranked by removing clusters (down from the seed count) and filling voids (up to the end).
fn void_and_cluster() -> Vec<u16> {
    let n = BLUE_SIDE * BLUE_SIDE;
    let mut field = Field::new();
    // A fixed xorshift seed: the tile is the same every run.
    let mut state: u32 = 0x9e37_79b9;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let seeds = n / 10;
    let mut placed = 0;
    while placed < seeds {
        let at = next() as usize % n;
        if !field.on[at] {
            field.set(at, true);
            placed += 1;
        }
    }
    // Relax: move the tightest cluster into the largest void until they are the same pixel.
    for _ in 0..n * 4 {
        let Some(cluster) = field.tightest() else {
            break;
        };
        field.set(cluster, false);
        let Some(void) = field.largest_void() else {
            break;
        };
        field.set(void, true);
        if void == cluster {
            break;
        }
    }
    let prototype = field.on.clone();
    let mut rank = vec![0u16; n];
    // Down: the seeds get the ranks below their count, the tightest cluster the highest.
    for r in (0..seeds).rev() {
        let at = field.tightest().expect("a seed is still set");
        field.set(at, false);
        rank[at] = r as u16;
    }
    // Up: restore the prototype, then every remaining pixel in void order. Filling the largest void past half is the
    // same as removing the inverted pattern's tightest cluster (its energy is the total less this one's).
    for (at, on) in prototype.iter().enumerate() {
        field.set(at, *on);
    }
    for r in seeds..n {
        let at = field.largest_void().expect("a pixel is still clear");
        field.set(at, true);
        rank[at] = r as u16;
    }
    rank
}

/// A palette of colors to dither between.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InkSet {
    /// The terminal ground and one orange ink: one-bit.
    #[default]
    Two,
    /// Sixteen colors: grounds and grays, warm oranges, signal blues and greens.
    Sixteen,
    /// The ground, paper and four P3 accents past sRGB (vivid on a wide-gamut surface, clipped on an 8-bit one).
    Vivid,
}

/// sRGB bytes as 0..1.
const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

/// The terminal ground every palette starts with (the kit's glyph ground, a deep blue-black).
const GROUND: u32 = 0x05_07_0d;

const SIXTEEN: [u32; 16] = [
    GROUND, 0x1a_1f_33, 0x3b_42_58, 0x7a_7f_91, 0xb9_bc_cb, 0xf2_ec_dc, 0x6b_1f_12, 0xb5_40_1d,
    0xf0_7a_2a, 0xff_b3_47, 0xff_e2_b0, 0x0d_2a_7a, 0x1f_5c_ff, 0x1c_8a_7e, 0x5c_ff_8a, 0xe0_5a_8a,
];

impl InkSet {
    pub const ALL: [InkSet; 3] = [InkSet::Two, InkSet::Sixteen, InkSet::Vivid];

    /// The palette in words (a control's label).
    pub fn word(self) -> &'static str {
        match self {
            InkSet::Two => "Two colors",
            InkSet::Sixteen => "Sixteen",
            InkSet::Vivid => "Vivid P3",
        }
    }

    /// The palette as a flag's word.
    pub fn id(self) -> &'static str {
        match self {
            InkSet::Two => "two",
            InkSet::Sixteen => "sixteen",
            InkSet::Vivid => "vivid",
        }
    }

    pub fn parse(word: &str) -> Option<InkSet> {
        InkSet::ALL.into_iter().find(|p| p.id() == word)
    }

    /// The colors as a surface writes them: sRGB-encoded, D65, extended past 0..1 for P3 (the ground first).
    pub fn colors(self) -> Vec<[f32; 3]> {
        match self {
            InkSet::Two => vec![hex(GROUND), hex(0xff_8a_3d)],
            InkSet::Sixteen => SIXTEEN.iter().map(|c| hex(*c)).collect(),
            InkSet::Vivid => {
                let p3 = |l, c, h| {
                    let v = color::oklch(l, c, h, 1.0);
                    [v.r, v.g, v.b]
                };
                vec![
                    hex(GROUND),
                    hex(0x1a_1f_33),
                    p3(0.70, 0.21, 45.0),
                    p3(0.62, 0.26, 350.0),
                    p3(0.86, 0.15, 195.0),
                    p3(0.88, 0.25, 142.0),
                    hex(0xf6_f1_e4),
                ]
            }
        }
    }

    /// The colors in OKLab, in [`InkSet::colors`]' order.
    pub fn lab(self) -> Vec<Oklab> {
        self.colors().into_iter().map(lab).collect()
    }
}

/// An sRGB-encoded (possibly extended) color in OKLab.
pub fn lab(rgb: [f32; 3]) -> Oklab {
    color::linear_srgb_to_oklab(rgb.map(color::decode))
}

fn distance2(a: Oklab, b: Oklab) -> f32 {
    (a.l - b.l).powi(2) + (a.a - b.a).powi(2) + (a.b - b.b).powi(2)
}

/// The palette entry nearest `c` (the first on a tie); 0 for an empty palette.
pub fn nearest(c: Oklab, palette: &[Oklab]) -> usize {
    nearest_two(c, palette).0
}

/// The nearest entry and the second nearest (the same when the palette has one).
fn nearest_two(c: Oklab, palette: &[Oklab]) -> (usize, usize) {
    let (mut first, mut second) = (0usize, 0usize);
    let (mut d1, mut d2) = (f32::INFINITY, f32::INFINITY);
    for (i, p) in palette.iter().enumerate() {
        let d = distance2(c, *p);
        if d < d1 {
            (second, d2) = (first, d1);
            (first, d1) = (i, d);
        } else if d < d2 {
            (second, d2) = (i, d);
        }
    }
    if d2.is_infinite() {
        second = first;
    }
    (first, second)
}

/// The entry a pixel of color `c` takes at threshold `t` (0..1): its two nearest entries, `c`'s place `s` along the
/// segment from the nearest to the other (0..1), and the other when `s > t`. A flat area thus takes the second
/// entry in share `s`, and a color on the palette takes itself everywhere.
pub fn pick(c: Oklab, t: f32, palette: &[Oklab]) -> usize {
    let (first, second) = nearest_two(c, palette);
    if first == second {
        return first;
    }
    let (p, q) = (palette[first], palette[second]);
    let d = [q.l - p.l, q.a - p.a, q.b - p.b];
    let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if len2 <= f32::EPSILON {
        return first;
    }
    let s = ((c.l - p.l) * d[0] + (c.a - p.a) * d[1] + (c.b - p.b) * d[2]) / len2;
    if s.clamp(0.0, 1.0) > t {
        second
    } else {
        first
    }
}

/// What text runs do under the look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Text {
    /// Inside a text run's rectangle each pixel takes its nearest palette color at full resolution (no threshold,
    /// no cell): letters keep their shapes.
    #[default]
    Crisp,
    /// Text dithers with everything else.
    Dithered,
}

/// The dither look: which threshold, how big a cell, which palette, and what text does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dither {
    pub pattern: Pattern,
    /// A cell's side, points ([`CELL_MIN_PT`]..=[`CELL_MAX_PT`]).
    pub cell_pt: f32,
    pub palette: InkSet,
    pub text: Text,
}

impl Default for Dither {
    fn default() -> Self {
        Dither::new()
    }
}

impl Dither {
    /// Bayer 4x4 in 2 pt cells, two colors, crisp text.
    pub const fn new() -> Dither {
        Dither {
            pattern: Pattern::Bayer4,
            cell_pt: 2.0,
            palette: InkSet::Two,
            text: Text::Crisp,
        }
    }

    pub fn pattern(self, pattern: Pattern) -> Dither {
        Dither { pattern, ..self }
    }

    pub fn cell(self, cell_pt: f32) -> Dither {
        Dither { cell_pt, ..self }
    }

    pub fn palette(self, palette: InkSet) -> Dither {
        Dither { palette, ..self }
    }

    pub fn text(self, text: Text) -> Dither {
        Dither { text, ..self }
    }

    /// The cell's side in device pixels at `scale`, clamped to the range (never under one pixel).
    pub fn cell_px(&self, scale: f32) -> f32 {
        let pt = if self.cell_pt.is_finite() {
            self.cell_pt.clamp(CELL_MIN_PT, CELL_MAX_PT)
        } else {
            2.0
        };
        let scale = if scale.is_finite() {
            scale.max(0.5)
        } else {
            1.0
        };
        (pt * scale).max(1.0)
    }

    /// The color a cell at (cx, cy) shows for a source color `rgb` (sRGB-encoded): the CPU twin of the pass.
    pub fn shade(&self, rgb: [f32; 3], cx: u32, cy: u32) -> [f32; 3] {
        let colors = self.palette.colors();
        let palette = self.palette.lab();
        colors[pick(lab(rgb), self.pattern.threshold(cx, cy), &palette)]
    }
}

#[cfg(test)]
#[path = "dither_tests.rs"]
mod tests;
