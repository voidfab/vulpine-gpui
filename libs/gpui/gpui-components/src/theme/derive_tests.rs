//! The derived token file's tests: a three-color fixture grows every token, and each text/ground pair stands the kit's
//! floors (4.5:1 words, 3:1 marks: `theme_tests.rs` holds the shipped files to the same numbers).

use super::*;
use crate::theme::hex;

fn partial(ground: &str, ink: &str, accent: &str) -> Partial {
    Partial {
        ground: ground.into(),
        ink: ink.into(),
        accent: accent.into(),
    }
}

/// Dark and light fixtures, plus ones that start below the floor (a dim ink, an accent equal to the ground, a mid-grey
/// ground) so the lift is exercised.
const FIXTURES: [(&str, &str, &str); 7] = [
    ("#0f1216", "#e7eaef", "#ff7a3d"),
    ("#fbf8f3", "#2a2622", "#c2410c"),
    ("#101418", "#4a5058", "#101418"),
    ("#fdfdfd", "#e0e0e0", "#ffff00"),
    ("#808080", "#909090", "#8a8a8a"),
    ("#1b1033", "#d8cff5", "#7c5cff"),
    (
        "oklch(0.98 0.01 90)",
        "oklch(0.3 0.02 90)",
        "oklch(0.6 0.2 250)",
    ),
];

#[test]
fn a_three_color_fixture_derives_every_token_at_the_floors() {
    let mut short = Vec::new();
    for (g, i, a) in FIXTURES {
        let theme = derive(&partial(g, i, a)).expect("the fixture parses");
        let (u, c, k) = (&theme.ui, &theme.color, &theme.chart);
        let grounds: Vec<&String> = vec![&u.ground, &u.sunken, &u.raised, &c.page, &c.card];
        let fills = [
            u.quiet(),
            &u.active,
            &u.primary,
            &u.confirm_ground,
            &u.ok_ground,
            &u.warn_ground,
            &u.bad_ground,
            &c.button,
        ];
        let words = [
            ("strong", &u.strong),
            ("plain", &u.plain),
            ("soft", &u.soft),
            ("hint", &u.hint),
            ("muted", &u.muted),
            ("accent", &u.accent),
            ("ok", &u.ok),
            ("warn", &u.warn),
            ("bad", &u.bad),
            ("info", &u.info),
            ("text", &c.text),
            ("text_soft", &c.text_soft),
            ("c.muted", &c.muted),
            ("c.hint", &c.hint),
            ("error", &c.error),
            ("c.ok", &c.ok),
        ];
        let mut check = |what: &str, ink: &str, ground: &str, floor: f64| {
            let r = contrast(hex(ink), hex(ground));
            if r < floor {
                short.push(format!("{g}/{i}/{a}: {what} {ink} on {ground} is {r:.2}"));
            }
        };
        for (what, ink) in words {
            for ground in &grounds {
                check(what, ink, ground, WORDS);
            }
        }
        // Words over a fill: the ink's own ladder reads on every fill (the window's words, `contrast::measure`).
        for (what, ink) in &words[..10] {
            for fill in fills {
                check(what, ink, fill, WORDS);
            }
        }
        for (what, ink) in [("accent_solid", &u.accent_solid), ("focus", &c.focus)] {
            for ground in &grounds {
                check(what, ink, ground, MARKS);
            }
        }
        for mark in [&k.line, &k.guide, &k.warn, &k.heat_high]
            .into_iter()
            .chain(k.series.iter())
        {
            for ground in &grounds {
                check("chart mark", mark, ground, MARKS);
            }
        }
        // The same measure the high-contrast mode reads: every window word over the grounds and the fills stands the floor
        // (its edges and lines are the quiet ones of a standard file; `contrast::high` lifts those).
        let m = crate::contrast::measure(&theme);
        assert!(m.words >= WORDS && m.on_fill >= WORDS, "{g}: {m:?}");
        let (black, white) = (hex("#000000"), hex("#ffffff"));
        assert_eq!(
            theme.is_light(),
            contrast(black, hex(g)) > contrast(white, hex(g)),
            "{g}: appearance"
        );
    }
    assert!(
        short.is_empty(),
        "{} short:\n{}",
        short.len(),
        short.join("\n")
    );
}

#[test]
fn the_derived_file_round_trips_as_a_token_file() {
    let theme = derive(&partial("#0f1216", "#e7eaef", "#ff7a3d")).expect("derives");
    let json = serde_json::to_string(&theme).expect("encodes");
    let back: Theme = serde_json::from_str(&json).expect("decodes");
    assert_eq!(back, theme);
    // Every color token is a #rrggbb: nothing falls back to white.
    for t in [&theme.ui.sunken, &theme.ui.primary, &theme.chart.series[5]] {
        assert_eq!(t.len(), 7);
        assert!(t.starts_with('#'));
    }
}

#[test]
fn a_bad_color_names_its_field() {
    let err = derive(&partial("#0f1216", "ink", "#ff7a3d")).unwrap_err();
    assert_eq!(err.field, "ink");
    assert!(err.to_string().contains("ink"));
}

#[test]
fn a_mix_is_made_in_oklab_not_per_channel() {
    let (a, b) = (hex("#ff0000"), hex("#0000ff"));
    let m = mix(a, b, 0.5);
    // Per-channel sRGB would give #800080 (r = b = 128, L about 0.42); OKLab keeps the mean lightness and the chroma
    // between the two, so the channels differ from the per-channel ones.
    let srgb_mid = crate::theme::mix("#ff0000", "#0000ff", 0.5);
    assert_ne!(bytes(m), bytes(srgb_mid));
    let (la, lb, lm) = (lab(a).l, lab(b).l, lab(m).l);
    assert!(((la + lb) / 2.0 - lm).abs() < 0.02, "{la} {lb} {lm}");
    // Ends are the ends; a grey ramp stays grey.
    assert_eq!(bytes(mix(a, b, 0.0)), bytes(a));
    assert_eq!(bytes(mix(a, b, 1.0)), bytes(b));
    let g = bytes(mix(hex("#000000"), hex("#ffffff"), 0.5));
    assert!(
        g[0].abs_diff(g[1]) <= 1 && g[1].abs_diff(g[2]) <= 1,
        "{g:?}"
    );
}

#[test]
fn a_color_that_stands_its_floor_is_not_touched() {
    let (g, i) = (hex("#0f1216"), hex("#ffffff"));
    assert_eq!(bytes(hold(i, &[g], WORDS, i)), bytes(i));
    // And one that does not is lifted to the floor, no further than it needs.
    let dim = hex("#30343a");
    let lifted = hold(dim, &[g], WORDS, hex("#ffffff"));
    assert!(contrast(lifted, g) >= WORDS);
    assert!(contrast(mix(dim, hex("#ffffff"), 0.0), g) < WORDS);
}
