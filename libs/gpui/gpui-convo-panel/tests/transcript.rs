//! The view-model's reducer, through its public API: a voice turn, a typed turn, tools, cards and the limits.

use vulpine_gpui_convo_panel::{
    Ask, Card, CardBlock, ChipState, Fact, Heard, Item, LineState, PanelEvent, ReplyState,
    Transcript,
};

fn heard(text: &str, heard: Heard) -> PanelEvent {
    PanelEvent::Heard {
        text: text.to_string(),
        heard,
    }
}

fn delta(turn: &str, text: &str) -> PanelEvent {
    PanelEvent::ReplyDelta {
        turn: turn.to_string(),
        text: text.to_string(),
    }
}

#[test]
fn a_spoken_turn_goes_from_partial_to_reply() {
    let mut t = Transcript::new();
    assert!(t.apply(heard("what is the", Heard::Partial)));
    assert!(t.apply(heard("what is the weather", Heard::Final)));
    assert!(t.apply(PanelEvent::ReplyStarted {
        turn: "t1".into(),
        voice: None,
    }));
    t.apply(delta("t1", "Sunny, "));
    t.apply(delta("t1", "21 degrees."));
    t.apply(PanelEvent::ReplyDone { turn: "t1".into() });

    let turns: Vec<_> = t.turns().collect();
    assert_eq!(turns.len(), 1, "the partial and the final are one line");
    let user = turns[0].user.as_ref().unwrap();
    assert_eq!(user.text, "what is the weather");
    assert_eq!(user.state, LineState::Settled);
    let reply = turns[0].reply.as_ref().unwrap();
    assert_eq!(reply.text, "Sunny, 21 degrees.");
    assert_eq!(reply.state, ReplyState::Done);
    assert_eq!(reply.blocks().len(), 1);
}

#[test]
fn the_next_line_opens_a_new_turn() {
    let mut t = Transcript::new();
    t.apply(heard("one", Heard::Final));
    t.apply(delta("t1", "first"));
    t.apply(heard("two", Heard::Partial));
    t.apply(delta("t2", "second"));
    let turns: Vec<_> = t.turns().collect();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[1].user.as_ref().unwrap().state, LineState::Hearing);
    assert_eq!(turns[1].reply.as_ref().unwrap().text, "second");
    assert_eq!(turns[0].key.as_deref(), Some("t1"));
    // A late delta for the first turn still lands there.
    t.apply(delta("t1", " again"));
    assert_eq!(
        t.turns().next().unwrap().reply.as_ref().unwrap().text,
        "first again"
    );
}

#[test]
fn a_typed_line_is_sending_until_heard() {
    let mut t = Transcript::new();
    t.apply(PanelEvent::Sent {
        text: "lights off".into(),
    });
    assert_eq!(
        t.turns().next().unwrap().user.as_ref().unwrap().state,
        LineState::Sending
    );
    t.apply(heard("lights off", Heard::Final));
    assert_eq!(t.turns().count(), 1);
    assert_eq!(
        t.turns().next().unwrap().user.as_ref().unwrap().state,
        LineState::Settled
    );
}

#[test]
fn a_landed_typed_line_leaves_sending() {
    let mut t = Transcript::new();
    assert!(!t.apply(PanelEvent::Landed), "nothing typed yet");
    t.apply(PanelEvent::Sent {
        text: "lights off".into(),
    });
    assert!(t.apply(PanelEvent::Landed));
    let line = t.turns().next().unwrap().user.as_ref().unwrap();
    assert_eq!(line.state, LineState::Settled);
    assert_eq!(line.text, "lights off");
    assert_eq!(line.note.as_deref(), Some("typed"));
    assert!(!t.apply(PanelEvent::Landed), "already sent");
}

#[test]
fn tools_run_and_end_as_chips() {
    let mut t = Transcript::new();
    t.apply(heard("search the docs", Heard::Final));
    t.apply(PanelEvent::ToolStarted {
        words: "code search".into(),
    });
    assert!(t.apply(PanelEvent::ToolEnded {
        state: ChipState::Ok,
        ms: Some(120),
    }));
    assert!(
        !t.apply(PanelEvent::ToolEnded {
            state: ChipState::Ok,
            ms: None,
        }),
        "no chip is running"
    );
    t.apply(PanelEvent::Tool {
        words: "door".into(),
        state: ChipState::Error,
    });
    let chips = &t.turns().next().unwrap().chips;
    assert_eq!(chips.len(), 2);
    assert_eq!(chips[0].words, "code search · 120 ms");
    assert_eq!(chips[0].state, ChipState::Ok);
    assert_eq!(chips[1].state, ChipState::Error);
}

#[test]
fn a_card_with_the_same_title_replaces_the_first() {
    let mut t = Transcript::new();
    let card = |value: &str| Card {
        title: "Weather".into(),
        summary: None,
        blocks: vec![CardBlock::Facts(vec![Fact {
            label: "high".into(),
            value: value.into(),
        }])],
    };
    t.apply(PanelEvent::Card(card("20")));
    t.apply(PanelEvent::Card(card("21")));
    t.apply(PanelEvent::Ask(Ask {
        title: "Open the blinds?".into(),
        options: vec!["yes".into(), "no".into()],
        note: None,
    }));
    let turn = t.turns().next().unwrap();
    assert_eq!(turn.cards, vec![card("21")]);
    assert!(turn.ask.is_some());
}

#[test]
fn an_interrupt_cuts_the_newest_reply_once() {
    let mut t = Transcript::new();
    assert!(!t.apply(PanelEvent::Interrupted), "nothing to cut");
    t.apply(delta("t1", "a long"));
    assert!(t.apply(PanelEvent::Interrupted));
    assert!(!t.apply(PanelEvent::Interrupted));
    t.apply(PanelEvent::ReplyDone { turn: "t1".into() });
    assert_eq!(
        t.turns().next().unwrap().reply.as_ref().unwrap().state,
        ReplyState::Interrupted,
        "a done after the cut keeps it cut"
    );
}

#[test]
fn the_oldest_entries_go_and_ids_stay() {
    let mut t = Transcript::keeping(3);
    for n in 0..5 {
        t.apply(PanelEvent::Divider(format!("session {n}")));
    }
    let ids: Vec<u64> = t.entries().iter().map(|e| e.id).collect();
    assert_eq!(ids, [2, 3, 4]);
    assert_eq!(t.entries()[0].item, Item::Divider("session 2".into()));
    t.apply(PanelEvent::Notice {
        code: "brain_down".into(),
        words: "The brain is not answering.".into(),
    });
    assert_eq!(t.entries().len(), 3);
    assert!(t.apply(PanelEvent::Phase("listening".into())));
    assert!(!t.apply(PanelEvent::Phase("listening".into())));
    assert_eq!(t.phase(), "listening");
}

/// A host's kept turns go back in as they are, under the keep limit, and a clear empties it.
#[test]
fn kept_turns_restore_as_they_are_and_clear_empties() {
    use vulpine_gpui_convo_panel::{Reply, Turn, UserLine};
    let kept = |n: usize| Turn {
        key: Some(format!("earlier-{n}")),
        user: Some(UserLine {
            text: format!("line {n}"),
            state: LineState::Settled,
            note: Some("earlier".into()),
        }),
        reply: Some(Reply {
            state: ReplyState::Done,
            voice: None,
            text: format!("reply {n}"),
        }),
        ..Turn::default()
    };
    let mut t = Transcript::keeping(3);
    assert_eq!(t.restore((0..5).map(kept)), 5);
    let lines: Vec<_> = t
        .turns()
        .map(|turn| turn.user.as_ref().unwrap().text.clone())
        .collect();
    assert_eq!(
        lines,
        ["line 2", "line 3", "line 4"],
        "the keep limit holds, oldest first"
    );
    assert_eq!(
        t.turns()
            .last()
            .unwrap()
            .user
            .as_ref()
            .unwrap()
            .note
            .as_deref(),
        Some("earlier")
    );
    // A new spoken line after the kept turns opens its own turn.
    t.apply(heard("and now", Heard::Final));
    assert_eq!(t.turns().count(), 3);
    assert_eq!(
        t.turns().last().unwrap().user.as_ref().unwrap().text,
        "and now"
    );
    t.apply(PanelEvent::Phase("listening".into()));
    assert!(t.clear());
    assert_eq!(t.entries().len(), 0);
    assert_eq!(t.phase(), "listening", "the phase word stays");
    assert!(!t.clear(), "nothing left to clear");
}

/// Kept turns a host could only read after newer turns began go in front of them, in order; the keep limit leaves out
/// the oldest of the kept turns, never a newer one; the newer turn still takes its reply.
#[test]
fn kept_turns_restore_in_front_of_newer_turns_under_the_keep_limit() {
    use vulpine_gpui_convo_panel::{Turn, UserLine};
    let kept = |n: usize| Turn {
        key: Some(format!("earlier-{n}")),
        user: Some(UserLine {
            text: format!("line {n}"),
            state: LineState::Settled,
            note: Some("earlier".into()),
        }),
        ..Turn::default()
    };
    let lines = |t: &Transcript| -> Vec<String> {
        t.turns()
            .map(|turn| turn.user.as_ref().unwrap().text.clone())
            .collect()
    };
    let mut t = Transcript::keeping(4);
    t.apply(heard("new one", Heard::Final));
    t.apply(heard("new two", Heard::Partial));
    assert_eq!(t.restore_before((0..5).map(kept)), 2);
    assert_eq!(lines(&t), ["line 3", "line 4", "new one", "new two"]);
    let ids: Vec<u64> = t.entries().iter().map(|entry| entry.id).collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        ids.len(),
        "every entry keeps an id of its own"
    );
    // The line still being heard is the newest turn's, not a kept one's.
    t.apply(heard("new two, done", Heard::Final));
    assert_eq!(lines(&t), ["line 3", "line 4", "new one", "new two, done"]);
    assert_eq!(t.restore_before((0..2).map(kept)), 0, "no room is no turns");
    assert_eq!(Transcript::new().restore_before((0..2).map(kept)), 2);
}
