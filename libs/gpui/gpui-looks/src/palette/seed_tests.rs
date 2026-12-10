//! The HCT port held to upstream's own output (every role of the 416 schemes in `fixtures/mcu-schemes.json`, made by
//! running material-color-utilities' TypeScript at its pinned commit), and the twelve roles held to their contrast
//! floors.

use super::mcu::contrast::ratio_of_tones;
use super::mcu::utils::lstar_from_argb;
use super::mcu::{DynamicRole, DynamicScheme, Hct, SpecVersion, Variant};
use super::*;

const FIXTURE: &str = include_str!("../../fixtures/mcu-schemes.json");

/// The string value of `"key":"..."` in one fixture line.
fn text<'a>(line: &'a str, key: &str) -> &'a str {
    let tag = format!("\"{key}\":\"");
    let start = line.find(&tag).unwrap_or_else(|| panic!("{key} in {line}")) + tag.len();
    let end = line[start..].find('"').unwrap() + start;
    &line[start..end]
}

/// The bare value of `"key":value` (a number or a bool) in one fixture line.
fn bare<'a>(line: &'a str, key: &str) -> &'a str {
    let tag = format!("\"{key}\":");
    let start = line.find(&tag).unwrap_or_else(|| panic!("{key} in {line}")) + tag.len();
    let end = line[start..].find([',', '}']).unwrap() + start;
    &line[start..end]
}

/// The names in `"key":["a","b",...]`.
fn names(meta: &str, key: &str) -> Vec<String> {
    let tag = format!("\"{key}\":[");
    let start = meta.find(&tag).unwrap() + tag.len();
    let end = meta[start..].find(']').unwrap() + start;
    meta[start..end]
        .split(',')
        .map(|name| name.trim_matches('"').to_owned())
        .collect()
}

fn role(name: &str) -> DynamicRole {
    DynamicRole::ALL
        .into_iter()
        .find(|role| role.name() == name)
        .unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn every_role_of_every_fixture_scheme_matches_upstream() {
    let mut lines = FIXTURE.lines();
    let meta = lines.next().unwrap();
    let base = names(meta, "roles");
    let extra = names(meta, "roles_2025_extra");
    let rows: Vec<&str> = lines.filter(|l| l.starts_with("{\"seed\"")).collect();
    assert_eq!(rows.len(), 416);
    let (mut compared, mut mismatches) = (0, Vec::new());
    for row in rows {
        let seed = u32::from_str_radix(text(row, "seed"), 16).unwrap();
        let variant = match text(row, "variant") {
            "monochrome" => Variant::Monochrome,
            "neutral" => Variant::Neutral,
            "tonal-spot" => Variant::TonalSpot,
            "vibrant" => Variant::Vibrant,
            "expressive" => Variant::Expressive,
            "fidelity" => Variant::Fidelity,
            "content" => Variant::Content,
            "rainbow" => Variant::Rainbow,
            "fruit-salad" => Variant::FruitSalad,
            other => panic!("{other}"),
        };
        let spec = if text(row, "spec") == "2025" {
            SpecVersion::Spec2025
        } else {
            SpecVersion::Spec2021
        };
        let dark = bare(row, "dark") == "true";
        let contrast: f64 = bare(row, "contrast").parse().unwrap();
        let dynamic = DynamicScheme::new(
            Hct::from_argb(0xff00_0000 | seed),
            variant,
            dark,
            contrast,
            spec,
        );
        let list = base
            .iter()
            .chain(extra.iter().filter(|_| spec == SpecVersion::Spec2025));
        for (name, expected) in list.zip(text(row, "colors").split(' ')) {
            let actual = format!("{:06x}", dynamic.argb(role(name)) & 0xff_ffff);
            compared += 1;
            if actual != expected {
                mismatches.push(format!(
                    "{seed:06x} {variant:?} {spec:?} dark={dark} contrast={contrast} {name}: {actual}, upstream {expected}"
                ));
            }
        }
    }
    assert!(compared > 20_000, "{compared}");
    assert!(
        mismatches.is_empty(),
        "{} of {compared} differ, first: {:#?}",
        mismatches.len(),
        &mismatches[..mismatches.len().min(20)]
    );
}

#[test]
fn tone_solves_hue_chroma_and_l_star() {
    for hue in (0..360).step_by(15) {
        for l_star in [10., 30., 50., 70., 90.] {
            let [r, g, b] = tone(f64::from(hue), 36., l_star);
            let argb = 0xff00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
            assert!(
                (lstar_from_argb(argb) - l_star).abs() < 0.6,
                "hue {hue} L* {l_star}: {}",
                lstar_from_argb(argb)
            );
        }
    }
    assert_eq!(tone(0., 0., 100.), [255, 255, 255]);
    assert_eq!(tone(0., 0., 0.), [0, 0, 0]);
}

fn l_star([r, g, b]: Rgb) -> f64 {
    lstar_from_argb(0xff00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b))
}

fn ratio(a: Rgb, b: Rgb) -> f64 {
    ratio_of_tones(l_star(a), l_star(b))
}

#[test]
fn every_seed_holds_its_floors_light_and_dark_at_every_contrast() {
    for rgb in [0x2f6fde, 0xe8742c, 0x2e9e5b, 0x6750a4, 0x000000, 0xffffff] {
        for dark in [false, true] {
            let mut last_text = 0.;
            for contrast in [-1., 0., 0.5, 1.] {
                let seed = Seed::new(rgb).dark(dark).contrast(contrast);
                let p = scheme(&seed);
                let text = ratio(p.text, p.ground);
                // The text curve is 4.5 at -1 and 0, 7 at 0.5, 11 at 1.
                let floor = if contrast < 0.5 { 4.5 } else { 7. };
                assert!(text >= floor - 0.05, "{seed:?}: text {text}");
                assert!(
                    text >= last_text - 0.05,
                    "{seed:?}: text falls as contrast rises"
                );
                last_text = text;
                assert!(ratio(p.on_accent, p.accent) >= 4.45, "{seed:?}: on accent");
                let accent_floor = if contrast < 0.5 { 3. } else { 4.5 };
                for (name, c) in [("ok", p.ok), ("warn", p.warn), ("info", p.info)] {
                    assert!(
                        ratio(c, p.ground) >= accent_floor - 0.05,
                        "{seed:?}: {name} {}",
                        ratio(c, p.ground)
                    );
                }
                assert_eq!(l_star(p.ground) < 50., dark, "{seed:?}: the ground's side");
            }
        }
    }
}

#[test]
fn the_states_turn_toward_the_seed_and_keep_their_meaning() {
    let hue = |c: Rgb| {
        Hct::from_argb(0xff00_0000 | u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]))
            .hue()
    };
    let near = |a: f64, b: f64| {
        let d = (a - b).rem_euclid(360.);
        d.min(360. - d)
    };
    let base_ok = Hct::from_argb(0xff00_0000 | BASELINE_OK).hue();
    for rgb in [0x2f6fde, 0xe8742c, 0x2e9e5b] {
        let seed_hue = Hct::from_argb(0xff00_0000 | rgb).hue();
        let p = scheme(&Seed::new(rgb));
        let moved = near(hue(p.ok), base_ok);
        assert!(moved <= 15.5, "{rgb:06x}: ok moved {moved}");
        assert!(
            near(hue(p.ok), seed_hue) <= near(base_ok, seed_hue) + 0.5,
            "{rgb:06x}: ok turns toward the seed"
        );
    }
    // Light and dark of one seed are different palettes; the same seed twice is the same one.
    let light = scheme(&Seed::new(0x2f6fde));
    assert_ne!(light, scheme(&Seed::new(0x2f6fde).dark(true)));
    assert_eq!(light, scheme(&Seed::new(0x2f6fde)));
    assert_eq!(light.roles().map(|(name, _)| name), Palette12::NAMES);
}
