//! Every look drawn off screen on a headless Metal device, one line per still with its size and an FNV-1a 64 digest of
//! its bytes, so two builds compare byte for byte on one Mac. It names the looks only by the kit's paths
//! (`vulpine_gpui_components::view3d::*`, `vulpine_gpui_looks::effect`), which are the same before and after the looks
//! moved into libs/gpui/gpui-looks, so the very same source runs on both sides:
//!
//! ```text
//! cargo run --release --manifest-path libs/gpui/gpui-components/Cargo.toml --example look_stills --features view3d,effect
//! ```
//!
//! The stills: the palette test card plain; through the dither pass (each pattern and palette), the glyph pass (each
//! mode, ink and block palette), the palette pass (each period palette snapped; posterize, colormaps, a duotone) and
//! the pixel pass (each present on each ground); a dot-matrix board (each dot shape); the HDR orbs through the EDR pass
//! (each fit) and the bloom (each glow), and the foil card (each gamut), read back as floats; and the subtree effect's
//! sentinel values for each look. Nothing on screen, nothing audible, no file written.

use vulpine_gpui_looks::dither::{self, Dither, Pattern, Text};
use vulpine_gpui_looks::edr::Headroom;
use vulpine_gpui_looks::effect::{self, Ascii, Crt};
use vulpine_gpui_looks::palette::{Colormap, Grade as PaletteLook, PeriodPalette, Space};
use vulpine_gpui_looks::passes::bloom::{Bloom, BloomControl, BloomMode, Settings};
use vulpine_gpui_looks::passes::dither_pass::{DitherControl, DitherPass};
use vulpine_gpui_looks::passes::dotmatrix::{
    Board, Dot, DotColors as DotInk, DotMatrix, Layout, Panel,
};
use vulpine_gpui_looks::passes::edr_orbs::Orbs;
use vulpine_gpui_looks::passes::edr_pass::{EdrControl, EdrPass, Fit, SOURCE_FORMAT};
use vulpine_gpui_looks::passes::foil::{Foil, FoilControl, Gamut};
use vulpine_gpui_looks::passes::glyphs::{self, GlyphControl, GlyphMethod, GlyphPass, Ink};
use vulpine_gpui_looks::passes::palette_pass::{
    PaletteControl, PalettePass, Panel as SheetPanel, Sheet,
};
use vulpine_gpui_looks::passes::pixel::{
    Ground, PixelControl, PixelLook, PixelPass, Ramp, Scaling,
};
use vulpine_gpui_looks::passes::test_card::TestCard;
use vulpine_gpui_surface::offscreen::{render, render_float};
use vulpine_gpui_surface::{Gpu, OutputColor, FORMAT};

const SIZE: (u32, u32) = (256, 160);

/// FNV-1a, 64 bits: a stable digest with no dependency.
fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn line(name: &str, size: (u32, u32), digest: u64) {
    println!("still {name} {}x{} fnv1a64={digest:016x}", size.0, size.1);
}

fn card(gpu: &Gpu) -> TestCard {
    TestCard::new(gpu, FORMAT)
}

fn still(gpu: &Gpu, name: &str, scene: &mut dyn vulpine_gpui_surface::Scene3d) {
    let pic = render(gpu, scene, SIZE, 1.0, 0.0).unwrap_or_else(|e| panic!("{name}: {e}"));
    line(name, (pic.width, pic.height), fnv(pic.rgba.iter().copied()));
}

fn still_float(gpu: &Gpu, name: &str, scene: &mut dyn vulpine_gpui_surface::Scene3d) {
    let pic = render_float(gpu, scene, SIZE, 1.0, 0.0).unwrap_or_else(|e| panic!("{name}: {e}"));
    let bytes = pic
        .rgba
        .iter()
        .flat_map(|p| p.iter().flat_map(|c| c.to_bits().to_le_bytes()));
    line(name, (pic.width, pic.height), fnv(bytes));
}

fn main() {
    let gpu = Gpu::headless().expect("a Metal device");

    still(&gpu, "card", &mut card(&gpu));

    for pattern in Pattern::ALL {
        for palette in dither::InkSet::ALL {
            let look = Dither {
                pattern,
                cell_pt: 2.0,
                palette,
                text: Text::Crisp,
            };
            let control = DitherControl::new(Some(look));
            let mut pass = DitherPass::new(&gpu, FORMAT, card(&gpu), control);
            still(
                &gpu,
                &format!("dither-{}-{}", pattern.id(), palette.id()),
                &mut pass,
            );
        }
    }

    let mut glyph_looks = Vec::new();
    for mode in GlyphMethod::ALL {
        glyph_looks.push((
            format!("glyphs-mode-{}", mode.id()),
            glyphs::GlyphStyle::new(Ink::Phosphor).mode(mode),
        ));
    }
    for ink in Ink::ALL {
        glyph_looks.push((
            format!("glyphs-ink-{}", ink.id()),
            glyphs::GlyphStyle::new(ink),
        ));
    }
    for palette in glyphs::BlockColors::ALL {
        glyph_looks.push((
            format!("glyphs-blocks-{}", palette.id()),
            glyphs::GlyphStyle::new(Ink::Source)
                .mode(GlyphMethod::HalfBlock)
                .palette(palette),
        ));
    }
    for (name, look) in glyph_looks {
        let control = GlyphControl::new(Some(look));
        let mut pass = GlyphPass::new(&gpu, FORMAT, card(&gpu), control);
        still(&gpu, &name, &mut pass);
    }

    let snaps: Vec<SheetPanel> = PeriodPalette::ALL
        .iter()
        .map(|p| SheetPanel::of(&PaletteLook::Snap(*p), 32))
        .collect();
    let mut grades = vec![
        SheetPanel::of(
            &PaletteLook::Posterize {
                space: Space::Rgb,
                levels: 4,
            },
            32,
        ),
        SheetPanel::of(
            &PaletteLook::Posterize {
                space: Space::Oklch,
                levels: 4,
            },
            32,
        ),
        SheetPanel::of(
            &PaletteLook::Duotone {
                ground: [0.05, 0.03, 0.1],
                ink: [1.0, 0.55, 0.2],
            },
            32,
        ),
    ];
    for map in Colormap::ALL.iter().take(4) {
        grades.push(SheetPanel::of(
            &PaletteLook::Colormap {
                map: *map,
                steps: 0,
            },
            32,
        ));
    }
    for (name, panels, dither) in [
        ("palette-snaps", snaps.clone(), None),
        ("palette-snaps-bayer4", snaps, Some(Pattern::Bayer4)),
        ("palette-grades", grades, None),
    ] {
        let control = PaletteControl::new(Some(Sheet::new(panels).dither(dither)));
        let mut pass = PalettePass::new(&gpu, FORMAT, card(&gpu), control);
        still(&gpu, name, &mut pass);
    }

    for present in Scaling::ALL {
        for ground in [Ground::Ramp, Ground::Clear] {
            let look = PixelLook {
                present,
                ground,
                ..PixelLook::rows(48)
            };
            let control = PixelControl::new(Some(look), Ramp::ember());
            let mut pass = PixelPass::new(&gpu, FORMAT, card(&gpu), control);
            let ground_word = match ground {
                Ground::Ramp => "ramp",
                Ground::Clear => "clear",
            };
            still(
                &gpu,
                &format!("pixel-{}-{ground_word}", present.id()),
                &mut pass,
            );
        }
    }

    for (word, dot) in [
        ("round", Dot::Round),
        ("square", Dot::Square),
        ("sized", Dot::Sized),
    ] {
        let mut board = Board::new(12, 6);
        for c in 0..12 {
            for r in 0..6 {
                board.set(c, r, ((c * 6 + r) % 7) as f32 / 6.0);
            }
        }
        let mut scene = DotMatrix::new(&gpu, FORMAT);
        scene.set(Layout {
            panels: vec![Panel::new(board, [8.0, 8.0], 12.0, DotInk::amber()).shaped(dot)],
            ..Layout::default()
        });
        still(&gpu, &format!("dotmatrix-{word}"), &mut scene);
    }

    let headroom = Headroom {
        current: 2.0,
        potential: 16.0,
        reference: None,
    };
    for fit in Fit::ALL {
        let control = EdrControl::new(fit, 4.0);
        control.set_headroom(headroom);
        let orbs = Orbs::new(&gpu, SOURCE_FORMAT, &[1.0, 2.0, 4.0]);
        let mut pass = EdrPass::new(&gpu, OutputColor::EdrLinear, orbs, control);
        still_float(&gpu, &format!("edr-{}", fit.id()), &mut pass);
    }

    for glow in BloomMode::ALL {
        let orbs = Orbs::new(&gpu, SOURCE_FORMAT, &[1.0, 2.0, 4.0]);
        let settings = Settings {
            glow,
            ..Settings::default()
        };
        let mut bloom = Bloom::new(&gpu, SOURCE_FORMAT, orbs, BloomControl::new(settings));
        still_float(&gpu, &format!("bloom-{}", glow.id()), &mut bloom);
    }

    for gamut in [Gamut::P3, Gamut::Srgb] {
        let control = FoilControl::new();
        control.set_gamut(gamut);
        control.set_tilt(0.3, -0.2);
        let mut foil = Foil::new(&gpu, SOURCE_FORMAT, control);
        still_float(&gpu, &format!("foil-{}", gamut.id()), &mut foil);
    }

    for (name, look) in [
        (
            "effect-ascii-terminal",
            effect::Look::Ascii(Ascii::TERMINAL),
        ),
        ("effect-ascii-vigil", effect::Look::Ascii(Ascii::VIGIL)),
        ("effect-crt", effect::Look::Crt(Crt::DEFAULT)),
        ("effect-dither", effect::Look::Dither(Dither::new())),
    ] {
        let values = effect::Uniforms::new(&look, 0.75, 0.5, 0.25, 2.0)
            .expect("a look has values")
            .values();
        let bytes = values.iter().flat_map(|v| v.to_bits().to_le_bytes());
        line(name, (values.len() as u32, 1), fnv(bytes));
    }
}
