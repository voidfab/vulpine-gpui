//! Identified utterances retain their rows across late transcript revisions.

use vulpine_gpui_convo_panel::{Heard, LineState, PanelEvent, Transcript};

fn heard(turn: &str, text: &str, heard: Heard) -> PanelEvent {
    PanelEvent::HeardFor {
        turn: turn.into(),
        text: text.into(),
        heard,
    }
}

#[test]
fn a_final_revision_updates_its_row_after_reply_start() {
    let mut t = Transcript::new();
    t.apply(heard("one", "a partial", Heard::Partial));
    t.apply(PanelEvent::ReplyStarted {
        turn: "one".into(),
        voice: None,
    });
    t.apply(PanelEvent::ReplyDelta {
        turn: "one".into(),
        text: "The answer".into(),
    });
    t.apply(heard("one", "a corrected final", Heard::Final));
    let rows: Vec<_> = t.turns().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].user.as_ref().unwrap().text, "a corrected final");
    assert_eq!(rows[0].user.as_ref().unwrap().state, LineState::Settled);
    assert_eq!(rows[0].reply.as_ref().unwrap().text, "The answer");
}

#[test]
fn identical_words_in_distinct_utterances_stay_distinct() {
    let mut t = Transcript::new();
    t.apply(heard("one", "again", Heard::Final));
    t.apply(heard("two", "again", Heard::Final));
    assert_eq!(t.turns().count(), 2);
    t.apply(heard("one", "corrected again", Heard::Final));
    let rows: Vec<_> = t.turns().collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].user.as_ref().unwrap().text, "corrected again");
    assert_eq!(rows[1].user.as_ref().unwrap().text, "again");
}

#[test]
fn an_identified_spoken_line_does_not_overwrite_a_pending_typed_line() {
    let mut t = Transcript::new();
    t.apply(PanelEvent::Sent {
        text: "pending typed line".into(),
    });
    t.apply(heard("spoken", "spoken line", Heard::Partial));
    let rows: Vec<_> = t.turns().collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].user.as_ref().unwrap().text, "pending typed line");
    assert_eq!(rows[0].user.as_ref().unwrap().state, LineState::Sending);
    assert_eq!(rows[1].key.as_deref(), Some("spoken"));
}
