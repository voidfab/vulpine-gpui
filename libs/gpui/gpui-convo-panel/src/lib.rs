//! The conversation panel as a GPUI component, shared by the macOS window and the phone app.
//!
//! Two halves, as the web's voice UI splits them (a view-model package and a view package):
//!
//! - **The view-model** ([`model`], [`blocks`]): turns with the user's line (partial or final), the tool chips, the
//!   reply and its blocks, cards as already-typed blocks, a question asked back, dividers and notices; the input
//!   row's state; and [`PanelEvent`], the panel's own events, which a [`Transcript`] applies. Plain data, no protocol:
//!   an app maps its own events into it.
//! - **The view** ([`view`], [`ConvoPanel`]): each piece as a labeled GPUI element drawn with a [`Tokens`] (the app's
//!   tokens), and the whole panel as one view whose actions (Send) are callbacks. A block's inline Markdown (bold,
//!   italic, strike, code, links) is read by [`inline`] and drawn as one styled text.
//!
//! The crate names no vulpine type and depends on GPUI alone, and builds for macOS and
//! the iOS simulator alike. The view is the default feature `view`; without it the crate is the view-model alone and
//! depends on nothing. `inline` is the GPUI half of the inline Markdown without the panel, and `mark` the header's
//! animated mark.

#[cfg(feature = "view")]
mod a11y;
pub mod blocks;
// The Changes list of what the model edited (its data), and its view.
pub mod changes;
#[cfg(feature = "view")]
pub mod changes_view;
pub mod inline;
#[cfg(feature = "view")]
pub mod look;
// The tokens read from the Mac's theme file, so a user's theme reaches every host.
#[cfg(feature = "serde")]
pub mod look_file;
pub mod model;
// The header's animated mark, a Lottie bound to the look. Its own feature; without it the panel's header draws no mark
// and the crate links no vector player.
#[cfg(feature = "mark")]
pub mod mark;
#[cfg(all(feature = "view", not(feature = "mark")))]
#[path = "mark_off.rs"]
mod mark;
#[cfg(feature = "view")]
mod panel;
#[cfg(feature = "view")]
pub mod pictures;
// Where the pieces are drawn, for a host that publishes them to assistive technology itself.
#[cfg(feature = "view")]
mod place;
// Older turns go in above without moving what the reader reads.
#[cfg(feature = "view")]
pub mod scroll_anchor;
pub mod seam;
// How a list of rows changed, as the fewest splices a virtual list can take while keeping its scroll.
pub mod splice;
// The agent's queued steer and follow-up messages and the running turn's clock (data), and their chips (view).
pub mod steer_queue;
#[cfg(feature = "view")]
pub mod steer_queue_view;
#[cfg(feature = "view")]
pub mod view;

#[cfg(feature = "view")]
pub use a11y::{clip, labeled, role_requires_keyboard_focus};
pub use blocks::{BlockKind, TextBlock};
#[cfg(feature = "view")]
pub use look::Tokens;
pub use model::{
    Ask, Bar, Card, CardBlock, Chip, ChipState, Entry, Fact, Heard, Input, InputMode, Item,
    LineState, LinkRow, PanelEvent, Picture, Reply, ReplyState, Series, Transcript, Turn, UserLine,
};
#[cfg(feature = "view")]
pub use panel::ConvoPanel;
#[cfg(feature = "view")]
pub use place::{reveal_by, PanelPiece};
