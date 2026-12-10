//! The searchable choice's pure half: what a query keeps, what Enter and Escape do, and the words under it.

use super::*;

fn models() -> Vec<Choice> {
    [
        ("claude-opus-5-5", "Claude Opus 5.5"),
        ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
        ("claude-haiku-5-5", "Claude Haiku 5.5"),
        ("gpt-oss-20b", "gpt-oss-20b"),
        ("qwen3.5-0.8b", "Qwen3.5 0.8B"),
    ]
    .into_iter()
    .map(|(k, l)| Choice::new(k, l))
    .collect()
}

fn keys(kept: &[&Choice]) -> Vec<String> {
    kept.iter().map(|c| c.key.to_string()).collect()
}

#[test]
fn an_empty_query_keeps_every_choice_in_order() {
    let all = models();
    assert_eq!(filtered(&all, "").len(), all.len());
    assert_eq!(filtered(&all, "   ").len(), all.len());
    assert_eq!(keys(&filtered(&all, ""))[0], "claude-opus-5-5");
}

#[test]
fn a_query_filters_by_name_and_by_id_in_any_case() {
    let all = models();
    assert_eq!(keys(&filtered(&all, "SONNET")), ["claude-sonnet-5-5"]);
    // By id only: the name says "Qwen3.5 0.8B", the id "qwen3.5-0.8b".
    assert_eq!(keys(&filtered(&all, "0.8b")), ["qwen3.5-0.8b"]);
    assert_eq!(keys(&filtered(&all, "-5-5")).len(), 3);
    // Every word must match, in the name or the id.
    assert_eq!(
        keys(&filtered(&all, "claude 5.5 haiku")),
        ["claude-haiku-5-5"]
    );
    assert!(filtered(&all, "llama").is_empty());
}

#[test]
fn enter_picks_the_first_match_and_escape_clears_only_a_query() {
    assert_eq!(search_key("enter", false, true), Some(SearchKey::PickFirst));
    assert_eq!(search_key("escape", false, true), Some(SearchKey::Clear));
    assert_eq!(
        search_key("escape", false, false),
        None,
        "an empty field leaves Escape to the window"
    );
    assert_eq!(
        search_key("enter", true, true),
        None,
        "a shortcut is the window's"
    );
    assert_eq!(search_key("a", false, true), None, "typing is the field's");
}

#[test]
fn the_count_and_the_empty_state_say_what_to_do() {
    assert_eq!(
        count_words(24, 24, ""),
        "24 to choose from; type to filter by name or id"
    );
    assert_eq!(count_words(3, 24, "son"), "3 of 24");
    assert_eq!(
        empty_words(" llama "),
        "Nothing matches \u{201c}llama\u{201d}. Press Escape to see them all."
    );
}

#[test]
fn a_long_list_wants_the_search_and_a_short_one_does_not() {
    assert!(!wants_search(2));
    assert!(!wants_search(SEARCH_FROM - 1));
    assert!(wants_search(SEARCH_FROM));
}
