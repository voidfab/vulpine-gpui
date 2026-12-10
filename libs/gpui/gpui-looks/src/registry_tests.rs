//! The registry: unique ids, schemas whose defaults and presets sit inside them, every frame look's whole shader
//! (prelude and source) parsed and validated by naga, a style for each of the top families, and the schema held to
//! the Rust values it names.

use std::collections::HashSet;

use super::{find, of_family, Family, Surface, PRELUDE, STYLES};

fn validate(label: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{label}: {}", e.emit_to_string(source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{label}: {}", e.emit_to_string(source)));
}

#[test]
fn ids_are_unique_and_found() {
    let mut seen = HashSet::new();
    for s in STYLES {
        assert!(seen.insert(s.id), "{} twice", s.id);
        assert_eq!(find(s.id).map(|f| f.id), Some(s.id));
        assert!(!s.label.is_empty() && !s.note.is_empty(), "{}", s.id);
    }
    assert!(find("no-such-look").is_none());
}

#[test]
fn schemas_hold_their_defaults_and_presets() {
    for s in STYLES {
        let mut keys = HashSet::new();
        for p in s.params {
            assert!(keys.insert(p.key), "{}: {} twice", s.id, p.key);
            assert!(p.min < p.max && p.step > 0.0, "{}: {}", s.id, p.key);
            assert!(
                (p.min..=p.max).contains(&p.default),
                "{}: {} default {}",
                s.id,
                p.key,
                p.default
            );
        }
        for c in s.choices {
            assert!(keys.insert(c.key), "{}: {} twice", s.id, c.key);
            assert!(c.options.contains(&c.default), "{}: {}", s.id, c.key);
        }
        let mut presets = HashSet::new();
        for preset in s.presets {
            assert!(presets.insert(preset.id), "{}: {} twice", s.id, preset.id);
            for (key, value) in preset.params {
                let def = s.param(key).unwrap_or_else(|| panic!("{}: {}", s.id, key));
                assert!((def.min..=def.max).contains(value), "{}: {key}", s.id);
                assert_eq!(s.value(Some(preset.id), key), Some(*value));
            }
            for (key, word) in preset.choices {
                let def = s.choice(key).unwrap_or_else(|| panic!("{}: {}", s.id, key));
                assert!(def.options.contains(word), "{}: {key} {word}", s.id);
                assert_eq!(s.word(Some(preset.id), key), Some(*word));
            }
        }
    }
}

#[test]
fn every_frame_look_is_a_valid_shader_after_the_prelude() {
    validate("the prelude", PRELUDE);
    for s in STYLES {
        match s.surface {
            Surface::Frame => {
                let whole = s.wgsl().expect("a frame look has WGSL");
                assert!(whole.starts_with(PRELUDE), "{}", s.id);
                assert!(!whole.contains("__WHITE_NITS__"), "{}", s.id);
                validate(s.id, &whole);
            }
            Surface::Subtree => assert!(s.wgsl().is_none(), "{}", s.id),
        }
    }
}

#[test]
fn each_top_family_has_a_style() {
    for family in Family::TOP {
        assert!(of_family(family).next().is_some(), "{}", family.word());
    }
}

#[test]
fn the_dither_schema_is_the_dither_rules_defaults() {
    use crate::dither::{Dither, InkSet, Pattern, CELL_MAX_PT, CELL_MIN_PT};
    let d = Dither::new();
    for id in ["dither", "dither-subtree"] {
        let s = find(id).expect("dither");
        let cell = s.param("cell_pt").expect("cell");
        assert_eq!(
            (cell.min, cell.max, cell.default),
            (CELL_MIN_PT, CELL_MAX_PT, d.cell_pt)
        );
        assert_eq!(
            s.choice("pattern").map(|c| c.options.to_vec()),
            Some(Pattern::ALL.map(Pattern::id).to_vec())
        );
        assert_eq!(s.word(None, "pattern"), Some(d.pattern.id()));
        assert_eq!(
            s.choice("palette").map(|c| c.options.to_vec()),
            Some(InkSet::ALL.map(InkSet::id).to_vec())
        );
        assert_eq!(s.word(None, "palette"), Some(d.palette.id()));
        assert_eq!(s.word(None, "text"), Some("crisp"));
        assert_eq!(d.text, crate::dither::Text::Crisp);
    }
}

#[cfg(feature = "effect")]
#[test]
fn the_subtree_schemas_are_the_effects_presets() {
    use crate::effect::{Ascii, Crt};
    let ascii = find("ascii-subtree").expect("ascii");
    for (id, a) in [("vigil", Ascii::VIGIL), ("terminal", Ascii::TERMINAL)] {
        let v = |key| ascii.value(Some(id), key).expect(key);
        assert_eq!(
            [
                v("cell"),
                v("tint"),
                v("curve"),
                v("scanlines"),
                v("threshold")
            ],
            [a.cell, a.tint, a.curve, a.scanlines, a.threshold],
            "{id}"
        );
    }
    let v = |key| ascii.value(None, key).expect(key);
    let a = Ascii::VIGIL;
    assert_eq!(
        [
            v("cell"),
            v("tint"),
            v("curve"),
            v("scanlines"),
            v("threshold")
        ],
        [a.cell, a.tint, a.curve, a.scanlines, a.threshold],
        "the defaults are Vigil's"
    );
    let crt = find("crt-subtree").expect("crt");
    let v = |key| crt.value(None, key).expect(key);
    let c = Crt::DEFAULT;
    assert_eq!(
        [
            v("scanlines"),
            v("curvature"),
            v("aberration"),
            v("vignette"),
            v("glow")
        ],
        [c.scanlines, c.curvature, c.aberration, c.vignette, c.glow]
    );
}

/// The beam's schema is the rules' own: the judged line counts are in range, the defaults are `crt::Beam::new`'s and
/// the feed's words are `crt::Feed`'s still presets.
#[test]
fn the_crt_beam_schema_is_the_crt_rules_defaults() {
    use crate::crt::{self, Beam};
    let s = find("crt-beam").expect("crt-beam");
    assert_eq!((s.family, s.surface), (Family::Crt, Surface::Frame));
    let lines = s.param("lines").expect("lines");
    assert_eq!((lines.min, lines.max), (crt::LINES_MIN, crt::LINES_MAX));
    for judged in crt::LINES {
        assert!((lines.min..=lines.max).contains(&(judged as f32)));
    }
    let beam = Beam::new(lines.default as u32);
    assert_eq!(s.value(None, "hard_scan"), Some(beam.hard_scan));
    assert_eq!(s.value(None, "hard_pix"), Some(beam.hard_pix));
    assert_eq!(s.word(None, "mask"), Some("off"));
    assert!(!beam.mask);
    // The feeds a look offers are the still ones: one that drops sync never rests.
    let still: Vec<&str> = crt::Feed::WORDS
        .iter()
        .filter(|(_, feed)| feed.is_none_or(|f| !f.drops()))
        .map(|(word, _)| *word)
        .collect();
    assert_eq!(s.choice("feed").map(|c| c.options.to_vec()), Some(still));
    assert_eq!(
        of_family(Family::Crt).count(),
        3,
        "the beam, the phosphor and the subtree CRT"
    );
}

/// The sketch's fill words are rough's fill styles, in its picker's order.
#[test]
fn the_sketch_schema_is_the_rough_rules() {
    use crate::rough::FillStyle;
    let s = find("sketch").expect("sketch");
    assert_eq!((s.family, s.surface), (Family::Sketch, Surface::Subtree));
    assert_eq!(
        s.choice("fill").map(|c| c.options.to_vec()),
        Some(FillStyle::ALL.map(FillStyle::key).to_vec())
    );
    assert_eq!(
        s.value(None, "roughness"),
        Some(crate::rough::Rough::new(1).roughness as f32)
    );
}

/// The mosh pass's shader (no registry look: it is a hand-over) parses and validates on every target too.
#[test]
fn the_mosh_shader_is_valid() {
    validate("mosh", crate::wgsl::MOSH);
    validate("ghost", crate::wgsl::GHOST);
}

/// The phosphor's schema is `crate::ghost`'s: its range ends at the most persistence a trail keeps, its default and
/// presets are the rule's own phosphors.
#[test]
fn the_phosphor_schema_is_the_ghost_rules() {
    use crate::ghost::{Ghost, MAX_PERSISTENCE};
    let s = find("phosphor").expect("phosphor");
    assert_eq!((s.family, s.surface), (Family::Crt, Surface::Frame));
    let p = s.param("persistence").expect("persistence");
    assert_eq!((p.min, p.max), (0.0, MAX_PERSISTENCE));
    assert_eq!(
        s.value(None, "persistence"),
        Some(Ghost::DEFAULT.persistence)
    );
    assert_eq!(
        s.value(Some("short"), "persistence"),
        Some(Ghost::SHORT.persistence)
    );
    assert_eq!(
        s.value(Some("long"), "persistence"),
        Some(Ghost::LONG.persistence)
    );
}

#[cfg(all(feature = "passes", target_os = "macos"))]
/// The glow's schema is the code's own: the default resolve (the glow at gpui-maps' numbers) and its choices.
#[test]
fn the_glow_schema_is_the_resolves_own() {
    use crate::glow::{GlowResolve, Resolve};
    let g = find("glow").expect("glow");
    let Resolve::Glow(GlowResolve {
        exposure,
        desaturate,
    }) = Resolve::default()
    else {
        panic!("the default resolve is the glow");
    };
    assert_eq!(g.value(None, "exposure"), Some(exposure));
    assert_eq!(g.value(None, "desaturate"), Some(desaturate));
    assert_eq!(g.word(None, "resolve"), Some(Resolve::default().id()));
    assert_eq!(
        g.choice("resolve").map(|c| c.options.to_vec()),
        Some(Resolve::ALL.map(Resolve::id).to_vec())
    );
    assert_eq!(g.word(Some("cut"), "resolve"), Some(Resolve::Clip.id()));
}

#[cfg(all(feature = "passes", target_os = "macos"))]
#[test]
fn the_frame_schemas_are_the_passes_own() {
    use crate::passes::{bloom, edr_pass, foil, glyphs, pixel};
    let words = |id: &str, key: &str| {
        find(id)
            .and_then(|s| s.choice(key))
            .map(|c| c.options.to_vec())
    };
    assert_eq!(
        words("bloom", "glow"),
        Some(bloom::BloomMode::ALL.map(bloom::BloomMode::id).to_vec())
    );
    assert_eq!(
        words("edr", "fit"),
        Some(edr_pass::Fit::ALL.map(edr_pass::Fit::id).to_vec())
    );
    assert_eq!(
        words("pixel", "present"),
        Some(pixel::Scaling::ALL.map(pixel::Scaling::id).to_vec())
    );
    assert_eq!(
        words("ascii", "ink"),
        Some(glyphs::Ink::ALL.map(glyphs::Ink::id).to_vec())
    );
    assert_eq!(
        words("ascii", "mode"),
        Some(
            glyphs::GlyphMethod::ALL
                .map(glyphs::GlyphMethod::id)
                .to_vec()
        )
    );
    assert_eq!(
        words("ascii", "palette"),
        Some(
            glyphs::BlockColors::ALL
                .map(glyphs::BlockColors::id)
                .to_vec()
        )
    );
    assert_eq!(
        words("foil", "gamut"),
        Some(
            [foil::Gamut::P3, foil::Gamut::Srgb]
                .map(foil::Gamut::id)
                .to_vec()
        )
    );
    let b = find("bloom").expect("bloom");
    let s = bloom::Settings::default();
    let v = |key| b.value(None, key).expect(key);
    assert_eq!(
        [
            v("intensity"),
            v("levels"),
            v("radius"),
            v("threshold"),
            v("softness")
        ],
        [
            s.intensity,
            s.levels as f32,
            s.radius,
            s.knee.threshold,
            s.knee.softness
        ]
    );
    assert_eq!(b.word(None, "glow"), Some(s.glow.id()));
    assert_eq!(
        find("bloom").and_then(|s| s.param("levels")).map(|p| p.max),
        Some(bloom::MAX_LEVELS as f32)
    );
    let a = find("ascii")
        .and_then(|s| s.param("cell_pt"))
        .expect("cell");
    assert_eq!((a.min, a.max), (glyphs::CELL_MIN_PT, glyphs::CELL_MAX_PT));
    assert_eq!(
        a.default,
        glyphs::GlyphStyle::new(glyphs::Ink::Phosphor).cell_pt
    );
    let p = find("pixel").expect("pixel");
    let look = pixel::PixelLook::default();
    assert_eq!(
        look.canvas,
        pixel::Canvas::Rows(p.value(None, "rows").expect("rows") as u32)
    );
    assert_eq!(p.word(None, "present"), Some(look.present.id()));
    assert_eq!(
        find("edr").and_then(|s| s.word(None, "fit")),
        Some(edr_pass::Fit::default().id())
    );
}
