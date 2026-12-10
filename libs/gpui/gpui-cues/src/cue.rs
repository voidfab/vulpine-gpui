//! The fourteen cues and the three emphases: what a sound means, never how it sounds (a theme decides that).

use std::fmt;

/// One interface job a sound does. Every theme carries all fourteen, so switching themes changes the material and
/// never the meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cue {
    /// A button, link or nav press.
    Tap,
    /// One keystroke.
    Type,
    /// A choice in a dropdown, menu or list.
    Select,
    /// A switch thrown.
    Toggle,
    /// A panel, menu, drawer or dialog opening.
    Open,
    /// Closing and dismissing.
    Close,
    /// Confirmed completion.
    Success,
    /// A calm, recoverable refusal.
    Error,
    /// A route, page, gallery or carousel moving on.
    Navigate,
    /// Heads up, nothing broke: between success and error.
    Warning,
    /// Work has begun; nothing has landed.
    Loading,
    /// A result is there.
    Ready,
    /// Blocked until the person answers.
    Attention,
    /// A number rolling to a new value.
    Count,
}

impl Cue {
    /// Every cue, in cuelume's palette order (the order of a theme file and of the reel).
    pub const ALL: [Cue; 14] = [
        Cue::Tap,
        Cue::Type,
        Cue::Select,
        Cue::Toggle,
        Cue::Open,
        Cue::Close,
        Cue::Success,
        Cue::Error,
        Cue::Navigate,
        Cue::Warning,
        Cue::Loading,
        Cue::Ready,
        Cue::Attention,
        Cue::Count,
    ];

    /// The cue's name in a theme file.
    pub const fn name(self) -> &'static str {
        match self {
            Cue::Tap => "tap",
            Cue::Type => "type",
            Cue::Select => "select",
            Cue::Toggle => "toggle",
            Cue::Open => "open",
            Cue::Close => "close",
            Cue::Success => "success",
            Cue::Error => "error",
            Cue::Navigate => "navigate",
            Cue::Warning => "warning",
            Cue::Loading => "loading",
            Cue::Ready => "ready",
            Cue::Attention => "attention",
            Cue::Count => "count",
        }
    }

    /// The cue a theme file's name means, if any.
    pub fn from_name(name: &str) -> Option<Cue> {
        Cue::ALL.into_iter().find(|cue| cue.name() == name)
    }

    /// The cue's place in [`Cue::ALL`].
    pub const fn index(self) -> usize {
        self as usize
    }
}

impl fmt::Display for Cue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.name())
    }
}

/// How much the action matters. Most of the difference is which layers play: subtle leaves out the ornament (layers
/// from `normal`), and each cue has one layer of its own that only strong plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Emphasis {
    Subtle,
    #[default]
    Normal,
    Strong,
}

impl Emphasis {
    pub const ALL: [Emphasis; 3] = [Emphasis::Subtle, Emphasis::Normal, Emphasis::Strong];

    pub const fn name(self) -> &'static str {
        match self {
            Emphasis::Subtle => "subtle",
            Emphasis::Normal => "normal",
            Emphasis::Strong => "strong",
        }
    }

    pub fn from_name(name: &str) -> Option<Emphasis> {
        Emphasis::ALL
            .into_iter()
            .find(|emphasis| emphasis.name() == name)
    }
}

impl fmt::Display for Emphasis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.name())
    }
}
