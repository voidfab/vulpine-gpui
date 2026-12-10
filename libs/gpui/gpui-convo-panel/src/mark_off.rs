//! The header's mark slot when the `mark` feature is off: the panel keeps one code path and the header draws no mark.
//! Nothing here names vulpine-gpui-surface, so a host that takes the panel without `mark` links no vector player. The
//! real slot is `mark.rs`.

use crate::look::Tokens;

/// The header's mark: none in this build.
pub(crate) struct MarkSlot;

impl MarkSlot {
    pub(crate) fn fox(_look: &Tokens) -> Self {
        MarkSlot
    }

    pub(crate) fn clear(&mut self) {}

    pub(crate) fn manual_clock(&mut self) {}

    pub(crate) fn sync(&mut self, _phase: &str, _cx: &mut gpui::App) {}

    pub(crate) fn set_look(&mut self, _look: &Tokens, _phase: &str, _cx: &mut gpui::App) {}

    pub(crate) fn badge(&self, _look: &Tokens) -> Option<gpui::AnyElement> {
        None
    }
}
