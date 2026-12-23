//! The story graph adapter: ink, through bladeink, read as beats a player shows: a line (its speaker,
//! its words, its tags), a set of choices, or the end. The host feeds a choice in by its index.

use std::path::Path;

use vulpine_gpui_episode::{EpisodeStory, StoryBeat, StoryTag};

fn source() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny/story.ink"),
    )
    .expect("the tiny story")
}

fn line(beat: StoryBeat) -> (Option<String>, String, Vec<StoryTag>) {
    match beat {
        StoryBeat::Line(l) => (l.speaker, l.text, l.tags),
        other => panic!("expected a line, got {other:?}"),
    }
}

fn tag(key: &str, value: &str) -> StoryTag {
    StoryTag {
        key: key.into(),
        value: value.into(),
    }
}

#[test]
fn the_lines_come_with_their_speaker_and_tags() {
    let mut story = EpisodeStory::from_ink(&source()).expect("compiles");
    let (speaker, text, tags) = line(story.next_beat().unwrap());
    assert_eq!(speaker, None);
    assert_eq!(text, "Nothing moves here.");
    assert_eq!(tags, vec![tag("scene", "room"), tag("shot", "wide")]);
    let (speaker, text, tags) = line(story.next_beat().unwrap());
    assert_eq!(speaker.as_deref(), Some("Fox"));
    assert_eq!(text, "Hello.");
    assert_eq!(tags, vec![tag("play", "fox twitch")]);
    match story.next_beat().unwrap() {
        StoryBeat::Choices(choices) => {
            let words: Vec<_> = choices.iter().map(|c| c.text.as_str()).collect();
            assert_eq!(words, ["Say hello", "Say nothing"]);
            assert_eq!(choices[1].index, 1);
        }
        other => panic!("expected choices, got {other:?}"),
    }
}

#[test]
fn a_choice_fed_in_takes_its_branch_and_the_condition_reads_the_variable() {
    let mut story = EpisodeStory::from_ink(&source()).unwrap();
    while !matches!(story.next_beat().unwrap(), StoryBeat::Choices(_)) {}
    story.choose(0).expect("choice 0");
    let (speaker, text, tags) = line(story.next_beat().unwrap());
    assert_eq!((speaker.as_deref(), text.as_str()), (Some("Fox"), "Hi!"));
    assert_eq!(tags, vec![tag("card", "forecast sun,rain")]);
    assert_eq!(story.variable("lamps").as_deref(), Some("1"));
    assert_eq!(line(story.next_beat().unwrap()).1, "You said hello.");
    let (_, text, tags) = line(story.next_beat().unwrap());
    assert_eq!(text, "When you are done talking, everything rests.");
    assert_eq!(tags, vec![tag("rest", "")]);
    assert!(matches!(story.next_beat().unwrap(), StoryBeat::End));
    assert!(matches!(story.next_beat().unwrap(), StoryBeat::End));
}

#[test]
fn the_other_branch_and_the_refusals() {
    let mut story = EpisodeStory::from_ink(&source()).unwrap();
    while !matches!(story.next_beat().unwrap(), StoryBeat::Choices(_)) {}
    assert!(story.choose(7).unwrap_err().to_string().contains("7"));
    story.choose(1).unwrap();
    let (_, text, tags) = line(story.next_beat().unwrap());
    assert_eq!(text, "Crickets chat.");
    assert_eq!(tags, vec![tag("hold", "2.5")]);
    assert_eq!(line(story.next_beat().unwrap()).1, "You watched.");
    assert_eq!(story.variable("lamps").as_deref(), Some("0"));
    assert!(EpisodeStory::from_json("{not ink}").is_err());
    assert!(EpisodeStory::from_ink("* [a] -> nowhere").is_err());
}

#[test]
fn compiled_json_plays_the_same_as_the_source() {
    let json = EpisodeStory::compile(&source()).unwrap();
    let mut a = EpisodeStory::from_json(&json).unwrap();
    let mut b = EpisodeStory::from_ink(&source()).unwrap();
    for _ in 0..3 {
        assert_eq!(
            format!("{:?}", a.next_beat().unwrap()),
            format!("{:?}", b.next_beat().unwrap())
        );
    }
}
