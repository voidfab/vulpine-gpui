//! A whole token file from three colors (after halyard's theme derivation; written fresh): a community theme is a
//! ground, an ink and an accent ([`Partial`]), and [`derive`] grows every [`Theme`] token from them.
//!
//! Every step between two colors is mixed in OKLab through `vulpine_gpui_looks::color` ([`mix`]), never per-channel sRGB, so a
//! midpoint keeps its lightness and a hue does not drift through grey. Then every role that is read as words is held to
//! the kit's own floors (the ones the shipped token files are tested to, `theme_tests.rs`): words 4.5:1 over the grounds
//! and over the fills, the accent's solid and the charts' marks 3:1 over the grounds ([`WORDS`], [`MARKS`], the same
//! numbers as [`crate::contrast`]'s `ON_FILL` and `MARKS`). A color that already stands its floor is not touched; one
//! that does not is walked toward the ink's pole (or, for a fill, toward the ground) in OKLab until it does.
//!
//! The fonts, spacing and window are the house file's of the same appearance (`fox` or `fox-light`, chosen by the
//! ground's lightness); the colors are all derived. Library-shaped: strings in, a token file out; nothing here knows a
//! window.

use gpui::Rgba;
use serde::{Deserialize, Serialize};
use vulpine_gpui_looks::color::{self, Oklab, Oklch};

use super::{contrast, Theme};

/// Words over a ground or a fill (the shipped files' floor).
pub const WORDS: f64 = 4.5;
/// The accent's solid, a control's edge and a chart's marks over the grounds.
pub const MARKS: f64 = 3.0;

/// The three colors a theme file may be (`#rrggbb`, `oklch(...)` or `oklab(...)`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Partial {
    /// The page.
    pub ground: String,
    /// The words.
    pub ink: String,
    /// The accent.
    pub accent: String,
}

/// A token of the partial file that is not a color.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadColor {
    /// `ground`, `ink` or `accent`.
    pub field: &'static str,
    /// What the file said.
    pub value: String,
}

impl std::fmt::Display for BadColor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is not a color: {:?}", self.field, self.value)
    }
}

impl std::error::Error for BadColor {}

fn lab(c: Rgba) -> Oklab {
    color::rgba_to_oklab(c)
}

fn bytes(c: Rgba) -> [u8; 3] {
    [c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn plain(c: Rgba) -> Rgba {
    let [r, g, b] = bytes(c);
    gpui::rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
}

fn token(c: Rgba) -> String {
    let [r, g, b] = bytes(c);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// `a` moved `t` of the way to `b`, mixed in OKLab (lightness, green-red and blue-yellow each linearly), clipped to
/// sRGB bytes.
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let (x, y) = (lab(a), lab(b));
    let t = t.clamp(0.0, 1.0);
    let at = |p: f32, q: f32| p + (q - p) * t;
    from_lab(Oklab {
        l: at(x.l, y.l),
        a: at(x.a, y.a),
        b: at(x.b, y.b),
    })
}

/// An OKLab color in sRGB bytes, its chroma reduced (CSS Color 4) when it lies past the gamut.
fn from_lab(c: Oklab) -> Rgba {
    let [r, g, b] = color::oklab_to_linear_srgb(color::map_to_srgb(c)).map(color::encode);
    plain(Rgba { r, g, b, a: 1.0 })
}

fn least(ink: Rgba, grounds: &[Rgba]) -> f64 {
    grounds
        .iter()
        .map(|g| contrast(ink, *g))
        .fold(f64::INFINITY, f64::min)
}

/// `ink` as it is when it stands `floor`:1 over every one of `grounds`; else mixed toward `pole` in 1/50 steps (OKLab)
/// until it does; `pole` itself when no step does.
fn hold(ink: Rgba, grounds: &[Rgba], floor: f64, pole: Rgba) -> Rgba {
    let ink = plain(ink);
    if least(ink, grounds) >= floor {
        return ink;
    }
    (1..=50)
        .map(|i| mix(ink, pole, i as f32 / 50.0))
        .find(|c| least(*c, grounds) >= floor)
        .unwrap_or_else(|| plain(pole))
}

/// A state hue as an accent-toned color: OKLCH `hue`, a fixed chroma, and the lightness of `tone`.
fn state(hue: f32, tone: f32) -> Rgba {
    from_lab(
        Oklch {
            l: tone,
            c: 0.13,
            h: hue,
        }
        .to_oklab(),
    )
}

/// The full token file for `partial`, or the first of its colors that does not parse.
pub fn derive(partial: &Partial) -> Result<Theme, BadColor> {
    let read = |field: &'static str, value: &str| {
        color::parse(value)
            .map(|c| plain(color::clipped_srgb(c)))
            .ok_or_else(|| BadColor {
                field,
                value: value.into(),
            })
    };
    let ground = read("ground", &partial.ground)?;
    let ink_in = read("ink", &partial.ink)?;
    let accent_in = read("accent", &partial.accent)?;

    let (white, black) = (plain(gpui::rgb(0xffffff)), plain(gpui::rgb(0x000000)));
    // The appearance follows the ground: a light file is one whose words read better in black than in white (a mid-grey
    // ground is the case that matters: white over #808080 stands 3.9:1, black 5.3:1).
    let light = contrast(black, ground) > contrast(white, ground);
    let (pole, deep) = if light {
        (black, white)
    } else {
        (white, black)
    };
    let mut theme = if light {
        Theme::named("fox-light")
    } else {
        Theme::named("fox")
    }
    .expect("fox ships");

    // The grounds: the page, a sunken one (the sidebar) and a raised one (a row), each a short OKLab step from it.
    let sunken = if light {
        mix(ground, ink_in, 0.05)
    } else {
        mix(ground, deep, 0.35)
    };
    let raised = if light {
        mix(ground, deep, 0.5)
    } else {
        mix(ground, ink_in, 0.04)
    };
    let grounds = [ground, sunken, raised];
    // The ink, lifted until it reads on every ground (words 4.5:1).
    let strong = hold(ink_in, &grounds, WORDS, pole);

    // The fills (quiet, the open entry, the primary step, the chips, the confirm card). Each is held so the ink reads
    // over it, by moving it toward the ground's own pole.
    let accent = hold(accent_in, &grounds, WORDS, pole);
    let fill = |c: Rgba| hold(c, &[strong], WORDS, deep);
    let line = mix(ground, strong, 0.12);
    let quiet = fill(mix(ground, strong, 0.08));
    let active = fill(mix(ground, accent, 0.18));
    let primary = fill(mix(accent_in, ground, 0.65));
    let tone = lab(accent).l.clamp(0.55, 0.9);
    let (ok, warn, bad, info) = (
        state(150.0, tone),
        state(85.0, tone),
        state(25.0, tone),
        state(230.0, tone),
    );
    let (ok_ground, warn_ground, bad_ground) = (
        fill(mix(ground, ok, 0.15)),
        fill(mix(ground, warn, 0.15)),
        fill(mix(ground, bad, 0.15)),
    );
    let confirm_ground = warn_ground;
    let fills = [quiet, active, primary, ok_ground, warn_ground, bad_ground];
    let mut over = grounds.to_vec();
    over.extend(fills);
    let word = |c: Rgba| hold(c, &over, WORDS, pole);

    let (plain_ink, soft, hint, muted) = (
        word(mix(strong, ground, 0.1)),
        word(mix(strong, ground, 0.3)),
        word(mix(strong, ground, 0.5)),
        word(mix(strong, ground, 0.55)),
    );
    let (accent, ok, warn, bad, info) = (word(accent), word(ok), word(warn), word(bad), word(info));
    let strong = word(strong);
    let accent_solid = hold(accent_in, &grounds, MARKS, pole);
    let edge = mix(ground, strong, 0.22);

    let t = token;
    let ui = &mut theme.ui;
    ui.sunken = t(sunken);
    ui.ground = t(ground);
    ui.raised = t(raised);
    ui.line = t(line);
    ui.quiet = Some(t(quiet));
    ui.knob = None;
    ui.edge = t(edge);
    ui.muted = t(muted);
    ui.hint = t(hint);
    ui.soft = t(soft);
    ui.plain = t(plain_ink);
    ui.strong = t(strong);
    ui.accent = t(accent);
    ui.accent_solid = t(accent_solid);
    ui.active = t(active);
    ui.active_edge = t(mix(ground, accent, 0.5));
    ui.ok = t(ok);
    ui.ok_ground = t(ok_ground);
    ui.warn = t(warn);
    ui.warn_edge = t(mix(ground, warn, 0.5));
    ui.warn_ground = t(warn_ground);
    ui.bad = t(bad);
    ui.bad_edge = t(mix(ground, bad, 0.5));
    ui.bad_ground = t(bad_ground);
    ui.info = t(info);
    ui.primary = t(primary);
    ui.confirm_ground = t(confirm_ground);

    let button = fill(mix(ground, strong, 0.08));
    let c = &mut theme.color;
    c.page = t(ground);
    c.card = t(raised);
    c.border = t(edge);
    c.text = t(strong);
    c.text_soft = t(soft);
    c.muted = t(muted);
    c.hint = t(hint);
    c.error = t(bad);
    c.ok = t(ok);
    c.button = t(button);
    c.focus = t(accent_solid);

    // A chart's marks stand 3:1 over the grounds.
    let mark = |c: Rgba| hold(c, &grounds, MARKS, pole);
    let k = &mut theme.chart;
    k.line = t(accent_solid);
    k.guide = t(mark(mix(ground, strong, 0.5)));
    k.track = t(line);
    k.warn = t(mark(warn));
    k.heat_low = t(raised);
    k.heat_high = t(accent_solid);
    k.series = [accent_solid, info, ok, warn, bad, strong]
        .map(|c| t(mark(c)))
        .to_vec();
    k.accent_wide = None;

    let v = &mut theme.conversation;
    v.user_bubble = t(line);
    v.user_text = t(strong);
    v.user_echo = t(hint);
    v.assistant_text = t(plain_ink);
    v.readout_badge = t(edge);
    v.readout_text = t(soft);
    v.action_ok = t(ok);
    v.action_ok_bg = t(ok_ground);
    v.action_error = t(bad);
    v.action_error_bg = t(bad_ground);
    v.job_running = t(info);
    v.job_done = t(ok);
    v.job_failed = t(bad);
    v.job_inferred = t(hint);
    v.panel_card = t(sunken);
    v.panel_border = t(edge);
    v.panel_series = k.series.clone();
    v.heat_low = k.heat_low.clone();
    v.heat_high = k.heat_high.clone();
    v.cut_marker = t(warn);
    v.session_divider = t(edge);
    Ok(theme)
}

#[cfg(test)]
#[path = "derive_tests.rs"]
mod tests;
