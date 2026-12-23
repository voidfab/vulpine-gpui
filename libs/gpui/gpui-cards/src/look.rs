//! The panel looks (frozen): Vigil's three
//! (the web stylesheet's `[data-panel-look]`), as colors and a few shape flags. Graphite is
//! the default; field kit is square and caps-mono with a lime signal; porcelain is light (bone and lacquer, one signal
//! red). The drawer names no data color: it maps tones, series, categories and heat levels through a [`PanelTokens`].
//!
//! It also adds a fourth, native only: **Fox**, the Gateway app's look (libs/gpui/gpui-components/themes/fox.json, the
//! Admin's and the phone's default token set, paper and one fox-orange signal, the Gateway's 8 pt corners), which the
//! conversation window draws its panels in by default. It is not one of Vigil's looks, so it is not in
//! [`PanelLook::ALL`] (Vigil's three, the gallery's and the frozen kit's); [`PanelLook::EVERY`] holds all four.

use crate::gpui::Rgba;
use crate::material::Material;
use vulpine_gpui_components::look::InkScale;

use super::tone::{DeltaTone, StateTone};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanelLook {
    #[default]
    Graphite,
    FieldKit,
    Porcelain,
    /// The Gateway app's look (the kit's Fox token set); native only, not one of Vigil's.
    Fox,
}

impl PanelLook {
    /// Vigil's three looks (its `PANEL_LOOKS`, the frozen kit's, the gallery's).
    pub const ALL: [PanelLook; 3] = [
        PanelLook::Graphite,
        PanelLook::FieldKit,
        PanelLook::Porcelain,
    ];

    /// Every look a window can draw its panels in: Vigil's three and the Gateway's Fox.
    pub const EVERY: [PanelLook; 4] = [
        PanelLook::Graphite,
        PanelLook::FieldKit,
        PanelLook::Porcelain,
        PanelLook::Fox,
    ];

    /// The look's id (Vigil's `PANEL_LOOKS`).
    pub fn id(self) -> &'static str {
        match self {
            PanelLook::Graphite => "graphite",
            PanelLook::FieldKit => "field-kit",
            PanelLook::Porcelain => "porcelain",
            PanelLook::Fox => "fox",
        }
    }

    pub fn parse(id: &str) -> Option<PanelLook> {
        PanelLook::EVERY.into_iter().find(|look| look.id() == id)
    }

    pub fn look(self) -> PanelTokens {
        match self {
            PanelLook::Graphite => GRAPHITE,
            PanelLook::FieldKit => FIELD_KIT,
            PanelLook::Porcelain => PORCELAIN,
            PanelLook::Fox => FOX,
        }
    }

    /// The glyph tile's border is dashed: graphite's `--pnl-tile-border` is `1px dashed` (the mark); field kit's is
    /// `1px solid` and porcelain's a round `1.5px solid` in the accent
    /// (as the web stylesheet has it). A rule per look, not a token: the token table stays the
    /// frozen freya kit's.
    pub fn tile_dashed(self) -> bool {
        matches!(self, PanelLook::Graphite)
    }

    /// The material this look's cards are made of when none is named. Flat for every look, so every card draws as it
    /// did before materials; which look wears which material by default is the host's call.
    pub fn material(self) -> Material {
        Material::Flat
    }

    /// This look with its cards made of `material`.
    pub fn with_material(self, material: Material) -> CardLook {
        CardLook {
            look: self,
            material,
            scale: None,
            colormap: None,
        }
    }
}

/// A panel look and the material its cards are made of. A bare [`PanelLook`] becomes one wearing its own
/// [`PanelLook::material`], so every card call that names a look draws as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CardLook {
    pub look: PanelLook,
    pub material: Material,
    /// The display scale of the window the card is drawn in, in hundredths (200 at 2x), when the caller knows it: the
    /// frame, the well, the rules and the material's 1 pt rims are then one device pixel wide. `None` draws them 1 pt
    /// wide, as before.
    pub scale: Option<u16>,
    /// Optional ink for heat tiles and dot-matrix charts.
    pub colormap: Option<InkScale>,
}

impl CardLook {
    /// Choose a shared colormap by id (for example `viridis`, `magma`, `amber`).
    /// Unknown ids are refused rather than silently changing the scale.
    pub fn with_colormap(self, id: &str) -> Option<Self> {
        Some(Self {
            colormap: Some(InkScale::parse(id)?),
            ..self
        })
    }

    /// The card's own tokens, including the scale read by both chart and legend.
    pub fn tokens(self) -> PanelTokens {
        PanelTokens {
            colormap: self.colormap,
            ..self.look.look()
        }
    }

    /// This look drawn in a window of display scale `scale` (`Window::scale_factor`): its edges one device pixel wide.
    pub fn at_scale(self, scale: f32) -> CardLook {
        let hundredths = if scale.is_finite() {
            (scale.clamp(0.5, 8.0) * 100.0).round() as u16
        } else {
            100
        };
        CardLook {
            scale: Some(hundredths),
            ..self
        }
    }

    /// The width of the card's edges and rules, points: one device pixel at its window's scale, else 1.
    pub fn hair(&self) -> f32 {
        self.scale.map_or(1.0, |s| 100.0 / f32::from(s))
    }
}

impl From<PanelLook> for CardLook {
    fn from(look: PanelLook) -> CardLook {
        look.with_material(look.material())
    }
}

/// One look's tokens (0xRRGGBB, or 0xAARRGGBB for a tint).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelTokens {
    /// The intensity ramp for numeric marks, never for status or prose.
    pub colormap: Option<InkScale>,
    pub page: u32,
    pub ground: u32,
    pub well: u32,
    pub edge: u32,
    pub hairline: u32,
    pub ink: u32,
    pub ink_soft: u32,
    pub quiet: u32,
    pub mark: u32,
    pub mark_soft: u32,
    pub dot: u32,
    pub accent: u32,
    pub accent_ink: u32,
    pub accent_tint: u32,
    pub good: u32,
    pub good_tint: u32,
    pub warn: u32,
    pub warn_tint: u32,
    pub bad: u32,
    pub bad_tint: u32,
    pub radius: f32,
    pub well_radius: f32,
    pub chip_radius: f32,
    pub bar_radius: f32,
    /// Field kit: titles and labels in caps mono.
    pub caps: bool,
    /// Porcelain: a round glyph tile.
    pub round_tile: bool,
}

pub const GRAPHITE: PanelTokens = PanelTokens {
    colormap: None,
    page: 0x101113,
    ground: 0x1b1c1f,
    well: 0x131416,
    edge: 0x2c2e33,
    hairline: 0x25272b,
    ink: 0xeceef1,
    ink_soft: 0xc4c7ce,
    quiet: 0x9b9fa8,
    mark: 0x5a5e66,
    mark_soft: 0x2d3035,
    dot: 0x2a2d32,
    accent: 0x5ee0ac,
    accent_ink: 0x06251a,
    accent_tint: 0x215ee0ac,
    good: 0x5fd68f,
    good_tint: 0x215fd68f,
    warn: 0xf2b552,
    warn_tint: 0x24f2b552,
    bad: 0xff7468,
    bad_tint: 0x24ff7468,
    radius: 18.0,
    well_radius: 12.0,
    chip_radius: 999.0,
    bar_radius: 3.0,
    caps: false,
    round_tile: false,
};

pub const FIELD_KIT: PanelTokens = PanelTokens {
    colormap: None,
    page: 0x050607,
    ground: 0x0b0d0e,
    well: 0x070809,
    edge: 0x3a4146,
    hairline: 0x20262a,
    ink: 0xe8ece6,
    ink_soft: 0xc3cbc0,
    quiet: 0x9aa3ad,
    mark: 0x4b545a,
    mark_soft: 0x1b2124,
    dot: 0x1f262a,
    accent: 0xc8ff1a,
    accent_ink: 0x0b0d0e,
    accent_tint: 0x1ac8ff1a,
    good: 0xc8ff1a,
    good_tint: 0x1ac8ff1a,
    warn: 0xffb000,
    warn_tint: 0x1fffb000,
    bad: 0xff6a33,
    bad_tint: 0x1fff6a33,
    radius: 0.0,
    well_radius: 0.0,
    chip_radius: 0.0,
    bar_radius: 0.0,
    caps: true,
    round_tile: false,
};

pub const PORCELAIN: PanelTokens = PanelTokens {
    colormap: None,
    page: 0xe3dccf,
    ground: 0xece6dc,
    well: 0xfaf7f1,
    edge: 0xcbc1b2,
    hairline: 0xe2dacd,
    ink: 0x141112,
    ink_soft: 0x3b3632,
    quiet: 0x5c554e,
    mark: 0xb0a594,
    mark_soft: 0xe7e0d4,
    dot: 0xddd4c6,
    accent: 0xb81e2e,
    accent_ink: 0xfff8f0,
    accent_tint: 0x17b81e2e,
    good: 0x1b6640,
    good_tint: 0x1a1b6640,
    warn: 0x7f5200,
    warn_tint: 0x1a7f5200,
    bad: 0xb01c2b,
    bad_tint: 0x17b01c2b,
    radius: 16.0,
    well_radius: 11.0,
    chip_radius: 999.0,
    bar_radius: 3.0,
    caps: false,
    round_tile: true,
};

/// An opaque token, or a tint with its alpha in the top byte.
pub fn color(token: u32) -> Rgba {
    let alpha = (token >> 24) as u8;
    let channel = |shift: u32| ((token >> shift) & 0xff) as f32 / 255.0;
    Rgba {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: if alpha == 0 {
            1.0
        } else {
            alpha as f32 / 255.0
        },
    }
}

/// A token at an opacity (the heat levels, the area fills).
pub fn faded(token: u32, opacity: f32) -> Rgba {
    Rgba {
        a: opacity.clamp(0.0, 1.0),
        ..color(token & 0x00ff_ffff)
    }
}

/// The Gateway app's look, every token one of the kit's Fox set (libs/gpui/gpui-components/themes/fox.json; a test
/// reads that file and holds each equal): the window's paper, the card's ground, the raised well, the edge and the
/// line, the text inks, the muted words as the quiet ink and the hint as the marks, the one fox-orange signal, and the
/// set's ok, warn and bad, tinted as graphite tints them. The Gateway's 8 pt corners; titles in sentence case. Not one
/// of Vigil's looks: it sits apart from the frozen kit's table above, which a test holds equal.
pub const FOX: PanelTokens = PanelTokens {
    colormap: None,
    page: 0x0f1216,
    ground: 0x171b21,
    well: 0x14181d,
    edge: 0x2a3039,
    hairline: 0x1c2129,
    ink: 0xe7eaef,
    ink_soft: 0xc5cbd3,
    quiet: 0x97a0ad,
    mark: 0x7d8590,
    mark_soft: 0x2a3039,
    dot: 0x2a3039,
    accent: 0xff7a3d,
    accent_ink: 0x0b0d10,
    accent_tint: 0x21ff7a3d,
    good: 0x6bc28e,
    good_tint: 0x216bc28e,
    warn: 0xe0a43a,
    warn_tint: 0x24e0a43a,
    bad: 0xff7b72,
    bad_tint: 0x24ff7b72,
    radius: 8.0,
    well_radius: 6.0,
    chip_radius: 999.0,
    bar_radius: 2.0,
    caps: false,
    round_tile: false,
};

impl PanelTokens {
    /// A state tone's ink.
    pub fn tone(&self, tone: StateTone) -> Rgba {
        color(match tone {
            StateTone::Good => self.good,
            StateTone::Warn => self.warn,
            StateTone::Bad => self.bad,
            StateTone::Active => self.accent,
            StateTone::Quiet | StateTone::Pending => self.quiet,
        })
    }

    /// A state tone's tint (a chip's or a troubled tile's ground); none for the quiet tones.
    pub fn tint(&self, tone: StateTone) -> Option<Rgba> {
        match tone {
            StateTone::Good => Some(color(self.good_tint)),
            StateTone::Warn => Some(color(self.warn_tint)),
            StateTone::Bad => Some(color(self.bad_tint)),
            StateTone::Active => Some(color(self.accent_tint)),
            StateTone::Quiet | StateTone::Pending => None,
        }
    }

    /// A change's ink and tint.
    pub fn delta(&self, tone: DeltaTone) -> (Rgba, Option<Rgba>) {
        match tone {
            DeltaTone::Good => (color(self.good), Some(color(self.good_tint))),
            DeltaTone::Bad => (color(self.bad), Some(color(self.bad_tint))),
            DeltaTone::Flat => (color(self.quiet), None),
        }
    }

    /// A series' solid color (lines and swatches; bars draw series 1 and 5 hatched).
    pub fn series(&self, series: usize) -> Rgba {
        color(self.series_token(series))
    }

    /// A series' token (an area's fill fades it).
    pub fn series_token(&self, series: usize) -> u32 {
        match series {
            0 => self.accent,
            1 => self.ink_soft,
            2 => self.quiet,
            _ => self.mark,
        }
    }

    /// A breakdown category's color (the parts of a whole in order, the rest hatched).
    pub fn category(&self, cat: usize) -> Rgba {
        match cat % 8 {
            0 => color(self.accent),
            1 => color(self.ink_soft),
            2 => color(self.mark),
            3 => faded(self.accent, 0.5),
            4 => color(self.quiet),
            5 => faded(self.ink_soft, 0.45),
            6 => color(self.mark_soft),
            _ => faded(self.accent, 0.25),
        }
    }

    /// A heat level's cell color (0 empty .. 4 full); the peak is drawn in ink.
    pub fn heat(&self, level: u8, peak: bool) -> Rgba {
        if peak {
            return color(self.ink);
        }
        if let Some(scale) = self.colormap
            && level > 0
        {
            return color(scale.stops()[usize::from(level.min(4) - 1)]);
        }
        match level {
            0 => color(self.mark_soft),
            1 => faded(self.accent, 0.28),
            2 => faded(self.accent, 0.5),
            3 => faded(self.accent, 0.74),
            _ => color(self.accent),
        }
    }

    /// A label as this look sets it (field kit's caps).
    pub fn caps(&self, text: &str) -> String {
        if self.caps {
            text.to_uppercase()
        } else {
            text.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relative luminance and contrast (WCAG 2), on 0..1 channels.
    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let lum = |c: Rgba| {
            let ch = |v: f32| {
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Over an opaque ground, a tint composites to a solid color (for the contrast test).
    fn over(tint: Rgba, ground: Rgba) -> Rgba {
        let a = tint.a;
        let ch = |t: f32, g: f32| t * a + g * (1.0 - a);
        Rgba {
            r: ch(tint.r, ground.r),
            g: ch(tint.g, ground.g),
            b: ch(tint.b, ground.b),
            a: 1.0,
        }
    }

    #[test]
    fn every_looks_text_holds_four_and_a_half_to_one() {
        for id in PanelLook::EVERY {
            let l = id.look();
            for ground in [l.ground, l.well] {
                for ink in [l.ink, l.ink_soft, l.quiet, l.good, l.warn, l.bad, l.accent] {
                    let ratio = contrast(color(ink), color(ground));
                    assert!(
                        ratio >= 4.5,
                        "{id:?}: {ink:06x} on {ground:06x}: {ratio:.2}"
                    );
                }
            }
            for (ink, tint) in [
                (l.good, l.good_tint),
                (l.warn, l.warn_tint),
                (l.bad, l.bad_tint),
            ] {
                let chip = over(color(tint), color(l.well));
                let ratio = contrast(color(ink), chip);
                assert!(ratio >= 4.5, "{id:?}: {ink:06x} on its tint: {ratio:.2}");
            }
        }
    }

    /// The Gateway's look is the kit's Fox set, token for token (the file the Admin, the phone and the Glyph's
    /// Gateway theme read), and its marks hold 3:1 on its grounds.
    #[test]
    fn the_fox_look_is_native_kits_fox_set() {
        let fox =
            vulpine_gpui_components::theme::Theme::named("fox").expect("native-kit ships fox");
        let token = |value: &str| -> u32 {
            u32::from_str_radix(value.trim_start_matches('#'), 16).expect("a #rrggbb token")
        };
        let l = PanelLook::Fox.look();
        for (what, ours, theirs) in [
            ("page = color.page", l.page, &fox.color.page),
            ("ground = color.card", l.ground, &fox.color.card),
            ("well = ui.raised", l.well, &fox.ui.raised),
            ("edge = color.border", l.edge, &fox.color.border),
            ("hairline = ui.line", l.hairline, &fox.ui.line),
            ("ink = color.text", l.ink, &fox.color.text),
            (
                "ink_soft = color.text_soft",
                l.ink_soft,
                &fox.color.text_soft,
            ),
            ("quiet = color.muted", l.quiet, &fox.color.muted),
            ("mark = color.hint", l.mark, &fox.color.hint),
            ("mark_soft = ui.edge", l.mark_soft, &fox.ui.edge),
            ("dot = ui.edge", l.dot, &fox.ui.edge),
            ("accent = ui.accent", l.accent, &fox.ui.accent),
            ("accent_ink = ui.sunken", l.accent_ink, &fox.ui.sunken),
            ("good = ui.ok", l.good, &fox.ui.ok),
            ("warn = ui.warn", l.warn, &fox.ui.warn),
            ("bad = ui.bad", l.bad, &fox.ui.bad),
            (
                "accent_tint's hue",
                l.accent_tint & 0xff_ffff,
                &fox.ui.accent,
            ),
            ("good_tint's hue", l.good_tint & 0xff_ffff, &fox.ui.ok),
            ("warn_tint's hue", l.warn_tint & 0xff_ffff, &fox.ui.warn),
            ("bad_tint's hue", l.bad_tint & 0xff_ffff, &fox.ui.bad),
            (
                "series 0 = chart.series[0]",
                l.series_token(0),
                &fox.chart.series[0],
            ),
        ] {
            assert_eq!(ours, token(theirs), "{what}: {ours:06x} vs {theirs}");
        }
        assert_eq!(l.radius, fox.space.radius, "the Gateway's corners");
        for ground in [l.ground, l.well] {
            for mark in [l.mark, l.accent, l.good, l.warn, l.bad] {
                let ratio = contrast(color(mark), color(ground));
                assert!(
                    ratio >= 3.0,
                    "fox: mark {mark:06x} on {ground:06x}: {ratio:.2}"
                );
            }
        }
        assert_eq!(PanelLook::parse("fox"), Some(PanelLook::Fox));
        assert!(
            !PanelLook::ALL.contains(&PanelLook::Fox),
            "Fox is not one of Vigil's looks"
        );
        assert!(!PanelLook::Fox.tile_dashed());
    }

    /// Today's default is unchanged: every look's cards are flat unless a material is named.
    #[test]
    fn every_look_wears_flat_unless_named() {
        for look in PanelLook::EVERY {
            assert_eq!(look.material(), Material::Flat, "{look:?}");
            assert_eq!(CardLook::from(look).material, Material::Flat);
            assert_eq!(look.with_material(Material::Clay).look, look);
        }
    }

    #[test]
    fn looks_parse_by_their_vigil_ids() {
        assert_eq!(PanelLook::parse("field-kit"), Some(PanelLook::FieldKit));
        assert_eq!(PanelLook::parse("porcelain"), Some(PanelLook::Porcelain));
        assert_eq!(PanelLook::parse("neon"), None);
        assert_eq!(PanelLook::default(), PanelLook::Graphite);
        assert!((color(0x215ee0ac).a - 0x21 as f32 / 255.0).abs() < 1e-6);
        assert_eq!(color(0x5ee0ac).a, 1.0);
    }
}
