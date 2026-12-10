//! The panel's [`Tokens`] read from a theme file (feature `serde`), so a user's theme reaches every host that draws the
//! panel, the phone included.
//!
//! The file is the token file the Mac's windows already read (`color`, `conversation`, `font` and `space` objects with
//! `#rrggbb` colors, point sizes and family names; any other key is ignored). The panel takes:
//!
//! - `color`: `page`, `card`, `border`, `text`;
//! - `conversation`: `user_bubble`, `user_text`, `user_echo`, `assistant_text`, `readout_badge`, `readout_text`,
//!   `action_ok`, `action_ok_bg`, `action_error`, `action_error_bg`, `job_running`, `cut_marker`, `session_divider`,
//!   `listening`;
//! - `font`: `sans`, `mono` (`system-ui` is the system's own family), `size_heading`, `size_body`, `size_small`;
//! - `space`: `bubble_radius`, `turn_gap`.
//!
//! A key the file leaves out keeps [`Tokens::slate`]'s value, so a file names only what it changes. A key present with
//! a value the panel cannot draw (a color that is not `#rrggbb`, a size that is not a number of points, a family that is
//! not a string) refuses the whole file with that key's name: a host then draws its own look, never half a theme.

use std::fmt;

use gpui::SharedString;
use serde_json::Value;

use crate::look::{hex, Tokens};

/// The family the panel draws for a file's `system-ui` (the system's own sans, as [`Tokens::slate`] draws it).
pub const SYSTEM_SANS: &str = ".AppleSystemUIFont";

/// Why a theme file was refused: the key whose value the panel cannot draw, and what was wrong with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFileError {
    /// The key, `object.field` (`conversation.user_bubble`), or `file` for the file as a whole.
    pub key: String,
    /// What was wrong, in a few closed words.
    pub why: &'static str,
}

impl fmt::Display for ThemeFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "theme file refused at {}: {}", self.key, self.why)
    }
}

impl std::error::Error for ThemeFileError {}

impl Tokens {
    /// The panel's tokens from a theme file's text (see the module's head for the keys it reads).
    pub fn from_theme_json(text: &str) -> Result<Tokens, ThemeFileError> {
        let value: Value = serde_json::from_str(text).map_err(|_| ThemeFileError {
            key: "file".into(),
            why: "not JSON",
        })?;
        Tokens::from_theme_value(&value)
    }

    /// The panel's tokens from a theme file already read as JSON.
    pub fn from_theme_value(file: &Value) -> Result<Tokens, ThemeFileError> {
        if !file.is_object() {
            return Err(ThemeFileError {
                key: "file".into(),
                why: "not an object",
            });
        }
        let mut tokens = Tokens::slate();
        let c = &mut tokens.colors;
        for (key, slot) in [
            ("page", &mut c.page),
            ("card", &mut c.card),
            ("border", &mut c.border),
            ("text", &mut c.text),
        ] {
            color(file, "color", key, slot)?;
        }
        for (key, slot) in [
            ("user_bubble", &mut c.user_bubble),
            ("user_text", &mut c.user_text),
            ("user_echo", &mut c.user_echo),
            ("assistant_text", &mut c.assistant_text),
            ("readout_badge", &mut c.readout_badge),
            ("readout_text", &mut c.readout_text),
            ("action_ok", &mut c.action_ok),
            ("action_ok_bg", &mut c.action_ok_bg),
            ("action_error", &mut c.action_error),
            ("action_error_bg", &mut c.action_error_bg),
            ("job_running", &mut c.job_running),
            ("cut_marker", &mut c.cut_marker),
            ("session_divider", &mut c.session_divider),
            ("listening", &mut c.listening),
        ] {
            color(file, "conversation", key, slot)?;
        }
        let f = &mut tokens.fonts;
        family(file, "sans", &mut f.sans)?;
        family(file, "mono", &mut f.mono)?;
        for (key, slot) in [
            ("size_heading", &mut f.size_heading),
            ("size_body", &mut f.size_body),
            ("size_small", &mut f.size_small),
        ] {
            points(file, "font", key, slot, false)?;
        }
        let s = &mut tokens.space;
        points(file, "space", "bubble_radius", &mut s.bubble_radius, true)?;
        points(file, "space", "turn_gap", &mut s.turn_gap, true)?;
        Ok(tokens)
    }
}

/// The value at `object.key`, if the file has it.
fn field<'a>(file: &'a Value, object: &str, key: &str) -> Option<&'a Value> {
    file.get(object).and_then(|o| o.get(key))
}

fn refused(object: &str, key: &str, why: &'static str) -> ThemeFileError {
    ThemeFileError {
        key: format!("{object}.{key}"),
        why,
    }
}

fn color(
    file: &Value,
    object: &str,
    key: &str,
    slot: &mut gpui::Rgba,
) -> Result<(), ThemeFileError> {
    let Some(value) = field(file, object, key) else {
        return Ok(());
    };
    *slot = value
        .as_str()
        .and_then(hex)
        .ok_or_else(|| refused(object, key, "not a #rrggbb color"))?;
    Ok(())
}

fn family(file: &Value, key: &str, slot: &mut SharedString) -> Result<(), ThemeFileError> {
    let Some(value) = field(file, "font", key) else {
        return Ok(());
    };
    let name = value
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| refused("font", key, "not a family name"))?;
    *slot = if name == "system-ui" {
        SharedString::new_static(SYSTEM_SANS)
    } else {
        SharedString::from(name.to_string())
    };
    Ok(())
}

/// A size in points: a font's above zero, a space's zero or more (square bubbles, turns that touch).
fn points(
    file: &Value,
    object: &str,
    key: &str,
    slot: &mut f32,
    zero: bool,
) -> Result<(), ThemeFileError> {
    let Some(value) = field(file, object, key) else {
        return Ok(());
    };
    *slot = value
        .as_f64()
        .filter(|v| v.is_finite() && *v < 1000.0 && (*v > 0.0 || (zero && *v == 0.0)))
        .ok_or_else(|| refused(object, key, "not a size in points"))? as f32;
    Ok(())
}
