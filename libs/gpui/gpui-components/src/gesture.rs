//! One interaction, one edit: a four-phase gesture adapter that turns a drag or a held key into exactly one edit,
//! whatever its pointer did on the way. Library-shaped: it holds the value the interaction started from and the one it
//! is at, and no document, undo or history type; the caller owns its history and decides what an [`Edit`] records.
//!
//! - **Begin** ([`Gesture::begin`]): a press opens a gesture at the value under it. A begin while one is open settles
//!   the open one first (its edit is returned), so two interactions never merge.
//! - **Update** ([`Gesture::update`]): each move while open; the caller previews it live, nothing is recorded.
//! - **Commit** ([`Gesture::commit`]): the release. One edit from the start to the end, or none when it was released
//!   where it started.
//! - **Cancel** ([`Gesture::cancel`]): Escape. The start value comes back for the caller to restore, and the rest of that
//!   press is ignored, so the pointer still held down cannot open a second gesture.
//! - **A press in the capture phase** ([`Gesture::on_capture_press`]) ends an interaction whose release was lost (the
//!   mouse-up landed outside the window) by committing it, and clears a cancelled press.
//! - **Focus loss** ([`Gesture::focus_lost`]) commits, for the same reason.
//!
//! Ported from tessel-editor (its four phases and the lost-release rule; `slider_gesture_tests.rs` for the cases below;
//! Copyright (c) 2026 Journey Studios, MIT, the notice in `libs/gpui/gpui-components/LICENSE-tessel-editor`). Reshaped:
//! generic over the value, no Kit slider events, the history rules left to the caller. Event-driven: it asks for no
//! frame.

/// What one finished interaction changed: the value it started from and the one it ended at (never equal).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit<T> {
    pub from: T,
    pub to: T,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase<T> {
    /// No interaction.
    Idle,
    /// An interaction is open: where it started, where it is now.
    Open { from: T, now: T },
    /// Cancelled: the rest of this press is ignored until the next press.
    Ended,
}

/// One control's gesture (keep it beside the control's retained state).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gesture<T> {
    phase: Phase<T>,
}

impl<T> Default for Gesture<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Gesture<T> {
    /// No interaction.
    pub const fn new() -> Self {
        Self { phase: Phase::Idle }
    }

    /// Whether an interaction is open.
    pub fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Open { .. })
    }

    /// Whether the press was cancelled and its rest is being ignored.
    pub fn is_ended(&self) -> bool {
        matches!(self.phase, Phase::Ended)
    }
}

impl<T: Clone + PartialEq> Gesture<T> {
    /// The value the open interaction is at, if one is open.
    pub fn current(&self) -> Option<&T> {
        match &self.phase {
            Phase::Open { now, .. } => Some(now),
            _ => None,
        }
    }

    /// Opens an interaction at `start`. One already open is settled first: its edit is returned for the caller to
    /// record before the new one begins.
    pub fn begin(&mut self, start: T) -> Option<Edit<T>> {
        let settled = self.commit();
        self.phase = Phase::Open {
            from: start.clone(),
            now: start,
        };
        settled
    }

    /// Moves the open interaction to `value`: true when it was applied (preview it), false when no interaction is
    /// open or the press was cancelled (drop it).
    pub fn update(&mut self, value: T) -> bool {
        match &mut self.phase {
            Phase::Open { now, .. } => {
                *now = value;
                true
            }
            _ => false,
        }
    }

    /// Ends the open interaction: one edit from its start to its end, or none when nothing is open or it ended where
    /// it began (no empty step).
    pub fn commit(&mut self) -> Option<Edit<T>> {
        match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Open { from, now } if from != now => Some(Edit { from, to: now }),
            Phase::Ended => {
                // A release after a cancel ends the ignored press; nothing was recorded.
                None
            }
            _ => None,
        }
    }

    /// Escape: ends the open interaction with no edit and returns the value it started from (restore it). The rest
    /// of this press is ignored until the next press. None when nothing was open.
    pub fn cancel(&mut self) -> Option<T> {
        match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Open { from, .. } => {
                self.phase = Phase::Ended;
                Some(from)
            }
            other => {
                self.phase = other;
                None
            }
        }
    }

    /// A press seen in the capture phase, before the control handles it: an interaction still open lost its release,
    /// so it is committed here (its edit returned); a cancelled press is forgotten. The control then begins as usual.
    pub fn on_capture_press(&mut self) -> Option<Edit<T>> {
        match self.phase {
            Phase::Ended => {
                self.phase = Phase::Idle;
                None
            }
            _ => self.commit(),
        }
    }

    /// The window or the control lost focus: the open interaction commits.
    pub fn focus_lost(&mut self) -> Option<Edit<T>> {
        self.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake pointer: press, moves, and a release that may be lost.
    fn drag(g: &mut Gesture<i32>, start: i32, moves: &[i32]) {
        assert!(
            g.on_capture_press().is_none(),
            "the previous drag was released"
        );
        assert!(g.begin(start).is_none());
        for m in moves {
            assert!(g.update(*m));
        }
    }

    #[test]
    fn many_updates_make_one_edit_from_the_start_to_the_end() {
        let mut g = Gesture::new();
        drag(&mut g, 100, &(101..=120).collect::<Vec<_>>());
        assert_eq!(g.current(), Some(&120));
        assert_eq!(g.commit(), Some(Edit { from: 100, to: 120 }));
        assert!(!g.is_open());
        assert_eq!(g.commit(), None, "one release, one edit");
    }

    #[test]
    fn a_lost_mouse_up_ends_in_exactly_one_commit_at_the_next_press() {
        let mut g = Gesture::new();
        g.begin(10);
        g.update(30);
        g.update(45);
        // The mouse-up landed outside the window: no commit. The next press, seen in the capture phase, ends it.
        let mut edits = Vec::new();
        edits.extend(g.on_capture_press());
        g.begin(45);
        g.update(50);
        edits.extend(g.commit());
        assert_eq!(
            edits,
            vec![Edit { from: 10, to: 45 }, Edit { from: 45, to: 50 }],
            "the lost drag is one edit, the next drag another"
        );
    }

    #[test]
    fn escape_restores_the_start_value_and_ignores_the_rest_of_the_press() {
        let mut g = Gesture::new();
        g.begin(150);
        g.update(220);
        g.update(310);
        assert_eq!(g.cancel(), Some(150), "back to the value at begin");
        assert!(g.is_ended());
        assert!(!g.update(400), "the pointer still down moves nothing");
        assert_eq!(g.commit(), None, "and its release records nothing");
        assert!(!g.is_ended());
        assert_eq!(g.cancel(), None, "nothing open to cancel");
    }

    #[test]
    fn a_cancelled_press_is_cleared_by_the_next_press() {
        let mut g = Gesture::new();
        g.begin(1);
        g.update(2);
        g.cancel();
        assert_eq!(g.on_capture_press(), None);
        assert!(!g.is_ended());
        g.begin(1);
        g.update(3);
        assert_eq!(g.commit(), Some(Edit { from: 1, to: 3 }));
    }

    #[test]
    fn released_where_it_started_or_back_at_the_start_records_nothing() {
        let mut g = Gesture::new();
        g.begin(130);
        assert_eq!(g.commit(), None, "no empty step");
        g.begin(130);
        g.update(200);
        g.update(130);
        assert_eq!(g.commit(), None);
    }

    #[test]
    fn a_new_begin_settles_the_open_one_and_focus_loss_commits() {
        let mut g = Gesture::new();
        g.begin(100);
        g.update(150);
        assert_eq!(g.begin(40), Some(Edit { from: 100, to: 150 }));
        g.update(60);
        assert_eq!(g.focus_lost(), Some(Edit { from: 40, to: 60 }));
        assert_eq!(g.focus_lost(), None);
    }

    #[test]
    fn updates_without_a_begin_are_dropped() {
        let mut g: Gesture<i32> = Gesture::new();
        assert!(!g.update(5));
        assert_eq!(g.current(), None);
        assert_eq!(g.commit(), None);
    }
}
