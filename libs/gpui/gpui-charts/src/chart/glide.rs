//! Values that glide to new data instead of jumping, after Ely GPUI Components' chart glide
//! (MIT, `LICENSE-ely` beside this crate's manifest; ely-charts/src/glide.rs): a change glides from wherever the last
//! glide stood, so data that changes again mid-flight retargets from the current value and never jumps back to the
//! first start; a new shape (another number of series or values) snaps. The share eases out (cubic).
//!
//! Time is the page's [`StepClock`]: [`Approach::follow`] reads it where it is drawn and answers a [`Underway`]:
//! the values to draw now and whether they still move; a stall between two draws moves a glide one capped step. The
//! owner asks the next frame only while they do ([`super::settle::ask`]), so a chart at rest draws 0 frames; under
//! Reduce Motion a change lands at once. The work while moving is one O(n) mix per frame.
//!
//! [`treemap_items`] glides a [`Treemap`](super::treemap::Treemap)'s tile sizes: the items' values follow, and the
//! squarified layout of the glided values moves every tile a little each frame.

use std::time::Duration;

use super::settle::{progress, Ease, StepClock, Underway};
use super::treemap::Item;

/// How long a glide runs: a data change reads as motion, not lag.
pub const GLIDE: Duration = Duration::from_millis(450);

/// Values gliding from where they were to where the owner last put them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Approach {
    from: Vec<Vec<f64>>,
    to: Vec<Vec<f64>>,
    since: Option<Duration>,
}

impl Approach {
    pub fn new() -> Approach {
        Approach::default()
    }

    /// The values to draw at the `clock`'s moment, and whether they still move. A change from the last `values`
    /// glides over `length` from wherever the glide stands now (mid-flight included); the first values and a new
    /// shape hold still at once; under `reduce` (Reduce Motion) every change lands at once.
    pub fn follow(
        &mut self,
        values: &[Vec<f64>],
        length: Duration,
        clock: &StepClock,
        reduce: bool,
    ) -> Underway<Vec<Vec<f64>>> {
        let now = clock.now();
        if !same_values(&self.to, values) {
            let here = if same_shape(&self.from, &self.to) {
                let t = progress(self.since, now, length, reduce);
                mix(&self.from, &self.to, Ease::OutCubic.at(t))
            } else {
                self.to.clone()
            };
            let glides = !reduce && !self.to.is_empty() && same_shape(&here, values);
            self.from = if glides { here } else { values.to_vec() };
            self.to = values.to_vec();
            self.since = glides.then_some(now);
        }
        let t = progress(self.since, now, length, reduce);
        if t < 1.0 {
            Underway {
                now: mix(&self.from, &self.to, Ease::OutCubic.at(t)),
                moving: true,
            }
        } else {
            self.since = None;
            Underway::rest(self.to.clone())
        }
    }

    /// Whether a glide is under way (as of the last [`Approach::follow`]).
    pub fn moving(&self) -> bool {
        self.since.is_some()
    }
}

/// Values `share` of the way from `from` to `to` (same shape).
pub fn mix(from: &[Vec<f64>], to: &[Vec<f64>], share: f32) -> Vec<Vec<f64>> {
    let share = f64::from(share);
    to.iter()
        .zip(from)
        .map(|(to, from)| {
            to.iter()
                .zip(from)
                .map(|(b, a)| a + (b - a) * share)
                .collect()
        })
        .collect()
}

fn same_shape(a: &[Vec<f64>], b: &[Vec<f64>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.len() == b.len())
}

/// Whether `a` and `b` hold the same values; two that are no number are the same (`!=` would call them a change every
/// frame, and the glide would never end).
fn same_values(a: &[Vec<f64>], b: &[Vec<f64>]) -> bool {
    let same = |(a, b): (&f64, &f64)| a == b || (a.is_nan() && b.is_nan());
    same_shape(a, b) && a.iter().zip(b).all(|(a, b)| a.iter().zip(b).all(same))
}

/// A treemap's items with their values glided: the tile sizes follow a data change instead of jumping. The keys
/// (and so the shape) staying the same, the values glide; a tile arriving or leaving is a new shape and snaps (the
/// treemap's own keyed reflow carries that one).
pub fn treemap_items(
    glide: &mut Approach,
    items: &[Item],
    length: Duration,
    clock: &StepClock,
    reduce: bool,
) -> Underway<Vec<Item>> {
    let values = vec![items.iter().map(|i| f64::from(i.value)).collect::<Vec<_>>()];
    let Underway {
        now: glided,
        moving,
    } = glide.follow(&values, length, clock, reduce);
    let row = glided.into_iter().next().unwrap_or_default();
    let out = items
        .iter()
        .zip(row.iter().copied().chain(std::iter::repeat(f64::NAN)))
        .map(|(item, v)| {
            let mut item = item.clone();
            if v.is_finite() {
                item.value = v as f32;
            }
            item
        })
        .collect();
    Underway { now: out, moving }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use vulpine_gpui_components::theme::rgb;

    const LONG: Duration = Duration::from_secs(60);

    /// A clock pinned at `ms` of chart time.
    fn at(ms: u64) -> StepClock {
        let mut clock = StepClock::new();
        clock.pin(Duration::from_millis(ms));
        clock
    }

    // Ely's own test (ely-charts/src/glide.rs), the clock passed in.
    #[test]
    fn a_glide_starts_still_then_moves_toward_a_change() {
        let (from, to) = (vec![vec![0.0, 10.0]], vec![vec![10.0, 20.0]]);
        assert_eq!(mix(&from, &to, 0.5), [vec![5.0, 15.0]]);
        let mut glide = Approach::default();
        assert_eq!(
            glide.follow(&from, LONG, &at(0), false),
            Underway::rest(from.clone()),
            "the first values hold still"
        );
        let step = glide.follow(&to, LONG, &at(16), false);
        assert!(
            step.moving && step.now[0][0] < 1.0,
            "a change starts from the old values, got {step:?}"
        );
        assert_eq!(
            glide.follow(&[vec![1.0]], LONG, &at(32), false),
            Underway::rest(vec![vec![1.0]]),
            "a new shape snaps"
        );
    }

    #[test]
    fn a_retarget_mid_flight_starts_from_the_current_value_not_the_first_start() {
        let len = Duration::from_millis(400);
        let mut glide = Approach::new();
        glide.follow(&[vec![0.0]], len, &at(0), false);
        // To 100; halfway through (200 ms of 400) the eased share is 1 - 0.5^3 = 0.875.
        glide.follow(&[vec![100.0]], len, &at(0), false);
        let here = glide.follow(&[vec![100.0]], len, &at(200), false).now[0][0];
        assert!((here - 87.5).abs() < 1e-3, "{here}");
        // Retarget to 0 at that moment: the glide starts at 87.5, not at 0 (the first start) or 100 (the old target).
        let step = glide.follow(&[vec![0.0]], len, &at(200), false);
        assert!(step.moving);
        assert!((step.now[0][0] - here).abs() < 1e-3, "{step:?}");
        // A frame on, it has come down from 87.5 a little, and nowhere near the old target.
        let next = glide.follow(&[vec![0.0]], len, &at(216), false).now[0][0];
        assert!(next < here && next > 50.0, "{next}");
        // Then it rests on the new target and asks no more frames.
        let end = glide.follow(&[vec![0.0]], len, &at(600), false);
        assert_eq!(end, Underway::rest(vec![vec![0.0]]));
        assert!(!glide.moving());
    }

    /// A 300 ms stall between two draws (a hidden window, a slow frame) moves a glide one capped step
    /// ([`super::super::settle::STEP_CAP_MS`]), as the live charts' step does, not 300 ms on toward its end.
    #[test]
    fn a_300_ms_stall_moves_a_glide_one_capped_step_not_to_its_end() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut clock = StepClock::new();
        let mut glide = Approach::new();
        clock.tick(ms(0));
        glide.follow(&[vec![0.0]], GLIDE, &clock, false);
        assert!(glide.follow(&[vec![100.0]], GLIDE, &clock, false).moving);
        clock.tick(ms(16));
        glide.follow(&[vec![100.0]], GLIDE, &clock, false);
        clock.tick(ms(316));
        let after = glide.follow(&[vec![100.0]], GLIDE, &clock, false);
        // 16 ms, then the stall cut to 50 ms: the glide stands where 66 ms of it puts it.
        let capped = 100.0 * f64::from(Ease::OutCubic.at(66.0 / 450.0));
        assert!(after.moving, "{after:?}");
        assert!(
            (after.now[0][0] - capped).abs() < 0.5,
            "after the stall {} (one capped step puts it at {capped:.1})",
            after.now[0][0]
        );
    }

    #[test]
    fn reduce_motion_lands_a_change_at_once() {
        let mut glide = Approach::new();
        glide.follow(&[vec![1.0, 2.0]], LONG, &at(0), true);
        let step = glide.follow(&[vec![5.0, 6.0]], LONG, &at(0), true);
        assert_eq!(step, Underway::rest(vec![vec![5.0, 6.0]]));
    }

    #[test]
    fn treemap_tiles_glide_their_sizes_and_rest() {
        let fox = rgb(0xff7a3d);
        let a = vec![
            Item::new("a", "A", 10.0, fox),
            Item::new("b", "B", 30.0, fox),
        ];
        let b = vec![
            Item::new("a", "A", 30.0, fox),
            Item::new("b", "B", 10.0, fox),
        ];
        let len = Duration::from_millis(400);
        let mut glide = Approach::new();
        assert!(!treemap_items(&mut glide, &a, len, &at(0), false).moving);
        let mid = treemap_items(&mut glide, &b, len, &at(1), false);
        assert!(mid.moving);
        let half = treemap_items(&mut glide, &b, len, &at(200), false);
        assert!(
            half.now[0].value > 10.0 && half.now[0].value < 30.0,
            "{half:?}"
        );
        assert_eq!(half.now[0].key, "a", "the keys stay");
        let end = treemap_items(&mut glide, &b, len, &at(1_000), false);
        assert!(!end.moving);
        assert_eq!(end.now, b);
    }

    /// A value that is no number is the same value next frame: it does not start the glide again for ever.
    #[test]
    fn a_value_that_is_no_number_still_comes_to_rest() {
        let len = Duration::from_millis(400);
        let mut glide = Approach::new();
        glide.follow(&[vec![1.0, 2.0]], len, &at(0), false);
        let odd = [vec![f64::NAN, 3.0]];
        assert!(glide.follow(&odd, len, &at(0), false).moving);
        glide.follow(&odd, len, &at(200), false);
        let end = glide.follow(&odd, len, &at(400), false);
        assert!(!end.moving, "{end:?}");
        assert_eq!(end.now[0][1], 3.0);

        let item = Item::new("a", "A", f32::NAN, rgb(0xff7a3d));
        let mut glide = Approach::new();
        for ms in [0, 16, 32] {
            let step = treemap_items(&mut glide, std::slice::from_ref(&item), len, &at(ms), false);
            assert!(!step.moving, "a still treemap asks at {ms} ms");
        }
    }
}
