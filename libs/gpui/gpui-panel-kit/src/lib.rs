//! The creator kit's panel contract: a panel a person adds to a host window as ONE folder, with no edit to the host's
//! source.
//!
//! - [`Manifest`] (std only): what the host needs to list the panel (its id, its sidebar word, its header line) and the
//!   named [`Feed`]s it reads. [`Manifest::problems`] holds the rules every host shares.
//! - [`discover`] (std only, for a host's build script): every folder under a root that holds a `panel.rs`, turned into
//!   a registry file the host `include!`s. Adding a folder adds the panel; nothing else is edited.
//! - [`Panel`] (feature `view`): the manifest and two functions, `render` (the GPUI view) and `words` (every word
//!   the view draws, for the host's tests, its copy rules and a screen reader's review), over an [`Input`]: the feeds'
//!   JSON answers, the host's [`Tones`] and [`Type`], the clock and the reduced-motion answer.
//! - [`parts`] (feature `view`): the chrome every panel draws (a card, an eyebrow, the stale-read line, a status row,
//!   the hero figure) in the host's tones and type, so a panel's own code is its picture alone; and the role-carrying
//!   parts (a region, a switch, tabs, a list), each needing its accessible name.
//! - [`keys`] (std only): where an arrow, Home or End moves in a list or a tab strip, and a bounded number.
//!
//! The contract names no host type: a feed is a name and its answer is JSON; the colors are GPUI colors the host fills
//! from its own theme. A host decides which feed names it admits (the Admin: its read-only commands only).

pub mod discover;
#[cfg(feature = "view")]
mod fold;
/// Where an arrow, Home or End moves in a list or a tab strip, and a bounded number (std only).
pub mod keys;
mod manifest;
/// A panel's chrome: its card, eyebrow, stale-read line, status row and hero figure, and a tone at an alpha.
#[cfg(feature = "view")]
pub mod parts;
#[cfg(feature = "view")]
pub mod plots;
/// Where a panel's parts land, for a host's gate (feature `probe`; nothing without it).
#[cfg(feature = "view")]
pub mod probe;
#[cfg(all(feature = "process", unix))]
pub mod process;
#[cfg(feature = "view")]
mod view;

#[cfg(feature = "view")]
pub use fold::Fold;
pub use manifest::{is_id, Feed, Manifest, MAX_LABEL, MAX_LINE};
#[cfg(feature = "view")]
pub use view::{
    named, words_of, FeedState, Feeds, Folds, Fonts, Input, Links, NoLinks, Panel, ThreadFolds,
    Tones,
};

/// The GPUI and the JSON a panel is written against: a panel folder names only this crate (`vulpine_gpui_panel_kit::gpui`,
/// `vulpine_gpui_panel_kit::serde_json`), so it compiles in any host on the kit's pins.
#[cfg(feature = "view")]
pub use gpui;
#[cfg(feature = "view")]
pub use serde_json;
