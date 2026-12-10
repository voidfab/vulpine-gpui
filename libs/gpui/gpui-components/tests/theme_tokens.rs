//! The kit's slate token table and JSON defaults are populated and round-trip cleanly.

use vulpine_gpui_components::theme::{token_table, Convo, WindowTokens};

#[test]
fn slate_token_table_is_complete_and_populated() {
    let native = token_table();
    assert!(
        native.len() >= 37,
        "expected >= 37 slate tokens, got {}",
        native.len()
    );
    for (name, val) in native {
        assert!(!name.is_empty(), "empty token name");
        assert!(!val.is_empty(), "empty token value for {name}");
    }
}

#[test]
fn the_token_file_defaults_round_trip() {
    let convo_val = serde_json::to_value(Convo::default()).unwrap();
    let convo_back: Convo = serde_json::from_value(convo_val).unwrap();
    assert_eq!(convo_back, Convo::default());

    let window_val = serde_json::to_value(WindowTokens::default()).unwrap();
    let window_back: WindowTokens = serde_json::from_value(window_val).unwrap();
    assert_eq!(window_back, WindowTokens::default());
}
