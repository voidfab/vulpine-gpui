//! The panel's tokens: the colors, the type and the spacing every element of the panel is drawn with.
//!
//! An app fills a [`Tokens`] from its own theme (the macOS window from its theme file), so the panel holds no theme of
//! its own; [`Tokens::slate`] is the default dark look, the same values as the conversation window's theme file, for a
//! host that brings none (the phone app).

use gpui::{Rgba, SharedString};

/// The panel's colors: the page and card grounds, the text inks and the states' marks.
#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    /// The panel's ground.
    pub page: Rgba,
    /// A card's ground (code blocks, asks, notices, cards).
    pub card: Rgba,
    /// Rules and outlines.
    pub border: Rgba,
    /// The panel's own text (the title).
    pub text: Rgba,
    /// The user's bubble.
    pub user_bubble: Rgba,
    /// The user's settled words.
    pub user_text: Rgba,
    /// Secondary words: a partial transcript, notes, the reply's state, the composer's hint.
    pub user_echo: Rgba,
    /// The reply's words.
    pub assistant_text: Rgba,
    /// The badge naming a reply's voice when it is not the model's.
    pub readout_badge: Rgba,
    /// The words on that badge.
    pub readout_text: Rgba,
    /// A finished tool call's chip, and its ground.
    pub action_ok: Rgba,
    pub action_ok_bg: Rgba,
    /// A failed tool call's chip, and its ground; also a notice's rule.
    pub action_error: Rgba,
    pub action_error_bg: Rgba,
    /// A running tool call's chip.
    pub job_running: Rgba,
    /// An interrupted reply's rule and an ask's mark.
    pub cut_marker: Rgba,
    /// The rule a divider draws between sessions.
    pub session_divider: Rgba,
    /// The listening light.
    pub listening: Rgba,
}

/// The panel's type: two families and three sizes.
#[derive(Clone, Debug, PartialEq)]
pub struct Fonts {
    /// The family of the words (a resolved family name, not a CSS keyword).
    pub sans: SharedString,
    /// The family of code, chips and notes.
    pub mono: SharedString,
    /// Headings, in points.
    pub size_heading: f32,
    /// Body text, in points.
    pub size_body: f32,
    /// Notes, chips and code, in points.
    pub size_small: f32,
}

/// The panel's spacing that a theme may change.
#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    /// The user bubble's corner radius, in points.
    pub bubble_radius: f32,
    /// The gap between turns, in points.
    pub turn_gap: f32,
}

/// Everything the panel is drawn with.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub colors: Colors,
    pub fonts: Fonts,
    pub space: Space,
}

impl Tokens {
    /// The default dark look: the slate palette of the conversation window's theme file.
    pub fn slate() -> Self {
        Tokens {
            colors: Colors {
                page: rgb(0x020617),
                card: rgb(0x0f172a),
                border: rgb(0x1e293b),
                text: rgb(0xf1f5f9),
                user_bubble: rgb(0x1e293b),
                user_text: rgb(0xf1f5f9),
                user_echo: rgb(0x94a3b8),
                assistant_text: rgb(0xe2e8f0),
                readout_badge: rgb(0x334155),
                readout_text: rgb(0xcbd5e1),
                action_ok: rgb(0x6ee7b7),
                action_ok_bg: rgb(0x022c22),
                action_error: rgb(0xfda4af),
                action_error_bg: rgb(0x4c0519),
                job_running: rgb(0x6fd3ff),
                cut_marker: rgb(0xfcd34d),
                session_divider: rgb(0x334155),
                listening: rgb(0xd3263a),
            },
            fonts: Fonts {
                sans: SharedString::new_static(".AppleSystemUIFont"),
                mono: SharedString::new_static("Menlo"),
                size_heading: 14.0,
                size_body: 13.0,
                size_small: 12.0,
            },
            space: Space {
                bubble_radius: 12.0,
                turn_gap: 12.0,
            },
        }
    }

    /// The same look with other font families (a phone ships its own fonts).
    #[must_use]
    pub fn with_fonts(
        mut self,
        sans: impl Into<SharedString>,
        mono: impl Into<SharedString>,
    ) -> Self {
        self.fonts.sans = sans.into();
        self.fonts.mono = mono.into();
        self
    }
}

impl Default for Tokens {
    fn default() -> Self {
        Tokens::slate()
    }
}

/// A `0xRRGGBB` constant as a color.
pub fn rgb(value: u32) -> Rgba {
    gpui::rgb(value)
}

/// A `#rrggbb` token as a color, or `None` when it is not one.
pub fn hex(value: &str) -> Option<Rgba> {
    let digits = value.strip_prefix('#').unwrap_or(value);
    if digits.len() != 6 {
        return None;
    }
    u32::from_str_radix(digits, 16).ok().map(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_reads_six_digits_only() {
        assert_eq!(hex("#1e293b"), Some(rgb(0x1e293b)));
        assert_eq!(hex("6FD3FF"), Some(rgb(0x6fd3ff)));
        assert_eq!(hex("#fff"), None);
        assert_eq!(hex("oklch(0.7 0.1 200)"), None);
    }

    #[test]
    fn slate_is_the_default() {
        assert_eq!(Tokens::default(), Tokens::slate());
        let phone = Tokens::slate().with_fonts("IBM Plex Sans", "Lilex");
        assert_eq!(phone.fonts.mono.as_ref(), "Lilex");
        assert_eq!(phone.colors, Tokens::slate().colors);
    }
}
