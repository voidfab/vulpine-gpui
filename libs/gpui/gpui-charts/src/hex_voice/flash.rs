//! WCAG 2.3.1 flash counting (Three Flashes or Below Threshold), for a test or a probe over any luminance series.
//!
//! A flash is a pair of opposing changes in relative luminance of [`STEP`] (10 %) or more where the darker state is
//! under [`DARK`] (0.80). [`max_per_second`] finds the changes in a series sampled at a fixed rate (each change measured
//! from the last extreme, so a slow drift and a fast swing count alike) and returns the most flashes any one-second
//! window holds, a change pair rounded up (so 7 changes in a second count as 4 flashes, the cautious reading).

use gpui::Rgba;

/// The smallest change in relative luminance that counts.
pub const STEP: f32 = 0.1;
/// A change counts only when its darker end is under this.
pub const DARK: f32 = 0.8;

/// Relative luminance (WCAG's, from sRGB) of `color` composited over `ground`.
#[must_use]
pub fn luminance(color: Rgba, ground: Rgba) -> f32 {
    let a = color.a.clamp(0.0, 1.0);
    let lin = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let over = |c: f32, g: f32| lin(c) * a + lin(g) * (1.0 - a);
    0.2126 * over(color.r, ground.r)
        + 0.7152 * over(color.g, ground.g)
        + 0.0722 * over(color.b, ground.b)
}

/// The sample indices at which a change of [`STEP`] or more completes (alternating rises and falls).
#[must_use]
pub fn changes(series: &[f32]) -> Vec<usize> {
    let Some(&first) = series.first() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // Before the first change both directions are open: the lowest and highest seen so far.
    let (mut lo, mut hi) = (first, first);
    let mut rising: Option<bool> = None;
    let mut extreme = first;
    for (i, &v) in series.iter().enumerate() {
        match rising {
            None => {
                lo = lo.min(v);
                hi = hi.max(v);
                if v - lo >= STEP && lo < DARK {
                    rising = Some(true);
                    extreme = v;
                    out.push(i);
                } else if hi - v >= STEP && v < DARK {
                    rising = Some(false);
                    extreme = v;
                    out.push(i);
                }
            }
            Some(true) => {
                if v > extreme {
                    extreme = v;
                } else if extreme - v >= STEP && v < DARK {
                    rising = Some(false);
                    extreme = v;
                    out.push(i);
                }
            }
            Some(false) => {
                if v < extreme {
                    extreme = v;
                } else if v - extreme >= STEP && extreme < DARK {
                    rising = Some(true);
                    extreme = v;
                    out.push(i);
                }
            }
        }
    }
    out
}

/// The most flashes in any one-second window of `series` sampled at `fps`.
#[must_use]
pub fn max_per_second(series: &[f32], fps: f32) -> usize {
    let at = changes(series);
    let window = fps.max(1.0).round() as usize;
    let mut most = 0;
    let mut from = 0;
    for (to, &i) in at.iter().enumerate() {
        while i - at[from] >= window {
            from += 1;
        }
        most = most.max(to + 1 - from);
    }
    most.div_ceil(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(hz: f32, fps: f32, seconds: f32, lo: f32, hi: f32) -> Vec<f32> {
        let n = (fps * seconds) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / fps;
                if (t * hz * 2.0).floor() as i64 % 2 == 0 {
                    lo
                } else {
                    hi
                }
            })
            .collect()
    }

    #[test]
    fn a_square_wave_flashes_at_its_frequency() {
        assert_eq!(max_per_second(&square(5.0, 60.0, 3.0, 0.0, 0.5), 60.0), 5);
        assert_eq!(max_per_second(&square(2.0, 60.0, 3.0, 0.0, 0.5), 60.0), 2);
        // Under the step, nothing counts.
        assert_eq!(max_per_second(&square(10.0, 60.0, 3.0, 0.0, 0.08), 60.0), 0);
        // Both ends brighter than the dark line: no flash.
        assert_eq!(
            max_per_second(&square(10.0, 60.0, 3.0, 0.82, 0.99), 60.0),
            0
        );
        assert_eq!(max_per_second(&[], 60.0), 0);
    }

    #[test]
    fn a_slow_ramp_is_one_change_and_luminance_runs_black_to_white() {
        let ramp: Vec<f32> = (0..120).map(|i| i as f32 / 119.0).collect();
        assert_eq!(changes(&ramp).len(), 1);
        let black = Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let white = Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        assert_eq!(luminance(black, white), 0.0);
        assert!((luminance(white, black) - 1.0).abs() < 1e-5);
        assert!((luminance(Rgba { a: 0.0, ..white }, black)).abs() < 1e-6);
    }
}
