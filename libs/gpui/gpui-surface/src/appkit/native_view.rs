//! Native content views in a GPUI window, interface `native-view/0`: a PDF in PDFKit's `PDFView`, a clip or a song in
//! AVKit's `AVPlayerView`, and anything Quick Look reads (a sheet, a slide deck, a Pages or Keynote file, every page of
//! it) in Quick Look's `QLPreviewView`, each placed on a GPUI element's bounds.
//!
//! The shape is re-derived from herdr-universal-preview's `herdr-native-view` (Apache-2.0; its LICENSE beside this
//! crate as `LICENSE-herdr-native-view`): a per-kind action allowlist, a file spec that only names an existing absolute
//! file, and the frame taken at paint time from the element's bounds intersected with the content mask. What differs:
//! no JSON (typed [`Action`] and [`Args`]), no web or Chromium kind (a web page is vulpine-gpui-components' webpanel),
//! and the view sits on gpui-fast's window composition, under GPUI's overlay surface, so a deferred draw (a menu, a
//! popover) lands above it with no holes cut.
//!
//! This half is pure (no window, no AppKit call): what a kind may do, what a spec may name, what the host can do.
//! [`host`] is the AppKit half.
//!
//! **What no action does:** run a shell, evaluate script text, or read a file the spec did not name. A view reads one
//! file, chosen when it is made; the only way to show another is a new view.

use std::fmt;
use std::path::{Path, PathBuf};

pub mod guard;
pub mod host;
pub use host::{NativeView, NativeViewElement};

/// The interface a host checks before using any of this.
pub const INTERFACE: &str = "native-view/0";

/// What a view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A PDF in PDFKit's view: every page, scrolled continuously, its text selectable.
    Pdf,
    /// A clip or a song in AVKit's player view; it never plays until asked.
    Media,
    /// Whatever Quick Look reads (Office, iWork, RTF, images, archives' listings), every page or sheet.
    QuickLook,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Pdf, Kind::Media, Kind::QuickLook];

    /// The kind's word in `native-view/0`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Pdf => "pdf",
            Kind::Media => "media",
            Kind::QuickLook => "quicklook",
        }
    }

    pub fn parse(word: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == word)
    }

    /// The only actions a view of this kind runs.
    pub fn actions(self) -> &'static [Action] {
        use Action::*;
        match self {
            Kind::Pdf => &[
                Focus,
                Blur,
                SetVisible,
                State,
                Dispose,
                PdfGoToPage,
                PdfNext,
                PdfPrevious,
                PdfZoomIn,
                PdfZoomOut,
                PdfFitWidth,
            ],
            Kind::Media => &[
                Focus,
                Blur,
                SetVisible,
                State,
                Dispose,
                MediaPlay,
                MediaPause,
                MediaSeek,
                MediaSetMuted,
                MediaSetVolume,
            ],
            Kind::QuickLook => &[Focus, Blur, SetVisible, State, Dispose],
        }
    }

    pub fn allows(self, action: Action) -> bool {
        self.actions().contains(&action)
    }
}

/// Every action any kind runs, by its `native-view/0` name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// The view takes the keyboard.
    Focus,
    /// The keyboard goes back to GPUI's view.
    Blur,
    /// [`Args::Visible`]: the host hides or shows the view (its state kept).
    SetVisible,
    /// The view's [`State`], changing nothing.
    State,
    /// The view goes now (as dropping its last handle does).
    Dispose,
    /// [`Args::Page`] (1-based).
    PdfGoToPage,
    PdfNext,
    PdfPrevious,
    PdfZoomIn,
    PdfZoomOut,
    /// Fit the page to the view's width again.
    PdfFitWidth,
    MediaPlay,
    MediaPause,
    /// [`Args::Seconds`] from the start.
    MediaSeek,
    /// [`Args::Flag`].
    MediaSetMuted,
    /// [`Args::Level`], 0 to 1.
    MediaSetVolume,
}

impl Action {
    pub const ALL: [Action; 16] = [
        Action::Focus,
        Action::Blur,
        Action::SetVisible,
        Action::State,
        Action::Dispose,
        Action::PdfGoToPage,
        Action::PdfNext,
        Action::PdfPrevious,
        Action::PdfZoomIn,
        Action::PdfZoomOut,
        Action::PdfFitWidth,
        Action::MediaPlay,
        Action::MediaPause,
        Action::MediaSeek,
        Action::MediaSetMuted,
        Action::MediaSetVolume,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Action::Focus => "focus",
            Action::Blur => "blur",
            Action::SetVisible => "setVisible",
            Action::State => "state",
            Action::Dispose => "dispose",
            Action::PdfGoToPage => "pdf.goToPage",
            Action::PdfNext => "pdf.next",
            Action::PdfPrevious => "pdf.previous",
            Action::PdfZoomIn => "pdf.zoomIn",
            Action::PdfZoomOut => "pdf.zoomOut",
            Action::PdfFitWidth => "pdf.fitWidth",
            Action::MediaPlay => "media.play",
            Action::MediaPause => "media.pause",
            Action::MediaSeek => "media.seek",
            Action::MediaSetMuted => "media.setMuted",
            Action::MediaSetVolume => "media.setVolume",
        }
    }

    pub fn parse(word: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.name() == word)
    }
}

/// An action's argument.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Args {
    #[default]
    None,
    /// A page, 1-based.
    Page(u32),
    /// A time in seconds from the start.
    Seconds(f64),
    /// On or off (muted, visible).
    Flag(bool),
    /// A level from 0 to 1 (a volume).
    Level(f32),
}

/// The action `word` if a `kind` view runs it; refused otherwise, never guessed.
pub fn check(kind: Kind, word: &str) -> Result<Action, Refusal> {
    let action = Action::parse(word).ok_or_else(|| Refusal::UnknownAction(word.to_string()))?;
    if !kind.allows(action) {
        return Err(Refusal::NotAllowed { kind, action });
    }
    Ok(action)
}

/// How far a view may trust its file's own code. No kind here runs any: a PDF's scripts, a document's macros and a
/// web archive's script stay off. [`Trust::Interactive`] is refused for every kind of this interface (it is the word a
/// later web kind would take, as herdr's does).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trust {
    #[default]
    Static,
    Interactive,
}

/// A validated request for one view: its kind and the one file it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub kind: Kind,
    /// Absolute, symlinks and `..` resolved: a regular file when the spec was checked. The view opens this path later,
    /// so what it reads is whatever the path holds then: keep the file in a folder only this process writes, and name
    /// that folder with [`Spec::within`].
    pub file: PathBuf,
    pub trust: Trust,
}

impl Spec {
    /// The spec for `kind` over `path` ([`canonical_file`]), static.
    pub fn new(kind: Kind, path: impl AsRef<Path>) -> Result<Spec, Refusal> {
        Spec::with_trust(kind, path, Trust::Static)
    }

    pub fn with_trust(kind: Kind, path: impl AsRef<Path>, trust: Trust) -> Result<Spec, Refusal> {
        if trust == Trust::Interactive {
            return Err(Refusal::Trust(kind));
        }
        Ok(Spec {
            kind,
            file: canonical_file(path.as_ref())?,
            trust,
        })
    }

    /// The spec, refused unless its file lies inside one of `roots` (each resolved as the file is): a host names the
    /// folders it writes, so a symlink or a path from elsewhere cannot point a view at another file.
    pub fn within(self, roots: &[impl AsRef<Path>]) -> Result<Spec, Refusal> {
        let inside = roots.iter().any(|root| {
            std::fs::canonicalize(root.as_ref()).is_ok_and(|root| self.file.starts_with(root))
        });
        if inside {
            Ok(self)
        } else {
            Err(Refusal::Path(format!(
                "{} is outside the folders this host reads",
                self.redacted()
            )))
        }
    }

    /// For a log: the file's name only, never its folder.
    pub fn redacted(&self) -> String {
        self.file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// An absolute path to an existing regular file, symlinks and `..` resolved. A relative path is refused: it would
/// be read against whatever folder the app runs in.
pub fn canonical_file(path: &Path) -> Result<PathBuf, Refusal> {
    if !path.is_absolute() {
        return Err(Refusal::Path(format!("not absolute: {}", path.display())));
    }
    let real = std::fs::canonicalize(path)
        .map_err(|e| Refusal::Path(format!("cannot open {}: {e}", path.display())))?;
    let meta = std::fs::metadata(&real).map_err(|e| Refusal::Path(e.to_string()))?;
    if !meta.is_file() {
        return Err(Refusal::Path(format!("not a file: {}", real.display())));
    }
    Ok(real)
}

/// Why something was refused, in words a host can show.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// No action of the interface has this name.
    UnknownAction(String),
    /// The action is not on this kind's allowlist.
    NotAllowed { kind: Kind, action: Action },
    /// The action needs another argument (what it needs, in words).
    Args(&'static str),
    /// The spec named no readable absolute file.
    Path(String),
    /// [`Trust::Interactive`] asked of a kind that runs no file's code.
    Trust(Kind),
    /// The platform cannot host this kind (not a Mac, a missing framework, no window).
    Unavailable(String),
    /// The view was disposed.
    Gone,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::UnknownAction(word) => write!(f, "`{word}` is not a native-view action"),
            Refusal::NotAllowed { kind, action } => write!(
                f,
                "`{}` is not an action of {} views",
                action.name(),
                kind.name()
            ),
            Refusal::Args(what) => write!(f, "the action needs {what}"),
            Refusal::Path(why) => write!(f, "{why}"),
            Refusal::Trust(kind) => write!(f, "{} views never run a file's code", kind.name()),
            Refusal::Unavailable(why) => write!(f, "{why}"),
            Refusal::Gone => write!(f, "the view is gone"),
        }
    }
}

impl std::error::Error for Refusal {}

/// What a view reports after an action (or [`Action::State`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Placed on its element and not hidden.
    pub shown: bool,
    /// A PDF's page shown and its page count.
    pub page: Option<(u32, u32)>,
    /// A clip's playback.
    pub media: Option<Playback>,
    /// What was kept from leaving the window: a PDF's links refused, or the clicks a Quick Look document's shield took.
    pub refused: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playback {
    pub playing: bool,
    pub seconds: f64,
    pub duration: Option<f64>,
    pub muted: bool,
}

/// What this host can do, for feature detection (a creator-kit host asks before it offers a kind).
#[derive(Clone, Debug, PartialEq)]
pub struct HostFeatures {
    pub interface: &'static str,
    /// The kinds this process can make, with their actions (empty off a Mac or without the frameworks).
    pub kinds: Vec<(Kind, &'static [Action])>,
}

impl HostFeatures {
    pub fn offers(&self, kind: Kind) -> bool {
        self.kinds.iter().any(|(k, _)| *k == kind)
    }
}

/// The kinds the frameworks of this Mac provide (each kind's view class looked up, nothing made).
pub fn capabilities() -> HostFeatures {
    HostFeatures {
        interface: INTERFACE,
        kinds: Kind::ALL
            .into_iter()
            .filter(|k| host::available(*k))
            .map(|k| (k, k.actions()))
            .collect(),
    }
}

/// The rectangle a view is shown in this frame, window points from the top left: the element's `bounds` cut to the
/// content `mask`; `None` (hidden) when the cut is empty or the host `suppressed` it (an overlay that is not a deferred
/// draw, a pane drag).
pub fn visible_rect(bounds: [f32; 4], mask: [f32; 4], suppressed: bool) -> Option<[f32; 4]> {
    if suppressed {
        return None;
    }
    let cut = crate::placement::intersection(bounds, mask);
    (cut[2] >= 1.0 && cut[3] >= 1.0).then_some(cut)
}

#[cfg(test)]
#[path = "native_view_tests.rs"]
mod tests;
