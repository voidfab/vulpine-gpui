//! Two forms of one palette, as there:
//!
//! - the constants (the Tauri Admin's Tailwind classNames as colors; the duel's `fixture/theme.json` for the type
//!   sizes and the fonts), with [`Tone`] for a text's meaning;
//! - [`Theme`], the same palette as a token file (`color`, `font`, `space`, plus `conversation` and `window`), so a
//!   window can be restyled by a file. A token the file lacks falls back to the value below.
//!
//! Colors are GPUI's [`Rgba`]. No text under 11 px.

use gpui::Rgba;
use serde::{Deserialize, Serialize};

pub mod derive;

pub const SANS: &str = ".AppleSystemUIFont";
pub const MONO: &str = "Menlo";

pub const SIZE_TITLE: f32 = 20.0;
pub const SIZE_HEADING: f32 = 14.0;
pub const SIZE_BODY: f32 = 13.0;
pub const SIZE_SMALL: f32 = 12.0;
pub const SIZE_TINY: f32 = 11.0;

pub const SIDEBAR_WIDTH: f32 = 256.0;
pub const PAD: f32 = 24.0;
pub const GAP: f32 = 16.0;
pub const RADIUS: f32 = 8.0;

/// slate-950: the sidebar and the inner cards (the conversation window's page).
pub const SLATE_950: u32 = 0x020617;
/// slate-900: the page and the cards.
pub const SLATE_900: u32 = 0x0f172a;
pub const SLATE_850: u32 = 0x131c31;
pub const SLATE_800: u32 = 0x1e293b;
pub const SLATE_700: u32 = 0x334155;
pub const SLATE_500: u32 = 0x64748b;
pub const SLATE_400: u32 = 0x94a3b8;
pub const SLATE_300: u32 = 0xcbd5e1;
pub const SLATE_200: u32 = 0xe2e8f0;
pub const SLATE_100: u32 = 0xf1f5f9;
pub const INDIGO_300: u32 = 0xa5b4fc;
pub const INDIGO_500: u32 = 0x6366f1;
/// indigo-600 at 20 % over slate-950 (the active section).
pub const INDIGO_ACTIVE: u32 = 0x1a1d4a;
pub const INDIGO_BORDER: u32 = 0x3b3f8f;
pub const EMERALD_300: u32 = 0x6ee7b7;
pub const EMERALD_950: u32 = 0x022c22;
pub const AMBER_300: u32 = 0xfcd34d;
pub const AMBER_800: u32 = 0x92400e;
pub const AMBER_950: u32 = 0x2a1606;
pub const ROSE_300: u32 = 0xfda4af;
pub const ROSE_800: u32 = 0x9f1239;
pub const ROSE_950: u32 = 0x2b0614;
pub const SKY_300: u32 = 0x7dd3fc;
/// The primary write step (indigo-900, the Tauri Admin's `bg-indigo-900` apply button).
pub const INDIGO_PRIMARY: u32 = 0x312e81;
/// The confirmation card (amber-950 over slate, amber-800 edge): a write waits on it.
pub const CONFIRM_GROUND: u32 = 0x221407;
pub const CONFIRM_EDGE: u32 = 0x92400e;
/// Slate-800 as a quiet fill (a chosen row, a chip, the selected segment, a hover), drawn as [`SLATE_800`] is. Its own
/// key, so a token file can draw the lines brighter than the fills under words (high contrast lifts the lines to 3:1
/// and leaves this): the top byte marks it and is never drawn.
pub const SLATE_800_QUIET: u32 = 0x0100_0000 | SLATE_800;

/// Spacing inside a card, in points (the page gutter is [`PAD`], the gap between cards [`GAP`]). A panel names a step
/// instead of a raw `px(..)` literal.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
}

/// The slate constants by what a color is for ([`UiTokens`]' roles), so a panel says `rgb(role::LINE)` for a line
/// instead of a hue. The same values: a light token file remaps them as it remaps the hue names.
pub mod role {
    use super::*;
    /// The page and the cards.
    pub const GROUND: u32 = SLATE_900;
    /// The sidebar and the inner cards.
    pub const SUNKEN: u32 = SLATE_950;
    /// A row or a control on a card.
    pub const RAISED: u32 = SLATE_850;
    /// Lines between rows, around a control (a segmented strip, a status pill).
    pub const LINE: u32 = SLATE_800;
    /// A quiet fill under words (a chosen row, a chip, the selected segment): the line's color unless a token file says
    /// otherwise ([`super::UiTokens::quiet`]).
    pub const QUIET: u32 = SLATE_800_QUIET;
    /// A card's edge.
    pub const EDGE: u32 = SLATE_700;
    /// Muted words (counts, eyebrows).
    pub const MUTED: u32 = SLATE_500;
    /// Secondary words (a description, a hint).
    pub const HINT: u32 = SLATE_400;
}

/// An eyebrow: the small uppercase word over a card or a group, muted, bold.
pub fn eyebrow(words: &str) -> gpui::Div {
    eyebrow_sized(words, SIZE_TINY)
}

/// [`eyebrow`] at `size` points, for a host that draws its page larger or smaller than the kit's point sizes.
pub fn eyebrow_sized(words: &str, size: f32) -> gpui::Div {
    use gpui::{div, px, FontWeight, ParentElement, Styled};
    let size = if size.is_finite() && size > 0.0 {
        size
    } else {
        SIZE_TINY
    };
    div()
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .text_color(ink(Tone::Muted))
        .child(gpui::SharedString::from(words.to_uppercase()))
}

/// A `0xRRGGBB` constant as a GPUI color, through the window's active palette ([`set_active`]): a constant above that
/// names a [`UiTokens`] role is drawn in the active token file's color for that role; any other value, or every value
/// while no palette is active, is drawn as it is.
pub fn rgb(hex: u32) -> Rgba {
    ACTIVE
        .with(|active| {
            active
                .borrow()
                .as_ref()
                .and_then(|map| map.iter().find(|(k, _)| *k == hex).map(|(_, c)| *c))
        })
        .unwrap_or_else(|| gpui::rgb(hex))
}

thread_local! {
    /// The active palette's remap: each role's constant and the color it is drawn in. GPUI draws on one thread.
    static ACTIVE: std::cell::RefCell<Option<Vec<(u32, Rgba)>>> = const { std::cell::RefCell::new(None) };
}

/// Makes `theme`'s [`UiTokens`] the colors every constant above draws in on this thread (the window's chosen token
/// file: Fox, Slate, or a light one), or puts the constants back (`None`). A window calls it once per change, before it
/// draws; every [`rgb`], [`ink`] and [`chip_ground`] after it follows. A palette whose roles are the constants (Slate's)
/// draws exactly as no palette.
pub fn set_active(theme: Option<&Theme>) {
    let map = theme.map(|t| t.ui.remap()).filter(|map| !map.is_empty());
    ACTIVE.with(|active| *active.borrow_mut() = map);
}

/// Makes `theme`'s roles the active palette (as [`set_active`]) until the guard drops, then puts back the palette that
/// was active before. For a window that draws in a token file of its own on a thread it shares with windows that draw
/// in another (the orb's settings sheet, light or dark, beside its overlay): hold the guard over the render.
#[must_use = "the palette is put back when the guard drops"]
pub struct ActiveGuard(Option<Vec<(u32, Rgba)>>);

pub fn scoped_active(theme: Option<&Theme>) -> ActiveGuard {
    let map = theme.map(|t| t.ui.remap()).filter(|map| !map.is_empty());
    ActiveGuard(ACTIVE.with(|active| std::mem::replace(&mut *active.borrow_mut(), map)))
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        let before = self.0.take();
        ACTIVE.with(|active| *active.borrow_mut() = before);
    }
}

/// Whether a palette other than the constants is active on this thread.
pub fn palette_active() -> bool {
    ACTIVE.with(|active| active.borrow().is_some())
}

/// A text's ink, by meaning ([`ink`] maps each to a color).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Strong,
    Soft,
    Muted,
    Accent,
    Ok,
    Warn,
    Bad,
    Info,
}

/// A tone's ink.
pub fn ink(tone: Tone) -> Rgba {
    rgb(match tone {
        Tone::Plain => SLATE_200,
        Tone::Strong => SLATE_100,
        Tone::Soft => SLATE_300,
        Tone::Muted => SLATE_500,
        Tone::Accent => INDIGO_300,
        Tone::Ok => EMERALD_300,
        Tone::Warn => AMBER_300,
        Tone::Bad => ROSE_300,
        Tone::Info => SKY_300,
    })
}

/// A chip's ground for a tone (the Admin's `bg-*-950` pills).
pub fn chip_ground(tone: Tone) -> Rgba {
    rgb(match tone {
        Tone::Ok => EMERALD_950,
        Tone::Warn => AMBER_950,
        Tone::Bad => ROSE_950,
        _ => SLATE_800_QUIET,
    })
}

/// The palette as a token file (the conversation window's `fixture/theme.json`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Theme {
    pub color: Palette,
    pub font: Fonts,
    pub space: Space,
    #[serde(default)]
    pub conversation: Convo,
    #[serde(default)]
    pub window: WindowTokens,
    /// The charts' and looks' colors; a file without them draws charts in slate.
    #[serde(default)]
    pub chart: ChartTokens,
    /// The window's colors by role; a file without them draws the constants (slate).
    #[serde(default)]
    pub ui: UiTokens,
}

/// The token file a window draws with when nothing chose one (Fox).
pub const DEFAULT_TOKENS: &str = "fox";

/// The token files the kit ships, by name: `fox` (the house tokens, the default) and `slate` (today's palette, kept for
/// the side-by-side review).
pub const TOKEN_FILES: [(&str, &str); 2] = [
    ("fox", include_str!("../themes/fox.json")),
    ("slate", include_str!("../themes/slate.json")),
];

/// Each set's light side, for a window under a light appearance (`fox-light`, `slate-light`).
pub const LIGHT_TOKEN_FILES: [(&str, &str); 2] = [
    ("fox-light", include_str!("../themes/fox-light.json")),
    ("slate-light", include_str!("../themes/slate-light.json")),
];

/// A token set, one of [`TOKEN_FILES`], drawn from its dark file or its light one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TokenSet {
    /// The house tokens (the default).
    #[default]
    Fox,
    /// Today's slate palette.
    Slate,
}

impl TokenSet {
    pub const ALL: [TokenSet; 2] = [TokenSet::Fox, TokenSet::Slate];

    /// The set's name in words.
    pub fn word(self) -> &'static str {
        match self {
            TokenSet::Fox => "Fox",
            TokenSet::Slate => "Slate",
        }
    }

    /// The set's key, its dark file's name.
    pub fn key(self) -> &'static str {
        match self {
            TokenSet::Fox => "fox",
            TokenSet::Slate => "slate",
        }
    }

    pub fn from_key(key: &str) -> Option<TokenSet> {
        TokenSet::ALL.into_iter().find(|set| set.key() == key)
    }

    /// The token file's name for a dark or a light window.
    pub fn file(self, dark: bool) -> &'static str {
        match (self, dark) {
            (TokenSet::Fox, true) => "fox",
            (TokenSet::Fox, false) => "fox-light",
            (TokenSet::Slate, true) => "slate",
            (TokenSet::Slate, false) => "slate-light",
        }
    }

    /// The set's theme for a dark or a light window.
    pub fn theme(self, dark: bool) -> Theme {
        Theme::named(self.file(dark)).expect("every set ships both sides")
    }
}

/// Whether a window is drawn dark or light: as the system says (the default), or held one way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Appearance {
    /// Follow the system's appearance, live.
    #[default]
    System,
    Dark,
    Light,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Dark, Appearance::Light];

    pub fn word(self) -> &'static str {
        match self {
            Appearance::System => "Follow the system",
            Appearance::Dark => "Dark",
            Appearance::Light => "Light",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        }
    }

    pub fn from_key(key: &str) -> Option<Appearance> {
        Appearance::ALL.into_iter().find(|a| a.key() == key)
    }

    /// Whether the window draws dark, given whether the system is dark now.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Appearance::System => system_dark,
            Appearance::Dark => true,
            Appearance::Light => false,
        }
    }
}

/// Whether GPUI's window appearance is a dark one (`darkAqua` or its vibrant twin).
pub fn system_is_dark(appearance: gpui::WindowAppearance) -> bool {
    matches!(
        appearance,
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    )
}

impl Theme {
    /// A shipped token file by name ([`TOKEN_FILES`], [`LIGHT_TOKEN_FILES`]), or `None` for a name the kit does not
    /// ship.
    pub fn named(name: &str) -> Option<Theme> {
        let (_, json) = TOKEN_FILES
            .iter()
            .chain(LIGHT_TOKEN_FILES.iter())
            .find(|(n, _)| *n == name)?;
        // The files are the kit's own and a test decodes each, so a failure here is a broken build, not input.
        Some(serde_json::from_str(json).expect("a shipped token file decodes"))
    }

    /// The house tokens: paper `#0f1216`, fox `#ff7a3d` (the default, [`DEFAULT_TOKENS`]).
    pub fn fox() -> Theme {
        Self::named("fox").expect("fox ships")
    }

    /// Today's slate palette as a token file (the constants above).
    pub fn slate() -> Theme {
        Self::named("slate").expect("slate ships")
    }

    /// `self` with the shell's, panels' and kit elements' roles taken from a palette grown from one accent
    /// ([`UiTokens::from_seed`]), and the accent carried into the charts' line, their heat and first series and the
    /// focus ring (a blue flavour drew orange charts); the page and text tokens stay `self`'s. gpui-component's own
    /// controls (its buttons' primary, its focus ring) draw from its `ThemeColor`, which this does not touch: they keep
    /// their dark or light palette.
    pub fn seeded(self, palette: &vulpine_gpui_looks::palette::seed::Palette12) -> Theme {
        let [r, g, b] = palette.accent;
        let accent = format!("#{r:02x}{g:02x}{b:02x}");
        let mut chart = self.chart.clone();
        chart.line = accent.clone();
        chart.heat_high = accent.clone();
        chart.accent_wide = None;
        if let Some(first) = chart.series.first_mut() {
            *first = accent.clone();
        }
        let mut color = self.color.clone();
        color.focus = accent;
        Theme {
            ui: UiTokens::from_seed(palette),
            chart,
            color,
            ..self
        }
    }

    /// Whether the file is a light one (its page brighter than its text).
    pub fn is_light(&self) -> bool {
        contrast(hex(&self.color.page), rgb_plain(0x000000))
            > contrast(hex(&self.color.text), rgb_plain(0x000000))
    }

    /// The theme for this screen: on a wide-gamut window (`wide`, [`crate::wide_gamut`]) the accent's wide value
    /// (`chart.accent_wide`, past sRGB) replaces the chart line and the focus ink; elsewhere, or for a file without
    /// one, the sRGB value stays (its fallback).
    pub fn for_screen(mut self, wide: bool) -> Theme {
        if wide && let Some(accent) = self.chart.accent_wide.clone() {
            self.chart.line = accent.clone();
            self.color.focus = accent;
        }
        self
    }
}

/// A `0xRRGGBB` value as a color, never through the active palette (a marked key such as [`SLATE_800_QUIET`] is its
/// low three bytes).
fn rgb_plain(hex: u32) -> Rgba {
    gpui::rgb(hex & 0x00ff_ffff)
}

/// The window's colors by role, one per constant above (the constant each stands for is in [`UiTokens::remap`]), so a
/// token file restyles every element the constants draw: the shell, the panels, the kit's elements. A file without them
/// draws the constants (Slate's palette). [`set_active`] makes a file's roles the window's.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct UiTokens {
    /// SLATE_950: the sidebar and the inner cards.
    pub sunken: String,
    /// SLATE_900: the page and the cards.
    pub ground: String,
    /// SLATE_850.
    pub raised: String,
    /// SLATE_800: the lines between rows and around controls.
    pub line: String,
    /// SLATE_800_QUIET, a quiet fill under words (a chosen row, a chip, the selected segment). A file without it fills
    /// with its line ([`UiTokens::quiet`]); high contrast writes the plain line here before it lifts the line, so the
    /// fills stay quiet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<String>,
    /// A switch's knob, on either track (the line off, the accent on). A file without it draws the knob in its words'
    /// ink when on and its hint when off; high contrast writes one that stands 3:1 over both tracks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob: Option<String>,
    /// SLATE_700: edges.
    pub edge: String,
    /// SLATE_500: muted words.
    pub muted: String,
    /// SLATE_400: secondary words.
    pub hint: String,
    /// SLATE_300.
    pub soft: String,
    /// SLATE_200: body words.
    pub plain: String,
    /// SLATE_100: headings.
    pub strong: String,
    /// INDIGO_300: accent words.
    pub accent: String,
    /// INDIGO_500.
    pub accent_solid: String,
    /// INDIGO_ACTIVE: the open entry's ground.
    pub active: String,
    /// INDIGO_BORDER.
    pub active_edge: String,
    /// EMERALD_300.
    pub ok: String,
    /// EMERALD_950.
    pub ok_ground: String,
    /// AMBER_300.
    pub warn: String,
    /// AMBER_800 (CONFIRM_EDGE is the same value and draws the same).
    pub warn_edge: String,
    /// AMBER_950.
    pub warn_ground: String,
    /// ROSE_300.
    pub bad: String,
    /// ROSE_800.
    pub bad_edge: String,
    /// ROSE_950.
    pub bad_ground: String,
    /// SKY_300.
    pub info: String,
    /// INDIGO_PRIMARY: the primary write step's ground.
    pub primary: String,
    /// CONFIRM_GROUND.
    pub confirm_ground: String,
}

impl Default for UiTokens {
    fn default() -> Self {
        let h = |v: u32| format!("#{v:06x}");
        UiTokens {
            sunken: h(SLATE_950),
            ground: h(SLATE_900),
            raised: h(SLATE_850),
            line: h(SLATE_800),
            quiet: None,
            knob: None,
            edge: h(SLATE_700),
            muted: h(SLATE_500),
            hint: h(SLATE_400),
            soft: h(SLATE_300),
            plain: h(SLATE_200),
            strong: h(SLATE_100),
            accent: h(INDIGO_300),
            accent_solid: h(INDIGO_500),
            active: h(INDIGO_ACTIVE),
            active_edge: h(INDIGO_BORDER),
            ok: h(EMERALD_300),
            ok_ground: h(EMERALD_950),
            warn: h(AMBER_300),
            warn_edge: h(AMBER_800),
            warn_ground: h(AMBER_950),
            bad: h(ROSE_300),
            bad_edge: h(ROSE_800),
            bad_ground: h(ROSE_950),
            info: h(SKY_300),
            primary: h(INDIGO_PRIMARY),
            confirm_ground: h(CONFIRM_GROUND),
        }
    }
}

impl UiTokens {
    /// The roles of a palette grown from one accent (`vulpine_gpui_looks::palette::seed`): its grounds, line and inks
    /// as given, the steps between them (edges, hints, the open entry's ground, each state's edge and ground) mixed in
    /// sRGB between a role and the ground. For user themes and Admin flavours; the shipped token files stay as they
    /// are.
    pub fn from_seed(p: &vulpine_gpui_looks::palette::seed::Palette12) -> UiTokens {
        let h = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        // `a` moved `t` of the way to `b`.
        let mix = |a: [u8; 3], b: [u8; 3], t: f32| {
            h(std::array::from_fn(|i| {
                (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8
            }))
        };
        UiTokens {
            sunken: h(p.sunken),
            ground: h(p.ground),
            raised: h(p.raised),
            line: h(p.line),
            quiet: Some(mix(p.line, p.ground, 0.4)),
            knob: None,
            edge: mix(p.line, p.muted, 0.35),
            // 0.25 read 3.4:1 on the sunken ground (light, standard); 0.1 holds 5:1.
            muted: mix(p.muted, p.ground, 0.1),
            hint: h(p.muted),
            soft: mix(p.muted, p.text, 0.5),
            plain: mix(p.text, p.muted, 0.15),
            strong: h(p.text),
            accent: h(p.accent),
            accent_solid: h(p.accent),
            active: mix(p.accent, p.ground, 0.82),
            active_edge: mix(p.accent, p.ground, 0.5),
            ok: h(p.ok),
            ok_ground: mix(p.ok, p.ground, 0.85),
            warn: h(p.warn),
            warn_edge: mix(p.warn, p.ground, 0.5),
            warn_ground: mix(p.warn, p.ground, 0.85),
            bad: h(p.bad),
            bad_edge: mix(p.bad, p.ground, 0.5),
            bad_ground: mix(p.bad, p.ground, 0.85),
            info: h(p.info),
            // The accent itself under strong words read 1.1-2.7:1; most of the way to the ground holds 6:1.
            primary: mix(p.accent, p.ground, 0.65),
            confirm_ground: mix(p.warn, p.ground, 0.85),
        }
    }

    /// The quiet fill under words: the file's own, else its line.
    pub fn quiet(&self) -> &str {
        self.quiet.as_deref().unwrap_or(&self.line)
    }

    /// Each constant and the color its role is drawn in, leaving out the roles that are the constant itself (so the
    /// constants' own palette remaps nothing).
    pub fn remap(&self) -> Vec<(u32, Rgba)> {
        let pairs: [(u32, &str); 26] = [
            (SLATE_950, &self.sunken),
            (SLATE_900, &self.ground),
            (SLATE_850, &self.raised),
            (SLATE_800, &self.line),
            (SLATE_800_QUIET, self.quiet()),
            (SLATE_700, &self.edge),
            (SLATE_500, &self.muted),
            (SLATE_400, &self.hint),
            (SLATE_300, &self.soft),
            (SLATE_200, &self.plain),
            (SLATE_100, &self.strong),
            (INDIGO_300, &self.accent),
            (INDIGO_500, &self.accent_solid),
            (INDIGO_ACTIVE, &self.active),
            (INDIGO_BORDER, &self.active_edge),
            (EMERALD_300, &self.ok),
            (EMERALD_950, &self.ok_ground),
            (AMBER_300, &self.warn),
            (AMBER_800, &self.warn_edge),
            (AMBER_950, &self.warn_ground),
            (ROSE_300, &self.bad),
            (ROSE_800, &self.bad_edge),
            (ROSE_950, &self.bad_ground),
            (SKY_300, &self.info),
            (INDIGO_PRIMARY, &self.primary),
            (CONFIRM_GROUND, &self.confirm_ground),
        ];
        pairs
            .into_iter()
            .map(|(k, token)| (k, hex(token)))
            .filter(|(k, color)| *color != rgb_plain(*k))
            .collect()
    }
}

/// The charts' and looks' colors (`chart`): the line and its guide, a gauge's track, the warning ink, the heatmap's
/// ramp and the series order. The defaults are slate's.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct ChartTokens {
    pub line: String,
    pub guide: String,
    pub track: String,
    pub warn: String,
    pub heat_low: String,
    pub heat_high: String,
    pub series: Vec<String>,
    /// The accent past sRGB (an `oklch(...)` value in Display P3) for a wide-gamut window; `line` is its sRGB fallback
    /// ([`Theme::for_screen`]). `None`: the line is the same everywhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent_wide: Option<String>,
}

impl Default for ChartTokens {
    fn default() -> Self {
        ChartTokens {
            line: s("#a5b4fc"),
            guide: s("#64748b"),
            track: s("#1e293b"),
            warn: s("#fcd34d"),
            heat_low: s("#0f172a"),
            heat_high: s("#6FD3FF"),
            series: Convo::default().panel_series,
            accent_wide: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Palette {
    pub page: String,
    pub card: String,
    pub border: String,
    pub text: String,
    pub text_soft: String,
    pub muted: String,
    pub hint: String,
    pub error: String,
    pub ok: String,
    pub button: String,
    pub focus: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Fonts {
    pub sans: String,
    pub mono: String,
    pub size_title: f32,
    pub size_heading: f32,
    pub size_body: f32,
    pub size_small: f32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Space {
    pub pad: f32,
    pub gap: f32,
    pub radius: f32,
    #[serde(default = "twelve")]
    pub bubble_radius: f32,
    #[serde(default = "twelve")]
    pub turn_gap: f32,
}

fn twelve() -> f32 {
    12.0
}

fn s(value: &str) -> String {
    value.to_string()
}

/// The feed's tokens (`conversation`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Convo {
    pub user_bubble: String,
    pub user_text: String,
    pub user_echo: String,
    pub assistant_text: String,
    pub readout_badge: String,
    pub readout_text: String,
    pub action_ok: String,
    pub action_ok_bg: String,
    pub action_error: String,
    pub action_error_bg: String,
    pub job_running: String,
    pub job_done: String,
    pub job_failed: String,
    pub job_inferred: String,
    pub panel_card: String,
    pub panel_border: String,
    pub panel_series: Vec<String>,
    pub heat_low: String,
    pub heat_high: String,
    pub cut_marker: String,
    pub session_divider: String,
    pub listening: String,
}

impl Default for Convo {
    fn default() -> Self {
        Convo {
            user_bubble: s("#1e293b"),
            user_text: s("#f1f5f9"),
            user_echo: s("#94a3b8"),
            assistant_text: s("#e2e8f0"),
            readout_badge: s("#334155"),
            readout_text: s("#cbd5e1"),
            action_ok: s("#6ee7b7"),
            action_ok_bg: s("#022c22"),
            action_error: s("#fda4af"),
            action_error_bg: s("#4c0519"),
            job_running: s("#6FD3FF"),
            job_done: s("#6ee7b7"),
            job_failed: s("#fda4af"),
            job_inferred: s("#94a3b8"),
            panel_card: s("#0b1324"),
            panel_border: s("#334155"),
            panel_series: vec![
                s("#6FD3FF"),
                s("#fcd34d"),
                s("#6ee7b7"),
                s("#fda4af"),
                s("#c4b5fd"),
                s("#f8fafc"),
            ],
            heat_low: s("#0f172a"),
            heat_high: s("#6FD3FF"),
            cut_marker: s("#fcd34d"),
            session_divider: s("#334155"),
            listening: s("#D3263A"),
        }
    }
}

/// The panel spec (`window`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct WindowTokens {
    pub width: f64,
    pub height: f64,
    pub margin: f64,
    pub slide_ms: u64,
    pub hotkey: String,
}

impl Default for WindowTokens {
    fn default() -> Self {
        WindowTokens {
            width: 440.0,
            height: 960.0,
            margin: 16.0,
            slide_ms: 220,
            hotkey: s("cmd+alt+space"),
        }
    }
}

/// A `#rrggbb` token as a color, or an `oklch(L C H [/ A])` or `oklab(L a b [/ A])` one with its chroma kept past sRGB
/// ([`vulpine_gpui_looks::color::parse`], shown as it is in a wide-color window); anything else is white (freya-kit's
/// fallback).
pub fn hex(value: &str) -> Rgba {
    let lower = value.trim_start().get(..6).map(str::to_ascii_lowercase);
    // A token is its own color: never through the active palette.
    if matches!(lower.as_deref(), Some("oklch(" | "oklab(")) {
        return vulpine_gpui_looks::color::parse(value).unwrap_or_else(|| rgb_plain(0xffffff));
    }
    let digits = value.strip_prefix('#').unwrap_or(value);
    match (digits.len(), u32::from_str_radix(digits, 16)) {
        (6, Ok(v)) => rgb_plain(v),
        _ => rgb_plain(0xffffff),
    }
}

/// The font family a token names: the system sans when the token says `system-ui`.
pub fn family(value: &str) -> String {
    if value == "system-ui" {
        SANS.into()
    } else {
        value.into()
    }
}

/// A color between two hex tokens (a ramp), `t` in 0..=1, rounded to 8-bit channels as freya-kit's is.
pub fn mix(a: &str, b: &str, t: f32) -> Rgba {
    let (ca, cb) = (hex(a), hex(b));
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: f32, y: f32| {
        let (x, y) = ((x * 255.0).round(), (y * 255.0).round());
        (x + (y - x) * t).round() / 255.0
    };
    Rgba {
        r: lerp(ca.r, cb.r),
        g: lerp(ca.g, cb.g),
        b: lerp(ca.b, cb.b),
        a: 1.0,
    }
}

/// WCAG relative-luminance contrast between two opaque colors (the windows' 4.5:1 floor is tested with it).
pub fn contrast(a: Rgba, b: Rgba) -> f64 {
    fn lum(c: Rgba) -> f64 {
        let ch = |v: f32| {
            let v = ((v * 255.0).round() / 255.0) as f64;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
    }
    let (la, lb) = (lum(a), lum(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Every constant above by its name, as freya-kit writes it (`0x020617`, `20.0`, `"Menlo"`), for the test that holds
/// the two kits' tables equal.
pub fn token_table() -> Vec<(&'static str, String)> {
    macro_rules! table {
        (hex: $($h:ident),* ; num: $($n:ident),* ; text: $($t:ident),*) => {
            vec![
                $((stringify!($h), format!("0x{:06x}", $h)),)*
                $((stringify!($n), format!("{:?}", $n)),)*
                $((stringify!($t), format!("{:?}", $t)),)*
            ]
        };
    }
    table!(
        hex: SLATE_950, SLATE_900, SLATE_850, SLATE_800, SLATE_700, SLATE_500, SLATE_400, SLATE_300, SLATE_200,
            SLATE_100, INDIGO_300, INDIGO_500, INDIGO_ACTIVE, INDIGO_BORDER, EMERALD_300, EMERALD_950, AMBER_300,
            AMBER_800, AMBER_950, ROSE_300, ROSE_800, ROSE_950, SKY_300, INDIGO_PRIMARY, CONFIRM_GROUND, CONFIRM_EDGE;
        num: SIZE_TITLE, SIZE_HEADING, SIZE_BODY, SIZE_SMALL, SIZE_TINY, SIDEBAR_WIDTH, PAD, GAP, RADIUS;
        text: SANS, MONO
    )
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;
