//! The player: the story's beats paced by the host's clock. Each line is shown and held for reading (or for its
//! `hold:` seconds), every tag reaches the hooks, the stage's tags are queued for the stage, and a set of choices
//! waits, with nothing scheduled, until a click, a key or the host's hook picks one. [`EpisodePlayer::next_wake`] is
//! the only timer a host keeps: a view at rest between beats draws nothing.
//!
//! A line tagged `# board: <name>` puts the next choice set on that board (a surface in the world, the manifest's
//! `[boards.<name>]`): [`EpisodePlayer::board`] names it while those choices wait, and the view decides whether they
//! are drawn there or over the frame. The choices, the hooks and the branch are the same either way.
//!
//! A line the player types into a board's page and returns ([`EpisodePlayer::give_line`]) goes to the hooks, and into
//! the story's string variable of the text input's name when it declares one (`VAR note = ""` for
//! `data-field="note"`): a later line says it back (`{note}`).

use crate::hooks::{ChoiceSource, EpisodeCard, EpisodeHooks};
use crate::manifest::EpisodeError;
use crate::story::{
    never_pauses, EpisodeStory, StoryBeat, StoryChoice, StoryLine, StoryTag, BEATS_WITHOUT_TIME,
};

/// The tags the stage acts on; the player queues them for [`EpisodePlayer::take_stage_cues`].
pub const STAGE_KEYS: [&str; 9] = [
    "scene", "shot", "look", "play", "wake", "rest", "lamp", "weather", "place",
];

/// A line that is only a pause: no caption, held for its `wait:` seconds (a screenplay's "(beat)"; ink drops an empty
/// line, so a pause is written as this word).
pub const BEAT: &str = "(beat)";

/// How long a line of `chars` characters is held when it names no `hold:` (seconds): a reading pace with a floor and a
/// ceiling.
pub fn reading_time(chars: usize) -> f64 {
    (1.4 + 0.06 * chars as f64).clamp(1.6, 7.0)
}

/// A story, its host's hooks and the clock between them.
pub struct EpisodePlayer<H: EpisodeHooks> {
    story: EpisodeStory,
    hooks: H,
    now: f64,
    caption: Option<StoryLine>,
    caption_since: f64,
    choices: Vec<StoryChoice>,
    card: Option<(EpisodeCard, f64)>,
    wake_at: Option<f64>,
    ended: bool,
    stage: Vec<StoryTag>,
    /// The board the next choice set goes on (a `board:` tag since the last offer).
    next_board: Option<String>,
    /// The board the choices on offer are on.
    board: Option<String>,
}

impl<H: EpisodeHooks> EpisodePlayer<H> {
    /// A player at the story's start; nothing is shown until the first [`EpisodePlayer::advance`].
    pub fn new(story: EpisodeStory, hooks: H) -> Self {
        EpisodePlayer {
            story,
            hooks,
            now: 0.0,
            caption: None,
            caption_since: 0.0,
            choices: Vec::new(),
            card: None,
            wake_at: Some(0.0),
            ended: false,
            stage: Vec::new(),
            next_board: None,
            board: None,
        }
    }

    /// Plays every beat that is due at `now` (seconds on the host's clock, never going back).
    ///
    /// # Errors
    ///
    /// The story's own error, or a story that goes round without ever pausing. The player stops there: it keeps what is
    /// on screen and asks for no further wake.
    pub fn advance(&mut self, now: f64) -> Result<(), EpisodeError> {
        self.now = now.max(self.now);
        if self.ended {
            return Ok(());
        }
        if !self.choices.is_empty() {
            match self.hooks.poll_choice(&self.choices) {
                Some(index) => self.choose(index, ChoiceSource::Hook)?,
                None => return Ok(()),
            }
        }
        let played = self.play_due();
        if played.is_err() {
            self.wake_at = None;
        }
        played
    }

    /// Plays the beats that are due: at most [`BEATS_WITHOUT_TIME`] in one call.
    fn play_due(&mut self) -> Result<(), EpisodeError> {
        for _ in 0..BEATS_WITHOUT_TIME {
            match self.wake_at {
                Some(at) if self.now >= at => {}
                _ => return Ok(()),
            }
            match self.story.next_beat()? {
                StoryBeat::Line(line) => {
                    let dwell = self.show(line);
                    self.wake_at = Some(self.now + dwell);
                    if dwell > 0.0 {
                        return Ok(());
                    }
                }
                StoryBeat::Choices(choices) => {
                    self.hooks.offer(&choices);
                    self.board = self.next_board.take();
                    self.choices = choices;
                    self.wake_at = None;
                    return Ok(());
                }
                StoryBeat::End => {
                    self.ended = true;
                    self.wake_at = None;
                    self.hooks.ended();
                    return Ok(());
                }
            }
        }
        Err(never_pauses("a run of beats held for no time"))
    }

    /// Shows one line: its tags to the hooks (and the stage's to the stage), its words to the caption and the
    /// narrator. Answers how long it is held.
    fn show(&mut self, line: StoryLine) -> f64 {
        for tag in &line.tags {
            self.hooks.cue(tag);
            if STAGE_KEYS.contains(&tag.key.as_str()) {
                self.stage.push(tag.clone());
            }
            if tag.key == "card"
                && let Some(card) = EpisodeCard::parse(&tag.value)
            {
                self.hooks.card(&card);
                self.card = Some((card, self.now));
            }
            if tag.key == "uncard" {
                self.card = None;
            }
            if tag.key == "board" {
                let name = tag.value.trim();
                self.next_board = (!name.is_empty()).then(|| name.to_string());
            }
        }
        let hold = line.tag("hold").and_then(StoryTag::seconds);
        if line.text.is_empty() || line.text == BEAT {
            self.caption = None;
            return line.tag("wait").and_then(StoryTag::seconds).unwrap_or(0.0);
        }
        self.hooks.narrate(&line);
        let dwell = hold.unwrap_or_else(|| reading_time(line.text.chars().count()));
        self.caption = Some(line);
        self.caption_since = self.now;
        dwell
    }

    /// Takes choice `index` of those on offer.
    pub fn choose(&mut self, index: usize, source: ChoiceSource) -> Result<(), EpisodeError> {
        let Some(choice) = self.choices.get(index).cloned() else {
            return Err(EpisodeError::Story(format!(
                "choice {index} is not on offer ({} are)",
                self.choices.len()
            )));
        };
        self.hooks.chose(&choice, source);
        self.story.choose(index)?;
        self.choices.clear();
        self.board = None;
        self.caption = None;
        self.wake_at = Some(self.now);
        Ok(())
    }

    /// The player gave a line (typed into a board's page, its text input `field`, and returned): told to the hooks
    /// and, when the story declares a string variable of that name, kept in it, so a later line can say it. Leading
    /// and trailing space is dropped. True when the story kept it.
    pub fn give_line(&mut self, field: &str, text: &str) -> Result<bool, EpisodeError> {
        let text = text.trim();
        self.hooks.line(field, text);
        self.story.set_text(field, text)
    }

    /// The line on screen.
    pub fn caption(&self) -> Option<&StoryLine> {
        self.caption.as_ref()
    }

    /// When the line on screen was shown.
    pub fn caption_since(&self) -> f64 {
        self.caption_since
    }

    /// The choices on offer (empty while none are).
    pub fn choices(&self) -> &[StoryChoice] {
        &self.choices
    }

    /// The card on screen and when it was shown.
    pub fn card(&self) -> Option<(&EpisodeCard, f64)> {
        self.card.as_ref().map(|(c, at)| (c, *at))
    }

    /// The board the choices on offer were put on (`# board: <name>`), while they wait.
    pub fn board(&self) -> Option<&str> {
        self.board.as_deref().filter(|_| !self.choices.is_empty())
    }

    pub fn waiting_for_choice(&self) -> bool {
        !self.choices.is_empty()
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    /// When the next beat is due; none while choices wait or after the end.
    pub fn next_wake(&self) -> Option<f64> {
        self.wake_at
    }

    /// The stage's tags reached since the last take, in order.
    pub fn take_stage_cues(&mut self) -> Vec<StoryTag> {
        std::mem::take(&mut self.stage)
    }

    pub fn hooks(&self) -> &H {
        &self.hooks
    }

    pub fn hooks_mut(&mut self) -> &mut H {
        &mut self.hooks
    }

    /// A global variable of the story, as text.
    pub fn variable(&self, name: &str) -> Option<String> {
        self.story.variable(name)
    }
}
