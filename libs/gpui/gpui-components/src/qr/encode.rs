//! A QR Code Model 2 encoder (ISO/IEC 18004), byte mode only, std only: versions 1 to 40, the four error-correction
//! levels, the eight masks with the standard's penalty to pick one. Written in-tree (no dependency, so no lock file
//! moves in the twenty that hold the kit); the steps follow the standard's order, and the structure is the
//! technique of Project Nayuki's MIT-licensed `qrcodegen` (a reference, no code copied).
//!
//! What comes out is the module grid only (dark or light per cell, no quiet zone); [`super`] draws it.

/// The error-correction level: how much of the code can be lost and still read (about 7, 15, 25 and 30 percent).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ecc {
    Low,
    #[default]
    Medium,
    Quartile,
    High,
}

impl Ecc {
    fn row(self) -> usize {
        match self {
            Ecc::Low => 0,
            Ecc::Medium => 1,
            Ecc::Quartile => 2,
            Ecc::High => 3,
        }
    }

    /// The two format bits the standard gives each level.
    fn format_bits(self) -> u32 {
        match self {
            Ecc::Low => 1,
            Ecc::Medium => 0,
            Ecc::Quartile => 3,
            Ecc::High => 2,
        }
    }
}

/// The text does not fit a version-40 code at that level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLong {
    pub bytes: usize,
    pub max: usize,
}

impl std::fmt::Display for TooLong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} bytes do not fit a QR code at this level (at most {})",
            self.bytes, self.max
        )
    }
}

impl std::error::Error for TooLong {}

// The standard's tables, indexed [level][version] (index 0 unused).
#[rustfmt::skip]
const ECC_PER_BLOCK: [[u8; 41]; 4] = [
    [0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    [0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];
#[rustfmt::skip]
const BLOCKS: [[u8; 41]; 4] = [
    [0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    [0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    [0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];

/// A version's side in modules.
pub fn side(version: u8) -> usize {
    usize::from(version) * 4 + 17
}

/// The modules a version leaves for data and error correction (everything but the function patterns), in bits.
fn raw_modules(version: u8) -> usize {
    let v = usize::from(version);
    let mut n = (16 * v + 128) * v + 64;
    if v >= 2 {
        let align = v / 7 + 2;
        n -= (25 * align - 10) * align - 55;
        if v >= 7 {
            n -= 36;
        }
    }
    n
}

/// The data codewords a version holds at a level.
fn data_codewords(version: u8, ecc: Ecc) -> usize {
    let (v, e) = (usize::from(version), ecc.row());
    raw_modules(version) / 8 - usize::from(ECC_PER_BLOCK[e][v]) * usize::from(BLOCKS[e][v])
}

/// The bytes a byte-mode code holds at a version and level.
pub fn capacity(version: u8, ecc: Ecc) -> usize {
    let count_bits = if version < 10 { 8 } else { 16 };
    (data_codewords(version, ecc) * 8 - 4 - count_bits) / 8
}

/// The module grid: `size` x `size`, row after row, `true` dark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub version: u8,
    pub ecc: Ecc,
    pub mask: u8,
    pub size: usize,
    pub modules: Vec<bool>,
}

impl Grid {
    /// Whether the module at column `x`, row `y` is dark (outside the grid: light, as the quiet zone is).
    pub fn dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.modules[y * self.size + x]
    }

    /// The grid as text, one string a row, `#` dark and `.` light (the tests' and the receipts' form).
    pub fn rows(&self) -> Vec<String> {
        (0..self.size)
            .map(|y| {
                (0..self.size)
                    .map(|x| if self.dark(x, y) { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }
}

/// `data` in byte mode at the smallest version that holds it at `ecc`; `mask` forces one of the eight masks, `None`
/// picks the one with the lowest penalty.
pub fn encode(data: &[u8], ecc: Ecc, mask: Option<u8>) -> Result<Grid, TooLong> {
    let version = (1..=40u8)
        .find(|&v| data.len() <= capacity(v, ecc))
        .ok_or(TooLong {
            bytes: data.len(),
            max: capacity(40, ecc),
        })?;
    let codewords = add_ecc(&data_stream(data, version, ecc), version, ecc);
    let mut m = Matrix::new(version);
    m.function_patterns(ecc);
    m.place(&codewords);
    let mask = match mask {
        Some(k) => k & 7,
        None => (0..8u8)
            .min_by_key(|&k| {
                m.apply_mask(k);
                m.format(ecc, k);
                let p = m.penalty();
                m.apply_mask(k);
                p
            })
            .unwrap_or(0),
    };
    m.apply_mask(mask);
    m.format(ecc, mask);
    Ok(Grid {
        version,
        ecc,
        mask,
        size: m.size,
        modules: m.dark,
    })
}

// ------------------------------------------------------------------------------------------------ the bit stream

struct Bits(Vec<bool>);

impl Bits {
    fn push(&mut self, value: u32, len: u32) {
        for i in (0..len).rev() {
            self.0.push((value >> i) & 1 == 1);
        }
    }
}

/// Mode, count, the bytes, the terminator and the pad codewords.
fn data_stream(data: &[u8], version: u8, ecc: Ecc) -> Vec<u8> {
    let cap_bits = data_codewords(version, ecc) * 8;
    let mut b = Bits(Vec::with_capacity(cap_bits));
    b.push(0b0100, 4);
    b.push(data.len() as u32, if version < 10 { 8 } else { 16 });
    for &byte in data {
        b.push(u32::from(byte), 8);
    }
    let terminator = (cap_bits - b.0.len()).min(4) as u32;
    b.push(0, terminator);
    let to_byte = ((8 - b.0.len() % 8) % 8) as u32;
    b.push(0, to_byte);
    for pad in [0xEC, 0x11].into_iter().cycle() {
        if b.0.len() >= cap_bits {
            break;
        }
        b.push(pad, 8);
    }
    b.0.chunks(8)
        .map(|c| c.iter().fold(0u8, |acc, &bit| (acc << 1) | u8::from(bit)))
        .collect()
}

/// GF(256) product under the standard's polynomial (x^8 + x^4 + x^3 + x^2 + 1).
fn gf_mul(x: u8, y: u8) -> u8 {
    let mut z: u8 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x1D);
        z ^= ((y >> i) & 1) * x;
    }
    z
}

/// The Reed-Solomon generator of `degree`, its leading 1 left out.
fn rs_divisor(degree: usize) -> Vec<u8> {
    let mut out = vec![0u8; degree];
    out[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            out[j] = gf_mul(out[j], root);
            if j + 1 < degree {
                out[j] ^= out[j + 1];
            }
        }
        root = gf_mul(root, 0x02);
    }
    out
}

fn rs_remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; divisor.len()];
    for &b in data {
        let factor = b ^ out.remove(0);
        out.push(0);
        for (x, &y) in out.iter_mut().zip(divisor) {
            *x ^= gf_mul(y, factor);
        }
    }
    out
}

/// Splits the data into the version's blocks, appends each block's error correction and interleaves them.
fn add_ecc(data: &[u8], version: u8, ecc: Ecc) -> Vec<u8> {
    let (v, e) = (usize::from(version), ecc.row());
    let blocks = usize::from(BLOCKS[e][v]);
    let ecc_len = usize::from(ECC_PER_BLOCK[e][v]);
    let raw = raw_modules(version) / 8;
    let short = blocks - raw % blocks;
    let short_len = raw / blocks;
    let divisor = rs_divisor(ecc_len);
    let mut split = Vec::with_capacity(blocks);
    let mut at = 0;
    for i in 0..blocks {
        let len = short_len - ecc_len + usize::from(i >= short);
        let chunk = &data[at..at + len];
        at += len;
        split.push((chunk, rs_remainder(chunk, &divisor)));
    }
    let mut out = Vec::with_capacity(raw);
    for i in 0..=short_len - ecc_len {
        for (chunk, _) in &split {
            if let Some(&b) = chunk.get(i) {
                out.push(b);
            }
        }
    }
    for i in 0..ecc_len {
        for (_, rem) in &split {
            out.push(rem[i]);
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ the matrix

struct Matrix {
    size: usize,
    version: u8,
    dark: Vec<bool>,
    function: Vec<bool>,
}

impl Matrix {
    fn new(version: u8) -> Matrix {
        let size = side(version);
        Matrix {
            size,
            version,
            dark: vec![false; size * size],
            function: vec![false; size * size],
        }
    }

    fn set(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.size + x;
        self.dark[i] = dark;
        self.function[i] = true;
    }

    fn finder(&mut self, cx: isize, cy: isize) {
        for dy in -4..=4isize {
            for dx in -4..=4isize {
                let (x, y) = (cx + dx, cy + dy);
                let n = self.size as isize;
                if (0..n).contains(&x) && (0..n).contains(&y) {
                    let d = dx.abs().max(dy.abs());
                    self.set(x as usize, y as usize, d != 2 && d != 4);
                }
            }
        }
    }

    fn alignment(&mut self, cx: usize, cy: usize) {
        for dy in -2..=2isize {
            for dx in -2..=2isize {
                let d = dx.abs().max(dy.abs());
                self.set(
                    cx.wrapping_add_signed(dx),
                    cy.wrapping_add_signed(dy),
                    d != 1,
                );
            }
        }
    }

    /// The alignment patterns' centres on each axis.
    fn alignment_positions(&self) -> Vec<usize> {
        let v = usize::from(self.version);
        if v == 1 {
            return Vec::new();
        }
        let n = v / 7 + 2;
        let step = if v == 32 {
            26
        } else {
            (v * 4 + n * 2 + 1) / (n * 2 - 2) * 2
        };
        let mut out = vec![6];
        let mut pos = self.size - 7;
        for _ in 0..n - 1 {
            out.insert(1, pos);
            pos -= step;
        }
        out
    }

    fn function_patterns(&mut self, ecc: Ecc) {
        for i in 0..self.size {
            self.set(6, i, i % 2 == 0);
            self.set(i, 6, i % 2 == 0);
        }
        let last = self.size as isize - 4;
        self.finder(3, 3);
        self.finder(last, 3);
        self.finder(3, last);
        let pos = self.alignment_positions();
        let k = pos.len();
        for (i, &x) in pos.iter().enumerate() {
            for (j, &y) in pos.iter().enumerate() {
                let corner = (i == 0 && j == 0) || (i == 0 && j == k - 1) || (i == k - 1 && j == 0);
                if !corner {
                    self.alignment(x, y);
                }
            }
        }
        self.format(ecc, 0);
        self.version_bits();
    }

    /// The 15 format bits (level and mask), both copies, and the dark module.
    fn format(&mut self, ecc: Ecc, mask: u8) {
        let data = (ecc.format_bits() << 3) | u32::from(mask);
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = ((data << 10) | rem) ^ 0x5412;
        let bit = |i: usize| (bits >> i) & 1 == 1;
        let s = self.size;
        for i in 0..=5 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(s - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, s - 15 + i, bit(i));
        }
        self.set(8, s - 8, true);
    }

    /// The 18 version bits (version 7 and up), both copies.
    fn version_bits(&mut self) {
        if self.version < 7 {
            return;
        }
        let v = u32::from(self.version);
        let mut rem = v;
        for _ in 0..12 {
            rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
        }
        let bits = (v << 12) | rem;
        for i in 0..18 {
            let dark = (bits >> i) & 1 == 1;
            let (a, b) = (self.size - 11 + i % 3, i / 3);
            self.set(a, b, dark);
            self.set(b, a, dark);
        }
    }

    /// The codewords in the zigzag, two columns at a time from the bottom right, skipping the function modules.
    fn place(&mut self, codewords: &[u8]) {
        let s = self.size as isize;
        let total = codewords.len() * 8;
        let mut i = 0;
        let mut right = s - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..s {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { s - 1 - vert } else { vert } as usize;
                    let at = y * self.size + x;
                    if !self.function[at] && i < total {
                        self.dark[at] = (codewords[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    /// XORs mask `k` over the data modules (twice undoes it).
    fn apply_mask(&mut self, k: u8) {
        for y in 0..self.size {
            for x in 0..self.size {
                let flip = match k {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                let at = y * self.size + x;
                if flip && !self.function[at] {
                    self.dark[at] = !self.dark[at];
                }
            }
        }
    }

    /// The standard's four penalty rules (runs, 2x2 blocks, finder look-alikes, dark balance); lower is better.
    fn penalty(&self) -> usize {
        let s = self.size;
        let at = |x: usize, y: usize| self.dark[y * s + x];
        let mut p = 0;
        for line in 0..s {
            let row: Vec<bool> = (0..s).map(|x| at(x, line)).collect();
            let col: Vec<bool> = (0..s).map(|y| at(line, y)).collect();
            p += line_penalty(&row) + line_penalty(&col);
        }
        for y in 0..s - 1 {
            for x in 0..s - 1 {
                let c = at(x, y);
                if c == at(x + 1, y) && c == at(x, y + 1) && c == at(x + 1, y + 1) {
                    p += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|&&d| d).count();
        let total = s * s;
        let k = (dark * 20).abs_diff(total * 10).div_ceil(total) - 1;
        p + k * 10
    }
}

/// Rules 1 and 3 over one row or column: 3 + (n - 5) for each run of five or more of one color, and 40 for each
/// 1:1:3:1:1 finder look-alike with four light modules on a side (the quiet zone counts as light).
fn line_penalty(line: &[bool]) -> usize {
    let mut p = 0;
    let mut run = 1;
    for i in 1..=line.len() {
        if i < line.len() && line[i] == line[i - 1] {
            run += 1;
        } else {
            if run >= 5 {
                p += run - 2;
            }
            run = 1;
        }
    }
    const LOOK: [bool; 7] = [true, false, true, true, true, false, true];
    let n = line.len() as isize;
    let get = |i: isize| (0..n).contains(&i) && line[i as usize];
    for start in -4..n {
        if (0..7).all(|k| get(start + k) == LOOK[k as usize]) {
            let before = (1..=4).all(|k| !get(start - k));
            let after = (7..11).all(|k| !get(start + k));
            if before || after {
                p += 40;
            }
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_add_up_for_every_version_and_level() {
        // Every version's raw modules split whole into its blocks' data and error correction.
        for v in 1..=40u8 {
            for ecc in [Ecc::Low, Ecc::Medium, Ecc::Quartile, Ecc::High] {
                assert!(data_codewords(v, ecc) > 0, "v{v} {ecc:?}");
                assert!(capacity(v, ecc) < capacity(v.min(39) + 1, ecc) || v == 40);
            }
        }
        // The standard's byte-mode capacities at the two ends.
        assert_eq!(capacity(1, Ecc::Medium), 14);
        assert_eq!(capacity(40, Ecc::Low), 2953);
        assert_eq!(capacity(40, Ecc::High), 1273);
        assert_eq!(raw_modules(1), 208);
        assert_eq!(raw_modules(40), 29648);
    }

    #[test]
    fn the_generator_and_format_bits_match_the_standard() {
        // Annex C: level M, mask 5 reads 100000011001110.
        let mut m = Matrix::new(1);
        m.format(Ecc::Medium, 5);
        let read: String = (0..=5)
            .map(|i| (8, i))
            .chain([(8, 7), (8, 8), (7, 8)])
            .chain((9..15).map(|i| (14 - i, 8)))
            .map(|(x, y)| if m.dark[y * 21 + x] { '1' } else { '0' })
            .collect();
        assert_eq!(read.chars().rev().collect::<String>(), "100000011001110");
        // The degree-7 generator's coefficients, alpha^0 first left out: 87 229 146 149 238 102 21.
        assert_eq!(rs_divisor(7), [127, 122, 154, 164, 11, 68, 117]);
    }

    #[test]
    fn too_long_says_by_how_much() {
        let err = encode(&vec![b'a'; 3000], Ecc::Low, None).unwrap_err();
        assert_eq!(
            err,
            TooLong {
                bytes: 3000,
                max: 2953
            }
        );
    }
}
