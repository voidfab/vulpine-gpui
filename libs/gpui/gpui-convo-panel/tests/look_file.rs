//! The panel's tokens read from a theme file, the token file the Mac's windows read. The crate's own dev-dependency on
//! itself turns `serde` on for its tests; a `--no-default-features` row builds none of it.
#![cfg(feature = "serde")]

use vulpine_gpui_convo_panel::look::rgb;
use vulpine_gpui_convo_panel::look_file::{ThemeFileError, SYSTEM_SANS};
use vulpine_gpui_convo_panel::Tokens;

/// The slate palette as a theme file, in the Mac's shape (with keys the panel does not read).
const SLATE_FILE: &str = r##"{
  "window": {"width": 440},
  "color": {"page": "#020617", "card": "#0f172a", "border": "#1e293b", "text": "#f1f5f9", "muted": "#64748b"},
  "conversation": {
    "user_bubble": "#1e293b", "user_text": "#f1f5f9", "user_echo": "#94a3b8", "assistant_text": "#e2e8f0",
    "readout_badge": "#334155", "readout_text": "#cbd5e1", "action_ok": "#6ee7b7", "action_ok_bg": "#022c22",
    "action_error": "#fda4af", "action_error_bg": "#4c0519", "job_running": "#6FD3FF", "cut_marker": "#fcd34d",
    "session_divider": "#334155", "listening": "#D3263A", "panel_series": ["#6FD3FF"]
  },
  "font": {"sans": "system-ui", "mono": "Menlo", "size_title": 20, "size_heading": 14, "size_body": 13, "size_small": 12},
  "space": {"pad": 24, "bubble_radius": 12, "turn_gap": 12}
}"##;

#[test]
fn the_slate_file_reads_as_the_slate_tokens() {
    assert_eq!(Tokens::from_theme_json(SLATE_FILE), Ok(Tokens::slate()));
}

#[test]
fn a_file_names_only_what_it_changes() {
    assert_eq!(Tokens::from_theme_json("{}"), Ok(Tokens::slate()));
    let warm = Tokens::from_theme_json(
        r##"{"conversation": {"user_bubble": "#5a2d0c"}, "font": {"mono": "Lilex", "size_body": 16},
            "space": {"bubble_radius": 0}}"##,
    )
    .expect("a partial file reads");
    let mut want = Tokens::slate();
    want.colors.user_bubble = rgb(0x5a2d0c);
    want.fonts.mono = "Lilex".into();
    want.fonts.size_body = 16.0;
    want.space.bubble_radius = 0.0;
    assert_eq!(warm, want);
}

#[test]
fn system_ui_is_the_systems_own_family() {
    let tokens =
        Tokens::from_theme_json(r#"{"font": {"sans": "system-ui", "mono": "system-ui"}}"#).unwrap();
    assert_eq!(tokens.fonts.sans.as_ref(), SYSTEM_SANS);
    assert_eq!(tokens.fonts.mono.as_ref(), SYSTEM_SANS);
}

#[test]
fn a_value_the_panel_cannot_draw_refuses_the_file_by_its_key() {
    let refused = |text: &str| Tokens::from_theme_json(text).unwrap_err();
    assert_eq!(
        refused(r#"{"conversation": {"user_bubble": "oklch(0.7 0.2 40)"}}"#),
        ThemeFileError {
            key: "conversation.user_bubble".into(),
            why: "not a #rrggbb color"
        }
    );
    assert_eq!(
        refused(r##"{"color": {"page": "#12345"}}"##).key,
        "color.page"
    );
    assert_eq!(refused(r#"{"color": {"text": 7}}"#).key, "color.text");
    assert_eq!(
        refused(r#"{"font": {"size_body": 0}}"#).key,
        "font.size_body"
    );
    assert_eq!(
        refused(r#"{"font": {"size_small": "12"}}"#).key,
        "font.size_small"
    );
    assert_eq!(refused(r#"{"font": {"sans": ""}}"#).key, "font.sans");
    assert_eq!(
        refused(r#"{"space": {"turn_gap": -1}}"#).key,
        "space.turn_gap"
    );
    assert_eq!(refused("[]").key, "file");
    assert_eq!(refused("not json").key, "file");
    assert_eq!(
        refused("not json").to_string(),
        "theme file refused at file: not JSON"
    );
}
