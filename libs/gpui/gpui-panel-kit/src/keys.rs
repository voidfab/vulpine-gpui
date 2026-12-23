//! Keyboard movement through a panel's lists and tabs, pure: which row or tab an arrow, Home or End lands on, the
//! caller keeping the selection and the focus. And a bounded number for a meter or a slider that refuses a range or a
//! value that is not a number. After gpui-jig (MIT, Copyright (c) 2026 KahWee Teng; `LICENSE-gpui-jig`): `navigate`
//! and `Range` (here [`Clamped`]) from src/state.rs:30-70, `destination` from src/tabs.rs:40-56, with their tests.
//!
//! Std only: no GPUI type, no window. Keys are GPUI's key names ("up", "down", "left", "right", "home", "end").
//!
//! A row's or a tab's element id should name its document, not its position, so the ids stay put when the rows are
//! reordered; these functions answer positions, and the caller maps a position back to its document.

/// The row a key moves to in a list, menu or tab strip whose rows are `enabled` (a disabled row is skipped), from
/// `current`. Down and right go forward, up and left back, both wrapping; Home and End go to the first and last
/// enabled row. Any other key keeps `current` when it is an enabled row. `None` when no row is enabled.
pub fn navigate(key: &str, current: Option<usize>, enabled: &[bool]) -> Option<usize> {
    let n = enabled.len();
    let forward = match key {
        "home" => return enabled.iter().position(|&e| e),
        "end" => return enabled.iter().rposition(|&e| e),
        "down" | "right" => true,
        "up" | "left" => false,
        _ => return current.filter(|&i| enabled.get(i) == Some(&true)),
    };
    if n == 0 {
        return None;
    }
    // From nothing (or past the end), forward starts before the first row and back after the last.
    let start = current
        .filter(|&i| i < n)
        .unwrap_or(if forward { n - 1 } else { 0 });
    if forward {
        let split = start + 1;
        enabled[split..]
            .iter()
            .position(|&e| e)
            .map(|i| split + i)
            .or_else(|| enabled[..split].iter().position(|&e| e))
    } else {
        enabled[..start]
            .iter()
            .rposition(|&e| e)
            .or_else(|| enabled[start..].iter().rposition(|&e| e).map(|i| start + i))
    }
}

/// The tab a key moves to in a horizontal strip of `count` tabs, from `current`: left and right wrap, Home and End go
/// to the first and last. `None` for any other key, or a `current` past the strip (an empty strip included).
pub fn destination(key: &str, current: usize, count: usize) -> Option<usize> {
    if current >= count {
        return None;
    }
    match key {
        "left" => Some(current.checked_sub(1).unwrap_or(count - 1)),
        "right" => Some(if current + 1 == count { 0 } else { current + 1 }),
        "home" => Some(0),
        "end" => Some(count - 1),
        _ => None,
    }
}

/// A number held inside its bounds: a meter's, a progress bar's or a slider's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clamped {
    min: f64,
    max: f64,
    value: f64,
}

impl Clamped {
    /// `value` in `min..=max`, clamped; `None` when a bound or the value is not a number, or `min > max`.
    pub fn new(min: f64, max: f64, value: f64) -> Option<Clamped> {
        if !min.is_finite() || !max.is_finite() || !value.is_finite() || min > max {
            return None;
        }
        Some(Clamped {
            min,
            max,
            value: value.clamp(min, max),
        })
    }

    pub fn min(&self) -> f64 {
        self.min
    }

    pub fn max(&self) -> f64 {
        self.max
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    /// Set to `value`, clamped; a value that is not a number changes nothing.
    pub fn set(&mut self, value: f64) {
        if value.is_finite() {
            self.value = value.clamp(self.min, self.max);
        }
    }

    /// Moved by `delta`, clamped; a delta that is not a number changes nothing.
    pub fn step(&mut self, delta: f64) {
        if delta.is_finite() {
            // An overflow to infinity still clamps to the bound.
            self.value = (self.value + delta).clamp(self.min, self.max);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_wraps_and_skips_disabled_rows() {
        let rows = [true, false, true];
        assert_eq!(navigate("down", Some(0), &rows), Some(2));
        assert_eq!(navigate("right", Some(2), &rows), Some(0));
        assert_eq!(navigate("up", None, &rows), Some(2));
        assert_eq!(navigate("up", Some(0), &rows), Some(2));
        assert_eq!(navigate("left", Some(2), &rows), Some(0));
        assert_eq!(navigate("home", Some(2), &[false, false]), None);
        assert_eq!(navigate("left", None, &[]), None);
    }

    #[test]
    fn home_and_end_land_on_the_first_and_last_enabled_rows() {
        let rows = [false, true, true, false];
        assert_eq!(navigate("home", Some(2), &rows), Some(1));
        assert_eq!(navigate("end", Some(1), &rows), Some(2));
    }

    #[test]
    fn another_key_keeps_an_enabled_row_and_drops_a_disabled_one() {
        let rows = [true, false, true];
        assert_eq!(navigate("a", Some(2), &rows), Some(2));
        assert_eq!(navigate("a", Some(1), &rows), None);
        assert_eq!(navigate("a", Some(9), &rows), None);
        assert_eq!(navigate("a", None, &rows), None);
    }

    #[test]
    fn down_from_nothing_starts_at_the_first_enabled_row() {
        assert_eq!(navigate("down", None, &[false, true, true]), Some(1));
        // A current past the end counts as nothing.
        assert_eq!(navigate("down", Some(7), &[true, true]), Some(0));
    }

    #[test]
    fn tab_destinations_wrap_and_reach_the_ends() {
        assert_eq!(destination("left", 0, 3), Some(2));
        assert_eq!(destination("right", 2, 3), Some(0));
        assert_eq!(destination("right", 0, 3), Some(1));
        assert_eq!(destination("home", 2, 3), Some(0));
        assert_eq!(destination("end", 0, 3), Some(2));
        assert_eq!(destination("up", 1, 3), None);
        assert_eq!(destination("right", 3, 3), None);
        assert_eq!(destination("left", 0, 0), None);
    }

    #[test]
    fn a_range_refuses_bad_bounds_and_clamps_its_changes() {
        assert!(Clamped::new(2.0, 1.0, 0.0).is_none());
        assert!(Clamped::new(f64::NAN, 1.0, 0.0).is_none());
        assert!(Clamped::new(0.0, 1.0, f64::INFINITY).is_none());
        let mut r = Clamped::new(0.0, 10.0, 4.0).expect("a range");
        assert_eq!(r.value(), 4.0);
        r.step(20.0);
        r.set(f64::NAN);
        assert_eq!(r.value(), 10.0);
        r.step(f64::NAN);
        r.set(-3.0);
        assert_eq!((r.min(), r.max(), r.value()), (0.0, 10.0, 0.0));
        assert_eq!(Clamped::new(0.0, 1.0, 5.0).map(|r| r.value()), Some(1.0));
    }

    #[test]
    fn finite_steps_that_overflow_clamp_to_the_bound() {
        let mut range = Clamped::new(-f64::MAX, f64::MAX, f64::MAX / 2.0).expect("a range");
        range.step(f64::MAX);
        assert_eq!(range.value(), f64::MAX);
        range.set(-f64::MAX / 2.0);
        range.step(-f64::MAX);
        assert_eq!(range.value(), -f64::MAX);
    }
}
