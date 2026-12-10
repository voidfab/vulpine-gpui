//! The theme's tests (moved them out of theme.rs to keep it under the file ceiling).

use super::*;

fn byte(v: f32) -> u8 {
    (v * 255.0).round() as u8
}

#[test]
fn mix_walks_the_ramp() {
    assert_eq!(mix("#000000", "#ffffff", 0.0), hex("#000000"));
    assert_eq!(mix("#000000", "#ffffff", 1.0), hex("#ffffff"));
    assert_eq!(byte(mix("#000000", "#ffffff", 0.5).r), 128);
}

#[test]
fn hex_reads_six_digits_and_falls_back_to_white() {
    assert_eq!(hex("#0f172a"), rgb(SLATE_900));
    assert_eq!(hex("0f172a"), rgb(SLATE_900));
    assert_eq!(hex("#fff"), rgb(0xffffff));
    assert_eq!(hex("nope"), rgb(0xffffff));
    // Oklch and oklab tokens, their chroma kept past sRGB; a broken one is white. Glyph's light destructive red: its
    // green is below zero.
    let red = hex("oklch(0.577 0.245 27.325)");
    assert!(
        vulpine_gpui_looks::color::is_extended(red) && red.g < 0.0,
        "{red:?}"
    );
    assert_eq!(
        Some(red),
        vulpine_gpui_looks::color::parse("oklch(0.577 0.245 27.325)")
    );
    let grey = hex("oklab(0.5 0 0)");
    assert!((grey.r - grey.g).abs() < 1e-4 && (grey.g - grey.b).abs() < 1e-4);
    assert_eq!(hex("oklch(0.6 nope 25)"), rgb(0xffffff));
}

#[test]
fn the_constants_and_the_token_defaults_are_one_palette() {
    let k = Convo::default();
    assert_eq!(hex(&k.user_bubble), rgb(SLATE_800));
    assert_eq!(hex(&k.user_text), rgb(SLATE_100));
    assert_eq!(hex(&k.user_echo), rgb(SLATE_400));
    assert_eq!(hex(&k.assistant_text), rgb(SLATE_200));
    assert_eq!(hex(&k.action_ok), rgb(EMERALD_300));
    assert_eq!(hex(&k.action_ok_bg), rgb(EMERALD_950));
    assert_eq!(hex(&k.action_error), rgb(ROSE_300));
    assert_eq!(hex(&k.cut_marker), rgb(AMBER_300));
    assert_eq!(hex(&k.panel_border), rgb(SLATE_700));
}

#[test]
fn every_tone_holds_four_and_a_half_to_one_on_the_admin_grounds() {
    for tone in [
        Tone::Plain,
        Tone::Strong,
        Tone::Soft,
        Tone::Accent,
        Tone::Ok,
        Tone::Warn,
        Tone::Bad,
        Tone::Info,
    ] {
        for ground in [SLATE_950, SLATE_900] {
            let ratio = contrast(ink(tone), rgb(ground));
            assert!(ratio >= 4.5, "{tone:?} on {ground:06x}: {ratio:.2}");
        }
    }
    assert!(contrast(hex("#ffffff"), hex("#000000")) > 20.9);
}

#[test]
fn a_token_file_restyles_and_falls_back() {
    let theme: Theme = serde_json::from_value(serde_json::json!({
        "color": {"page": "#020617", "card": "#0f172a", "border": "#334155", "text": "#e2e8f0",
            "text_soft": "#cbd5e1", "muted": "#64748b", "hint": "#94a3b8", "error": "#fda4af", "ok": "#6ee7b7",
            "button": "#1e293b", "focus": "#a5b4fc"},
        "font": {"sans": "system-ui", "mono": "Menlo", "size_title": 20.0, "size_heading": 14.0,
            "size_body": 13.0, "size_small": 12.0},
        "space": {"pad": 24.0, "gap": 16.0, "radius": 8.0},
        "conversation": {"listening": "#ff0000"}
    }))
    .unwrap();
    assert_eq!(theme.space.bubble_radius, 12.0);
    assert_eq!(theme.conversation.listening, "#ff0000");
    assert_eq!(theme.conversation.user_bubble, "#1e293b");
    assert_eq!(theme.window, WindowTokens::default());
    assert_eq!(family(&theme.font.sans), SANS);
    assert_eq!(theme.chart, ChartTokens::default());
}

#[test]
fn the_shipped_token_files_decode_and_fox_is_the_default() {
    for (name, _) in TOKEN_FILES {
        assert!(Theme::named(name).is_some(), "{name}");
    }
    assert_eq!(Theme::named("sepia"), None);
    let fox = Theme::named(DEFAULT_TOKENS).unwrap();
    assert_eq!(fox, Theme::fox());
    assert_eq!(hex(&fox.color.page), rgb(0x0f1216));
    assert_eq!(hex(&fox.chart.line), rgb(0xff7a3d));
    assert_eq!(fox.conversation.panel_series, fox.chart.series);
}

#[test]
fn the_slate_file_is_the_constants() {
    let slate = Theme::slate();
    let c = &slate.color;
    for (token, constant) in [
        (&c.page, SLATE_950),
        (&c.card, SLATE_900),
        (&c.border, SLATE_700),
        (&c.text, SLATE_200),
        (&c.text_soft, SLATE_300),
        (&c.muted, SLATE_500),
        (&c.hint, SLATE_400),
        (&c.error, ROSE_300),
        (&c.ok, EMERALD_300),
        (&c.button, SLATE_800),
        (&c.focus, INDIGO_300),
    ] {
        assert_eq!(hex(token), rgb(constant), "{token}");
    }
    assert_eq!(slate.chart, ChartTokens::default());
    assert_eq!(slate.conversation, Convo::default());
    assert_eq!(slate.ui, UiTokens::default());
    assert_eq!(slate.font.size_body, SIZE_BODY);
    assert_eq!(slate.space.pad, PAD);
}

#[test]
fn every_set_has_a_light_side_and_the_appearance_picks_it() {
    for set in TokenSet::ALL {
        assert!(!set.theme(true).is_light(), "{set:?} dark");
        assert!(set.theme(false).is_light(), "{set:?} light");
        assert_eq!(TokenSet::from_key(set.key()), Some(set));
    }
    assert_eq!(TokenSet::default(), TokenSet::Fox);
    assert_eq!(TokenSet::Fox.file(true), DEFAULT_TOKENS);
    assert_eq!(Appearance::default(), Appearance::System);
    assert!(Appearance::System.is_dark(true) && !Appearance::System.is_dark(false));
    assert!(Appearance::Dark.is_dark(false) && !Appearance::Light.is_dark(true));
    for a in Appearance::ALL {
        assert_eq!(Appearance::from_key(a.key()), Some(a));
    }
    assert!(system_is_dark(gpui::WindowAppearance::VibrantDark));
    assert!(!system_is_dark(gpui::WindowAppearance::Light));
}

#[test]
fn the_light_files_hold_four_and_a_half_to_one_and_their_roles_read() {
    for set in TokenSet::ALL {
        let theme = set.theme(false);
        let (c, k, u) = (&theme.color, &theme.chart, &theme.ui);
        for ground in [&c.page, &c.card, &u.ground, &u.sunken] {
            for ink in [
                &c.text,
                &c.text_soft,
                &c.muted,
                &c.hint,
                &c.error,
                &c.ok,
                &c.focus,
                &k.line,
                &k.warn,
                &u.plain,
                &u.strong,
                &u.soft,
                &u.hint,
                &u.muted,
                &u.accent,
                &u.ok,
                &u.warn,
                &u.bad,
                &u.info,
            ] {
                let ratio = contrast(hex(ink), hex(ground));
                assert!(ratio >= 4.5, "{set:?} light: {ink} on {ground}: {ratio:.2}");
            }
        }
        // A chip's word on its own ground, and the open entry's accent on its ground.
        for (ink, ground) in [
            (&u.ok, &u.ok_ground),
            (&u.warn, &u.warn_ground),
            (&u.bad, &u.bad_ground),
            (&u.accent, &u.active),
            (&u.strong, &u.primary),
        ] {
            let ratio = contrast(hex(ink), hex(ground));
            assert!(ratio >= 4.5, "{set:?} light: {ink} on {ground}: {ratio:.2}");
        }
    }
}

#[test]
fn the_active_palette_redraws_the_constants_and_slate_redraws_nothing() {
    assert!(!palette_active());
    set_active(Some(&Theme::slate()));
    assert!(!palette_active(), "slate's roles are the constants");
    assert_eq!(rgb(SLATE_900), gpui::rgb(SLATE_900));
    set_active(Some(&TokenSet::Fox.theme(false)));
    assert!(palette_active());
    assert_eq!(rgb(SLATE_900), hex("#fbfaf8"));
    assert_eq!(ink(Tone::Plain), hex("#2a2622"));
    assert_eq!(chip_ground(Tone::Ok), hex("#dcf2e4"));
    // CONFIRM_EDGE is AMBER_800's value: it follows warn_edge.
    assert_eq!(rgb(CONFIRM_EDGE), hex("#d9a441"));
    assert_eq!(
        rgb(0x123456),
        gpui::rgb(0x123456),
        "a value no role names is drawn as it is"
    );
    set_active(Some(&Theme::fox()));
    assert_eq!(rgb(SLATE_900), hex("#0f1216"));
    set_active(None);
    assert!(!palette_active());
    assert_eq!(rgb(SLATE_900), gpui::rgb(SLATE_900));
}

#[test]
fn the_fox_accent_is_wide_on_a_wide_screen_and_srgb_elsewhere() {
    for dark in [true, false] {
        let theme = TokenSet::Fox.theme(dark);
        let srgb = hex(&theme.chart.line);
        let wide = hex(theme
            .chart
            .accent_wide
            .as_deref()
            .expect("fox has a wide accent"));
        assert!(
            vulpine_gpui_looks::color::is_extended(wide),
            "past sRGB: {wide:?}"
        );
        assert!(
            vulpine_gpui_looks::color::in_p3(vulpine_gpui_looks::color::rgba_to_oklab(wide)),
            "inside P3: {wide:?}"
        );
        assert!(!vulpine_gpui_looks::color::is_extended(srgb));
        // The same hue: the wide value clipped to sRGB lands near the fallback.
        let clipped = vulpine_gpui_looks::color::clipped_srgb(wide);
        assert!(
            (clipped.r - srgb.r).abs() < 0.08 && (clipped.g - srgb.g).abs() < 0.12,
            "{clipped:?} {srgb:?}"
        );
        assert_eq!(hex(&theme.clone().for_screen(true).chart.line), wide);
        assert_eq!(hex(&theme.clone().for_screen(true).color.focus), wide);
        assert_eq!(theme.clone().for_screen(false), theme);
    }
    let slate = Theme::slate();
    assert_eq!(
        slate.clone().for_screen(true),
        slate,
        "no wide value: the line stays"
    );
}

#[test]
fn both_token_files_hold_four_and_a_half_to_one_on_their_grounds() {
    for theme in [Theme::fox(), Theme::slate()] {
        let (c, k) = (&theme.color, &theme.chart);
        for ground in [&c.page, &c.card] {
            for ink in [
                &c.text,
                &c.text_soft,
                &c.error,
                &c.ok,
                &c.focus,
                &k.line,
                &k.warn,
            ] {
                let ratio = contrast(hex(ink), hex(ground));
                assert!(ratio >= 4.5, "{ink} on {ground}: {ratio:.2}");
            }
        }
    }
    // Fox's muted and hint words read too (slate's muted is the constants' and stays as it is).
    let fox = Theme::fox();
    for ink in [&fox.color.muted, &fox.color.hint] {
        assert!(contrast(hex(ink), hex(&fox.color.card)) >= 4.5, "{ink}");
    }
}

/// A scoped palette draws the constants in its file's roles while held and puts back the one before on drop.
#[test]
fn a_scoped_palette_puts_back_the_one_before() {
    set_active(Some(&Theme::fox()));
    let dark = rgb(role::LINE);
    {
        let light = Theme::named("fox-light").unwrap();
        let _held = scoped_active(Some(&light));
        assert_eq!(rgb(role::LINE), hex(&light.ui.line));
        {
            let _none = scoped_active(None);
            assert_eq!(rgb(role::LINE), gpui::rgb(role::LINE));
        }
        assert_eq!(
            rgb(role::LINE),
            hex(&light.ui.line),
            "the inner guard put light back"
        );
    }
    assert_eq!(rgb(role::LINE), dark, "fox is active again");
    set_active(None);
}

/// The light fox's switch knob is white on both tracks (the line off, the accent on), not the dark words' ink.
#[test]
fn the_light_foxs_switch_knob_is_white() {
    let light = Theme::named("fox-light").unwrap();
    assert_eq!(light.ui.knob.as_deref(), Some("#ffffff"));
    assert!(
        contrast(hex("#ffffff"), hex(&light.ui.accent)) >= 3.0,
        "white reads 3:1 over the on track"
    );
}

/// A palette grown from one accent restyles the Admin's roles and its words stand on its grounds: body and heading
/// words 4.5:1 on the page and the sunken ground at standard contrast, 7:1 at high, in each of the Admin's eight
/// accents and two of the fixture's seeds, light and dark. Every other word role and chip holds what the light token
/// files hold (4.5:1): soft, hint, muted, the accent and bad on the ground, the sunken and the raised ground; the
/// accent on the open entry, strong words on the primary button, bad on its chip. Before the fix: strong on primary
/// read 1.1-2.7:1, muted 3.4:1 on the sunken ground.
#[test]
fn a_seeded_palette_s_words_stand_on_its_grounds() {
    use vulpine_gpui_looks::palette::seed::{scheme, Seed};
    let seeds = [
        0x2f6fde, 0x7b5cd6, 0xd9487a, 0xe8742c, 0xd9a21b, 0x2e9e5b, 0x17a2a2, 0x64748b, 0x0000ff,
        0xff0000,
    ];
    let mut short = Vec::new();
    for rgb in seeds {
        for dark in [false, true] {
            for (level, floor) in [(0.0f32, 4.5), (0.5, 4.5), (1.0, 7.0)] {
                let palette = scheme(&Seed::new(rgb).dark(dark).contrast(level));
                let theme = Theme::slate().seeded(&palette);
                let ui = &theme.ui;
                assert_eq!(
                    ui.accent,
                    format!(
                        "#{:02x}{:02x}{:02x}",
                        palette.accent[0], palette.accent[1], palette.accent[2]
                    )
                );
                let mut hold = |words: &str, ground: &str, floor: f64, what: &str| {
                    let ratio = contrast(hex(words), hex(ground));
                    if ratio < floor {
                        short.push(format!(
                            "{rgb:06x} dark={dark} contrast {level}: {what} {words} on {ground} is {ratio:.2}"
                        ));
                    }
                };
                for (what, words) in [("plain", &ui.plain), ("strong", &ui.strong)] {
                    for ground in [&ui.ground, &ui.sunken] {
                        hold(words, ground, floor - 0.05, what);
                    }
                }
                for (what, words) in [
                    ("plain", &ui.plain),
                    ("strong", &ui.strong),
                    ("soft", &ui.soft),
                    ("hint", &ui.hint),
                    ("muted", &ui.muted),
                    ("accent", &ui.accent),
                    ("bad", &ui.bad),
                ] {
                    for ground in [&ui.ground, &ui.sunken, &ui.raised] {
                        hold(words, ground, 4.5, what);
                    }
                }
                for (what, words, ground) in [
                    ("accent on active", &ui.accent, &ui.active),
                    ("strong on primary", &ui.strong, &ui.primary),
                    ("bad on its chip", &ui.bad, &ui.bad_ground),
                ] {
                    hold(words, ground, 4.5, what);
                }
                assert!(
                    !ui.remap().is_empty(),
                    "a seeded palette restyles the constants"
                );
                // The charts and the kit's focus ring follow the accent.
                assert_eq!(theme.chart.line, ui.accent, "the charts' line");
                assert_eq!(theme.chart.heat_high, ui.accent);
                assert_eq!(theme.chart.series.first(), Some(&ui.accent));
                assert_eq!(theme.chart.accent_wide, None);
                assert_eq!(theme.color.focus, ui.accent, "the focus ring");
            }
        }
    }
    assert!(
        short.is_empty(),
        "{} short:\n{}",
        short.len(),
        short.join("\n")
    );
}
