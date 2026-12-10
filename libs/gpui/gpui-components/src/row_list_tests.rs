//! The row list: where its hairlines go, what a row is called and says, the order of its pieces, and the inks of the
//! toned lines.

use super::*;
use crate::a11y::read_back;

fn three(rule: RowRule) -> RowList {
    RowList::new("hosts", "Hosts")
        .says("3 rows")
        .rule(rule)
        .row(RowItem::of(Some("host-a"), "reachable", Tone::Ok))
        .row(RowItem::of(Some("host-b"), "asleep", Tone::Warn))
        .row(RowItem::of(None::<&str>, "one more is paired", Tone::Soft))
}

#[test]
fn the_list_is_a_named_list_that_says_what_the_caller_gave() {
    let list = three(RowRule::Every);
    assert_eq!((list.len(), list.is_empty()), (3, false));
    let node = read_back(list).expect("a node");
    assert_eq!((node.role(), node.label()), (Role::List, Some("Hosts")));
    assert_eq!(node.description(), Some("3 rows"));
    let bare = read_back(RowList::new("none", "Nothing")).expect("a node");
    assert_eq!(bare.description(), None, "the kit says nothing of its own");
}

#[test]
fn a_rule_says_which_rows_have_a_hairline_over_them() {
    let over = |rule: RowRule| (0..3).map(|i| rule.over(i)).collect::<Vec<bool>>();
    assert_eq!(over(RowRule::Every), [true, true, true]);
    assert_eq!(over(RowRule::Between), [false, true, true]);
    assert_eq!(over(RowRule::Off), [false, false, false]);
}

#[test]
fn a_row_of_one_line_is_named_by_its_lead_else_by_its_line() {
    let led = RowItem::of(Some("host-a"), "reachable", Tone::Ok);
    assert_eq!(led.words(), ("host-a", Some("reachable")));
    assert_eq!(led.len(), 1);
    let plain = RowItem::of(None::<String>, "one more is paired", Tone::Soft);
    assert_eq!(
        plain.words(),
        ("one more is paired", Some("one more is paired"))
    );
    let own = RowItem::named("Room A display");
    assert_eq!(own.words(), ("Room A display", None));
    assert!(own.is_empty());
}

#[test]
fn a_row_is_a_list_item_numbered_under_the_row_id() {
    let list = RowList::new("links", "Links").row_id("link");
    let row = RowItem::named("host-a to host-b")
        .says("direct, 4 ms")
        .line("host-a to host-b", Tone::Plain)
        .note("direct", Tone::Muted)
        .note_mono("ping 4 ms", Tone::Muted)
        .mono_line("relay_off", Tone::Soft)
        .child(div());
    assert_eq!(row.len(), 5, "every piece is kept, in the order given");
    let node = read_back(list.row_node(2, row)).expect("a node");
    assert_eq!(
        (node.role(), node.label(), node.description()),
        (
            Role::ListItem,
            Some("host-a to host-b"),
            Some("direct, 4 ms")
        )
    );
}

#[test]
fn the_first_line_takes_one_ink_and_the_rest_another() {
    let lines = ToneLines::new()
        .first_then(
            ["Asked 12 times today", "9 answered", "3 skipped"],
            Tone::Plain,
            Tone::Soft,
        )
        .mono("decision_shadow=on", Tone::Muted);
    assert_eq!(
        lines.tones(),
        [Tone::Plain, Tone::Soft, Tone::Soft, Tone::Muted]
    );
    assert_eq!(lines.len(), 4);
    let none = ToneLines::new().first_then(Vec::<String>::new(), Tone::Plain, Tone::Soft);
    assert!(none.is_empty());
    let one = ToneLines::new().first_then(["Only this"], Tone::Strong, Tone::Soft);
    assert_eq!(one.tones(), [Tone::Strong]);
    // a second run starts over: its first line is a first again
    let two =
        ToneLines::new()
            .line("Note", Tone::Muted)
            .first_then(["a", "b"], Tone::Plain, Tone::Soft);
    assert_eq!(two.tones(), [Tone::Muted, Tone::Plain, Tone::Soft]);
}

/// The hairlines are drawn where the rule says: down a column right of every word, on black, three rows show three
/// lines ruled over every row, two ruled between rows and none with the rule off; and the rows sit on the same
/// pixels whatever the rule (a hairline takes no room a row would move by more than its own width).
#[cfg(target_os = "macos")]
#[test]
fn the_hairlines_sit_where_the_rule_says() {
    use gpui::{AppContext, Context, Render, Window};

    struct Rows(RowRule);
    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .bg(rgb(0x000000))
                .child(three(self.0).pad(16.0, 10.0))
        }
    }
    let mut gate = crate::test_gate::headless();
    let mut lines = Vec::new();
    for rule in [RowRule::Every, RowRule::Between, RowRule::Off] {
        let handle = gate
            .open("row-list-rule", 420.0, 140.0, move |_, cx| {
                cx.new(|_| Rows(rule))
            })
            .expect("opens headless");
        let shot = gate.capture(handle.into()).expect("capture");
        let (w, h) = shot.dimensions();
        let x = w * 7 / 8;
        let lit: Vec<bool> = (0..h)
            .map(|y| shot.get_pixel(x, y).0[..3].iter().any(|&c| c > 16))
            .collect();
        let runs = lit
            .iter()
            .zip(std::iter::once(&false).chain(lit.iter()))
            .filter(|(now, before)| **now && !**before)
            .count();
        lines.push(runs);
    }
    assert_eq!(
        lines,
        [3, 2, 0],
        "hairlines over every row, between rows, none"
    );
}
