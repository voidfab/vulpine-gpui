//! Process panels: the creator kit's third tier, beside the compiled-in [`crate::Panel`] and the visual.v1 shader
//! nodes. A panel is a separate program in any language, in a folder with a `panel.json` ([`ProcessManifest`]), that
//! the host starts on the first open of one of its pages and speaks to in JSON lines over its stdin and stdout. It
//! needs no Rust build.
//!
//! The rules are pi-gpui's app plugins (MIT, Miroslaw Shpak; LICENSE-pi-gpui):
//!
//! - the host lists what a manifest contributes before the program starts; it starts on first use;
//! - a manifest for another protocol number is not loaded;
//! - every message is a notification with no reply, and an unknown method is ignored, so the protocol grows without
//!   breaking an older panel;
//! - a frame is taken only for a picture the manifest declares, base64 PNG or JPEG decoded to BGRA off the UI thread,
//!   and the picture it replaces is freed from the atlas;
//! - at most [`MAX_MESSAGES_PER_UPDATE`] messages are applied per update, with one notify for the batch;
//! - when the program exits, everything it showed is dropped, and a crash becomes one notice with stderr's last line.
//!
//! A host shows nothing of a program and starts nothing until the person trusts it ([`trust`]); it then runs in a
//! sandbox ([`sandbox`]: its own folder and a temp folder, nothing of the home folder, no network or other program
//! unless its manifest asks and the person granted it), supervised ([`supervise`]: memory and CPU limits, restarts with
//! a cap, at most four window wakes a second), in its own process group with only [`ENV_ALLOWED`] of the host's
//! environment narrowed further, and on macOS with the host's privacy grants disclaimed. On a system with no sandbox
//! nothing starts.
//!
//! The host decides which feed names a panel may be sent (the Admin: its read-only reads); vulpine names stay there.
//! The std half (this module) is the manifest, the wire, the program and the state it shows; the GPUI half is
//! [`view`] (feature `view`).

pub mod conformance;
mod manifest;
pub mod permissions;
mod run;
pub mod sandbox;
mod shown;
mod spawn;
pub mod supervise;
pub mod trust;
#[cfg(feature = "view")]
mod view;
pub mod wire;

pub use manifest::{
    discover, Contributes, Found, PanelSpec, ProcessManifest, StatusSpec, ViewSpec, CONTRIBUTES,
    MANIFEST_FILE, MAX_NAME, PROTOCOL, VIEW_SIDES,
};

pub use permissions::{Limits, Net, Permissions, DEFAULT_LIMITS, MAX_LIMITS};
pub use run::{
    finish_stopping, spawn_lazy, Event, ProcessHandle, Stopping, EVENT_QUEUE, MAX_LINE_BYTES,
    MAX_MESSAGE_BYTES, MAX_STDERR_LINE, SHUTDOWN_GRACE, STDERR_TAIL,
};
pub use shown::{
    Notice, RunState, Shown, StatusLine, Tabular, View, NO_PICTURE, STARTS_ON_OPEN, WAITING,
};
pub use spawn::{allowed_env, ENV_ALLOWED};
pub use supervise::{Breach, MAX_RESTARTS, MAX_WAKES_PER_SECOND};
pub use trust::{check_permissions, fingerprint, FileTrust, MemoryTrust, TrustStore};
#[cfg(feature = "view")]
pub use view::{tone_hexes, ProcessPanel};
pub use wire::{Out, Picture, Row, Tone};

/// The most messages applied in one update (one notify each batch).
pub const MAX_MESSAGES_PER_UPDATE: usize = 256;
