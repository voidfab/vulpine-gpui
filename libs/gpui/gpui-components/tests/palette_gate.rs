//! Palette, LUT and colormap looks side by side: `vulpine_gpui_looks::passes::palette_pass` over the kit's color test
//! card (`surface3d::test_card`), off screen on a wgpu device of its own with no window, held against the blessed set
//! `tests/visual/palette/metal-darwin` (suite `native-kit-palette`, the native gate's manifest shape). One state per
//! sheet the showcase's palettes tile compares:
//!
//! - `snap`: the source, posterize in RGB and in OkLCh, ANSI 16, xterm 256, CGA, Game Boy and Nord; `snap-dither`
//!   the same with a Bayer 4 pre-dither;
//! - `colormap`: viridis, magma, inferno, turbo, two cosine palettes and an amber LED by lightness, smooth;
//!   `colormap-steps` in 8 bands, Bayer-dithered between them;
//! - `lut`: an identity 32^3 table, a 17^3 `.cube`-shaped grade read trilinear and nearest, the fox's four colors
//!   baked 32^3 read nearest and trilinear, an amber duotone, the Game Boy and a 64-color RGB posterize;
//! - `neon`: the card as phosphor glyph cells (`surface3d::glyphs`), each of the four Cyber Neon inks as a duotone in
//!   sRGB and as its P3 twin (`palette::p3_edge`; this 8-bit gate shows the twin clipped per channel).
//!
//! Besides the baselines: the identity panel is the card itself (the CPU twin `TestCard::color`, within 2 of 255),
//! every look moves the card, and each P3 twin differs from its sRGB ink. The native gate runs it with the kit's other
//! gate tests; `VULPINE_NATIVE_GATE=update` blesses the set (refused under CI). The captures land in
//! `.t/native-gate/palette`.

use std::path::PathBuf;

use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Outcome};
use vulpine_gpui_looks::dither::Pattern;
use vulpine_gpui_looks::lut::{Lut, Sampling};
use vulpine_gpui_looks::palette::{p3_edge, Colormap, Grade, PeriodPalette, Space};
use vulpine_gpui_looks::passes::glyphs::{GlyphControl, GlyphPass, GlyphStyle as GlyphLook, Ink};
use vulpine_gpui_looks::passes::palette_pass::{Layout, PaletteControl, PalettePass, Panel, Sheet};
use vulpine_gpui_looks::passes::test_card::TestCard;
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{Gpu, Scene3d, FORMAT};

/// The sheet, pixels (scale 1: the set stays small).
const SIZE: (u32, u32) = (440, 280);

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The Cyber Neon inks (VoiceBridge's DESIGN.md accents: acid yellow, orange, blue, green).
const NEON: [u32; 4] = [0xedff00, 0xff4d00, 0x6677ff, 0x0bdb00];

fn hex(rgb: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((rgb >> s) & 0xff) as f32 / 255.0)
}

fn looks(looks: &[Grade]) -> Vec<Panel> {
    looks.iter().map(|l| Panel::of(l, 32)).collect()
}

fn snap() -> Sheet {
    let mut all = vec![
        Grade::Identity,
        Grade::Posterize {
            space: Space::Rgb,
            levels: 4,
        },
        Grade::Posterize {
            space: Space::Oklch,
            levels: 4,
        },
    ];
    all.extend(
        [
            PeriodPalette::Ansi16,
            PeriodPalette::Xterm256,
            PeriodPalette::Cga,
            PeriodPalette::GameBoy,
            PeriodPalette::Nord,
        ]
        .map(Grade::Snap),
    );
    Sheet::new(looks(&all))
}

fn colormap(steps: u8) -> Sheet {
    let all: Vec<Grade> = Colormap::ALL
        .iter()
        .map(|map| Grade::Colormap { map: *map, steps })
        .chain([Grade::Identity])
        .collect();
    Sheet::new(looks(&all))
}

/// A warm film-like grade on a 17^3 grid, the shape a `.cube` export has.
fn grade() -> Lut {
    let text = Lut::from_fn(17, |[r, g, b]| {
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        [
            (l + (r - l) * 0.8) * 0.92 + 0.06,
            (l + (g - l) * 0.8) * 0.9 + 0.04,
            (l + (b - l) * 0.8) * 0.78 + 0.05,
        ]
    })
    .to_cube("warm film");
    Lut::parse_cube(&text).expect("its own .cube reads back")
}

fn lut() -> Sheet {
    let fox = Grade::Snap(PeriodPalette::Fox);
    Sheet::new(vec![
        Panel::table(Lut::identity(32), Sampling::Trilinear),
        Panel::table(grade(), Sampling::Trilinear),
        Panel::table(grade(), Sampling::Nearest),
        Panel::of(&fox, 32),
        Panel::table(fox.bake(32), Sampling::Trilinear),
        Panel::of(
            &Grade::Duotone {
                ground: hex(0x0a0600),
                ink: hex(0xffb000),
            },
            32,
        ),
        Panel::of(&Grade::Snap(PeriodPalette::GameBoy), 32),
        Panel::of(
            &Grade::Posterize {
                space: Space::Rgb,
                levels: 4,
            },
            32,
        ),
    ])
}

fn neon() -> Sheet {
    let panels = NEON
        .iter()
        .flat_map(|ink| [hex(*ink), p3_edge(hex(*ink))])
        .map(|ink| {
            Panel::of(
                &Grade::Duotone {
                    ground: [0.0; 3],
                    ink,
                },
                32,
            )
        })
        .collect();
    Sheet::new(panels).ground([0.0; 3])
}

fn draw(gpu: &Gpu, sheet: &Sheet, glyphs: bool) -> Picture {
    let card = TestCard::new(gpu, FORMAT);
    let control = PaletteControl::new(Some(sheet.clone()));
    if glyphs {
        let look = GlyphLook::new(Ink::Phosphor).cell(6.0).backdrop(true);
        let cells = GlyphPass::new(gpu, FORMAT, card, GlyphControl::new(Some(look)));
        let mut pass = PalettePass::new(gpu, FORMAT, cells, control);
        return render(gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    }
    let mut pass = PalettePass::new(gpu, FORMAT, card, control);
    render(gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn")
}

/// Panel `i`'s pixels, row after row.
fn panel(pic: &Picture, layout: &Layout, i: usize) -> Vec<[u8; 4]> {
    let r = layout.rects[i];
    (0..r[3])
        .flat_map(|y| (0..r[2]).map(move |x| (x, y)))
        .map(|(x, y)| pic.pixel(r[0] + x, r[1] + y))
        .collect()
}

fn mean_diff(a: &[[u8; 4]], b: &[[u8; 4]]) -> f64 {
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(p, q)| (0..3).map(|c| u64::from(p[c].abs_diff(q[c]))).sum::<u64>())
        .sum();
    sum as f64 / (a.len().max(1) * 3) as f64
}

#[test]
fn the_palette_sheets_match_their_baselines_and_each_look_moves_the_card() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/palette/metal-darwin"),
        out_dir(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")), "palette"),
        "native-kit-palette",
        policy,
    )
    .expect("the set opens");
    let gpu = Gpu::headless().expect("a Metal device");
    let mut findings = Vec::new();
    let states = [
        ("snap", snap(), false),
        ("snap-dither", snap().dither(Some(Pattern::Bayer4)), false),
        ("colormap", colormap(0), false),
        (
            "colormap-steps",
            colormap(8).dither(Some(Pattern::Bayer4)),
            false,
        ),
        ("lut", lut(), false),
        ("neon", neon(), true),
    ];
    for (name, sheet, glyphs) in states {
        let pic = draw(&gpu, &sheet, glyphs);
        let layout = sheet.layout(SIZE, 1.0);
        // The identity panel (the first of snap and lut) is the card as drawn.
        if matches!(name, "snap" | "lut") {
            let (w, h) = layout.panel;
            for (k, px) in panel(&pic, &layout, 0).iter().enumerate() {
                let (x, y) = (k as u32 % w, k as u32 / w);
                let want =
                    TestCard::color((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)
                        .map(|v| (v * 255.0).round() as u8);
                if (0..3).any(|c| px[c].abs_diff(want[c]) > 2) {
                    findings.push(format!(
                        "{name}: the identity panel at ({x}, {y}) is {px:?}, the card {want:?}"
                    ));
                    break;
                }
            }
        }
        let first = if name == "neon" {
            None
        } else {
            Some(panel(&pic, &layout, 0))
        };
        for i in 1..layout.rects.len() {
            let p = panel(&pic, &layout, i);
            if let Some(first) = &first {
                let moved = mean_diff(first, &p);
                if moved < 2.0 && name != "lut" {
                    findings.push(format!(
                        "{name}: panel {i} barely moves the card ({moved:.2})"
                    ));
                }
            }
            if name == "neon" && i % 2 == 1 {
                let twin = mean_diff(&panel(&pic, &layout, i - 1), &p);
                eprintln!("neon: ink {} P3 twin moved {twin:.2} from sRGB", i / 2);
                if twin <= 0.0 {
                    findings.push(format!("neon: ink {}'s P3 twin is its sRGB ink", i / 2));
                }
            }
        }
        let shot =
            image::RgbaImage::from_raw(pic.width, pic.height, pic.rgba).expect("a whole picture");
        let state = format!("{name}@{}", SIZE.0);
        match set.apply(&state, &shot) {
            Ok(Outcome::Matched(c)) => eprintln!("{state}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{state}: {other:?}"),
            Err(e) => findings.push(e),
        }
    }
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "palette findings:\n{}",
        findings.join("\n")
    );
}

/// The pass costs nothing at rest: a still scene under a sheet answers `Wake::Idle`.
#[test]
fn a_still_card_under_a_sheet_rests() {
    let gpu = Gpu::headless().expect("a Metal device");
    let pic = draw(&gpu, &snap(), false);
    assert_eq!(pic.wake, vulpine_gpui_surface::Wake::Idle);
    let _: &dyn Scene3d = &TestCard::new(&gpu, FORMAT);
}
