//! The fixture panel: one feed, one line of words. tests/fixture_panel.rs compiles it as the registry would and reads
//! it through the contract.

use vulpine_gpui_panel_kit::gpui::{
    div, AnyElement, App, IntoElement, ParentElement, Role, Styled, Window,
};
use vulpine_gpui_panel_kit::{named, Feed, FeedState, Input, Manifest, Panel};

pub static PANEL: Panel = Panel {
    manifest: Manifest {
        id: "hello-feed",
        label: "Hello feed",
        line: "Says how many greetings the feed holds",
        feeds: &[Feed::new("greetings")],
        ..Manifest::DEFAULT
    },
    render,
    words,
};

fn words(input: &Input<'_>) -> Vec<String> {
    match input.state("greetings") {
        FeedState::Waiting => vec!["Waiting for the greetings.".into()],
        FeedState::Fresh(_) | FeedState::Stale(_) => {
            let n = input.list("greetings", "/items").len();
            vec![format!("{n} greetings")]
        }
    }
}

fn render(input: &Input<'_>, _window: &mut Window, _app: &mut App) -> AnyElement {
    named("hello-feed", Role::Group, "Greetings")
        .text_color(input.tones.text)
        .children(words(input).into_iter().map(|w| div().child(w)))
        .into_any_element()
}
