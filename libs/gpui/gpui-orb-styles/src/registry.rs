//! The registry: every style by its id, the classic disc first.

use crate::styles;
use crate::OrbStyle;

/// The Glyph's classic disc, the default style.
pub static CLASSIC: &OrbStyle = &styles::classic::STYLE;

/// The Iris: a lens aperture, the Glyph's default face, drawn natively.
pub static IRIS: &OrbStyle = &styles::iris::STYLE;

/// Every style, in the gallery's order: the classic disc, the Iris and Signal (the web Glyph's Signal look made
/// native), then orbkit's MIT originals in orbkit's order, each by its plain name (ten of its fourteen: Bricks, Voxel, the LED wall and
/// Meadow are retired, [`RETIRED`]), this repository's Inkblot (SHDR-29's wall with a hidden face, kept when SHDR-29
/// itself was retired) where SHDR-29 stood, then Scope (this repository's phosphor oscilloscope, Labs) Sand (Chladni
/// sand, Labs), then Ripple and Spectrogram (the scenes' other two audio looks, Labs), then Hypercube (the
/// megafork's presence tesseract, Labs), then the dotted looks Orbits, Ribbon, Web and Cube (thinking-orbs' modes from
/// the megafork, Labs), then Glass (a refractive ball after the vGPU glass sculpture, Labs), then Aura and Aura mono
/// (voice-ring's six-ring glass ribbon of light and its two grey tube loops, Labs), then Mercury (the metal family's
/// liquid-chrome orb, Glass's sibling, Labs), then Swell, Mosaic and Meridian (voice-ring's halftone cloud sphere, its
/// ball of square pixels and its great-circle wireframe, Labs), Petal Halo, Liquid and Wave Silk (Labs).
pub static STYLES: [&OrbStyle; 33] = [
    &styles::classic::STYLE,
    &styles::iris::STYLE,
    &styles::signal::STYLE,
    &styles::orbital::STYLE,
    &styles::plasma::STYLE,
    &styles::dither::STYLE,
    &styles::water::STYLE,
    &styles::storm::STYLE,
    &styles::cloud::STYLE,
    &styles::phosphor::STYLE,
    &styles::radar::STYLE,
    &styles::inkblot::STYLE,
    &styles::galaxy::STYLE,
    &styles::thermal::STYLE,
    &styles::scope::STYLE,
    &styles::sand::STYLE,
    &styles::ripple::STYLE,
    &styles::spectrogram::STYLE,
    &styles::hypercube::STYLE,
    &styles::orbits::STYLE,
    &styles::ribbon::STYLE,
    &styles::web::STYLE,
    &styles::cube::STYLE,
    &styles::glass::STYLE,
    &styles::aura::STYLE,
    &styles::aura_mono::STYLE,
    &styles::mercury::STYLE,
    &styles::swell::STYLE,
    &styles::mosaic::STYLE,
    &styles::meridian::STYLE,
    &styles::petal_halo::STYLE,
    &styles::liquid::STYLE,
    &styles::wave_silk::STYLE,
];

/// Orbkit's styles once went by their orbkit ids (`shdr-23`); each now goes by its plain name. Each old id stays an
/// alias of its style, so a saved preference, a frame or a verb that still says `shdr-23` wears Phosphor. The upstream credit keeps the orbkit id ([`crate::Provenance::Orbkit`]).
pub const ALIASES: [(&str, &str); 11] = [
    ("shdr-11", "orbital"),
    ("shdr-13", "plasma"),
    ("shdr-14", "dither"),
    ("shdr-16", "water"),
    ("shdr-17", "storm"),
    ("shdr-21", "cloud"),
    ("shdr-23", "phosphor"),
    ("shdr-27", "radar"),
    ("shdr-29-ink", "inkblot"),
    ("shdr-32", "galaxy"),
    ("shdr-33", "thermal"),
];

/// The registry id `id` stands for: the style an old id ([`ALIASES`], any case) now names, else `id` itself.
pub fn canonical(id: &str) -> &str {
    ALIASES
        .iter()
        .find(|(old, _)| old.eq_ignore_ascii_case(id))
        .map_or(id, |(_, new)| new)
}

/// The style with this id (an old id in [`ALIASES`] finds its style).
pub fn find(id: &str) -> Option<&'static OrbStyle> {
    let id = canonical(id);
    STYLES.iter().copied().find(|s| s.id == id)
}

/// The style a person names: its plain name or its id (an old one too), any case, surrounding space ignored
/// (`phosphor`, `Dither`, `shdr-23`).
pub fn find_named(word: &str) -> Option<&'static OrbStyle> {
    let word = canonical(word.trim());
    STYLES
        .iter()
        .copied()
        .find(|s| s.name.eq_ignore_ascii_case(word) || s.id.eq_ignore_ascii_case(word))
}

/// Every id, in order (a flag's help, a picker).
pub fn ids() -> impl Iterator<Item = &'static str> {
    STYLES.iter().map(|s| s.id)
}

/// The styles a picker offers, in order: every style with Labs on, the styles that are not Labs-only otherwise.
pub fn offered(labs: bool) -> impl Iterator<Item = &'static OrbStyle> {
    STYLES.iter().copied().filter(move |s| labs || !s.labs)
}

/// Orbkit's four originals that left the registry, by id. Their code, stills and site module went with them; a host
/// that remembered one wears [`current`]'s answer, the default, and says nothing (a migration, not a mistake).
pub const RETIRED: [&str; 4] = ["shdr-12", "shdr-24", "shdr-29", "shdr-30"];

/// The style a host wears for a stored id: the registry's style by that id or old id (surrounding space ignored), else
/// the Iris, the Glyph's default (a retired id, an unknown one).
pub fn current(stored: &str) -> &'static OrbStyle {
    find(stored.trim()).unwrap_or(IRIS)
}

/// The two faces the orb's styles are offered under. Both are the one orb a host draws; a style belongs to exactly one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OrbFamily {
    /// The thinking orbs: voice-ring's Swell, Mosaic and Meridian, then thinking-orbs' Orbits, Ribbon, Web and Cube.
    Orb,
    /// Every other style (the face that was called Orb): the Iris, Signal, orbkit's originals, Aura, Mercury, ...
    Shaders,
}

/// The Orb face's styles by id, in its order (Mosaic, Meridian, then Orbits, Ribbon, Web, Cube).
pub const ORB_FACE: [&str; 7] = [
    "swell", "mosaic", "meridian", "orbits", "ribbon", "web", "cube",
];

impl OrbFamily {
    /// The faces in the pickers' order: Orb, then Shaders.
    pub const ALL: [OrbFamily; 2] = [OrbFamily::Orb, OrbFamily::Shaders];

    /// The face's id in a picker (`orb`, `shaders`).
    pub fn id(self) -> &'static str {
        match self {
            OrbFamily::Orb => "orb",
            OrbFamily::Shaders => "shaders",
        }
    }

    /// The face's name as a picker draws it.
    pub fn name(self) -> &'static str {
        match self {
            OrbFamily::Orb => "Orb",
            OrbFamily::Shaders => "Shaders",
        }
    }

    /// The face with this picker id.
    pub fn by_id(id: &str) -> Option<OrbFamily> {
        OrbFamily::ALL.into_iter().find(|f| f.id() == id)
    }

    /// The face `style` is offered under.
    pub fn of(style: &OrbStyle) -> OrbFamily {
        OrbFamily::of_id(style.id)
    }

    /// The face the style a host wears for `stored` is offered under ([`current`]: a retired or unknown id is the
    /// default's, Shaders).
    pub fn of_id(stored: &str) -> OrbFamily {
        if ORB_FACE.contains(&current(stored).id) {
            OrbFamily::Orb
        } else {
            OrbFamily::Shaders
        }
    }

    /// The face's styles in its order: the Orb face's in [`ORB_FACE`]'s, Shaders' in the registry's.
    pub fn styles(self) -> impl Iterator<Item = &'static OrbStyle> {
        let orb = ORB_FACE.iter().filter_map(|id| find(id));
        let shaders = STYLES.iter().copied().filter(|s| !ORB_FACE.contains(&s.id));
        let (orb, shaders) = match self {
            OrbFamily::Orb => (Some(orb), None),
            OrbFamily::Shaders => (None, Some(shaders)),
        };
        orb.into_iter()
            .flatten()
            .chain(shaders.into_iter().flatten())
    }

    /// The face's styles a picker offers: every one with Labs on, the ones that are not Labs-only otherwise.
    pub fn offered(self, labs: bool) -> impl Iterator<Item = &'static OrbStyle> {
        self.styles().filter(move |s| labs || !s.labs)
    }

    /// Whether every style of the face is Labs-only, so the face itself is offered only with Labs on or while worn.
    pub fn labs(self) -> bool {
        self.styles().all(|s| s.labs)
    }

    /// The style a press on the face puts on when the worn one is the other face's: its first (Swell), or the Iris.
    pub fn first(self) -> &'static OrbStyle {
        match self {
            OrbFamily::Orb => self.styles().next().unwrap_or(IRIS),
            OrbFamily::Shaders => IRIS,
        }
    }
}
