//! The panel kit's number formatting, ported from the web panels' TypeScript view-model so a native card reads the figures Vigil reads: compact above ten thousand, grouped below, two
//! significant digits under one, the true minus, the unit where it belongs (currency before, `%` and degrees
//! attached, any other unit after a space). A text value (a duration, a name) is drawn as given.

/// The true minus sign: a hyphen is shorter than the figures in a tabular face.
pub const MINUS: char = '\u{2212}';

const PREFIX_UNITS: [&str; 3] = ["$", "\u{20ac}", "\u{a3}"];

/// A unit drawn right after the number, with no space: `%` and the degree units.
fn attaches(unit: &str) -> bool {
    unit == "%" || unit.starts_with('\u{b0}') || unit == "\u{d7}"
}

fn trim_zeros(text: String) -> String {
    if !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn fixed(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

fn grouped(integer: u64) -> String {
    let digits = integer.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

const COMPACT: [(f64, &str); 3] = [(1e9, "B"), (1e6, "M"), (1e3, "k")];

/// The magnitude of a number as drawn (no sign).
fn magnitude(abs: f64) -> String {
    if abs == 0.0 {
        return "0".into();
    }
    if abs >= 10_000.0 {
        for (i, (size, suffix)) in COMPACT.iter().enumerate() {
            if abs < *size {
                continue;
            }
            let scaled: f64 = fixed(abs / size, 1).parse().unwrap_or(0.0);
            // 999,999 rounds to 1000.0k: that is 1M
            if scaled >= 1000.0 && i > 0 {
                let (bigger, word) = COMPACT[i - 1];
                return format!("{}{word}", trim_zeros(fixed(abs / bigger, 1)));
            }
            return format!("{}{suffix}", trim_zeros(fixed(scaled, 1)));
        }
    }
    if abs >= 1000.0 {
        return grouped(abs.round() as u64);
    }
    if abs >= 100.0 {
        return format!("{}", abs.round() as u64);
    }
    if abs >= 10.0 {
        return trim_zeros(fixed(abs, 1));
    }
    if abs >= 1.0 {
        return trim_zeros(fixed(abs, 2));
    }
    let decimals = (1.0 - abs.log10().floor()).clamp(0.0, 8.0) as usize;
    trim_zeros(fixed(abs, decimals))
}

/// A number as drawn: compact, grouped, the true minus.
pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "\u{2013}".into();
    }
    let text = magnitude(value.abs());
    if value < 0.0 && text != "0" {
        format!("{MINUS}{text}")
    } else {
        text
    }
}

/// A value split for drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueParts {
    /// A currency sign drawn before the figures.
    pub prefix: String,
    /// The figures (with the minus when negative).
    pub number: String,
    pub suffix: String,
    /// A space between the number and the suffix (`212 GB`), none for `%` and degrees (`61%`, `18°C`).
    pub spaced: bool,
    /// False for a text value (`6d 4h`), which is drawn as given.
    pub numeric: bool,
    pub text: String,
}

impl ValueParts {
    /// The figures as drawn: the sign before a currency sign (`−$9`).
    pub fn figures(&self) -> String {
        if self.prefix.is_empty() {
            return self.number.clone();
        }
        match self.number.strip_prefix(MINUS) {
            Some(rest) => format!("{MINUS}{}{rest}", self.prefix),
            None => format!("{}{}", self.prefix, self.number),
        }
    }
}

fn joined(prefix: &str, number: &str, suffix: &str, spaced: bool) -> String {
    let head = if prefix.is_empty() {
        number.to_string()
    } else {
        match number.strip_prefix(MINUS) {
            Some(rest) => format!("{MINUS}{prefix}{rest}"),
            None => format!("{prefix}{number}"),
        }
    };
    match (suffix.is_empty(), spaced) {
        (true, _) => head,
        (false, true) => format!("{head} {suffix}"),
        (false, false) => format!("{head}{suffix}"),
    }
}

/// A value's parts, its unit placed: `number` is the figures as drawn (`numeric`) or a text value as given.
fn parts(numeric: bool, number: String, unit: Option<&str>) -> ValueParts {
    let u = unit.unwrap_or("").trim();
    let prefix = if numeric && PREFIX_UNITS.contains(&u) {
        u.to_string()
    } else {
        String::new()
    };
    let suffix = if prefix.is_empty() {
        u.to_string()
    } else {
        String::new()
    };
    let spaced = !suffix.is_empty() && !attaches(&suffix);
    let text = joined(&prefix, &number, &suffix, spaced);
    ValueParts {
        prefix,
        number,
        suffix,
        spaced,
        numeric,
        text,
    }
}

/// A number's parts, its unit placed.
pub fn number_parts(value: f64, unit: Option<&str>) -> ValueParts {
    parts(true, format_number(value), unit)
}

/// A text value's parts (a duration, a name: drawn as given), its unit placed.
pub fn text_parts(text: &str, unit: Option<&str>) -> ValueParts {
    parts(false, text.to_string(), unit)
}

/// A value with its unit, as one string.
pub fn format_value(value: f64, unit: Option<&str>) -> String {
    number_parts(value, unit).text
}

/// A change with its sign always shown (`+3`, `−14 GB`, `±0`).
pub fn format_delta(delta: f64, unit: Option<&str>) -> String {
    if !delta.is_finite() {
        return "\u{2013}".into();
    }
    let parts = number_parts(delta.abs(), unit);
    let sign = if delta > 0.0 {
        "+".to_string()
    } else if delta < 0.0 {
        MINUS.to_string()
    } else {
        "\u{b1}".to_string()
    };
    let head = format!("{sign}{}{}", parts.prefix, parts.number);
    match (parts.suffix.is_empty(), parts.spaced) {
        (true, _) => head,
        (false, true) => format!("{head} {}", parts.suffix),
        (false, false) => format!("{head}{}", parts.suffix),
    }
}

/// A share of one as a whole percent (`0.42` → `42%`).
pub fn format_share(fraction: f64) -> String {
    if !fraction.is_finite() {
        return "\u{2013}".into();
    }
    format!("{}%", (fraction.max(0.0) * 100.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_vigil_reads_them() {
        assert_eq!(format_number(0.0), "0");
        assert_eq!(format_number(7.0), "7");
        assert_eq!(format_number(2.5), "2.5");
        assert_eq!(format_number(18.04), "18");
        assert_eq!(format_number(212.0), "212");
        assert_eq!(format_number(8000.0), "8,000");
        assert_eq!(format_number(53_700.0), "53.7k");
        assert_eq!(format_number(12_100.0), "12.1k");
        assert_eq!(format_number(999_999.0), "1M");
        assert_eq!(format_number(0.042), "0.042");
        assert_eq!(format_number(-14.0), "\u{2212}14");
        assert_eq!(format_number(f64::NAN), "\u{2013}");
    }

    #[test]
    fn units_go_where_they_belong() {
        assert_eq!(format_value(61.0, Some("%")), "61%");
        assert_eq!(format_value(18.0, Some("\u{b0}C")), "18\u{b0}C");
        assert_eq!(format_value(212.0, Some("GB")), "212 GB");
        assert_eq!(format_value(9.0, Some("$")), "$9");
        assert_eq!(format_value(-9.0, Some("$")), "\u{2212}$9");
        let text = text_parts("6d 4h", None);
        assert!(!text.numeric);
        assert_eq!(text.text, "6d 4h");
        assert_eq!(number_parts(-9.0, Some("$")).figures(), "\u{2212}$9");
    }

    #[test]
    fn deltas_and_shares_carry_their_sign() {
        assert_eq!(format_delta(3.0, Some("\u{b0}C")), "+3\u{b0}C");
        assert_eq!(format_delta(-14.0, Some("GB")), "\u{2212}14 GB");
        assert_eq!(format_delta(0.0, None), "\u{b1}0");
        assert_eq!(format_delta(4200.0, Some("steps")), "+4,200 steps");
        assert_eq!(format_share(0.42), "42%");
        assert_eq!(format_share(-1.0), "0%");
    }
}
