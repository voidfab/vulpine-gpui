//! The palettes hold their published shape, the colormaps run the way their sources say, the P3 twin keeps lightness
//! and hue, and every look's table agrees with the look.

use super::*;
use crate::lut::Sampling;

/// A fixed spread of source colors (an xorshift, so every run reads the same ones).
fn sources(n: usize) -> Vec<[f32; 3]> {
    let mut state: u32 = 0x1234_5678;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    (0..n).map(|_| [next(), next(), next()]).collect()
}

#[test]
fn the_palettes_have_their_published_sizes_and_snap_to_themselves() {
    let sizes: Vec<usize> = PeriodPalette::ALL
        .iter()
        .map(|p| p.colors().len())
        .collect();
    assert_eq!(sizes, [16, 256, 16, 4, 16, 4]);
    let xterm = PeriodPalette::Xterm256.colors();
    assert_eq!(xterm[16], [0.0, 0.0, 0.0]);
    assert_eq!(xterm[231], [1.0, 1.0, 1.0]);
    assert_eq!(xterm[232], [8.0 / 255.0; 3]);
    assert_eq!(xterm[255], [238.0 / 255.0; 3]);
    for palette in PeriodPalette::ALL {
        for c in palette.colors() {
            assert_eq!(palette.snap(c), c, "{} keeps {c:?}", palette.word());
        }
        assert_eq!(PeriodPalette::parse(palette.id()), Some(palette));
        assert!(!palette.provenance().is_empty());
    }
}

#[test]
fn the_perceptual_maps_rise_in_lightness_and_end_on_their_stops() {
    for (map, table) in [
        (Colormap::Viridis, VIRIDIS),
        (Colormap::Magma, MAGMA),
        (Colormap::Inferno, INFERNO),
    ] {
        let mut last = -1.0;
        for i in 0..=40 {
            let l = lab(map.at(i as f32 / 40.0)).l;
            assert!(l > last, "{}: lightness falls at {i}/40", map.word());
            last = l;
        }
        for (end, t) in [(table[0], 0.0), (table[9], 1.0)] {
            let got = map.at(t);
            let want = hex(end);
            assert!(
                (0..3).all(|c| (got[c] - want[c]).abs() < 2e-3),
                "{}: {got:?} {want:?}",
                map.word()
            );
        }
    }
}

#[test]
fn turbo_runs_dark_blue_to_bright_green_to_dark_red() {
    // The fit is loose at the very ends (its t = 0 is a dark gray); a tenth in, it is the published blue.
    let (start, middle, end) = (
        Colormap::Turbo.at(0.1),
        Colormap::Turbo.at(0.55),
        Colormap::Turbo.at(1.0),
    );
    assert!(start[2] > start[0], "starts blue: {start:?}");
    assert!(middle[1] > 0.8, "bright in the middle: {middle:?}");
    assert!(end[0] > 0.4 && end[0] > 4.0 * end[2], "ends red: {end:?}");
    let dark = lab(Colormap::Turbo.at(0.0)).l;
    assert!(
        lab(middle).l > dark + 0.4 && lab(middle).l > lab(end).l + 0.3,
        "dark at both ends: {dark} {middle:?} {end:?}"
    );
}

#[test]
fn a_cosine_map_is_its_formula() {
    let at0 = Colormap::Rainbow.at(0.0);
    for c in 0..3 {
        let want = (RAINBOW[0][c] + RAINBOW[1][c] * (std::f32::consts::TAU * RAINBOW[3][c]).cos())
            .clamp(0.0, 1.0);
        assert!((at0[c] - want).abs() < 1e-6);
    }
    for map in Colormap::ALL {
        assert_eq!(Colormap::parse(map.id()), Some(map));
        assert!(map.at(f32::NAN).iter().all(|v| (0.0..=1.0).contains(v)));
    }
}

#[test]
fn the_p3_twin_keeps_lightness_and_hue_and_leaves_srgb() {
    // The Cyber Neon inks (VoiceBridge's DESIGN.md accents).
    for ink in [0xedff00, 0xff4d00, 0x6677ff, 0x0bdb00] {
        let srgb = hex(ink);
        let twin = p3_edge(srgb);
        let (a, b) = (lab(srgb).to_oklch(), lab(twin).to_oklch());
        assert!((a.l - b.l).abs() < 2e-3, "{ink:06x}: lightness {a:?} {b:?}");
        let dh = ((a.h - b.h + 540.0) % 360.0 - 180.0).abs();
        assert!(dh < 1.0, "{ink:06x}: hue {a:?} {b:?}");
        assert!(b.c > a.c + 0.01, "{ink:06x}: more chroma {a:?} {b:?}");
        assert!(
            color::in_p3(lab(twin)),
            "{ink:06x}: on P3's edge, not past it"
        );
        assert!(
            twin.iter().any(|v| !(-1e-3..=1.0 + 1e-3).contains(v)),
            "{ink:06x}: past sRGB {twin:?}"
        );
    }
    assert_eq!(
        p3_edge([0.5, 0.5, 0.5]),
        [0.5, 0.5, 0.5],
        "a gray stays gray"
    );
}

#[test]
fn posterize_and_bands_make_the_counts_they_name() {
    let rgb4 = Grade::Posterize {
        space: Space::Rgb,
        levels: 4,
    };
    let mut seen: Vec<[u32; 3]> = sources(4000)
        .into_iter()
        .map(|c| rgb4.apply(c).map(|v| (v * 3.0).round() as u32))
        .collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 64);
    let mut bands: Vec<u32> = (0..=100)
        .map(|i| (band(i as f32 / 100.0, 8) * 7.0).round() as u32)
        .collect();
    bands.dedup();
    assert_eq!(bands, (0..8).collect::<Vec<_>>());
    assert_eq!(band(0.37, 0), 0.37);
}

#[test]
fn a_duotone_runs_from_its_ground_to_its_ink() {
    let (ground, ink) = ([0.0, 0.0, 0.0], hex(0xffb000));
    let look = Grade::Duotone { ground, ink };
    let black = look.apply([0.0; 3]);
    let white = look.apply([1.0; 3]);
    assert!(black.iter().all(|v| v.abs() < 1e-3), "{black:?}");
    assert!(
        (0..3).all(|c| (white[c] - ink[c]).abs() < 2e-3),
        "{white:?}"
    );
}

#[test]
fn each_tables_sampling_and_step_suit_its_look() {
    let smooth = Grade::Colormap {
        map: Colormap::Magma,
        steps: 0,
    };
    let banded = Grade::Colormap {
        map: Colormap::Magma,
        steps: 8,
    };
    assert_eq!(smooth.sampling(), Sampling::Trilinear);
    assert_eq!(smooth.dither_step(), 0.0);
    assert_eq!(banded.sampling(), Sampling::Nearest);
    assert_eq!(banded.dither_step(), 1.0 / 8.0);
    assert_eq!(
        Grade::Snap(PeriodPalette::Cga).sampling(),
        Sampling::Nearest
    );
    let gb = Grade::Snap(PeriodPalette::GameBoy).dither_step();
    let xt = Grade::Snap(PeriodPalette::Xterm256).dither_step();
    assert!(
        gb > xt && xt > 0.0,
        "four colors step further than 256: {gb} {xt}"
    );
    assert_eq!(Grade::Identity.word(), "source");
    assert_eq!(banded.word(), "magma 8 steps");
}

/// The 32^3 table against the look it bakes, over 20,000 sources. The identity is exact; a smooth colormap uses a
/// lightness row, including in the shadows; a snap lands on the same entry nearly everywhere (it
/// differs only where a source sits near the line between two entries).
#[test]
fn a_32_cubed_table_reproduces_its_look() {
    let probe = sources(20_000);
    for (look, worst_at_most, mean_at_most) in [
        (Grade::Identity, 1e-5, 1e-6),
        (
            Grade::Colormap {
                map: Colormap::Viridis,
                steps: 0,
            },
            1.0 / 255.0,
            1.0 / 255.0,
        ),
    ] {
        let lut = look.bake(32);
        let errors: Vec<f32> = probe
            .iter()
            .map(|c| {
                let (a, b) = (lut.sample(*c, look.sampling()), look.apply(*c));
                (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max)
            })
            .collect();
        let worst = errors.iter().copied().fold(0.0, f32::max);
        let mean = errors.iter().sum::<f32>() / errors.len() as f32;
        println!(
            "{}: the baked table is off by {:.2} bytes on average, {:.2} at worst",
            look.word(),
            mean * 255.0,
            worst * 255.0
        );
        assert!(
            worst <= worst_at_most && mean <= mean_at_most,
            "{}: {worst} {mean}",
            look.word()
        );
    }
    for palette in [
        PeriodPalette::Ansi16,
        PeriodPalette::Cga,
        PeriodPalette::GameBoy,
        PeriodPalette::Fox,
    ] {
        let look = Grade::Snap(palette);
        let lut = look.bake(32);
        let same = probe
            .iter()
            .filter(|c| lut.sample(**c, Sampling::Nearest) == look.apply(**c))
            .count();
        let share = same as f32 / probe.len() as f32;
        println!(
            "{}: the 32^3 table agrees on {:.2} %",
            palette.word(),
            share * 100.0
        );
        assert!(share > 0.93, "{}: {share}", palette.word());
    }
}

#[test]
fn smooth_colormaps_stay_within_one_byte_through_black() {
    for map in Colormap::ALL {
        let grade = Grade::Colormap { map, steps: 0 };
        let lut = grade.bake(32);
        let mut worst = 0.0_f32;
        for r in 0..=12 {
            for g in 0..=12 {
                for b in 0..=12 {
                    let rgb = [r, g, b].map(|v| v as f32 / 255.0);
                    let want = grade.apply(rgb);
                    let got = lut.sample(rgb, grade.sampling());
                    for i in 0..3 {
                        worst = worst.max((got[i] - want[i]).abs());
                    }
                }
            }
        }
        println!("{map:?} worst near black: {:.4} bytes", worst * 255.0);
        assert!(
            worst < 1.0 / 255.0,
            "{map:?} off by {} bytes",
            worst * 255.0
        );
    }
}

#[test]
fn terminal_files_are_complete_and_snap_only_to_their_own_inks() {
    let mut text = String::from("system: base16\nname: Test\npalette:\n");
    for (i, rgb) in NORD.iter().enumerate().rev() {
        text.push_str(&format!("  base{i:02X}: '#{rgb:06X}' # slot\n"));
    }
    let palette = Base16::parse(&text).unwrap();
    assert_eq!(palette.colors(), &NORD);
    assert_eq!(palette.bake(8), Grade::Snap(PeriodPalette::Nord).bake(8));
    for bad in [
        text.replace("base0A", "base0b"),
        text.replace("base00", "other"),
        text.replace('#', "#X"),
        text.replace("base01", "base10"),
    ] {
        assert!(Base16::parse(&bad).is_err());
    }
    let file = std::env::temp_dir().join(format!("palette-{}-test.yaml", std::process::id()));
    std::fs::write(&file, text).unwrap();
    let loaded = PaletteFile::read(&file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(loaded.sampling, Sampling::Nearest);
    assert!(loaded.lut.table().iter().all(|c| NORD.map(hex).contains(c)));
}

#[test]
fn lightness_rows_export_cubes_without_changing_their_native_sampling() {
    for steps in [0, 2, 7, 32] {
        let grade = Grade::Colormap {
            map: Colormap::Magma,
            steps,
        };
        let lut = grade.bake(5);
        let original = lut.clone();
        assert_eq!(lut.lightness().unwrap().entries().len(), 256);
        assert_eq!(
            Lut::parse_cube(&lut.to_cube("map")).unwrap().table().len(),
            125
        );
        assert_eq!(original, lut);
        for rgb in sources(1000) {
            let got = lut.sample(rgb, grade.sampling());
            let want = grade.apply(rgb);
            assert!(
                (0..3).all(|i| (got[i] - want[i]).abs() < 1.0 / 255.0),
                "{steps}: {rgb:?} {got:?} {want:?}"
            );
        }
    }
}

/// Count just the bake, not Metal upload or a frame. The old RGB cube uses
/// the same map and source encoding as the row. The timing is a diagnostic,
/// not a relative-time assertion on shared build machines.
#[test]
fn palette_bake_cost_and_texel_budget() {
    use std::{hint::black_box, time::Instant};
    let grade = Grade::Colormap {
        map: Colormap::Viridis,
        steps: 0,
    };
    let timed = |bake: &dyn Fn() -> Lut| {
        let mut samples = [0u128; 7];
        for micros in &mut samples {
            let start = Instant::now();
            black_box(bake());
            *micros = start.elapsed().as_micros();
        }
        samples.sort_unstable();
        samples[3]
    };
    let cube_us = timed(&|| Lut::from_fn(32, |rgb| grade.apply(rgb)));
    let row_us = timed(&|| grade.bake(32));
    let lut = grade.bake(32);
    let bytes = std::mem::size_of_val(lut.lightness().unwrap().entries());
    assert_eq!(bytes, 3072);
    println!(
        "viridis bake median of 7: cube {cube_us} µs, row {row_us} µs; RGB32F row {bytes} bytes"
    );
}

#[test]
fn a_scheme_may_hold_keys_that_only_start_like_a_slot() {
    let mut text = String::from("baseline: 3\nbase: dark\n");
    for (i, rgb) in NORD.iter().enumerate() {
        text.push_str(&format!("base{i:02X}: '{rgb:06X}'\n"));
    }
    assert_eq!(Base16::parse(&text).unwrap().colors(), &NORD);
    // a slot with a digit too few or too many is a typo, said with its line, not a key to skip
    for typo in ["base0", "base00A", "base0ff"] {
        let e = Base16::parse(&text.replace("base0F", typo)).unwrap_err();
        assert_eq!(format!("{e:?}"), "InvalidSlot(18)", "{typo}");
    }
    // a sign is no digit of a slot
    assert!(Base16::parse(&text.replace("base0F", "base+f")).is_err());
}
