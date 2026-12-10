//! A perceptual compare of two pictures: CIEDE2000 per pixel over white and over black (so alpha changes count), an
//! anti-aliasing classifier that reports a subpixel edge shift apart from a real change, masks, and a diff image
//! (expected faded to light gray, changes red, tolerated anti-aliasing yellow, masks blue).
//!
//! A per-channel compare (the native gate's `compare`, 8 of 255) fails a glyph moved by half a pixel and can pass a hue
//! shift a person sees at once; this one passes the first (counted as `antialiased`) and fails the second.
//!
//! Ported from legend-spark's golden diff (https://github.com/LegendApp/legend-spark, MIT; the notice is
//! `LICENSE-legend-spark` beside this crate).

use std::fmt;
use std::sync::OnceLock;

use super::{Picture, PixelRect};

/// legend-spark's default: a ΔE00 at or under 2 is the same pixel (about a just-noticeable difference).
pub const DEFAULT_DELTA_E: f32 = 2.0;

/// How far two pixels may stray before they differ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threshold {
    /// The largest CIEDE2000 difference that still counts as the same pixel.
    pub delta_e: f32,
    /// Count a differing pixel that classifies as anti-aliasing as tolerated, not different.
    pub antialiasing: Antialiasing,
}

/// Whether anti-aliased edge pixels are tolerated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Antialiasing {
    Tolerated,
    Counted,
}

impl Default for Threshold {
    fn default() -> Self {
        Threshold {
            delta_e: DEFAULT_DELTA_E,
            antialiasing: Antialiasing::Tolerated,
        }
    }
}

/// What the compare found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Pixels outside every mask.
    pub compared: u64,
    /// Compared pixels beyond the tolerance that are not anti-aliasing.
    pub different: u64,
    /// Pixels beyond the tolerance tolerated as anti-aliasing.
    pub antialiased: u64,
    /// `different / compared`, 0..1.
    pub ratio: f64,
    /// The largest ΔE00 anywhere compared.
    pub max_delta_e: f32,
    /// The box around the different pixels: x0, y0, x1, y1, one past the last.
    pub bbox: Option<(u32, u32, u32, u32)>,
}

/// Two pictures that cannot be compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompareError {
    /// The sizes differ.
    Size {
        actual: (u32, u32),
        expected: (u32, u32),
    },
    /// A picture holds fewer bytes than its size says.
    Short { held: usize, want: usize },
}

impl fmt::Display for CompareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompareError::Size { actual, expected } => write!(
                f,
                "cannot compare a {}x{} picture with a {}x{} one",
                actual.0, actual.1, expected.0, expected.1
            ),
            CompareError::Short { held, want } => {
                write!(
                    f,
                    "a picture holds {held} bytes where its size needs {want}"
                )
            }
        }
    }
}

impl std::error::Error for CompareError {}

/// Compares `actual` with `expected` outside `masks`.
///
/// # Errors
/// [`CompareError`] when the sizes differ or a picture's bytes are short.
pub fn compare(
    actual: Picture<'_>,
    expected: Picture<'_>,
    tolerance: Threshold,
    masks: &[PixelRect],
) -> Result<Stats, CompareError> {
    run(actual, expected, tolerance, masks, None)
}

/// [`compare`], and the diff image (RGBA, `expected`'s size) a reviewer opens beside the two pictures.
///
/// # Errors
/// [`CompareError`] when the sizes differ or a picture's bytes are short.
pub fn compare_with_diff(
    actual: Picture<'_>,
    expected: Picture<'_>,
    tolerance: Threshold,
    masks: &[PixelRect],
) -> Result<(Stats, Vec<u8>), CompareError> {
    let mut diff = vec![0u8; expected.expected_len()];
    let stats = run(actual, expected, tolerance, masks, Some(&mut diff))?;
    Ok((stats, diff))
}

const RED: [u8; 3] = [255, 0, 0];
const YELLOW: [u8; 3] = [255, 200, 0];
const MASK: [u8; 3] = [120, 160, 255];

fn run(
    actual: Picture<'_>,
    expected: Picture<'_>,
    tolerance: Threshold,
    masks: &[PixelRect],
    mut diff: Option<&mut [u8]>,
) -> Result<Stats, CompareError> {
    if (actual.width, actual.height) != (expected.width, expected.height) {
        return Err(CompareError::Size {
            actual: (actual.width, actual.height),
            expected: (expected.width, expected.height),
        });
    }
    for p in [actual, expected] {
        if p.rgba.len() < p.expected_len() {
            return Err(CompareError::Short {
                held: p.rgba.len(),
                want: p.expected_len(),
            });
        }
    }
    let (w, h) = (expected.width, expected.height);
    let mut stats = Stats::default();
    let mut paint = |i: usize, c: [u8; 3]| {
        if let Some(d) = diff.as_deref_mut() {
            d[i * 4..i * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y as usize * w as usize + x as usize;
            if masks.iter().any(|m| m.contains_pixel(x, y)) {
                paint(i, MASK);
                continue;
            }
            stats.compared += 1;
            let at = i * 4;
            if actual.rgba[at..at + 4] != expected.rgba[at..at + 4] {
                let delta = pixel_delta(actual.rgba, expected.rgba, at);
                stats.max_delta_e = stats.max_delta_e.max(delta);
                if delta > tolerance.delta_e {
                    let aa = tolerance.antialiasing == Antialiasing::Tolerated
                        && (antialiased(actual, expected, x, y)
                            || antialiased(expected, actual, x, y));
                    if aa {
                        stats.antialiased += 1;
                        paint(i, YELLOW);
                    } else {
                        stats.different += 1;
                        stats.bbox = Some(match stats.bbox {
                            None => (x, y, x + 1, y + 1),
                            Some((x0, y0, x1, y1)) => {
                                (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1))
                            }
                        });
                        paint(i, RED);
                    }
                    continue;
                }
            }
            let gray = (255.0 - (255.0 - luma(expected.rgba, at)) * 0.15).round() as u8;
            paint(i, [gray; 3]);
        }
    }
    stats.ratio = if stats.compared == 0 {
        0.0
    } else {
        stats.different as f64 / stats.compared as f64
    };
    Ok(stats)
}

// ------------------------------------------------------------------------------------------------ colour

type Lab = [f64; 3];

/// sRGB's 8-bit values made linear (both pictures come from one capture path, so their bytes compare as sRGB).
fn linear() -> &'static [f64; 256] {
    static TABLE: OnceLock<[f64; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|v| {
            let c = v as f64 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
    })
}

/// sRGB (D65) to CIELAB.
fn lab(r: u8, g: u8, b: u8) -> Lab {
    let t = linear();
    let (r, g, b) = (t[r as usize], t[g as usize], t[b as usize]);
    let f = |v: f64| {
        if v > 216.0 / 24389.0 {
            v.cbrt()
        } else {
            (24389.0 / 27.0 * v + 16.0) / 116.0
        }
    };
    let fx = f((0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047);
    let fy = f(0.2126729 * r + 0.7151522 * g + 0.072175 * b);
    let fz = f((0.0193339 * r + 0.119192 * g + 0.9503041 * b) / 1.08883);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// CIEDE2000 (Sharma, Wu and Dalal, 2005).
#[must_use]
pub fn delta_e2000(p: Lab, q: Lab) -> f64 {
    let ([l1, a1, b1], [l2, a2, b2]) = (p, q);
    let rad = std::f64::consts::PI / 180.0;
    let pow7 = |v: f64| v.powi(7);
    let c25 = pow7(25.0);
    let cm = (a1.hypot(b1) + a2.hypot(b2)) / 2.0;
    let g = 0.5 * (1.0 - (pow7(cm) / (pow7(cm) + c25)).sqrt());
    let (a1p, a2p) = (a1 * (1.0 + g), a2 * (1.0 + g));
    let (c1, c2) = (a1p.hypot(b1), a2p.hypot(b2));
    let hue = |b: f64, a: f64| {
        if a == 0.0 && b == 0.0 {
            0.0
        } else {
            (b.atan2(a) / rad + 360.0) % 360.0
        }
    };
    let (h1, h2) = (hue(b1, a1p), hue(b2, a2p));
    let chroma = c1 * c2 != 0.0;
    let mut dh = if chroma { h2 - h1 } else { 0.0 };
    if dh > 180.0 {
        dh -= 360.0;
    } else if dh < -180.0 {
        dh += 360.0;
    }
    let d_h = 2.0 * (c1 * c2).sqrt() * (dh * rad / 2.0).sin();
    let mut hm = h1 + h2;
    if chroma {
        hm = if (h1 - h2).abs() > 180.0 {
            if hm < 360.0 {
                (hm + 360.0) / 2.0
            } else {
                (hm - 360.0) / 2.0
            }
        } else {
            hm / 2.0
        };
    }
    let lm = (l1 + l2) / 2.0;
    let cmp = (c1 + c2) / 2.0;
    let t = 1.0 - 0.17 * ((hm - 30.0) * rad).cos()
        + 0.24 * (2.0 * hm * rad).cos()
        + 0.32 * ((3.0 * hm + 6.0) * rad).cos()
        - 0.2 * ((4.0 * hm - 63.0) * rad).cos();
    let sl = 1.0 + 0.015 * (lm - 50.0).powi(2) / (20.0 + (lm - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cmp;
    let sh = 1.0 + 0.015 * cmp * t;
    let rt = -2.0
        * (pow7(cmp) / (pow7(cmp) + c25)).sqrt()
        * ((60.0 * (-(((hm - 275.0) / 25.0).powi(2))).exp()) * rad).sin();
    let (l, c, h) = ((l2 - l1) / sl, (c2 - c1) / sc, d_h / sh);
    (l * l + c * c + h * h + rt * c * h).sqrt()
}

/// A pixel composited over a gray `background` (0 or 255), in Lab.
fn over(data: &[u8], at: usize, background: f64) -> Lab {
    let alpha = f64::from(data[at + 3]) / 255.0;
    let mix = |v: u8| (f64::from(v) * alpha + background * (1.0 - alpha)).round() as u8;
    lab(mix(data[at]), mix(data[at + 1]), mix(data[at + 2]))
}

/// One pixel's difference, over white and (when either is not opaque) over black.
fn pixel_delta(a: &[u8], b: &[u8], at: usize) -> f32 {
    let white = delta_e2000(over(a, at, 255.0), over(b, at, 255.0));
    let d = if a[at + 3] == 255 && b[at + 3] == 255 {
        white
    } else {
        white.max(delta_e2000(over(a, at, 0.0), over(b, at, 0.0)))
    };
    d as f32
}

fn luma(data: &[u8], at: usize) -> f64 {
    let alpha = f64::from(data[at + 3]) / 255.0;
    (0.299 * f64::from(data[at])
        + 0.587 * f64::from(data[at + 1])
        + 0.114 * f64::from(data[at + 2]))
        * alpha
        + 255.0 * (1.0 - alpha)
}

// ------------------------------------------------------------------------------------------------ anti-aliasing

fn index(p: Picture<'_>, x: u32, y: u32) -> usize {
    (y as usize * p.width as usize + x as usize) * 4
}

fn same(a: &[u8], i: usize, b: &[u8], j: usize) -> bool {
    a[i..i + 4] == b[j..j + 4]
}

/// The 3 × 3 neighbourhood of (`x`, `y`), clipped to the picture, without the pixel itself.
fn neighbours(p: Picture<'_>, x: u32, y: u32) -> impl Iterator<Item = (u32, u32)> {
    let (x0, x1) = (x.saturating_sub(1), (x + 1).min(p.width - 1));
    let (y0, y1) = (y.saturating_sub(1), (y + 1).min(p.height - 1));
    (y0..=y1)
        .flat_map(move |ny| (x0..=x1).map(move |nx| (nx, ny)))
        .filter(move |&(nx, ny)| nx != x || ny != y)
}

/// An edge pixel counts one free identical neighbour.
fn on_edge(p: Picture<'_>, x: u32, y: u32) -> bool {
    x == 0 || y == 0 || x == p.width - 1 || y == p.height - 1
}

/// More than two neighbours with exactly the pixel's colour: the pixel sits in a flat region.
fn flat(p: Picture<'_>, x: u32, y: u32) -> bool {
    let at = index(p, x, y);
    let mut count = usize::from(on_edge(p, x, y));
    for (nx, ny) in neighbours(p, x, y) {
        if same(p.rgba, at, p.rgba, index(p, nx, ny)) {
            count += 1;
            if count > 2 {
                return true;
            }
        }
    }
    false
}

/// In `image`, the pixel has at most two identical neighbours, lies strictly between its darkest and brightest
/// neighbour, and one of those extremes sits in a flat region of both pictures: an edge blend that rendering may
/// shift by a subpixel.
fn antialiased(image: Picture<'_>, other: Picture<'_>, x: u32, y: u32) -> bool {
    let at = index(image, x, y);
    let centre = luma(image.rgba, at);
    let mut identical = usize::from(on_edge(image, x, y));
    let (mut darkest, mut brightest) = (0.0f64, 0.0f64);
    let (mut dark, mut bright) = (None, None);
    for (nx, ny) in neighbours(image, x, y) {
        let n = index(image, nx, ny);
        if same(image.rgba, at, image.rgba, n) {
            identical += 1;
            if identical > 2 {
                return false;
            }
            continue;
        }
        let delta = luma(image.rgba, n) - centre;
        if delta < darkest {
            darkest = delta;
            dark = Some((nx, ny));
        } else if delta > brightest {
            brightest = delta;
            bright = Some((nx, ny));
        }
    }
    let (Some(dark), Some(bright)) = (dark, bright) else {
        return false;
    };
    (flat(image, dark.0, dark.1) && flat(other, dark.0, dark.1))
        || (flat(image, bright.0, bright.1) && flat(other, bright.0, bright.1))
}

#[cfg(test)]
#[path = "perceptual_tests.rs"]
mod tests;
