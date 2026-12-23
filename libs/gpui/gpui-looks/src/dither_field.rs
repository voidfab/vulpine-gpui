//! Dither-kit's five fields, bloom and mirrored avatar (see LICENSE-dither-kit).
//! The host owns time and maps coverage bytes to its palette. A row of equal
//! cells costs one quad; other painters can use `runs` on their own grids.

use crate::color::Oklab;
use crate::dither_family::{atkinson, Technique};
use vulpine_gpui_motion::easing::smoothstep;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CellPattern {
    Plasma,
    Waves,
    Ripple,
    Noise,
    Aurora,
}

fn noise(x: f32, y: f32) -> f32 {
    let hash = |x: u32, y: u32| {
        let h = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
        let h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        let h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    };
    let (i, j) = (x.floor() as i32 as u32, y.floor() as i32 as u32);
    let sx = smoothstep(0., 1., x - x.floor());
    let row = |j| {
        let left = hash(i, j);
        left + (hash(i.wrapping_add(1), j) - left) * sx
    };
    let top = row(j);
    top + (row(j.wrapping_add(1)) - top) * smoothstep(0., 1., y - y.floor())
}

impl CellPattern {
    pub const ALL: [Self; 5] = [
        Self::Plasma,
        Self::Waves,
        Self::Ripple,
        Self::Noise,
        Self::Aurora,
    ];

    /// Unit coordinates, time in seconds.
    pub fn sample(self, u: f32, v: f32, t: f32) -> f32 {
        let radius = || (u - 0.5).hypot(v - 0.5);
        match self {
            Self::Plasma => {
                0.5 + ((u * 7. + t * 0.9).sin()
                    + (v * 6. - t * 0.7).sin()
                    + ((u + v) * 5. + t * 0.5).sin()
                    + (radius() * 12. - t * 1.2).sin())
                    / 8.
            }
            Self::Waves => {
                let crest =
                    0.5 + 0.18 * (u * 6. + t * 1.1).sin() + 0.08 * (u * 15. - t * 1.7).sin();
                (1. - (v - crest).abs() * 2.6).max(0.) * 0.9 + v * 0.15
            }
            Self::Ripple => {
                let d = radius();
                0.5 + 0.5 * (d * 30. - t * 3.).sin() * (1. - d * 1.2).max(0.)
            }
            Self::Noise => {
                0.7 * noise(u * 6. + t * 0.35, v * 4. - t * 0.2)
                    + 0.3 * noise(u * 13. - t * 0.5, v * 9.)
            }
            Self::Aurora => {
                let curtain =
                    0.6 * noise(u * 5. + t * 0.25, t * 0.15) + 0.4 * (u * 9. + t * 0.6).sin().abs();
                curtain * (1. - (v - 0.35 * curtain).max(0.) * 1.6)
            }
        }
        .clamp(0., 1.)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DotBloom {
    Off,
    Low,
    High,
    Aura,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CellRun<T> {
    pub x: usize,
    pub y: usize,
    pub len: usize,
    pub level: T,
}

pub fn runs<T: Copy + PartialEq>(
    cells: &[T],
    width: usize,
) -> impl Iterator<Item = CellRun<T>> + '_ {
    cells.chunks(width.max(1)).enumerate().flat_map(|(y, row)| {
        let mut x = 0;
        row.chunk_by(|a, b| a == b).map(move |group| {
            let len = group.len();
            let run = CellRun {
                x,
                y,
                len,
                level: group[0],
            };
            x += len;
            run
        })
    })
}

pub struct PixelGrid {
    width: usize,
    cells: Vec<u8>,
    source: Vec<f32>,
}

impl PixelGrid {
    pub fn new(
        width: usize,
        height: usize,
        field: CellPattern,
        technique: Technique,
        seconds: f32,
        bloom: DotBloom,
    ) -> Self {
        let intensity = |i: usize| {
            field.sample(
                (i % width) as f32 / width as f32,
                (i / width) as f32 / height as f32,
                seconds,
            )
        };
        let indices = 0..width * height;
        let source: Vec<_> = indices.clone().map(intensity).collect();
        let mut cells: Vec<u8> = if technique == Technique::Atkinson && !indices.is_empty() {
            let grey = |l| Oklab { l, a: 0., b: 0. };
            let lab: Vec<_> = source.iter().copied().map(grey).collect();
            atkinson(&lab, width, height, &[grey(0.), grey(1.)])
                .into_iter()
                .map(|i| i as u8 * 255)
                .collect()
        } else {
            indices
                .map(|i| {
                    let value = source[i];
                    match technique.threshold((i % width) as u32, (i / width) as u32) {
                        Some(t) => u8::from(value >= t) * 255,
                        None => (value * 255.).round() as u8,
                    }
                })
                .collect()
        };
        let (radius, strength) = match bloom {
            DotBloom::Off => {
                return Self {
                    width,
                    cells,
                    source,
                }
            }
            DotBloom::Low => (1, 0.45),
            DotBloom::High => (2, 0.6),
            DotBloom::Aura => (4, 0.7),
        };
        // A new halo is always below 161, so it cannot seed another halo.
        for i in 0..cells.len() {
            if cells[i] != 0 {
                continue;
            }
            let (x, y) = (i % width, i / width);
            let threshold = Technique::Bayer4
                .threshold(x as u32, y as u32)
                .expect("ordered");
            for d in 1..=radius {
                let gain = strength * (1. - (d - 1) as f32 / radius as f32);
                if gain < threshold {
                    break;
                }
                if (y.saturating_sub(d)..=(y + d).min(height - 1)).any(|row| {
                    cells[row * width + x.saturating_sub(d)..=row * width + (x + d).min(width - 1)]
                        .iter()
                        .any(|&v| v > 160)
                }) {
                    cells[i] = ((0.35 + 0.25 * gain) * 255.).round() as u8;
                    break;
                }
            }
        }
        Self {
            width,
            cells,
            source,
        }
    }

    /// Undithered intensities, for a painter that also lights the ground.
    pub fn source(&self) -> &[f32] {
        &self.source
    }

    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    pub fn runs(&self) -> impl Iterator<Item = CellRun<u8>> + '_ {
        runs(&self.cells, self.width)
    }
}

pub(crate) fn fnv1a(bytes: &[u8], basis: u64) -> u64 {
    bytes.iter().fold(basis, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

pub fn identicon(name: &str) -> [[bool; 8]; 8] {
    let h = fnv1a(name.as_bytes(), 0xcbf2_9ce4_8422_2325);
    std::array::from_fn(|y| {
        std::array::from_fn(|x| {
            let bit = if h & (1 << 32) == 0 {
                y * 4 + x.min(7 - x)
            } else {
                y.min(7 - y) * 8 + x
            };
            (h >> bit) & 1 != 0
        })
    })
}
