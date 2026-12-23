//! The player and its hooks: the story's beats paced by a clock the host gives, every line, offer,
//! choice, card and cue handed to the host's `EpisodeHooks` (a host's own, outside this library; here the
//! library's recording stub), the stage's directions queued for the stage,
//! and nothing scheduled while the episode waits on a choice.

use std::path::Path;

use vulpine_gpui_episode::{
    ChoiceSource, EpisodeCard, EpisodePlayer, EpisodeStory, HookEvent, RecordingHooks,
};

fn tiny() -> EpisodeStory {
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny/story.ink"),
    )
    .unwrap();
    EpisodeStory::from_ink(&source).unwrap()
}

/// Steps the player's clock by `dt` until it offers choices or ends, at most `cap` seconds.
fn run_until_waiting(player: &mut EpisodePlayer<RecordingHooks>, now: &mut f64, cap: f64) {
    let end = *now + cap;
    player.advance(*now).unwrap();
    while !player.waiting_for_choice() && !player.ended() && *now < end {
        *now = player
            .next_wake()
            .expect("a timed beat schedules its next wake");
        player.advance(*now).unwrap();
    }
}

#[test]
fn lines_are_narrated_one_at_a_time_and_held_for_reading() {
    let mut player = EpisodePlayer::new(tiny(), RecordingHooks::default());
    player.advance(0.0).unwrap();
    let caption = player.caption().expect("the first line");
    assert_eq!(caption.text, "Nothing moves here.");
    assert_eq!(
        player.hooks().events.len(),
        3,
        "{:?}",
        player.hooks().events
    );
    let wake = player.next_wake().expect("held");
    assert!(
        wake > 1.0 && wake < 4.0,
        "a short line is held 1 to 4 s, got {wake}"
    );
    player.advance(wake * 0.5).unwrap();
    assert_eq!(player.caption().unwrap().text, "Nothing moves here.");
    player.advance(wake).unwrap();
    assert_eq!(player.caption().unwrap().speaker.as_deref(), Some("Fox"));
    let cues: Vec<String> = player
        .take_stage_cues()
        .iter()
        .map(|t| t.to_string())
        .collect();
    assert_eq!(cues, ["scene: room", "shot: wide", "play: fox twitch"]);
    assert!(player.take_stage_cues().is_empty(), "taken once");
}

#[test]
fn an_offer_waits_with_no_wake_and_a_click_takes_the_branch() {
    let mut player = EpisodePlayer::new(tiny(), RecordingHooks::default());
    let mut now = 0.0;
    run_until_waiting(&mut player, &mut now, 30.0);
    assert!(player.waiting_for_choice());
    assert_eq!(
        player.next_wake(),
        None,
        "waiting on a choice schedules nothing"
    );
    let words: Vec<_> = player.choices().iter().map(|c| c.text.clone()).collect();
    assert_eq!(words, ["Say hello", "Say nothing"]);
    assert!(player.choose(5, ChoiceSource::Click).is_err());
    player.choose(0, ChoiceSource::Click).unwrap();
    now += 0.01;
    run_until_waiting(&mut player, &mut now, 60.0);
    assert!(player.ended());
    assert_eq!(player.next_wake(), None);
    let events = &player.hooks().events;
    assert!(events.contains(&HookEvent::Chose {
        index: 0,
        text: "Say hello".into(),
        source: ChoiceSource::Click
    }));
    assert!(events.contains(&HookEvent::Card(EpisodeCard {
        kind: "forecast".into(),
        items: vec!["sun".into(), "rain".into()],
    })));
    assert!(events.contains(&HookEvent::Ended));
    let narrated: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            HookEvent::Narrate { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        narrated,
        [
            "Nothing moves here.",
            "Hello.",
            "Hi!",
            "You said hello.",
            "When you are done talking, everything rests."
        ]
    );
}

#[test]
fn a_hook_may_pick_the_branch_and_a_hold_tag_sets_the_dwell() {
    // the stub stands in for a host's model picking a branch from speech
    let mut hooks = RecordingHooks::default();
    hooks.picks.push_back(1);
    let mut player = EpisodePlayer::new(tiny(), hooks);
    let mut now = 0.0;
    run_until_waiting(&mut player, &mut now, 30.0);
    // the offer is made, then the hook is asked on the next advance
    player.advance(now + 0.01).unwrap();
    assert!(!player.waiting_for_choice());
    let line = player.caption().expect("the quiet branch").clone();
    assert_eq!(line.text, "Crickets chat.");
    let held = player.next_wake().unwrap() - (now + 0.01);
    assert!(
        (held - 2.5).abs() < 1e-9,
        "hold: 2.5 sets the dwell, got {held}"
    );
    assert!(player.hooks().events.contains(&HookEvent::Chose {
        index: 1,
        text: "Say nothing".into(),
        source: ChoiceSource::Hook
    }));
}

/// A "(beat)" is a pause with nothing said: the last line's caption goes with it, so it never hangs over the next
/// shot.
#[test]
fn a_beat_takes_the_last_caption_away() {
    let story = EpisodeStory::from_ink(
        "Fox: First. # hold: 1\n(beat) # shot: wide # wait: 2\nFox: Second. # hold: 1\n-> END\n",
    )
    .unwrap();
    let mut player = EpisodePlayer::new(story, RecordingHooks::default());
    player.advance(0.0).unwrap();
    assert_eq!(player.caption().unwrap().text, "First.");
    player.advance(1.0).unwrap();
    assert!(player.caption().is_none(), "the beat clears it");
    assert_eq!(player.next_wake(), Some(3.0));
    player.advance(3.0).unwrap();
    assert_eq!(player.caption().unwrap().text, "Second.");
}

#[test]
fn a_board_tag_puts_the_next_choices_on_that_board_and_only_those() {
    let story = EpisodeStory::from_ink(
        "Fox: Which way? # board: sign # hold: 1\n* [Left] -> left\n* [Right] -> right\n\
         === left ===\nFox: Left. # hold: 1\n* [On] -> END\n=== right ===\nFox: Right. # hold: 1\n-> END\n",
    )
    .unwrap();
    let mut player = EpisodePlayer::new(story, RecordingHooks::default());
    let mut now = 0.0;
    assert_eq!(player.board(), None, "nothing waits yet");
    run_until_waiting(&mut player, &mut now, 10.0);
    assert!(player.waiting_for_choice());
    assert_eq!(player.board(), Some("sign"));
    player.choose(0, ChoiceSource::Click).unwrap();
    assert_eq!(player.board(), None, "the pick takes the board away");
    run_until_waiting(&mut player, &mut now, 10.0);
    assert!(player.waiting_for_choice());
    assert_eq!(
        player.board(),
        None,
        "the next choices were not put on a board"
    );
}

/// A board whose page has a line `note`, said back first thing once a way is taken (as the pilot's fork does).
const NOTED: &str = "VAR note = \"\"\nFox: Which way? # board: sign # hold: 1\n\
     * [Left] -> left\n* [Right] -> left\n\
     === left ===\n{ note != \"\":\n    Fox: You wrote \"{note}\". # hold: 2\n}\n\
     Fox: Left it is. # hold: 1\n-> END\n";

/// The first line shown after taking the first way, a line given on the board before it when `line` says so.
fn after_the_pick(
    line: Option<(&str, &str)>,
) -> (EpisodePlayer<RecordingHooks>, String, Vec<bool>) {
    let mut player = EpisodePlayer::new(
        EpisodeStory::from_ink(NOTED).unwrap(),
        RecordingHooks::default(),
    );
    let mut now = 0.0;
    run_until_waiting(&mut player, &mut now, 10.0);
    let mut kept = Vec::new();
    if let Some((field, text)) = line {
        kept.push(player.give_line(field, text).unwrap());
        kept.push(player.give_line("mood", "quiet").unwrap());
    }
    player.choose(0, ChoiceSource::Click).unwrap();
    player.advance(now).unwrap();
    let said = player
        .caption()
        .expect("a line after the pick")
        .text
        .clone();
    (player, said, kept)
}

#[test]
fn a_line_given_on_a_board_is_heard_and_kept_for_the_next_beat_to_say() {
    let (player, said, kept) = after_the_pick(Some(("note", "  the fox went north ")));
    assert_eq!(kept, [true, false], "the story declares note, not mood");
    assert_eq!(
        player.variable("note").as_deref(),
        Some("the fox went north")
    );
    assert_eq!(said, "You wrote \"the fox went north\".");
    let lines: Vec<&HookEvent> = player
        .hooks()
        .events
        .iter()
        .filter(|e| matches!(e, HookEvent::Line { .. }))
        .collect();
    assert_eq!(
        lines,
        [
            &HookEvent::Line {
                field: "note".into(),
                text: "the fox went north".into()
            },
            &HookEvent::Line {
                field: "mood".into(),
                text: "quiet".into()
            },
        ],
        "the hooks hear every line, kept or not"
    );
    // without a line the tunnel says nothing and the story goes on as before
    let (_, said, _) = after_the_pick(None);
    assert_eq!(said, "Left it is.");
}

/// Plays `source` from the top on a thread of its own (a story that never yields would hold the test for good) and
/// answers what the first `advance` said, how many calls the hooks saw and the wake it left.
fn first_advance(source: &str) -> (Result<(), String>, usize, Option<f64>) {
    let source = source.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let story = EpisodeStory::from_ink(&source).expect("compiles");
        let mut player = EpisodePlayer::new(story, RecordingHooks::default());
        let said = player.advance(0.0).map_err(|e| e.to_string());
        let _ = tx.send((said, player.hooks().events.len(), player.next_wake()));
    });
    rx.recv_timeout(std::time::Duration::from_secs(20))
        .expect("the advance returned")
}

#[test]
fn a_story_loop_that_takes_no_time_is_an_error_a_host_can_show_and_asks_for_no_wake() {
    for (what, source) in [
        (
            "a line held for no time",
            "-> a\n=== a ===\nx # hold: 0\n-> a\n",
        ),
        (
            "a line of tags alone",
            "-> a\n=== a ===\n(beat) # shot: wide\n-> a\n",
        ),
        ("a line with no words", "-> a\n=== a ===\n{\"\"}\n-> a\n"),
        ("a loop with nothing in it", "-> a\n=== a ===\n-> a\n"),
    ] {
        let (said, _, wake) = first_advance(source);
        let why = said.expect_err(what);
        assert!(why.contains("never pauses"), "{what}: {why}");
        assert_eq!(wake, None, "{what}: nothing more is asked");
    }
}

#[test]
fn a_long_run_of_tag_only_beats_still_plays_in_one_call() {
    let mut source = "(beat) # shot: wide\n".repeat(2000);
    source.push_str("Fox: Here. # hold: 1\n-> END\n");
    let (said, calls, wake) = first_advance(&source);
    assert_eq!(said, Ok(()));
    assert_eq!(calls, 2002, "2,000 cues, the line and its hold");
    assert_eq!(wake, Some(1.0));
}

#[test]
fn a_tags_seconds_are_finite_not_negative_and_at_most_an_hour() {
    for (tag, wake) in [
        ("hold: 1e20", Some(3600.0)),
        ("hold: 2.5", Some(2.5)),
        // not a length of time: the reading pace, as with no tag
        ("hold: inf", Some(1.6)),
        ("hold: nan", Some(1.6)),
        ("hold: -3", Some(1.6)),
    ] {
        let (said, _, at) = first_advance(&format!("Hi. # {tag}\n-> END\n"));
        assert_eq!((said, at), (Ok(()), wake), "{tag}");
    }
    let (_, _, at) = first_advance("(beat) # wait: 1e30\nHi.\n-> END\n");
    assert_eq!(at, Some(3600.0));
}
