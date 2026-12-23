use super::*;

/// orbkit's MIT originals (CREDITS.md, "Original orbs") the registry holds: the only orbkit styles it may hold. The
/// other nineteen are XorDev's, non-commercial, and never ported; four of the fourteen
/// originals are retired (Bricks, Voxel, the LED wall and Meadow, `registry::RETIRED`).
const ORBKIT_MIT: [&str; 10] = [
    "shdr-11", "shdr-13", "shdr-14", "shdr-16", "shdr-17", "shdr-21", "shdr-23", "shdr-27",
    "shdr-32", "shdr-33",
];

/// Every style's whole shader through naga's WGSL front end and validator, then to Metal (the backend surface3d
/// draws on), with the validator's every flag. A port that does not parse, breaks a uniformity rule or names a missing
/// accessor fails here, naming the style and naga's own words.
#[test]
fn every_style_is_valid_wgsl_and_translates_to_metal() {
    let mut failures = Vec::new();
    for style in STYLES {
        let source = style.wgsl();
        let module = match naga::front::wgsl::parse_str(&source) {
            Ok(m) => m,
            Err(e) => {
                failures.push(format!("{}: {}", style.id, e.emit_to_string(&source)));
                continue;
            }
        };
        let info = match naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        {
            Ok(info) => info,
            Err(e) => {
                failures.push(format!("{}: {}", style.id, e.emit_to_string(&source)));
                continue;
            }
        };
        for stage in ["vs", "fs"] {
            assert!(
                module.entry_points.iter().any(|e| e.name == stage),
                "{} has no entry point {stage}",
                style.id
            );
        }
        if let Err(e) = naga::back::msl::write_string(
            &module,
            &info,
            &naga::back::msl::Options::default(),
            &naga::back::msl::PipelineOptions::default(),
        ) {
            failures.push(format!("{}: to Metal: {e}", style.id));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn the_registry_is_the_classic_disc_the_iris_the_fourteen_mit_originals_and_the_variants() {
    assert_eq!(STYLES.len(), 33);
    assert_eq!(STYLES[0].id, "classic");
    assert!(std::ptr::eq(CLASSIC, STYLES[0]));
    // The Iris is this repository's own, second.
    assert!(std::ptr::eq(IRIS, STYLES[1]));
    assert_eq!(
        (IRIS.id, IRIS.name, IRIS.provenance),
        ("iris", "Iris", Provenance::Vulpine)
    );
    // Signal (the web Glyph's Signal look, native) is this repository's own, third.
    assert_eq!(
        (
            STYLES[2].id,
            STYLES[2].name,
            STYLES[2].provenance,
            STYLES[2].labs
        ),
        ("signal", "Signal", Provenance::Vulpine, false)
    );
    let mut orbkit: Vec<&str> = STYLES
        .iter()
        .filter_map(|s| match s.provenance {
            Provenance::Orbkit(key) => {
                assert_eq!(
                    canonical(key),
                    s.id,
                    "an orbkit style keeps orbkit's key, an alias of its id"
                );
                Some(key)
            }
            Provenance::Vulpine
            | Provenance::ThinkingOrbs(_)
            | Provenance::DesignLanguage(_)
            | Provenance::Port(_) => None,
        })
        .collect();
    orbkit.sort_unstable();
    assert_eq!(
        orbkit, ORBKIT_MIT,
        "only orbkit's MIT originals, every one of them"
    );
    let mut ids: Vec<&str> = ids().collect();
    ids.dedup();
    assert_eq!(ids.len(), 33, "ids are unique");
    let own: Vec<&str> = STYLES
        .iter()
        .filter(|s| s.provenance == Provenance::Vulpine)
        .map(|s| s.id)
        .collect();
    assert_eq!(
        own,
        [
            "classic",
            "iris",
            "signal",
            "inkblot",
            "scope",
            "sand",
            "ripple",
            "spectrogram",
            "hypercube",
            "mercury"
        ],
        "this repository's own styles"
    );
    // Thinking-orbs' modes from the megafork, each by its mode key, last.
    let thinking: Vec<(&str, &str)> = STYLES
        .iter()
        .filter_map(|s| match s.provenance {
            Provenance::ThinkingOrbs(key) => Some((s.id, key)),
            _ => None,
        })
        .collect();
    assert_eq!(
        thinking,
        [
            ("orbits", "orbits"),
            ("ribbon", "ribbon"),
            ("web", "web"),
            ("cube", "cube")
        ],
        "thinking-orbs' modes"
    );
    // The MIT ports, each by the key of its notice file beside the crate.
    let ports: Vec<(&str, &str)> = STYLES
        .iter()
        .filter_map(|s| match s.provenance {
            Provenance::Port(key) => Some((s.id, key)),
            _ => None,
        })
        .collect();
    assert_eq!(
        ports,
        [
            ("glass", "glass"),
            ("aura", "voice-ring"),
            ("aura-mono", "voice-ring"),
            ("swell", "voice-ring"),
            ("mosaic", "voice-ring"),
            ("meridian", "voice-ring"),
            ("petal-halo", "vanta"),
            ("liquid", "orb"),
            ("wave-silk", "siriwave")
        ],
        "the ports"
    );
    for (_, key) in ports {
        let notice =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("LICENSE-{key}"));
        assert!(notice.is_file(), "{} has no notice file", key);
    }
    assert_eq!(find("dither").map(|s| s.label), Some("Dither"));
    assert!(find("shdr-01").is_none(), "XorDev's ports are not here");
}

/// Every schema fits the block, every preset names a key of its own schema, every colour parses, and no key repeats.
#[test]
fn every_schema_fits_and_every_preset_names_its_own_keys() {
    for style in STYLES {
        let id = style.id;
        assert!(
            style.params.len() <= MAX_PARAMS,
            "{id}: {} params",
            style.params.len()
        );
        assert!(
            style.colors.len() <= MAX_COLORS,
            "{id}: {} colours",
            style.colors.len()
        );
        for (i, p) in style.params.iter().enumerate() {
            assert_eq!(style.param_index(p.key), Some(i), "{id}: {} repeats", p.key);
            assert!(
                p.min <= p.default && p.default <= p.max,
                "{id}: {} default out of range",
                p.key
            );
        }
        for c in style.colors {
            assert!(
                hex_rgb(c.default).is_some(),
                "{id}: {} = {}",
                c.key,
                c.default
            );
        }
        for preset in style.presets {
            for (key, _) in preset.params {
                assert!(style.param_index(key).is_some(), "{id}: preset names {key}");
            }
            for (key, hex) in preset.colors {
                assert!(
                    style.color_index(key).is_some(),
                    "{id}: preset colour {key}"
                );
                assert!(hex_rgb(hex).is_some(), "{id}: {key} = {hex}");
            }
        }
    }
}

/// Presets merge key by key: a state's preset retouches the keys it names; the rest stay on the schema default, and
/// `Listening` reads `Idle`'s keys it does not name itself.
#[test]
fn presets_merge_key_by_key_and_listening_falls_back_to_idle() {
    let s = find("dither").expect("dither");
    assert_eq!(s.param_target(OrbState::Thinking, "speed"), Some(1.6));
    assert_eq!(
        s.param_target(OrbState::Thinking, "cells"),
        Some(140.0),
        "unnamed: the default"
    );
    // Listening names its own speed now; `gain` it leaves to idle.
    assert_eq!(
        s.param_target(OrbState::Listening, "speed"),
        Some(0.35),
        "its own"
    );
    assert_eq!(
        s.param_target(OrbState::Listening, "gain"),
        Some(1.0),
        "idle's"
    );
    assert_eq!(s.color_target(OrbState::Speaking, "paper"), Some("#ffd9a4"));
    assert_eq!(
        s.color_target(OrbState::Listening, "paper"),
        Some("#cfe6ff")
    );
    assert_eq!(s.param_target(OrbState::Idle, "nope"), None);
}

#[test]
fn hex_colours_parse_as_orbkit_parses_them() {
    assert_eq!(hex_rgb("#ff0000"), Some([1.0, 0.0, 0.0]));
    assert_eq!(hex_rgb("#0f0"), Some([0.0, 1.0, 0.0]));
    assert_eq!(hex_rgb("nope"), None);
    assert_eq!(hex_rgb("#12345"), None);
}

#[test]
fn the_accessors_follow_the_schema_order() {
    let s = find("dither").expect("dither");
    let w = s.wgsl();
    assert!(w.starts_with(PRELUDE));
    assert!(w.contains("fn P_speed() -> f32 { return u.p[0].x; }"));
    assert!(w.contains("fn P_spin() -> f32 { return u.p[0].y; }"));
    assert!(w.contains("fn C_paper() -> vec3f { return u.c[1].xyz; }"));
    let mut u = Uniforms::default();
    u.set_param(4, 2.0);
    u.set_color(1, [0.1, 0.2, 0.3]);
    assert_eq!(u.param(4), 2.0);
    assert_eq!(u.color(1), [0.1, 0.2, 0.3]);
    assert_eq!(u.to_bytes().len(), UNIFORM_FLOATS * 4);
}

/// `classicNoiseField(128)` as the page computes it (the figure, read with bun 1.4.3 from Orb.tsx).
#[test]
fn the_field_is_the_pages() {
    let field = noise_field(FIELD);
    assert_eq!(field.len(), 16_384);
    let fnv = field
        .iter()
        .flat_map(|b| [*b, *b, *b, 255])
        .fold(0x811c_9dc5u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
        });
    assert_eq!(fnv, 0x65ae_8930, "field fnv {fnv:#010x}");
}

/// The validator above bites: a fragment left in GLSL ES 1.0 (orbkit's spelling) is refused, so a passing run means
/// every port really is WGSL.
#[test]
fn the_validator_refuses_a_fragment_left_in_glsl() {
    let glsl = OrbStyle {
        frag: "void main() { float a = mod(uP_speed, 2.0); gl_FragColor = vec4(a); }",
        ..*find("dither").expect("dither")
    };
    assert!(naga::front::wgsl::parse_str(&glsl.wgsl()).is_err());
}

/// Every style has a plain name a person can pick it by and say: letters and single spaces, unique in any case, never
/// another style's id. The two picks are Phosphor (the CRT glyph matrix) and Dither (the Bayer plasma dome).
#[test]
fn every_style_has_a_plain_name_a_person_can_say() {
    let mut said: Vec<String> = Vec::new();
    for style in STYLES {
        let name = style.name;
        assert!(
            !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ')
                && !name.starts_with(' ')
                && !name.ends_with(' ')
                && !name.contains("  "),
            "{}: {name:?} is letters and single spaces",
            style.id
        );
        let lower = name.to_ascii_lowercase();
        assert!(!said.contains(&lower), "{name} is said twice");
        assert!(
            find(&lower).is_none_or(|s| s.id == style.id),
            "{name} is another style's id"
        );
        said.push(lower);
    }
    assert_eq!(CLASSIC.name, "Classic");
    assert_eq!(find_named("phosphor").map(|s| s.id), Some("phosphor"));
    assert_eq!(find_named(" Dither ").map(|s| s.id), Some("dither"));
    assert_eq!(find_named("inkBLOT").map(|s| s.id), Some("inkblot"));
    assert_eq!(find_named("radar").map(|s| s.name), Some("Radar"));
    // The retired four are no names any more.
    assert!(find_named("led wall").is_none() && find_named("shdr-24").is_none());
    assert!(find_named("sparkle").is_none());
    assert!(find_named("").is_none());
}

/// Bricks and Voxel stayed in the registry, offered only with Labs on. Meadow joined them. The three and the LED wall
/// are retired for good, gone from the registry. Those eight are the everyday styles, every other one is Labs', Classic
/// included; the Glyph's default (the Iris) is never Labs-only.
#[test]
fn only_dks_eight_everyday_styles_are_offered_with_labs_off() {
    let labs: Vec<&str> = STYLES.iter().filter(|s| s.labs).map(|s| s.name).collect();
    assert_eq!(
        labs,
        [
            "Classic",
            "Plasma",
            "Water",
            "Radar",
            "Galaxy",
            "Thermal",
            "Scope",
            "Sand",
            "Ripple",
            "Spectrogram",
            "Hypercube",
            "Orbits",
            "Ribbon",
            "Web",
            "Cube",
            "Glass",
            "Aura",
            "Aura mono",
            "Mercury",
            "Swell",
            "Mosaic",
            "Meridian",
            "Petal Halo",
            "Liquid",
            "Wave Silk"
        ]
    );
    let off: Vec<&str> = offered(false).map(|s| s.name).collect();
    assert_eq!(
        off,
        ["Iris", "Signal", "Orbital", "Dither", "Storm", "Cloud", "Phosphor", "Inkblot"]
    );
    assert_eq!(offered(true).count(), STYLES.len());
    assert!(
        !IRIS.labs,
        "the Glyph's default face is offered without Labs"
    );
    assert!(
        find("plasma").is_some() && find("classic").is_some(),
        "kept in the registry, not deleted"
    );
}

/// The native Signal is in the everyday picker, offered with Labs off, by its plain name, with its still, and it draws
/// its own sleep (it never sleeps behind the shutter).
#[test]
fn signal_is_offered_in_the_everyday_picker() {
    let signal = find_named("signal").expect("Signal by its name");
    assert_eq!(signal.id, "signal");
    assert!(!signal.labs, "not Labs-only");
    assert!(
        offered(false).any(|s| s.id == "signal"),
        "offered with Labs off"
    );
    assert!(!crate::sleeps_behind_shutter(signal), "its own sleep");
    for word in ["P_mute()", "u.input_level", "u.output_level", "P_kick()"] {
        assert!(signal.frag.contains(word), "Signal reads {word}");
    }
}

/// Inkblot is SHDR-29's wall with a hidden face. It keeps SHDR-29's schema as its own first keys (the wall is
/// SHDR-29's) and stages the face on the states: faint at idle, up while listening, gone while thinking, up while
/// speaking. The LED wall itself is retired; Inkblot keeps the wall's schema and palette, held here as they were.
#[test]
fn inkblot_is_the_led_wall_with_a_face_staged_on_the_states() {
    let ink = find_named("inkblot").expect("Inkblot by its name");
    assert_eq!(ink.id, "inkblot");
    assert!(find("shdr-29").is_none(), "the LED wall is retired");
    let keys: Vec<&str> = ink.params.iter().map(|p| p.key).collect();
    assert_eq!(
        keys[..18],
        [
            "drift", "churn", "swirl", "shuffle", "pulse", "spin", "radius", "cells", "scale",
            "coverage", "confetti", "light", "gain", "contrast", "listen", "talk", "kick", "think"
        ],
        "SHDR-29's schema, in its order"
    );
    let palette: Vec<(&str, &str)> = ink.colors.iter().map(|c| (c.key, c.default)).collect();
    assert_eq!(
        palette[..2],
        [("lit", "#fff2dd"), ("wall", "#161616")],
        "the wall's palette"
    );
    // Inkblot is an everyday style.
    assert!(!ink.labs);
    let face = |state| ink.param_target(state, "face").expect("face");
    assert!(
        face(OrbState::Idle) > 0.0 && face(OrbState::Idle) < 0.3,
        "idle: faint"
    );
    assert!(face(OrbState::Listening) > 2.0 * face(OrbState::Idle));
    assert_eq!(face(OrbState::Thinking), 0.0, "thinking: dissolved");
    assert!(face(OrbState::Speaking) > face(OrbState::Listening));
    let surface = &ink.params[ink.param_index("surface").expect("surface")];
    assert!(surface.integrate, "the surfacing is a clock");
    for word in [
        "u.still",
        "u.input_level",
        "u.output_level",
        "P_jaw()",
        "P_face()",
    ] {
        assert!(ink.frag.contains(word), "the face reads {word}");
    }
}

/// Every shader file ships verbatim, comments included (`include_str!`), so none may name the build user: the release
/// bundle's PII scan (class `user-name`) refuses the app otherwise. The #448 app build stopped on one quote left in
/// `iris.wgsl`'s header cleared the others. The scan also reads the account's full-name words in prose (a word followed
/// by a space or `'s`), and the release build stopped on one in a comment of `opal.wgsl` that this test, reading the
/// login only, let through; it now reads the full name as the scan does (`id -F`, no env read), and names only the file
/// and line.
#[test]
fn no_shader_file_names_the_build_user() {
    // the login, as the home folder's name (no env read: the typed-env ratchet)
    let Some(user) = std::env::home_dir()
        .and_then(|home| home.file_name().map(|n| n.to_string_lossy().into_owned()))
        .filter(|u| u.len() >= 2)
    else {
        return;
    };
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let names_user = |text: &str| {
        text.match_indices(user.as_str()).any(|(at, _)| {
            let bytes = text.as_bytes();
            let before = at.checked_sub(1).map(|i| bytes[i]);
            let after = bytes.get(at + user.len()).copied();
            !before.is_some_and(is_word) && !after.is_some_and(is_word)
        })
    };
    // the full-name words as release_pii_check.local_user_words reads them (two letters or more), matched in prose
    let full: Vec<String> = std::process::Command::new("/usr/bin/id")
        .arg("-F")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|w| w.len() >= 2)
                .map(str::to_ascii_lowercase)
                .collect()
        })
        .unwrap_or_default();
    let names_user_in_prose = |text: &str| {
        let lower = text.to_ascii_lowercase();
        let bytes = lower.as_bytes();
        full.iter().any(|word| {
            lower.match_indices(word.as_str()).any(|(at, _)| {
                let before = at.checked_sub(1).map(|i| bytes[i]);
                let rest = &lower[at + word.len()..];
                !before.is_some_and(is_word) && (rest.starts_with(' ') || rest.starts_with("'s"))
            })
        })
    };
    let mut dirs = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut seen = 0;
    let mut naming = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("src") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "wgsl") {
                seen += 1;
                let text = std::fs::read_to_string(&path).expect("wgsl");
                for (n, line) in text.lines().enumerate() {
                    if names_user(line) || names_user_in_prose(line) {
                        naming.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
    }
    assert!(seen > 10, "found {seen} shader files");
    assert!(
        naming.is_empty(),
        "shader text names the build user: {naming:?}"
    );
}

/// The Scope's hue-kept glow is vulpine-gpui-looks' `glow_hue` byte for byte (this crate links no gpui, so it carries a
/// copy): both crates pin the function's FNV-1a 64 digest, here and in vulpine-gpui-looks' glow_tests.rs
/// (`the_glow_hue_text_is_pinned_for_its_copies`), so either side moving fails its own build alone. On by default
/// ("Everywhere") and set by no state's preset, so the setting stays the person's.
#[test]
fn the_scope_glow_is_the_looks_resolve_and_on_by_default() {
    const GLOW_HUE_FNV: u64 = 0xc395a8e018d899d7;
    let scope = find("scope").expect("scope");
    let at = scope
        .frag
        .find("fn glow_hue")
        .expect("Scope carries glow_hue");
    let end = at + scope.frag[at..].find("\n}\n").expect("its end") + 3;
    let digest = scope.frag[at..end]
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    assert_eq!(
        digest, GLOW_HUE_FNV,
        "the copy moved: match libs/gpui/gpui-looks/src/wgsl/glow_fn.wgsl"
    );
    let glow = scope
        .params
        .iter()
        .find(|p| p.key == "glow")
        .expect("a glow param");
    assert_eq!(glow.default, 1.0, "on by default");
    assert!(scope
        .presets
        .iter()
        .all(|p| p.params.iter().all(|(k, _)| *k != "glow")));
}

/// Every orbkit style's id is its plain name, and its old orbkit id (`shdr-23`) is an alias that
/// finds, names and wears the same style, so a saved preference or a verb from before the rename keeps working.
#[test]
fn every_old_orbkit_id_is_an_alias_of_its_named_style() {
    assert_eq!(ALIASES.len(), 11);
    for (old, new) in ALIASES {
        let style = find(new).unwrap_or_else(|| panic!("{new} is registered"));
        assert_eq!(style.id, new);
        assert_eq!(
            style.id,
            style.name.to_ascii_lowercase(),
            "{new}: the id is the plain name"
        );
        assert_eq!(
            style.label, style.name,
            "{new}: the label is the plain name"
        );
        assert!(
            std::ptr::eq(find(old).expect(old), style),
            "{old} finds {new}"
        );
        assert!(
            std::ptr::eq(current(old), style),
            "a stored {old} wears {new}"
        );
        assert!(std::ptr::eq(current(&format!(" {old} ")), style));
        assert!(std::ptr::eq(
            find_named(&old.to_ascii_uppercase()).expect(old),
            style
        ));
        assert_eq!(canonical(old), new);
        assert!(!ids().any(|id| id == old), "{old} is no registry id now");
    }
    assert_eq!(canonical("mercury"), "mercury");
    assert_eq!(canonical("shdr-24"), "shdr-24");
    assert!(
        std::ptr::eq(current("shdr-24"), IRIS),
        "a retired id is still the default's"
    );
}
