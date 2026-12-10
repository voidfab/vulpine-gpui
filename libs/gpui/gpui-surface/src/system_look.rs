//! The system's look for glass panels: System Settings' Appearance, "Icon & widget style", and Accessibility's Reduce
//! Transparency, read as one [`SystemLook`] the glass consumers take their tint, appearance and opaque fallback from
//! (after macos-liquid-glass's `icon_style` and `accessibility`, https://github.com/i-am-logger/macos-liquid-glass
//! at commit 6532a213bb, MIT: rewritten here, its KVO rule kept).
//!
//! - **Nine tokens, four buttons.** `AppleIconAppearanceTheme` holds a family and a light/dark axis in one string
//!   ([`IconAppearanceToken`], raw 0 to 8). "Default" removes the key: an absent key is a choice, read here as the
//!   regular family following the system's light or dark ([`ColorScheme::Auto`]; the source reads it as forced light, which
//!   would put light glass in a dark-mode window).
//! - **One event source.** No notification centre posts the change; key-value observing the global defaults domain
//!   does. A KVO callback runs while the preferences daemon's lock is held, so it never reads a preference: it only
//!   enqueues a read on the main run loop (`performSelectorOnMainThread:`, which defers even on the main thread).
//!   Reduce Transparency arrives as NSWorkspace's accessibility display options notification.
//! - **Cost.** One callback and one read per user change; no timer, nothing at rest, no frame. (The source adds a 50 ms
//!   reconcile timer because a write from another process can arrive late or not at all through KVO; a change made in
//!   System Settings arrives, about 4 s late, and that latency is the price of no timer.)
//!
//! The rules for glass (macos-liquid-glass's `glass.rs` notes): never glass on glass (one blurred layer under a panel's
//! content, not a frosted card on a frosted sheet), and several native glass views share one container. Compare
//! renders by mean absolute error, not a count of differing pixels (its MEASUREMENTS.md): blur and grain move every
//! pixel a little.
//!
//! No vulpine type lives here.

use gpui::{hsla, Hsla};

/// The preference the Appearance pane writes.
pub const ICON_APPEARANCE_KEY: &str = "AppleIconAppearanceTheme";

/// The global-domain keys whose change can change the look: the icon style, the accent (the tinted family's colour is
/// written to `AppleAccentColor`) and the system's light or dark.
pub const WATCHED_KEYS: [&str; 3] = [
    ICON_APPEARANCE_KEY,
    "AppleAccentColor",
    "AppleInterfaceStyle",
];

/// One of the nine values `AppleIconAppearanceTheme` holds, in its raw order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum IconAppearanceToken {
    /// 0: the Dark style with its Auto sub-option (not Default).
    RegularAutomatic,
    /// 1: never written (Default removes the key).
    RegularLight,
    /// 2: the Dark style.
    RegularDark,
    /// 3
    ClearAutomatic,
    /// 4
    ClearLight,
    /// 5
    ClearDark,
    /// 6
    TintedAutomatic,
    /// 7
    TintedLight,
    /// 8
    TintedDark,
}

/// Which glass a style asks for: untinted, clear, or tinted with the accent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Regular,
    Clear,
    Tinted,
}

/// The light or dark a style asks for, or the system's ([`ColorScheme::Auto`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    Auto,
    Light,
    Dark,
}

impl IconAppearanceToken {
    /// Every token, in raw order.
    pub const ALL: [IconAppearanceToken; 9] = [
        Self::RegularAutomatic,
        Self::RegularLight,
        Self::RegularDark,
        Self::ClearAutomatic,
        Self::ClearLight,
        Self::ClearDark,
        Self::TintedAutomatic,
        Self::TintedLight,
        Self::TintedDark,
    ];

    /// The string the Appearance pane writes.
    pub fn name(self) -> &'static str {
        match self {
            Self::RegularAutomatic => "RegularAutomatic",
            Self::RegularLight => "RegularLight",
            Self::RegularDark => "RegularDark",
            Self::ClearAutomatic => "ClearAutomatic",
            Self::ClearLight => "ClearLight",
            Self::ClearDark => "ClearDark",
            Self::TintedAutomatic => "TintedAutomatic",
            Self::TintedLight => "TintedLight",
            Self::TintedDark => "TintedDark",
        }
    }

    /// The raw value, 0 to 8.
    pub fn raw(self) -> i64 {
        self as i64
    }

    /// The token of a raw value; `None` outside 0 to 8.
    pub fn from_raw(raw: i64) -> Option<IconAppearanceToken> {
        usize::try_from(raw)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    /// The token of the pane's string; `None` for anything else.
    pub fn parse(name: &str) -> Option<IconAppearanceToken> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }

    /// The glass family this token asks for.
    pub fn family(self) -> Family {
        match self {
            Self::RegularAutomatic | Self::RegularLight | Self::RegularDark => Family::Regular,
            Self::ClearAutomatic | Self::ClearLight | Self::ClearDark => Family::Clear,
            Self::TintedAutomatic | Self::TintedLight | Self::TintedDark => Family::Tinted,
        }
    }

    /// The light or dark this token asks for.
    pub fn mode(self) -> ColorScheme {
        match self {
            Self::RegularAutomatic | Self::ClearAutomatic | Self::TintedAutomatic => {
                ColorScheme::Auto
            }
            Self::RegularLight | Self::ClearLight | Self::TintedLight => ColorScheme::Light,
            Self::RegularDark | Self::ClearDark | Self::TintedDark => ColorScheme::Dark,
        }
    }

    /// Whether the style carries the accent colour.
    pub fn is_tinted(self) -> bool {
        self.family() == Family::Tinted
    }
}

/// How the glass panels should look: the style's family and light or dark, the accent when the family is tinted, and
/// whether the person asked for less transparency.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemLook {
    pub family: Family,
    pub mode: ColorScheme,
    /// The accent, only under [`Family::Tinted`].
    pub tint: Option<Hsla>,
    pub reduce_transparency: bool,
}

impl Default for SystemLook {
    /// "Default" in the Appearance pane, full transparency: today's fixed glass.
    fn default() -> Self {
        SystemLook::from_token(None, None, false)
    }
}

/// The share of the accent's colour a tinted panel's tint takes.
pub const TINT_SHARE: f32 = 0.35;
/// How much of its tint a clear panel keeps.
pub const CLEAR_SHARE: f32 = 0.55;

impl SystemLook {
    /// The look of a token (`None`: the key is absent, "Default"), the accent and Reduce Transparency. The accent is
    /// dropped unless the family is tinted, so two looks that draw the same compare equal.
    pub fn from_token(
        token: Option<IconAppearanceToken>,
        accent: Option<Hsla>,
        reduce_transparency: bool,
    ) -> SystemLook {
        let (family, mode) = token.map_or((Family::Regular, ColorScheme::Auto), |t| {
            (t.family(), t.mode())
        });
        SystemLook {
            family,
            mode,
            tint: accent.filter(|_| family == Family::Tinted),
            reduce_transparency,
        }
    }

    /// Whether panels draw dark, with `system_dark` the system's own appearance (for [`ColorScheme::Auto`]).
    pub fn is_dark(&self, system_dark: bool) -> bool {
        match self.mode {
            ColorScheme::Auto => system_dark,
            ColorScheme::Light => false,
            ColorScheme::Dark => true,
        }
    }

    /// Whether a panel may blur what lies under it; `false` under Reduce Transparency, where it is opaque.
    pub fn glass_allowed(&self) -> bool {
        !self.reduce_transparency
    }

    /// A glass panel's tint under this look: opaque (alpha 1) under Reduce Transparency; under the tinted family the
    /// accent's hue and a share of the way to its saturation and lightness; under the clear family a lighter milk; else `base` as given.
    pub fn panel_tint(&self, base: Hsla) -> Hsla {
        let tinted = match (self.family, self.tint) {
            (Family::Tinted, Some(accent)) => Hsla {
                h: accent.h,
                s: base.s + (accent.s - base.s) * TINT_SHARE,
                l: base.l + (accent.l - base.l) * TINT_SHARE,
                a: base.a,
            },
            (Family::Clear, _) => Hsla {
                a: base.a * CLEAR_SHARE,
                ..base
            },
            _ => base,
        };
        if self.reduce_transparency {
            Hsla { a: 1., ..tinted }
        } else {
            tinted
        }
    }

    /// The alpha a compositor frost (a window's behind-window blur) is placed at: 0 under Reduce Transparency.
    pub fn frost_alpha(&self, alpha: f32) -> f32 {
        if self.reduce_transparency {
            0.
        } else {
            alpha
        }
    }
}

/// An sRGB colour (0 to 1 channels) as GPUI's `Hsla`.
pub fn hsla_of_srgb(r: f32, g: f32, b: f32) -> Hsla {
    let (r, g, b) = (r.clamp(0., 1.), g.clamp(0., 1.), b.clamp(0., 1.));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.;
    if max == min {
        return hsla(0., 0., l, 1.);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2. - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6. } else { 0. }
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    hsla(h / 6., s, l, 1.)
}

#[cfg(target_os = "macos")]
#[path = "system_look_observer.rs"]
mod observer;
#[cfg(target_os = "macos")]
pub use observer::{current, observe};

#[cfg(test)]
#[path = "system_look_tests.rs"]
mod tests;
