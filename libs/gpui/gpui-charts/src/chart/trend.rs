//! A trend badge that does not need color: a cue glyph, the signed change and a state word ("▲ +12 ms up"), with a
//! dead band so jitter reads flat, and the same words for the accessible label. The technique follows
//! gpui-task-manager's trend badge (GNU AGPL v3: technique only, written fresh here; no code or text taken): compare
//! the oldest and newest reading of a window, call anything inside the dead band flat, and say the direction in a
//! glyph and a word as well as in color.
//!
//! Library-shaped: two numbers and a unit in, words out; no vulpine type. A static badge: 0 frames.

/// A dead band for shares in percentage points (gpui-task-manager's 0.05 pt).
pub const PERCENT_EPSILON: f64 = 0.05;

/// Which way a reading moved over a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trend {
    /// Rose by this much (more than the dead band).
    Up(f64),
    /// Fell by this much (a positive amount).
    Down(f64),
    /// Moved less than the dead band.
    Flat,
    /// One end is missing or not a number.
    Unknown,
}

/// The trend from `oldest` to `latest`: up or down only past `eps` (a dead band in the readings' unit), flat inside
/// it, unknown when either end is missing or not a number.
pub fn trend(oldest: Option<f64>, latest: Option<f64>, eps: f64) -> Trend {
    match (oldest, latest) {
        (Some(a), Some(b)) if a.is_finite() && b.is_finite() => {
            let d = b - a;
            if d > eps.abs() {
                Trend::Up(d)
            } else if d < -eps.abs() {
                Trend::Down(-d)
            } else {
                Trend::Flat
            }
        }
        _ => Trend::Unknown,
    }
}

impl Trend {
    /// The cue glyph: a triangle up or down, a bar for flat, a question mark for unknown.
    pub fn cue(self) -> &'static str {
        match self {
            Trend::Up(_) => "\u{25b2}",
            Trend::Down(_) => "\u{25bc}",
            Trend::Flat => "\u{25ac}",
            Trend::Unknown => "?",
        }
    }

    /// The state word.
    pub fn word(self) -> &'static str {
        match self {
            Trend::Up(_) => "up",
            Trend::Down(_) => "down",
            Trend::Flat => "flat",
            Trend::Unknown => "unknown",
        }
    }

    /// The badge: cue, signed amount with `unit`, state word ("▲ +1.2 pt up", "▬ flat", "? unknown"). `decimals`
    /// digits after the point.
    pub fn badge_text(self, unit: &str, decimals: usize) -> String {
        match self {
            Trend::Up(d) => format!("{} +{d:.decimals$} {unit} {}", self.cue(), self.word()),
            Trend::Down(d) => format!(
                "{} \u{2212}{d:.decimals$} {unit} {}",
                self.cue(),
                self.word()
            ),
            Trend::Flat | Trend::Unknown => format!("{} {}", self.cue(), self.word()),
        }
    }

    /// The accessible label, no glyph: "up 1.2 pt", "flat", "trend unknown".
    pub fn a11y_label(self, unit: &str, decimals: usize) -> String {
        match self {
            Trend::Up(d) => format!("up {d:.decimals$} {unit}"),
            Trend::Down(d) => format!("down {d:.decimals$} {unit}"),
            Trend::Flat => "flat".into(),
            Trend::Unknown => "trend unknown".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_up_down_and_unknown() {
        let eps = PERCENT_EPSILON;
        let table: [(Option<f64>, Option<f64>, Trend); 7] = [
            (Some(40.0), Some(40.03), Trend::Flat),
            (Some(40.0), Some(39.96), Trend::Flat),
            (Some(40.0), Some(40.05), Trend::Flat),
            (Some(40.0), Some(41.2), Trend::Up(1.2)),
            (Some(40.0), Some(38.5), Trend::Down(1.5)),
            (None, Some(40.0), Trend::Unknown),
            (Some(f64::NAN), Some(40.0), Trend::Unknown),
        ];
        for (a, b, want) in table {
            let got = trend(a, b, eps);
            match (got, want) {
                (Trend::Up(x), Trend::Up(y)) | (Trend::Down(x), Trend::Down(y)) => {
                    assert!((x - y).abs() < 1e-9, "{a:?} -> {b:?}: {got:?}")
                }
                _ => assert_eq!(got, want, "{a:?} -> {b:?}"),
            }
        }
    }

    #[test]
    fn the_badge_reads_without_color() {
        assert_eq!(
            trend(Some(40.0), Some(41.2), PERCENT_EPSILON).badge_text("pt", 1),
            "\u{25b2} +1.2 pt up"
        );
        assert_eq!(
            trend(Some(1290.0), Some(1240.0), 5.0).badge_text("ms", 0),
            "\u{25bc} \u{2212}50 ms down"
        );
        assert_eq!(
            trend(Some(1.0), Some(1.0), 0.0).badge_text("ms", 0),
            "\u{25ac} flat"
        );
        assert_eq!(trend(None, None, 0.0).badge_text("ms", 0), "? unknown");
        assert_eq!(
            trend(Some(40.0), Some(41.2), PERCENT_EPSILON).a11y_label("pt", 1),
            "up 1.2 pt"
        );
        assert_eq!(
            trend(None, Some(1.0), 0.0).a11y_label("pt", 1),
            "trend unknown"
        );
    }
}
