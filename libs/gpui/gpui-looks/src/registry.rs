//! The style registry: every look by name, with its WGSL, its param schema and its presets, shaped like
//! `libs/gpui/gpui-orb-styles`' registry so a picker, a reel or the model lists looks the way it lists orbs.
//!
//! A [`LookStyle`] is one look on one surface: a post pass over a surface3d frame ([`Surface::Frame`], drawn by
//! `passes::*` from [`crate::wgsl`]'s source) or a look over any GPUI subtree ([`Surface::Subtree`], `effect::over`,
//! drawn by the kit's renderer patch in Metal, so it has no WGSL here). Its schema is numbers ([`ParamDef`]: key,
//! label, range, step, default, vulpine-gpui-orb-styles' shape) and choices ([`ChoiceDef`]: a key and its words), and
//! its presets name values by key. The schema's defaults and presets are the code's own (the tests hold each to the
//! Rust value it names: `effect::Ascii::VIGIL`, `dither::Dither::new()`, `bloom::Settings::default()`, ...).
//!
//! [`LookStyle::wgsl`] is the whole shader a style compiles: the palette-role [`PRELUDE`] (any three-color palette read
//! by role, `src/wgsl/palette_roles.wgsl`, CPU twin [`crate::palette_roles`]), then the pass's own source with its
//! placeholders filled. A test parses and validates every one with naga, on every target. The passes themselves compile
//! their source without the prelude, as before; a new look that wants palette roles compiles [`LookStyle::wgsl`].

use crate::wgsl;

/// The palette-role prelude every registry shader is assembled after. It binds no resource and every name it defines
/// starts with `pal_`, `Pal3` or `role_`.
pub const PRELUDE: &str = include_str!("wgsl/palette_roles.wgsl");

/// What kind of look a style is (more families come with new passes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Family {
    Dither,
    Ascii,
    Crt,
    DotMatrix,
    Pixel,
    /// Brighter than UI white: the EDR roll-off into the screen's headroom, on a wide-gamut (P3) surface.
    WideGamutHdr,
    Bloom,
    Foil,
    /// Palettes, LUTs and colormaps.
    Palette,
    /// Additive strand sums resolved hue-kept (`passes::glow`).
    Glow,
    /// Hand-drawn geometry, rough.js's (`rough`, painted by `sketch`).
    Sketch,
}

impl Family {
    /// The top-priority looks (dither, ASCII, CRT, dot matrix, pixel,
    /// wide-gamut HDR).
    pub const TOP: [Family; 6] = [
        Family::Dither,
        Family::Ascii,
        Family::Crt,
        Family::DotMatrix,
        Family::Pixel,
        Family::WideGamutHdr,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Family::Dither => "Dither",
            Family::Ascii => "ASCII",
            Family::Crt => "CRT",
            Family::DotMatrix => "Dot matrix",
            Family::Pixel => "Pixel",
            Family::WideGamutHdr => "Wide-gamut HDR",
            Family::Bloom => "Bloom",
            Family::Foil => "Foil",
            Family::Palette => "Palettes and LUTs",
            Family::Glow => "Glow",
            Family::Sketch => "Sketch",
        }
    }
}

/// Where a look draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Surface {
    /// A post pass over a surface3d frame (`passes::*`, WGSL).
    Frame,
    /// A look over any GPUI subtree (`effect::over`), drawn by the kit's renderer patch.
    Subtree,
}

/// One number of a style's schema (vulpine-gpui-orb-styles' `ParamDef`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamDef {
    pub key: &'static str,
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub default: f32,
}

impl ParamDef {
    pub const fn new(
        key: &'static str,
        label: &'static str,
        min: f32,
        max: f32,
        step: f32,
        default: f32,
    ) -> Self {
        ParamDef {
            key,
            label,
            min,
            max,
            step,
            default,
        }
    }
}

/// One choice of a style's schema: its words (the code's own ids) and the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceDef {
    pub key: &'static str,
    pub label: &'static str,
    pub options: &'static [&'static str],
    pub default: &'static str,
}

impl ChoiceDef {
    pub const fn new(
        key: &'static str,
        label: &'static str,
        options: &'static [&'static str],
        default: &'static str,
    ) -> Self {
        ChoiceDef {
            key,
            label,
            options,
            default,
        }
    }
}

/// A named set of values; a key it leaves out takes the schema's default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub params: &'static [(&'static str, f32)],
    pub choices: &'static [(&'static str, &'static str)],
}

/// One look: its name, where it draws, its WGSL, its schema and its presets.
#[derive(Debug, PartialEq)]
pub struct LookStyle {
    /// The registry's key (`dither`, `crt-subtree`).
    pub id: &'static str,
    pub label: &'static str,
    /// One line of what it looks like.
    pub note: &'static str,
    pub family: Family,
    pub surface: Surface,
    /// The pass's WGSL ([`crate::wgsl`]), before the prelude; None for a subtree look (drawn in Metal by the patch).
    pub source: Option<&'static str>,
    pub params: &'static [ParamDef],
    pub choices: &'static [ChoiceDef],
    pub presets: &'static [Preset],
}

/// A source's placeholders and what fills them (as the pass fills them before it compiles).
fn fill(source: &str) -> String {
    source.replace("__WHITE_NITS__", &format!("{:.1}", crate::edr::WHITE_NITS))
}

impl LookStyle {
    /// The whole shader: the palette-role prelude, then the source with its placeholders filled. None for a subtree
    /// look.
    pub fn wgsl(&self) -> Option<String> {
        let source = fill(self.source?);
        let mut out = String::with_capacity(PRELUDE.len() + source.len() + 64);
        out.push_str(PRELUDE);
        out.push_str("\n// The look's own source.\n");
        out.push_str(&source);
        Some(out)
    }

    pub fn param(&self, key: &str) -> Option<&'static ParamDef> {
        self.params.iter().find(|p| p.key == key)
    }

    pub fn choice(&self, key: &str) -> Option<&'static ChoiceDef> {
        self.choices.iter().find(|c| c.key == key)
    }

    pub fn preset(&self, id: &str) -> Option<&'static Preset> {
        self.presets.iter().find(|p| p.id == id)
    }

    /// A number under a preset (`None`: the defaults), else the schema's default; None for a key the schema lacks.
    pub fn value(&self, preset: Option<&str>, key: &str) -> Option<f32> {
        let def = self.param(key)?;
        let set = preset.and_then(|id| self.preset(id));
        Some(
            set.and_then(|p| p.params.iter().find(|(k, _)| *k == key).map(|(_, v)| *v))
                .unwrap_or(def.default),
        )
    }

    /// A choice's word under a preset, else the schema's default.
    pub fn word(&self, preset: Option<&str>, key: &str) -> Option<&'static str> {
        let def = self.choice(key)?;
        let set = preset.and_then(|id| self.preset(id));
        Some(
            set.and_then(|p| p.choices.iter().find(|(k, _)| *k == key).map(|(_, v)| *v))
                .unwrap_or(def.default),
        )
    }
}

const DITHER_PATTERNS: &[&str] = &["bayer2", "bayer4", "bayer8", "blue"];
const DITHER_PALETTES: &[&str] = &["two", "sixteen", "vivid"];
const DITHER_TEXT: &[&str] = &["crisp", "dithered"];
/// The dither rules' schema (`dither::Dither`), shared by the frame pass and the subtree look.
const DITHER_PARAMS: &[ParamDef] = &[ParamDef::new("cell_pt", "Cell (pt)", 1.0, 12.0, 0.5, 2.0)];
const DITHER_CHOICES: &[ChoiceDef] = &[
    ChoiceDef::new("pattern", "Pattern", DITHER_PATTERNS, "bayer4"),
    ChoiceDef::new("palette", "Palette", DITHER_PALETTES, "two"),
    ChoiceDef::new("text", "Text", DITHER_TEXT, "crisp"),
];

/// `passes::dither_pass`: ordered or blue-noise dithering into a small OKLab palette.
pub static DITHER: LookStyle = LookStyle {
    id: "dither",
    label: "Dither",
    note: "ordered (Bayer 2, 4, 8) or blue-noise dithering into a small OKLab palette; text stays crisp",
    family: Family::Dither,
    surface: Surface::Frame,
    source: Some(wgsl::DITHER),
    params: DITHER_PARAMS,
    choices: DITHER_CHOICES,
    presets: &[Preset {
        id: "vivid-blue",
        label: "Vivid P3, blue noise",
        params: &[("cell_pt", 3.0)],
        choices: &[("pattern", "blue"), ("palette", "vivid")],
    }],
};

/// `passes::glyphs`: the frame as terminal glyph cells.
pub static ASCII: LookStyle = LookStyle {
    id: "ascii",
    label: "ASCII cells",
    note: "the frame as terminal cells: a glyph ramp, shapes, braille, edges, half blocks, octants or flow, in an ink",
    family: Family::Ascii,
    surface: Surface::Frame,
    source: Some(wgsl::GLYPHS),
    params: &[ParamDef::new("cell_pt", "Cell (pt)", 4.0, 32.0, 1.0, 10.0)],
    choices: &[
        ChoiceDef::new(
            "ink",
            "Ink",
            &["phosphor", "amber", "signal", "source"],
            "phosphor",
        ),
        ChoiceDef::new(
            "mode",
            "Mode",
            &[
                "ramp",
                "shape",
                "braille",
                "edges",
                "halfblock",
                "octant",
                "flow",
            ],
            "ramp",
        ),
        ChoiceDef::new(
            "palette",
            "Block palette",
            &["signal", "handheld", "cga", "cube"],
            "signal",
        ),
    ],
    presets: &[Preset {
        id: "braille-amber",
        label: "Braille in amber",
        params: &[("cell_pt", 6.0)],
        choices: &[("ink", "amber"), ("mode", "braille")],
    }],
};

/// `passes::dotmatrix`: an LED board.
pub static DOT_MATRIX: LookStyle = LookStyle {
    id: "dot-matrix",
    label: "Dot matrix",
    note: "an LED board: round, square or sized dots lit by each cell's level, rising fast and falling slow",
    family: Family::DotMatrix,
    surface: Surface::Frame,
    source: Some(wgsl::DOT_MATRIX),
    params: &[],
    choices: &[ChoiceDef::new(
        "dot",
        "Dot",
        &["round", "square", "sized"],
        "round",
    )],
    presets: &[],
};

/// `passes::pixel`: the scene drawn at a true low resolution.
pub static PIXEL: LookStyle = LookStyle {
    id: "pixel",
    label: "Pixel",
    note: "the scene drawn at a true low resolution, snapped to a ramp and placed in whole texels",
    family: Family::Pixel,
    surface: Surface::Frame,
    source: Some(wgsl::PIXEL),
    params: &[ParamDef::new("rows", "Rows", 8.0, 256.0, 8.0, 72.0)],
    choices: &[
        ChoiceDef::new(
            "present",
            "Present",
            &["nearest", "sharp", "linear"],
            "nearest",
        ),
        ChoiceDef::new("ground", "Ground", &["ramp", "clear"], "ramp"),
    ],
    presets: &[Preset {
        id: "card",
        label: "On a card",
        params: &[("rows", 48.0)],
        choices: &[("ground", "clear")],
    }],
};

/// `passes::edr_pass`: brighter than UI white, rolled into the screen's headroom.
pub static EDR: LookStyle = LookStyle {
    id: "edr",
    label: "Wide-gamut HDR",
    note: "light past UI white rolled into the screen's live EDR headroom (BT.2390, or keep white), hue kept",
    family: Family::WideGamutHdr,
    surface: Surface::Frame,
    source: Some(wgsl::EDR),
    params: &[],
    choices: &[ChoiceDef::new(
        "fit",
        "Fit",
        &["split", "clip", "rolloff", "keepwhite"],
        "split",
    )],
    presets: &[Preset {
        id: "keep-white",
        label: "Keep white",
        params: &[],
        choices: &[("fit", "keepwhite")],
    }],
};

/// `passes::bloom`: a glow past the knee.
pub static BLOOM: LookStyle = LookStyle {
    id: "bloom",
    label: "Bloom",
    note: "light past the knee glows: a downsample and tent-upsample chain, clamped at white or past it on EDR",
    family: Family::Bloom,
    surface: Surface::Frame,
    source: Some(wgsl::BLOOM),
    params: &[
        ParamDef::new("intensity", "Intensity", 0.0, 2.0, 0.05, 0.8),
        ParamDef::new("levels", "Levels", 1.0, 7.0, 1.0, 6.0),
        ParamDef::new("radius", "Radius", 0.5, 3.0, 0.1, 1.0),
        ParamDef::new("threshold", "Knee", 0.0, 4.0, 0.05, 0.9),
        ParamDef::new("softness", "Knee softness", 0.0, 1.0, 0.05, 0.5),
    ],
    choices: &[ChoiceDef::new(
        "glow",
        "Glow",
        &["split", "edr", "clamped", "off"],
        "split",
    )],
    presets: &[],
};

/// `passes::foil`: a holographic foil card.
pub static FOIL: LookStyle = LookStyle {
    id: "foil",
    label: "Foil",
    note: "a holographic card: an OKLCh hue ramp that follows the tilt, in P3 or sRGB, past white at the glint",
    family: Family::Foil,
    surface: Surface::Frame,
    source: Some(wgsl::FOIL),
    params: &[
        ParamDef::new("tilt_x", "Tilt across", -1.0, 1.0, 0.05, 0.0),
        ParamDef::new("tilt_y", "Tilt down", -1.0, 1.0, 0.05, 0.0),
    ],
    choices: &[ChoiceDef::new("gamut", "Gamut", &["p3", "srgb"], "p3")],
    presets: &[],
};

/// `passes::palette_pass`: palettes, LUTs and colormaps.
pub static PALETTE: LookStyle = LookStyle {
    id: "palette",
    label: "Palettes and LUTs",
    note: "a 3D LUT over the frame: a period palette snapped in OKLab, posterized, a colormap or a duotone",
    family: Family::Palette,
    surface: Surface::Frame,
    source: Some(wgsl::PALETTE),
    params: &[
        ParamDef::new("levels", "Levels", 2.0, 16.0, 1.0, 4.0),
        ParamDef::new("steps", "Bands", 0.0, 32.0, 1.0, 0.0),
    ],
    choices: &[
        ChoiceDef::new(
            "look",
            "Look",
            &["identity", "posterize", "snap", "colormap", "duotone"],
            "snap",
        ),
        ChoiceDef::new(
            "palette",
            "Palette",
            &["ansi16", "xterm256", "cga", "gameboy", "nord", "fox"],
            "fox",
        ),
    ],
    presets: &[Preset {
        id: "game-boy",
        label: "Game Boy",
        params: &[],
        choices: &[("look", "snap"), ("palette", "gameboy")],
    }],
};

/// `effect::Look::Ascii`: terminal cells over any subtree.
pub static ASCII_SUBTREE: LookStyle = LookStyle {
    id: "ascii-subtree",
    label: "ASCII over a subtree",
    note:
        "5x5 glyph cells picked by brightness over any GPUI subtree (Vigil's ASCII pass, in Metal)",
    family: Family::Ascii,
    surface: Surface::Subtree,
    source: None,
    params: &[
        ParamDef::new("cell", "Cell (px)", 4.0, 64.0, 1.0, 10.0),
        ParamDef::new("tint", "Source color", 0.0, 1.0, 0.05, 0.0),
        ParamDef::new("curve", "Curve", 0.25, 4.0, 0.05, 0.9),
        ParamDef::new("scanlines", "Scanlines", 0.0, 1.0, 0.05, 0.35),
        ParamDef::new("threshold", "Threshold", 0.0, 1.0, 0.01, 0.2),
    ],
    choices: &[],
    presets: &[
        Preset {
            id: "vigil",
            label: "Vigil",
            params: &[
                ("cell", 10.0),
                ("tint", 0.0),
                ("curve", 0.9),
                ("scanlines", 0.35),
                ("threshold", 0.2),
            ],
            choices: &[],
        },
        Preset {
            id: "terminal",
            label: "Terminal",
            params: &[
                ("cell", 4.0),
                ("tint", 0.65),
                ("curve", 0.72),
                ("scanlines", 0.0),
                ("threshold", 0.08),
            ],
            choices: &[],
        },
    ],
};

/// `effect::Look::Crt`: curved glass over any subtree.
pub static CRT_SUBTREE: LookStyle = LookStyle {
    id: "crt-subtree",
    label: "CRT over a subtree",
    note: "curved glass, split channels, an aperture grille, scanlines and a band that rolls once, over any subtree",
    family: Family::Crt,
    surface: Surface::Subtree,
    source: None,
    params: &[
        ParamDef::new("scanlines", "Scanlines", 0.0, 1.0, 0.01, 0.28),
        ParamDef::new("curvature", "Curvature", 0.0, 1.0, 0.01, 0.12),
        ParamDef::new("aberration", "Aberration (px)", 0.0, 4.0, 0.01, 0.18),
        ParamDef::new("vignette", "Vignette", 0.0, 1.0, 0.01, 0.16),
        ParamDef::new("glow", "Glow", 0.0, 1.0, 0.01, 0.25),
    ],
    choices: &[],
    presets: &[],
};

/// `effect::Look::Dither`: the dither rules over any subtree.
pub static DITHER_SUBTREE: LookStyle = LookStyle {
    id: "dither-subtree",
    label: "Dither over a subtree",
    note: "the dither pass's rules over any GPUI subtree (drawn plain until the renderer's dither branch lands)",
    family: Family::Dither,
    surface: Surface::Subtree,
    source: None,
    params: DITHER_PARAMS,
    choices: DITHER_CHOICES,
    presets: &[],
};

/// `passes::crt_pass`: the frame on an emulated tube.
pub static CRT_BEAM: LookStyle = LookStyle {
    id: "crt-beam",
    label: "CRT beam",
    note: "the frame read at an emulated line count and redrawn by a Gaussian beam in linear light, a slanted \
           shadow mask on or off, plain or on VHS tape",
    family: Family::Crt,
    surface: Surface::Frame,
    source: Some(wgsl::CRT),
    params: &[
        ParamDef::new("lines", "Lines", 60.0, 1080.0, 1.0, 240.0),
        ParamDef::new("hard_scan", "Line hardness", -16.0, -4.0, 0.5, -10.0),
        ParamDef::new("hard_pix", "Pixel hardness", -4.0, -1.0, 0.25, -3.0),
    ],
    choices: &[
        ChoiceDef::new("mask", "Shadow mask", &["off", "on"], "off"),
        // The still feeds only: a look rests with its scene. A feed that drops sync (`crt::Feed::BROADCAST`) asks
        // for a timer forever, so it is a host's to put on air for a while (the showcase's broadcast tile).
        ChoiceDef::new("feed", "Feed", &["none", "vhs"], "none"),
    ],
    presets: &[
        Preset {
            id: "160",
            label: "160 lines",
            params: &[("lines", 160.0)],
            choices: &[],
        },
        Preset {
            id: "320-mask",
            label: "320 lines, mask",
            params: &[("lines", 320.0)],
            choices: &[("mask", "on")],
        },
        Preset {
            id: "tape",
            label: "240 lines on VHS tape",
            params: &[],
            choices: &[("feed", "vhs")],
        },
    ],
};

/// `passes::ghost`: phosphor ghosting, a moving frame leaving a trail that fades over a few frames (`crate::ghost`'s
/// rule over the previous-frame buffer). Rests with its scene once the trail has faded.
pub static PHOSPHOR: LookStyle = LookStyle {
    id: "phosphor",
    label: "Phosphor ghosting",
    note: "a lit phosphor fades over a few frames instead of going dark at once, so a moving picture leaves a trail \
           and a still one is itself",
    family: Family::Crt,
    surface: Surface::Frame,
    source: Some(wgsl::GHOST),
    params: &[ParamDef::new(
        "persistence",
        "Persistence",
        0.0,
        crate::ghost::MAX_PERSISTENCE,
        0.01,
        crate::ghost::Ghost::DEFAULT.persistence,
    )],
    choices: &[],
    presets: &[
        Preset {
            id: "short",
            label: "Short (P31)",
            params: &[("persistence", crate::ghost::Ghost::SHORT.persistence)],
            choices: &[],
        },
        Preset {
            id: "long",
            label: "Long (P7)",
            params: &[("persistence", crate::ghost::Ghost::LONG.persistence)],
            choices: &[],
        },
    ],
};

/// `passes::glow`: additive strands resolved hue-kept, on by default, or cut at white. A generator: it resolves the
/// sums of a scene drawn for it (the many-line `Strands`), not a finished frame.
pub static GLOW: LookStyle = LookStyle {
    id: "glow",
    label: "Hue-kept glow",
    note: "dense additive strands brighten in their own colour instead of washing white; or every channel cut at white",
    family: Family::Glow,
    surface: Surface::Frame,
    source: Some(wgsl::GLOW),
    params: &[
        ParamDef::new("exposure", "Gain", 0.25, 4.0, 0.05, 1.0),
        ParamDef::new("desaturate", "Pale share", 0.0, 1.0, 0.01, 0.35),
    ],
    choices: &[ChoiceDef::new("resolve", "Resolve", &["glow", "clip"], "glow")],
    presets: &[Preset {
        id: "cut",
        label: "Cut at white",
        params: &[],
        choices: &[("resolve", "clip")],
    }],
};

/// `sketch`: a card drawn by hand, rough.js's seeded wobble (`rough`), its frame, a dot and plot bars filled in
/// hachure, cross-hatch, zigzag, dots or solid. A generator over a GPUI subtree: it draws a picture of its own, so a
/// host shows it as a subject with these as its controls.
pub static SKETCH: LookStyle = LookStyle {
    id: "sketch",
    label: "Sketch",
    note: "a card drawn by hand: rough.js's seeded double strokes and hatch fills, the same lines while the seed is held",
    family: Family::Sketch,
    surface: Surface::Subtree,
    source: None,
    params: &[
        ParamDef::new("roughness", "Roughness", 0.0, 3.0, 0.1, 1.0),
        ParamDef::new("bowing", "Bowing", 0.0, 4.0, 0.1, 1.0),
        ParamDef::new("gap", "Hatch gap (pt)", 3.0, 16.0, 0.5, 6.0),
        ParamDef::new("seed", "Seed", 1.0, 999.0, 1.0, 7.0),
    ],
    choices: &[ChoiceDef::new(
        "fill",
        "Fill",
        &["hachure", "cross-hatch", "zigzag", "dots", "solid"],
        "hachure",
    )],
    presets: &[
        Preset {
            id: "straight",
            label: "Straight lines",
            params: &[("roughness", 0.0), ("bowing", 0.0)],
            choices: &[],
        },
        Preset {
            id: "napkin",
            label: "Napkin",
            params: &[("roughness", 2.2), ("bowing", 2.0), ("gap", 4.0)],
            choices: &[("fill", "cross-hatch")],
        },
    ],
};

/// Every look, in a picker's order: the frame passes, the top families first, then the subtree looks.
pub static STYLES: [&LookStyle; 15] = [
    &DITHER,
    &ASCII,
    &CRT_BEAM,
    &PHOSPHOR,
    &DOT_MATRIX,
    &PIXEL,
    &EDR,
    &BLOOM,
    &FOIL,
    &PALETTE,
    &GLOW,
    &ASCII_SUBTREE,
    &CRT_SUBTREE,
    &DITHER_SUBTREE,
    &SKETCH,
];

/// The style with this id.
pub fn find(id: &str) -> Option<&'static LookStyle> {
    STYLES.iter().copied().find(|s| s.id == id)
}

/// Every id, in order.
pub fn ids() -> impl Iterator<Item = &'static str> {
    STYLES.iter().map(|s| s.id)
}

/// The styles of one family, in order.
pub fn of_family(family: Family) -> impl Iterator<Item = &'static LookStyle> {
    STYLES.iter().copied().filter(move |s| s.family == family)
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
