//! The hook trait: what an episode tells its host, and the one thing a host may tell it back. A host
//! implements it outside this library (a voice for `narrate`, a choice made by speech for `poll_choice`, a panel of its
//! own for `card`, a line the player typed for `line`). Every method has a default that does nothing, so a host
//! supplies only what it has.

use std::collections::VecDeque;

use crate::story::{StoryChoice, StoryLine, StoryTag};

/// Who picked a choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceSource {
    /// A pointer click on the choice.
    Click,
    /// A key (its number, or Return on the highlighted one).
    Key,
    /// The host's [`EpisodeHooks::poll_choice`] (a voice picker, a remote).
    Hook,
}

/// A card for the host's visual channel (`# card: forecast sun,sun,clouds,rain`): its kind and its items, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeCard {
    pub kind: String,
    pub items: Vec<String>,
}

impl EpisodeCard {
    /// Reads a `card` tag's value: the kind, a space, then items split on commas.
    pub fn parse(value: &str) -> Option<EpisodeCard> {
        let value = value.trim();
        let (kind, rest) = value.split_once(' ').unwrap_or((value, ""));
        if kind.is_empty() {
            return None;
        }
        Some(EpisodeCard {
            kind: kind.to_string(),
            items: rest
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
        })
    }
}

/// What an episode tells its host, and how a host may pick a branch.
pub trait EpisodeHooks {
    /// A line is shown (and, with a narrator, spoken).
    fn narrate(&mut self, line: &StoryLine) {
        let _ = line;
    }
    /// Choices are on offer.
    fn offer(&mut self, choices: &[StoryChoice]) {
        let _ = choices;
    }
    /// A choice was taken.
    fn chose(&mut self, choice: &StoryChoice, source: ChoiceSource) {
        let _ = (choice, source);
    }
    /// A card is shown.
    fn card(&mut self, card: &EpisodeCard) {
        let _ = card;
    }
    /// Every tag of every line, the stage's included, as it is reached (a host's own directions: a voice, a house
    /// mirror, a sound).
    fn cue(&mut self, tag: &StoryTag) {
        let _ = tag;
    }
    /// The player gave a line: text typed into a board's page (its text input `field`) and returned. The story keeps
    /// it too when it declares a string variable of that name ([`crate::EpisodePlayer::give_line`]).
    fn line(&mut self, field: &str, text: &str) {
        let _ = (field, text);
    }
    /// Asked while choices are on offer: a host's picker answers the index it heard, or none.
    fn poll_choice(&mut self, choices: &[StoryChoice]) -> Option<usize> {
        let _ = choices;
        None
    }
    /// The story reached its end.
    fn ended(&mut self) {}
}

/// No hooks: the player alone (click and keyboard).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoHooks;

impl EpisodeHooks for NoHooks {}

/// One call a [`RecordingHooks`] saw.
#[derive(Clone, Debug, PartialEq)]
pub enum HookEvent {
    Narrate {
        speaker: Option<String>,
        text: String,
    },
    Offer(Vec<String>),
    Chose {
        index: usize,
        text: String,
        source: ChoiceSource,
    },
    Card(EpisodeCard),
    Cue(StoryTag),
    Line {
        field: String,
        text: String,
    },
    Ended,
}

/// A stub host for tests: records every call, and answers [`EpisodeHooks::poll_choice`] from `picks` in order (a
/// stand-in for a voice picker).
#[derive(Clone, Debug, Default)]
pub struct RecordingHooks {
    pub events: Vec<HookEvent>,
    pub picks: VecDeque<usize>,
}

impl EpisodeHooks for RecordingHooks {
    fn narrate(&mut self, line: &StoryLine) {
        self.events.push(HookEvent::Narrate {
            speaker: line.speaker.clone(),
            text: line.text.clone(),
        });
    }
    fn offer(&mut self, choices: &[StoryChoice]) {
        self.events.push(HookEvent::Offer(
            choices.iter().map(|c| c.text.clone()).collect(),
        ));
    }
    fn chose(&mut self, choice: &StoryChoice, source: ChoiceSource) {
        self.events.push(HookEvent::Chose {
            index: choice.index,
            text: choice.text.clone(),
            source,
        });
    }
    fn card(&mut self, card: &EpisodeCard) {
        self.events.push(HookEvent::Card(card.clone()));
    }
    fn cue(&mut self, tag: &StoryTag) {
        self.events.push(HookEvent::Cue(tag.clone()));
    }
    fn line(&mut self, field: &str, text: &str) {
        self.events.push(HookEvent::Line {
            field: field.to_string(),
            text: text.to_string(),
        });
    }
    fn poll_choice(&mut self, _choices: &[StoryChoice]) -> Option<usize> {
        self.picks.pop_front()
    }
    fn ended(&mut self) {
        self.events.push(HookEvent::Ended);
    }
}
