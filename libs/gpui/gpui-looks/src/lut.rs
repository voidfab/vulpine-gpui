//! 3D color lookup tables (the palette / LUT / colormap style family): a cube of colors indexed by a source color,
//! sampled nearest or trilinear, and read from or written as an Adobe / Resolve `.cube` file. Pure and library-shaped:
//! no window, no device, nothing of vulpine's. `surface3d::palette_pass` runs the same sampling in WGSL and its tests
//! hold the GPU to [`Lut::sample`].
//!
//! - **Indexing.** A table of side `n` holds `n^3` colors, red fastest, then green, then blue (the `.cube` order);
//!   entry `(r, g, b)` is the look at the source color `(r, g, b) / (n - 1)`. Sources and outputs are sRGB-encoded;
//!   an output may lie outside 0..1 (extended sRGB: a P3 color on a wide-gamut surface).
//! - **Sampling.** [`Sampling::Nearest`] takes the grid point nearest the source (a snap or a posterize keeps its
//!   hard edges); [`Sampling::Trilinear`] blends the eight around it (a smooth grade).
//! - **`.cube`.** [`Lut::parse_cube`] reads `LUT_3D_SIZE`, `TITLE`, comments and the data rows with the default
//!   0..1 domain; it refuses a 1D table, another domain, a side outside [`MIN_SIDE`]..=[`MAX_SIDE`], a non-finite
//!   value and a short or long table. [`Lut::to_cube`] writes one back.

use std::fmt;

/// The smallest side a table may have (two grid points per channel).
pub const MIN_SIDE: usize = 2;
/// The largest side read (65, the largest common grading export); a texture of 65^3 RGBA32F is 17 MiB.
pub const MAX_SIDE: usize = 65;

/// How a source color reads the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sampling {
    /// The grid point nearest the source: hard edges stay hard.
    #[default]
    Nearest,
    /// The eight grid points around the source, blended: a smooth grade.
    Trilinear,
}

impl Sampling {
    /// The sampling in words (a caption).
    pub fn word(self) -> &'static str {
        match self {
            Sampling::Nearest => "nearest",
            Sampling::Trilinear => "trilinear",
        }
    }
}

/// A 3D lookup table: `side^3` sRGB-encoded colors, red fastest.
#[derive(Clone, Debug, PartialEq)]
pub struct Lut {
    side: usize,
    table: Vec<[f32; 3]>,
}

/// Why a `.cube` file was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CubeError {
    /// No `LUT_3D_SIZE` line before the data.
    NoSize,
    /// A `LUT_1D_SIZE` line: a 1D table is not a 3D one.
    OneDimensional,
    /// A side outside [`MIN_SIDE`]..=[`MAX_SIDE`].
    Side(usize),
    /// A `DOMAIN_MIN` or `DOMAIN_MAX` other than 0 0 0 and 1 1 1, at this line (1-based).
    Domain(usize),
    /// A line that is not a keyword, a comment or three finite numbers, at this line (1-based).
    Line(usize),
    /// The data rows do not number `side^3`.
    Count { want: usize, got: usize },
}

impl fmt::Display for CubeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CubeError::NoSize => write!(f, "no LUT_3D_SIZE before the data"),
            CubeError::OneDimensional => write!(f, "a 1D table (LUT_1D_SIZE), not a 3D one"),
            CubeError::Side(n) => write!(f, "side {n} outside {MIN_SIDE}..={MAX_SIDE}"),
            CubeError::Domain(line) => write!(f, "line {line}: only the 0..1 domain is read"),
            CubeError::Line(line) => write!(f, "line {line}: not three finite numbers"),
            CubeError::Count { want, got } => write!(f, "{got} data rows, want {want}"),
        }
    }
}

impl std::error::Error for CubeError {}

/// A channel's grid coordinate: the source clamped to 0..1, times `side - 1`.
fn coord(x: f32, side: usize) -> f32 {
    let x = if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    };
    x * (side - 1) as f32
}

impl Lut {
    /// The table whose every entry is its own source color (a look that changes nothing).
    ///
    /// # Panics
    /// When `side` is outside [`MIN_SIDE`]..=[`MAX_SIDE`].
    pub fn identity(side: usize) -> Lut {
        Lut::from_fn(side, |rgb| rgb)
    }

    /// The table of `look` at every grid point.
    ///
    /// # Panics
    /// When `side` is outside [`MIN_SIDE`]..=[`MAX_SIDE`].
    pub fn from_fn(side: usize, look: impl Fn([f32; 3]) -> [f32; 3]) -> Lut {
        assert!(
            (MIN_SIDE..=MAX_SIDE).contains(&side),
            "a LUT side of {side} is outside {MIN_SIDE}..={MAX_SIDE}"
        );
        let step = 1.0 / (side - 1) as f32;
        let mut table = Vec::with_capacity(side * side * side);
        for b in 0..side {
            for g in 0..side {
                for r in 0..side {
                    table.push(look([r as f32 * step, g as f32 * step, b as f32 * step]));
                }
            }
        }
        Lut { side, table }
    }

    /// Grid points per channel.
    pub fn side(&self) -> usize {
        self.side
    }

    /// Every entry, red fastest, then green, then blue.
    pub fn table(&self) -> &[[f32; 3]] {
        &self.table
    }

    /// The entry at grid point (r, g, b), each clamped to the side.
    pub fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        let n = self.side;
        let (r, g, b) = (r.min(n - 1), g.min(n - 1), b.min(n - 1));
        self.table[r + n * (g + n * b)]
    }

    /// The look of the sRGB-encoded source `rgb` (clamped to 0..1): the CPU twin of the pass's lookup.
    pub fn sample(&self, rgb: [f32; 3], sampling: Sampling) -> [f32; 3] {
        let n = self.side;
        let x = rgb.map(|v| coord(v, n));
        match sampling {
            Sampling::Nearest => {
                let i = x.map(|v| (v + 0.5).floor() as usize);
                self.at(i[0], i[1], i[2])
            }
            Sampling::Trilinear => {
                // The lower corner stops one short of the edge, so the top grid point is a corner with weight 1.
                let i0 = x.map(|v| (v.floor() as usize).min(n - 2));
                let w = [0, 1, 2].map(|c| x[c] - i0[c] as f32);
                let mut out = [0.0f32; 3];
                for corner in 0..8usize {
                    let d = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
                    let weight = (0..3)
                        .map(|c| if d[c] == 1 { w[c] } else { 1.0 - w[c] })
                        .product::<f32>();
                    let e = self.at(i0[0] + d[0], i0[1] + d[1], i0[2] + d[2]);
                    for c in 0..3 {
                        out[c] += weight * e[c];
                    }
                }
                out
            }
        }
    }

    /// Reads a `.cube` file's text (Adobe's Cube LUT 1.0: `TITLE`, `LUT_3D_SIZE`, `DOMAIN_MIN`, `DOMAIN_MAX`, `#`
    /// comments, then `side^3` rows of three numbers, red fastest).
    ///
    /// # Errors
    /// [`CubeError`] for a 1D table, a missing or out-of-range side, a domain other than 0..1, a malformed or
    /// non-finite row, and a table that is not `side^3` rows long.
    pub fn parse_cube(text: &str) -> Result<Lut, CubeError> {
        let mut side = None;
        let mut table = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let mut words = line.split_whitespace();
            let first = words.next().unwrap_or("");
            match first {
                "TITLE" => continue,
                "LUT_1D_SIZE" => return Err(CubeError::OneDimensional),
                "LUT_3D_SIZE" => {
                    let n: usize = words
                        .next()
                        .and_then(|w| w.parse().ok())
                        .ok_or(CubeError::Line(i + 1))?;
                    if !(MIN_SIDE..=MAX_SIDE).contains(&n) {
                        return Err(CubeError::Side(n));
                    }
                    side = Some(n);
                    table.reserve(n * n * n);
                    continue;
                }
                "DOMAIN_MIN" | "DOMAIN_MAX" => {
                    let want = if first == "DOMAIN_MIN" { 0.0 } else { 1.0 };
                    let values: Vec<f32> = words.filter_map(|w| w.parse().ok()).collect();
                    if values.len() != 3 || values.iter().any(|v| (v - want).abs() > 1e-6) {
                        return Err(CubeError::Domain(i + 1));
                    }
                    continue;
                }
                _ => {}
            }
            if first.starts_with(|c: char| c.is_ascii_alphabetic()) {
                // Another keyword (LUT_3D_INPUT_RANGE and the like): not read, not refused.
                continue;
            }
            if side.is_none() {
                return Err(CubeError::NoSize);
            }
            let values: Vec<f32> = line
                .split_whitespace()
                .map(|w| w.parse::<f32>())
                .collect::<Result<_, _>>()
                .map_err(|_| CubeError::Line(i + 1))?;
            if values.len() != 3 || values.iter().any(|v| !v.is_finite()) {
                return Err(CubeError::Line(i + 1));
            }
            table.push([values[0], values[1], values[2]]);
        }
        let side = side.ok_or(CubeError::NoSize)?;
        let want = side * side * side;
        if table.len() != want {
            return Err(CubeError::Count {
                want,
                got: table.len(),
            });
        }
        Ok(Lut { side, table })
    }

    /// The table as a `.cube` file's text under `title` (six decimals a value).
    pub fn to_cube(&self, title: &str) -> String {
        let mut out = String::with_capacity(self.table.len() * 27 + 64);
        let title = title.replace('"', "'");
        out.push_str(&format!("TITLE \"{title}\"\nLUT_3D_SIZE {}\n", self.side));
        for [r, g, b] in &self.table {
            out.push_str(&format!("{r:.6} {g:.6} {b:.6}\n"));
        }
        out
    }
}

#[cfg(test)]
#[path = "lut_tests.rs"]
mod tests;
