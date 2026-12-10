//! The fixture folder's panel compiled as a host's registry compiles it (a `#[path]` module) and read through the
//! contract alone: its manifest is good, its words follow its feed.

#[path = "fixtures/panels/hello-feed/panel.rs"]
mod panel_hello_feed;

use serde_json::json;
use vulpine_gpui_panel_kit::{discover, Input};

#[test]
fn the_fixture_panel_is_registered_by_its_folder_and_reads_its_feed() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/panels");
    let folders = discover::discover(&root).expect("the fixture root");
    let panel = &panel_hello_feed::PANEL;
    assert_eq!(folders.len(), 1);
    assert_eq!(
        folders[0].id, panel.manifest.id,
        "the folder is named by its panel's id"
    );
    assert_eq!(panel.manifest.problems(), Vec::<String>::new());

    let none = serde_json::Map::new();
    assert_eq!(
        (panel.words)(&Input::new(&none)),
        ["Waiting for the greetings."]
    );
    let feeds = json!({"greetings": {"items": ["hi", "hello", "hey"]}})
        .as_object()
        .unwrap()
        .clone();
    assert_eq!((panel.words)(&Input::new(&feeds)), ["3 greetings"]);
}
