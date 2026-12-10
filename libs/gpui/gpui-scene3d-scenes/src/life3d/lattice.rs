//! The lattice's CPU half: the rule, the packed cells, the seeds and one generation, the mirror the GPU step is held to
//! bit for bit (`life3d_tests.rs`). Written fresh after the technique of cellular_automata_3d (GPL-3.0; technique only:
//! no code and no rule table copied).
//!
//! - **Packed bits.** Cell `(x, y, z)` of a lattice `side` cells on an edge is bit `i & 31` of word `i >> 5`, with
//!   `i = x + side * (y + side * z)`; the edges wrap (a torus), so every cell has 26 neighbours.
//! - **A rule is two masks.** Bit `k` of [`Rule::survive`] keeps a live cell with `k` live neighbours; bit `k` of
//!   [`Rule::birth`] lights a dead one. Bays' two are the published ones; Cumulus and Reef are this crate's own.
//! - **Seeds** ([`Spore`]): a ball of cells lit by an integer hash (PCG), the same arithmetic as the shader's, so a seed
//!   dropped on the GPU lights the cells the mirror lights.

/// The most cells on an edge (262,144 cells, 32 KiB of bits).
pub const MAX_SIDE: u32 = 64;

/// A rule: which neighbour counts keep a live cell and which light a dead one (bit `k` for `k` live neighbours, 0..=26).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rule {
    pub survive: u32,
    pub birth: u32,
}

/// The mask with a bit for each count in `counts` (counts over 26 are left out).
pub const fn mask(counts: &[u8]) -> u32 {
    let mut m = 0u32;
    let mut k = 0;
    while k < counts.len() {
        if counts[k] <= 26 {
            m |= 1 << counts[k];
        }
        k += 1;
    }
    m
}

/// The mask with a bit for every count from `lo` to `hi` (both kept, at most 26).
pub const fn span(lo: u8, hi: u8) -> u32 {
    let mut m = 0u32;
    let mut k = lo;
    while k <= hi && k <= 26 {
        m |= 1 << k;
        k += 1;
    }
    m
}

impl Rule {
    /// Carter Bays' Life 4555 (Complex Systems 1, 1987): a live cell with 4 or 5 live neighbours lives, a dead one
    /// with 5 is born.
    pub const BAYS_4555: Rule = Rule {
        survive: span(4, 5),
        birth: mask(&[5]),
    };
    /// Bays' Life 5766: lives on 5 to 7, born on 6.
    pub const BAYS_5766: Rule = Rule {
        survive: span(5, 7),
        birth: mask(&[6]),
    };
    /// Cumulus (lives on 10 or more, born on 10 to 12; the own, found by a search over survive and birth spans for a
    /// soup that holds): a ball of noise condenses into one still, rounded cloud in about 25 generations and rests. The
    /// default.
    pub const CUMULUS: Rule = Rule {
        survive: span(10, 26),
        birth: span(10, 12),
    };
    /// Reef (lives on 6 or more, born on 10 or 11; the own): the soup reaches outward a little longer before it holds,
    /// a larger, rougher still form.
    pub const REEF: Rule = Rule {
        survive: span(6, 26),
        birth: span(10, 11),
    };

    /// Whether a cell that is `alive` with `neighbours` live neighbours is alive next generation.
    pub fn next(self, alive: bool, neighbours: u32) -> bool {
        let m = if alive { self.survive } else { self.birth };
        neighbours <= 26 && (m >> neighbours) & 1 == 1
    }
}

impl Default for Rule {
    fn default() -> Rule {
        Rule::CUMULUS
    }
}

/// The shader's integer hash (PCG's output function over one LCG step), on the CPU.
pub fn pcg(v: u32) -> u32 {
    let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

/// A ball of seeded cells: its centre (cells, wrapped), its radius (cells), how many of its cells light (0 to 1) and the
/// hash's key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spore {
    pub at: [u32; 3],
    pub radius: u32,
    pub density: f32,
    pub key: u32,
}

impl Spore {
    /// The density as the hash's 24-bit threshold (a cell lights when `pcg(i ^ pcg(key)) >> 8` is under it): the one
    /// number the CPU and the shader compare, so neither rounds a float.
    pub fn threshold(self) -> u32 {
        (self.density.clamp(0.0, 1.0) * 16_777_216.0).round() as u32
    }

    /// The seed's edge: the cube the ball sits in (cells).
    pub fn edge(self) -> u32 {
        2 * self.radius + 1
    }

    /// The `n`th seed a lattice of `side` takes from a voice or a press: a ball `radius` of the side in radius (at least
    /// 2 cells), 60 % of its cells lit, its place and key from the hash of `n`, its centre at most `spread` (0 to 1) of
    /// the half side from the lattice's middle. A spread under one less the radius keeps the ball whole; a wider one
    /// lets it wrap round the torus's edges. Under Cumulus a seed holds as a small cloud of its own or joins the one it
    /// lands on.
    pub fn nth(n: u32, side: u32, spread: f32, radius: f32) -> Spore {
        let h = pcg(n.wrapping_add(0x9e37_79b9));
        let reach = ((side as f32 * 0.5 - 1.0) * spread.clamp(0.0, 1.0)).max(0.0) as u32;
        let span = 2 * reach + 1;
        let lo = side / 2 - reach;
        Spore {
            at: [
                lo + h % span,
                lo + pcg(h) % span,
                lo + pcg(h ^ 0x5bd1_e995) % span,
            ],
            radius: ((side as f32 * radius.clamp(0.0, 0.5)) as u32).max(2),
            density: 0.6,
            key: h,
        }
    }

    /// A soup: the ball in the middle of a lattice of `side` (its radius a third of the side, so what it grows into
    /// stays clear of the edges, which wrap), `density` lit.
    pub fn soup(side: u32, density: f32, key: u32) -> Spore {
        Spore {
            at: [side / 2; 3],
            radius: (side as f32 * 0.34) as u32,
            density,
            key,
        }
    }
}

/// The cells of a lattice `side` on an edge, packed 32 to a word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lattice {
    side: u32,
    words: Vec<u32>,
}

/// Whether `side` makes a lattice: a multiple of 4 (so the cells fill whole words) from 4 to [`MAX_SIDE`].
pub fn valid_side(side: u32) -> bool {
    side.is_multiple_of(4) && (4..=MAX_SIDE).contains(&side)
}

impl Lattice {
    /// An empty lattice; `side` is rounded to a multiple of 4 inside 4..=[`MAX_SIDE`].
    pub fn new(side: u32) -> Lattice {
        let side = (side.clamp(4, MAX_SIDE) / 4) * 4;
        Lattice {
            side,
            words: vec![0; words(side)],
        }
    }

    /// The lattice these words hold (none when they are the wrong length for `side`).
    pub fn from_words(side: u32, words: Vec<u32>) -> Option<Lattice> {
        (valid_side(side) && words.len() == self::words(side)).then_some(Lattice { side, words })
    }

    pub fn side(&self) -> u32 {
        self.side
    }

    pub fn words(&self) -> &[u32] {
        &self.words
    }

    /// The cell's index (each coordinate wrapped).
    pub fn index(&self, x: i64, y: i64, z: i64) -> u32 {
        let n = i64::from(self.side);
        let w = |c: i64| c.rem_euclid(n) as u32;
        w(x) + self.side * (w(y) + self.side * w(z))
    }

    pub fn get(&self, x: i64, y: i64, z: i64) -> bool {
        let i = self.index(x, y, z);
        (self.words[(i >> 5) as usize] >> (i & 31)) & 1 == 1
    }

    pub fn set(&mut self, x: i64, y: i64, z: i64, alive: bool) {
        let i = self.index(x, y, z);
        let bit = 1u32 << (i & 31);
        let word = &mut self.words[(i >> 5) as usize];
        if alive {
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }

    /// Live cells.
    pub fn population(&self) -> u32 {
        self.words.iter().map(|w| w.count_ones()).sum()
    }

    /// The cells' digest (FNV-1a over the words): two generations with the same digest are the same lattice.
    pub fn digest(&self) -> u64 {
        digest(&self.words)
    }

    /// `seed` dropped on the lattice: its cells lit (a lit cell stays lit), as the shader's seed pass lights them.
    pub fn drop_seed(&mut self, seed: Spore) {
        let r = i64::from(seed.radius);
        let edge = seed.edge();
        let threshold = seed.threshold();
        let key = pcg(seed.key);
        for t in 0..edge * edge * edge {
            let d = [
                i64::from(t % edge) - r,
                i64::from((t / edge) % edge) - r,
                i64::from(t / (edge * edge)) - r,
            ];
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > r * r {
                continue;
            }
            let i = self.index(
                i64::from(seed.at[0]) + d[0],
                i64::from(seed.at[1]) + d[1],
                i64::from(seed.at[2]) + d[2],
            );
            if pcg(i ^ key) >> 8 < threshold {
                self.words[(i >> 5) as usize] |= 1 << (i & 31);
            }
        }
    }

    /// Step `k` of a fade of `of` steps under hash `key` (the GPU's fade pass's mirror): a live cell whose hash falls in
    /// the first `k` of `of` shares is cleared, so each step clears another share and step `of` clears the rest.
    pub fn fade(&mut self, key: u32, k: u32, of: u32) {
        let threshold = fade_threshold(k, of);
        let key = pcg(key);
        for i in 0..self.side.pow(3) {
            if pcg(i ^ key) >> 8 < threshold {
                self.words[(i >> 5) as usize] &= !(1 << (i & 31));
            }
        }
    }

    /// One generation under `rule` (the GPU step's mirror).
    pub fn step(&self, rule: Rule) -> Lattice {
        let n = i64::from(self.side);
        let mut next = Lattice::new(self.side);
        for z in 0..n {
            for y in 0..n {
                for x in 0..n {
                    let mut count = 0;
                    for dz in -1..=1 {
                        for dy in -1..=1 {
                            for dx in -1..=1 {
                                if (dx, dy, dz) != (0, 0, 0) && self.get(x + dx, y + dy, z + dz) {
                                    count += 1;
                                }
                            }
                        }
                    }
                    if rule.next(self.get(x, y, z), count) {
                        next.set(x, y, z, true);
                    }
                }
            }
        }
        next
    }
}

/// Step `k` of a fade of `of` steps as the hash's 24-bit threshold (the shader compares the same number): `k / of` of
/// the range, the whole range at the last step.
pub fn fade_threshold(k: u32, of: u32) -> u32 {
    if k >= of {
        1 << 24
    } else {
        ((u64::from(k) << 24) / u64::from(of.max(1))) as u32
    }
}

/// Words a lattice of `side` takes.
pub fn words(side: u32) -> usize {
    (side as usize).pow(3).div_ceil(32)
}

/// FNV-1a over the words' little-endian bytes.
pub fn digest(words: &[u32]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for w in words {
        for b in w.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}
