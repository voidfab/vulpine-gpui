//! The story graph: inkle's ink, through bladeink (its Rust port, Apache-2.0), read as the beats a
//! player shows. A line is its words, its speaker (a leading `Name: ` is the speaker) and its tags; ink's tags
//! (`# key: value`) are the episode's directions for the stage and the hooks (`scene`, `shot`, `look`, `play`,
//! `hold`, `card`, ...). Choices are fed back in by index, from a click, a key or a host's hook.

use bladeink::story::Story;

use crate::manifest::EpisodeError;

/// The longest a tag's seconds may ask for: an hour. A larger number is held to it.
pub(crate) const MAX_TAG_SECONDS: f64 = 3600.0;

/// How long one step of the ink may run before the story is held to be going round for ever, milliseconds. A line takes
/// microseconds; a loop with nothing in it never answers.
const STEP_LIMIT_MS: f32 = 2000.0;

/// How many beats, or lines with nothing in them, may follow each other without taking any time before the story is
/// held to be going round for ever. A tag-only beat is one, so a story may set its stage with thousands of them.
pub(crate) const BEATS_WITHOUT_TIME: usize = 4096;

/// The error of a story that goes round without a pause, `how` it did.
pub(crate) fn never_pauses(how: &str) -> EpisodeError {
    EpisodeError::Story(format!(
        "it never pauses: {how} (a loop needs a line that is held, or a choice)"
    ))
}

/// Seconds from a number out of a story or a host: `None` unless it is finite and not negative, and never more than
/// [`MAX_TAG_SECONDS`], so nothing that is timed by it waits, eases or repaints for ever.
pub(crate) fn bounded_seconds(seconds: f64) -> Option<f64> {
    (seconds.is_finite() && seconds >= 0.0).then(|| seconds.min(MAX_TAG_SECONDS))
}

/// The one reading of a word of a tag as seconds (see [`bounded_seconds`]).
pub(crate) fn tag_seconds(word: &str) -> Option<f64> {
    bounded_seconds(word.trim().parse().ok()?)
}

/// One `# key: value` tag (`# rest` is the key alone, its value empty).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryTag {
    pub key: String,
    pub value: String,
}

impl StoryTag {
    /// Reads `key: value`, `key value` or `key`. The first `:` splits wherever it is; only a tag without one splits at
    /// its first space. Both sides are trimmed.
    pub fn parse(text: &str) -> StoryTag {
        let text = text.trim();
        let split = text
            .find(':')
            .map(|i| (i, 1))
            .or_else(|| text.find(' ').map(|i| (i, 1)));
        match split {
            Some((i, n)) => StoryTag {
                key: text[..i].trim().to_string(),
                value: text[i + n..].trim().to_string(),
            },
            None => StoryTag {
                key: text.to_string(),
                value: String::new(),
            },
        }
    }

    /// The value as a number of seconds (`hold: 2.5`): none when it is not finite or is negative, an hour at most.
    pub fn seconds(&self) -> Option<f64> {
        tag_seconds(&self.value)
    }
}

impl std::fmt::Display for StoryTag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.value.is_empty() {
            write!(f, "{}", self.key)
        } else {
            write!(f, "{}: {}", self.key, self.value)
        }
    }
}

/// One line of the story.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryLine {
    pub speaker: Option<String>,
    pub text: String,
    pub tags: Vec<StoryTag>,
}

impl StoryLine {
    /// The tag with this key, if the line has one.
    pub fn tag(&self, key: &str) -> Option<&StoryTag> {
        self.tags.iter().find(|t| t.key == key)
    }
}

/// One choice on offer.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryChoice {
    pub index: usize,
    pub text: String,
    pub tags: Vec<StoryTag>,
}

/// What the story says next.
#[derive(Clone, Debug, PartialEq)]
pub enum StoryBeat {
    Line(StoryLine),
    Choices(Vec<StoryChoice>),
    End,
}

/// A running ink story.
pub struct EpisodeStory {
    story: Story,
}

/// A leading `Name: ` (a capitalized name of up to three words and 24 bytes) is the line's speaker.
fn speaker(text: &str) -> (Option<String>, String) {
    if let Some(i) = text.find(": ") {
        let name = &text[..i];
        let looks_like_a_name = !name.is_empty()
            && name.len() <= 24
            && name.chars().next().is_some_and(char::is_uppercase)
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " -'()".contains(c))
            && name.split(' ').count() <= 3;
        if looks_like_a_name {
            return (Some(name.to_string()), text[i + 2..].trim().to_string());
        }
    }
    (None, text.trim().to_string())
}

impl EpisodeStory {
    /// Loads compiled ink (`.ink.json`, as inklecate, Inky or bladeink's compiler write it). The seed is fixed, so ink's
    /// shuffles and randoms play the same on every run.
    pub fn from_json(json: &str) -> Result<EpisodeStory, EpisodeError> {
        let story =
            Story::new_with_seed(json, 1).map_err(|e| EpisodeError::Story(e.to_string()))?;
        Ok(EpisodeStory { story })
    }

    /// Compiles ink source to the JSON [`EpisodeStory::from_json`] reads (feature `ink-source`).
    #[cfg(feature = "ink-source")]
    pub fn compile(source: &str) -> Result<String, EpisodeError> {
        bladeink_compiler::Compiler::new()
            .compile(source)
            .map_err(|e| EpisodeError::Story(e.to_string()))
    }

    /// Compiles and loads ink source (feature `ink-source`).
    #[cfg(feature = "ink-source")]
    pub fn from_ink(source: &str) -> Result<EpisodeStory, EpisodeError> {
        EpisodeStory::from_json(&EpisodeStory::compile(source)?)
    }

    /// Loads a package's story in whichever format its manifest names.
    pub fn from_package(package: &crate::EpisodePackage) -> Result<EpisodeStory, EpisodeError> {
        let text = package.story_text()?;
        match package.manifest.story_format() {
            crate::StoryFormat::InkJson => EpisodeStory::from_json(&text),
            #[cfg(feature = "ink-source")]
            crate::StoryFormat::InkSource => EpisodeStory::from_ink(&text),
            #[cfg(not(feature = "ink-source"))]
            crate::StoryFormat::InkSource => Err(EpisodeError::Story(format!(
                "{} is ink source: build with the ink-source feature, or ship it compiled (.ink.json)",
                package.manifest.story
            ))),
        }
    }

    /// The next beat. After the end, the end again. A story that goes round without ever saying anything is an error.
    pub fn next_beat(&mut self) -> Result<StoryBeat, EpisodeError> {
        let err = |e: bladeink::story::error::StoryError| EpisodeError::Story(e.to_string());
        let mut blank = 0;
        while self.story.can_continue() {
            self.story.continue_async(STEP_LIMIT_MS).map_err(err)?;
            if self.story.is_async_continue_active() {
                return Err(never_pauses("a loop with nothing in it"));
            }
            let text = self.story.get_current_text().map_err(err)?;
            let tags: Vec<StoryTag> = self
                .story
                .get_current_tags()
                .map_err(err)?
                .iter()
                .map(|t| StoryTag::parse(t))
                .filter(|t| !t.key.is_empty())
                .collect();
            let (speaker, text) = speaker(&text);
            if text.is_empty() && tags.is_empty() {
                blank += 1;
                if blank >= BEATS_WITHOUT_TIME {
                    return Err(never_pauses("a run of empty lines"));
                }
                continue;
            }
            return Ok(StoryBeat::Line(StoryLine {
                speaker,
                text,
                tags,
            }));
        }
        let choices = self.story.get_current_choices();
        if choices.is_empty() {
            return Ok(StoryBeat::End);
        }
        Ok(StoryBeat::Choices(
            choices
                .iter()
                .enumerate()
                .map(|(index, c)| StoryChoice {
                    index,
                    text: c.text.trim().to_string(),
                    tags: c.tags.iter().map(|t| StoryTag::parse(t)).collect(),
                })
                .collect(),
        ))
    }

    /// Takes choice `index` of the choices on offer.
    pub fn choose(&mut self, index: usize) -> Result<(), EpisodeError> {
        let on_offer = self.story.get_current_choices().len();
        if index >= on_offer {
            return Err(EpisodeError::Story(format!(
                "choice {index} is not on offer ({on_offer} are)"
            )));
        }
        self.story
            .choose_choice_index(index)
            .map_err(|e| EpisodeError::Story(e.to_string()))
    }

    /// Sets the global string variable `name` (declared `VAR name = ""`) to `value`: true when set; false, and nothing
    /// changed, when the story declares no string of that name.
    pub fn set_text(&mut self, name: &str, value: &str) -> Result<bool, EpisodeError> {
        use bladeink::value_type::ValueType;
        if !matches!(self.story.get_variable(name), Some(ValueType::String(_))) {
            return Ok(false);
        }
        self.story
            .set_variable(name, &ValueType::from(value))
            .map_err(|e| EpisodeError::Story(e.to_string()))?;
        Ok(true)
    }

    /// A global variable's value as text (`VAR lamps = 0` reads "0").
    pub fn variable(&self, name: &str) -> Option<String> {
        use bladeink::value_type::ValueType;
        Some(match self.story.get_variable(name)? {
            ValueType::Bool(b) => b.to_string(),
            ValueType::Int(i) => i.to_string(),
            ValueType::Float(f) => f.to_string(),
            ValueType::String(s) => s.string,
            // A divert target, a list or a variable pointer has no plain text.
            _ => return None,
        })
    }
}
