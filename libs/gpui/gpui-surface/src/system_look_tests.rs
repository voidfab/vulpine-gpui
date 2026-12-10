//! The nine tokens, the look they make and what the glass takes from it.

use super::*;

#[test]
fn raw_tokens_0_to_8_round_trip_through_the_enum() {
    for raw in 0..=8 {
        let token = IconAppearanceToken::from_raw(raw).unwrap_or_else(|| panic!("{raw}"));
        assert_eq!(token.raw(), raw);
        assert_eq!(IconAppearanceToken::parse(token.name()), Some(token));
    }
    assert_eq!(IconAppearanceToken::from_raw(-1), None);
    assert_eq!(IconAppearanceToken::from_raw(9), None);
    assert_eq!(
        IconAppearanceToken::parse("Dark"),
        None,
        "the Dark button writes RegularDark"
    );
    assert_eq!(IconAppearanceToken::parse(""), None);
}

#[test]
fn each_token_names_one_family_and_one_mode() {
    use IconAppearanceToken as T;
    let expected = [
        (T::RegularAutomatic, Family::Regular, ColorScheme::Auto),
        (T::RegularLight, Family::Regular, ColorScheme::Light),
        (T::RegularDark, Family::Regular, ColorScheme::Dark),
        (T::ClearAutomatic, Family::Clear, ColorScheme::Auto),
        (T::ClearLight, Family::Clear, ColorScheme::Light),
        (T::ClearDark, Family::Clear, ColorScheme::Dark),
        (T::TintedAutomatic, Family::Tinted, ColorScheme::Auto),
        (T::TintedLight, Family::Tinted, ColorScheme::Light),
        (T::TintedDark, Family::Tinted, ColorScheme::Dark),
    ];
    assert_eq!(IconAppearanceToken::ALL.len(), expected.len());
    for (token, family, mode) in expected {
        assert_eq!((token.family(), token.mode()), (family, mode), "{token:?}");
        assert_eq!(token.is_tinted(), family == Family::Tinted);
    }
}

#[test]
fn an_absent_key_is_default_and_follows_the_system() {
    let look = SystemLook::default();
    assert_eq!(look.family, Family::Regular);
    assert_eq!(look.mode, ColorScheme::Auto);
    assert!(look.is_dark(true) && !look.is_dark(false));
    let base = hsla(0., 0., 1., 0.18);
    assert_eq!(look.panel_tint(base), base, "today's fixed glass");
    assert!(look.glass_allowed());
    assert_eq!(look.frost_alpha(0.8), 0.8);
}

#[test]
fn the_accent_is_kept_only_by_the_tinted_family() {
    let accent = hsla(0.6, 0.8, 0.5, 1.);
    let clear = SystemLook::from_token(Some(IconAppearanceToken::ClearDark), Some(accent), false);
    assert_eq!(clear.tint, None);
    let tinted =
        SystemLook::from_token(Some(IconAppearanceToken::TintedLight), Some(accent), false);
    assert_eq!(tinted.tint, Some(accent));
    assert!(
        !tinted.is_dark(true),
        "a forced light style stays light in dark mode"
    );
    let base = hsla(0., 0., 1., 0.18);
    let tint = tinted.panel_tint(base);
    assert_eq!((tint.h, tint.a), (accent.h, base.a));
    assert!((tint.l - (base.l + (accent.l - base.l) * TINT_SHARE)).abs() < 1e-6);
    assert!((tint.s - accent.s * TINT_SHARE).abs() < 1e-6);
    let milk = clear.panel_tint(base);
    assert!(
        (milk.a - base.a * CLEAR_SHARE).abs() < 1e-6,
        "clear is lighter milk"
    );
}

#[test]
fn reduce_transparency_makes_every_panel_opaque() {
    for token in IconAppearanceToken::ALL {
        let look = SystemLook::from_token(Some(token), Some(hsla(0.1, 0.5, 0.5, 1.)), true);
        assert!(!look.glass_allowed(), "{token:?}");
        assert_eq!(look.panel_tint(hsla(0., 0., 0.06, 0.42)).a, 1., "{token:?}");
        assert_eq!(look.frost_alpha(1.), 0.);
    }
}

#[test]
fn srgb_reads_as_hsla() {
    let red = hsla_of_srgb(1., 0., 0.);
    assert_eq!((red.h, red.s, red.l), (0., 1., 0.5));
    let grey = hsla_of_srgb(0.5, 0.5, 0.5);
    assert_eq!((grey.s, grey.l), (0., 0.5));
    let blue = hsla_of_srgb(0., 0.478, 1.);
    assert!((blue.h * 360. - 211.3).abs() < 0.5, "{}", blue.h * 360.);
}
