//! A value word counted from an old number to a new one while its chart moves, so a refreshed chart's figures run with
//! its plot instead of snapping before it.
//!
//! Moved here from the conversation window, so any card's words count with its picture. Library-shaped: std only, no
//! vulpine or GPUI types. [`value_tween`] takes the two values, how far the move has run (`t`, already eased by the
//! caller) and the formatter the word is written with (its precision of display and its unit stay the formatter's:
//! `72.5°F`, `61%`, `12.1k`), and answers the word to draw at `t` and its opacity.
//!
//! - **Counted at the target's own precision.** The value in between is rounded to the decimals the new value is
//!   written with ([`decimals`]): two integers count through integers, `68` to `72.5` counts in tenths. A formatter
//!   coarser than both ends (one word for both) holds that word. A zero is never a negative zero once formatted (a sign
//!   change reads `−1`, `0`, `1`; `−0.0k` reads `0.0k`). Values too far apart to mix take the nearer end.
//! - **Exact at both ends.** `t` 0 is the old value's own word and `t` 1 the new one's.
//! - **Not a number.** A value that is not finite (written `–` by most formatters) is text: it changes at the end.
//! - **Appears or goes.** A word with no old value fades in (opacity `t`); one with no new value fades out (`1 − t`,
//!   opacity 0 at the end: the caller drops it).

/// A value word at one moment of its move: the text and its opacity (1 opaque, 0 not drawn).
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub alpha: f32,
}

/// The most decimals a value's own precision is read to.
pub const MAX_DECIMALS: u32 = 6;

/// The fewest decimals (up to [`MAX_DECIMALS`]) that write `v`: `7` → 0, `72.5` → 1, `0.65` → 2.
pub fn decimals(v: f64) -> u32 {
    if !v.is_finite() {
        return 0;
    }
    (0..MAX_DECIMALS)
        .find(|&d| {
            let scaled = v * 10f64.powi(d as i32);
            (scaled - scaled.round()).abs() <= 1e-9 * scaled.abs().max(1.0)
        })
        .unwrap_or(MAX_DECIMALS)
}

/// `v` rounded to `d` decimals (up to [`MAX_DECIMALS`]), a rounded zero positive; `v` itself where scaling it would overflow.
pub fn round_to(v: f64, d: u32) -> f64 {
    let scale = 10f64.powi(d.min(MAX_DECIMALS) as i32);
    let scaled = v * scale;
    if !scaled.is_finite() {
        return v;
    }
    let rounded = scaled.round() / scale;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// The value `t` (0..=1) of the way from `a` to `b`, rounded to the decimals the target `b` is written with; the
/// nearer end where the two are too far apart to mix (`-f64::MAX` to `f64::MAX`).
pub fn value_between(a: f64, b: f64, t: f32) -> f64 {
    between(a, b, t, decimals(b))
}

fn between(a: f64, b: f64, t: f32, precision: u32) -> f64 {
    let t = f64::from(t);
    let between = a * (1.0 - t) + b * t;
    if !between.is_finite() {
        return if t < 0.5 { a } else { b };
    }
    round_to(between, precision)
}

/// A formatted word without a negative zero's sign: `-0`, `−0.0k` and `−$0` read `0`, `0.0k` and `$0`.
pub fn unsigned_zero(text: String) -> String {
    let rest = text
        .strip_prefix('-')
        .or_else(|| text.strip_prefix('\u{2212}'));
    match rest {
        Some(rest) if rest.contains('0') && !rest.chars().any(|c| ('1'..='9').contains(&c)) => {
            rest.to_string()
        }
        _ => text,
    }
}

/// A value word's display policy. Ordinary formatting functions and closures work unchanged.
/// Override [`Self::precision`] for a fixed-resolution readout, e.g. tenths even at a whole degree.
pub trait ValueFormatter {
    /// Write the number with its unit. Non-finite values are passed through for the formatter's placeholder.
    fn format(&self, value: f64) -> String;

    /// Decimal places in the input units, capped at [`MAX_DECIMALS`].
    fn precision(&self, target: f64) -> u32 {
        decimals(target)
    }
}

impl<F: Fn(f64) -> String> ValueFormatter for F {
    fn format(&self, value: f64) -> String {
        self(value)
    }
}

/// The word for a value moving from `old` to `new` (`None`: the value is not there), `t` (0..=1, eased) of the way,
/// written by `format`.
pub fn value_tween(
    old: Option<f64>,
    new: Option<f64>,
    t: f32,
    format: impl ValueFormatter,
) -> Word {
    let t = if t.is_nan() { 1.0 } else { t.clamp(0.0, 1.0) };
    let write = |v| format.format(v);
    let word = |text: String, alpha: f32| Word {
        text: unsigned_zero(text),
        alpha,
    };
    match (old, new) {
        (Some(_), Some(b)) if t >= 1.0 => word(write(b), 1.0),
        (Some(a), Some(b)) if t <= 0.0 || a == b || !a.is_finite() || !b.is_finite() => {
            word(write(a), 1.0)
        }
        (Some(a), Some(b)) => {
            // A coarse display that reads the same at both ends holds that word throughout.
            let to = write(b);
            if write(a) == to {
                return word(to, 1.0);
            }
            let value = between(a, b, t, format.precision(b));
            word(write(value), 1.0)
        }
        (None, Some(b)) => word(write(b), t),
        (Some(a), None) => word(write(a), 1.0 - t),
        (None, None) => word(String::new(), 0.0),
    }
}

#[cfg(test)]
#[path = "tween_tests.rs"]
mod tests;
