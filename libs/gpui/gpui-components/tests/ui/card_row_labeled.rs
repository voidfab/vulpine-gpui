// A card row with its role and its name is an element, and publishes both.
use vulpine_gpui_components::a11y::read_back;
use vulpine_gpui_components::elements::card_row;
use vulpine_gpui_components::gpui::{div, ParentElement, Role};

fn main() {
    let row = card_row("steps")
        .role(Role::ListItem)
        .name("Steps")
        .child("4,300");
    let _card = div().child(row);
    let node = read_back(card_row("sleep").role(Role::ListItem).name("Sleep")).expect("a node");
    assert_eq!(node.label(), Some("Sleep"));
}
