//! The agent's queue while a turn runs: the steering messages it takes in mid-turn and the follow-ups it
//! takes when the turn ends, as removable chips over the composer, so steering is no longer invisible; and the turn's
//! clock, which ticks once a second only while a turn runs and then freezes ("worked 1m4s"). After pido's queue and
//! turn clock (MIT; pi-rpc protocol.rs:16-32, 349-450 and pido state.rs:1020-1040): the shapes are re-derived, no code
//! is taken.
//!
//! - [`SteerQueue`]: the queue as the agent last reported it ([`SteerQueue::update`], pi's `queue_update`), its
//!   [`QueueChip`]s, and the [`QueueCommand`]s a removal or Escape sends. The agent's queue clears only as a whole, so
//!   removing one message clears the queue and queues the others again, in order.
//! - [`TurnClock`]: when the running turn began, its words, and when the next redraw is due (none at rest).
//!
//! Plain data, std only; the chips' view is [`crate::steer_queue_view`] (feature `view`). A host maps its own events
//! in and sends the commands its own way.

/// Which of the agent's two queues a message waits in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Queued {
    /// Taken in during the running turn, after its tool calls.
    Steer,
    /// Taken in once the turn ends.
    FollowUp,
}

impl Queued {
    /// The kind's word on its chip.
    pub const fn word(self) -> &'static str {
        match self {
            Queued::Steer => "steer",
            Queued::FollowUp => "follow-up",
        }
    }
}

/// What the panel asks the agent to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueCommand {
    /// Queue a steering message.
    Steer(String),
    /// Queue a follow-up.
    FollowUp(String),
    /// Drop every queued message.
    ClearQueue,
    /// Stop the running turn.
    Abort,
}

/// One queued message as a chip: its kind, its place in the queue and its words (clipped to [`CHIP_CHARS`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueChip {
    pub kind: Queued,
    /// Its place among all the chips (steering first, then follow-ups): what [`SteerQueue::remove`] takes.
    pub index: usize,
    pub words: String,
    /// The whole message, for the chip's description.
    pub full: String,
}

/// The longest a chip's words run, in characters, before an ellipsis.
pub const CHIP_CHARS: usize = 48;

/// The agent's queue as last reported.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteerQueue {
    steering: Vec<String>,
    follow_up: Vec<String>,
}

impl SteerQueue {
    /// The queue the agent reported (`queue_update`); whether it changed.
    pub fn update(&mut self, steering: Vec<String>, follow_up: Vec<String>) -> bool {
        if self.steering == steering && self.follow_up == follow_up {
            return false;
        }
        self.steering = steering;
        self.follow_up = follow_up;
        true
    }

    /// How many messages wait.
    pub fn len(&self) -> usize {
        self.steering.len() + self.follow_up.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The chips, steering first, then follow-ups, each in queue order.
    pub fn chips(&self) -> Vec<QueueChip> {
        self.messages()
            .enumerate()
            .map(|(index, (kind, text))| QueueChip {
                kind,
                index,
                words: clip_words(text, CHIP_CHARS),
                full: text.to_string(),
            })
            .collect()
    }

    /// Every message with its kind, steering first.
    fn messages(&self) -> impl Iterator<Item = (Queued, &str)> {
        self.steering
            .iter()
            .map(|t| (Queued::Steer, t.as_str()))
            .chain(
                self.follow_up
                    .iter()
                    .map(|t| (Queued::FollowUp, t.as_str())),
            )
    }

    /// Removes chip `index`: the commands that do it (clear the queue, then queue the rest again in order), the queue
    /// already showing the rest. Nothing for an index past the chips.
    pub fn remove(&mut self, index: usize) -> Vec<QueueCommand> {
        if index >= self.len() {
            return Vec::new();
        }
        if index < self.steering.len() {
            self.steering.remove(index);
        } else {
            self.follow_up.remove(index - self.steering.len());
        }
        let mut commands = vec![QueueCommand::ClearQueue];
        commands.extend(self.messages().map(|(kind, text)| match kind {
            Queued::Steer => QueueCommand::Steer(text.to_string()),
            Queued::FollowUp => QueueCommand::FollowUp(text.to_string()),
        }));
        commands
    }

    /// Escape in the composer: the queue is cleared (when anything waits) and a running turn stopped.
    pub fn escape(&mut self, turn_running: bool) -> Vec<QueueCommand> {
        let mut commands = Vec::new();
        if !self.is_empty() {
            self.steering.clear();
            self.follow_up.clear();
            commands.push(QueueCommand::ClearQueue);
        }
        if turn_running {
            commands.push(QueueCommand::Abort);
        }
        commands
    }
}

/// `text` clipped to `max` characters, an ellipsis standing for the rest; one line (newlines become spaces); nothing
/// at all for a `max` of 0.
pub fn clip_words(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    let one_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        return one_line;
    }
    let kept: String = one_line.chars().take(max.saturating_sub(1)).collect();
    format!("{}\u{2026}", kept.trim_end())
}

/// The running turn's clock, in seconds on the host's own clock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TurnClock {
    started: Option<f64>,
    worked: Option<f64>,
}

impl TurnClock {
    /// A turn began at `now`.
    pub fn start(&mut self, now: f64) {
        self.started = Some(now);
        self.worked = None;
    }

    /// The turn ended at `now`: the clock freezes at what it worked.
    pub fn finish(&mut self, now: f64) {
        if let Some(started) = self.started.take() {
            self.worked = Some((now - started).max(0.0));
        }
    }

    /// Whether a turn runs.
    pub fn running(&self) -> bool {
        self.started.is_some()
    }

    /// The clock's words at `now`: "working 12s" while a turn runs, "worked 1m4s" once it ended, none before any.
    pub fn words(&self, now: f64) -> Option<String> {
        match (self.started, self.worked) {
            (Some(started), _) => Some(format!("working {}", duration_words(now - started))),
            (None, Some(worked)) => Some(format!("worked {}", duration_words(worked))),
            (None, None) => None,
        }
    }

    /// Seconds from `now` until the words change (the next whole second) while a turn runs; none at rest, so a host
    /// schedules nothing.
    pub fn next_redraw(&self, now: f64) -> Option<f64> {
        let started = self.started?;
        let elapsed = (now - started).max(0.0);
        elapsed.is_finite().then(|| elapsed.floor() + 1.0 - elapsed)
    }
}

/// Whole seconds as the clock says them: "4s", "1m4s", "1h2m".
pub fn duration_words(secs: f64) -> String {
    let whole = if secs.is_finite() && secs > 0.0 {
        secs.floor() as u64
    } else {
        0
    };
    let (h, m, s) = (whole / 3600, whole / 60 % 60, whole % 60);
    match (h, m) {
        (0, 0) => format!("{s}s"),
        (0, _) => format!("{m}m{s}s"),
        _ => format!("{h}h{m}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_string()).collect()
    }

    #[test]
    fn two_steering_and_one_follow_up_make_three_chips_in_order() {
        let mut q = SteerQueue::default();
        assert!(q.update(
            s(&["use the staging host", "skip the tests"]),
            s(&["then summarize"])
        ));
        let chips = q.chips();
        assert_eq!(chips.len(), 3);
        assert_eq!(
            chips.iter().map(|c| (c.kind, c.index)).collect::<Vec<_>>(),
            vec![
                (Queued::Steer, 0),
                (Queued::Steer, 1),
                (Queued::FollowUp, 2)
            ]
        );
        assert_eq!(chips[2].words, "then summarize");
        assert_eq!(Queued::Steer.word(), "steer");
        assert_eq!(Queued::FollowUp.word(), "follow-up");
        // The same report again changes nothing.
        assert!(!q.update(
            s(&["use the staging host", "skip the tests"]),
            s(&["then summarize"])
        ));
    }

    #[test]
    fn removing_one_clears_the_queue_and_queues_the_rest_again() {
        let mut q = SteerQueue::default();
        q.update(s(&["a", "b"]), s(&["c"]));
        assert_eq!(
            q.remove(0),
            vec![
                QueueCommand::ClearQueue,
                QueueCommand::Steer("b".into()),
                QueueCommand::FollowUp("c".into()),
            ]
        );
        assert_eq!(q.len(), 2, "the queue shows the rest at once");
        assert_eq!(
            q.remove(1),
            vec![QueueCommand::ClearQueue, QueueCommand::Steer("b".into())]
        );
        assert_eq!(q.remove(5), vec![], "past the chips: nothing");
        assert_eq!(q.remove(0), vec![QueueCommand::ClearQueue]);
        assert!(q.is_empty());
    }

    #[test]
    fn escape_clears_the_queue_and_stops_the_turn() {
        let mut q = SteerQueue::default();
        q.update(s(&["a"]), s(&[]));
        assert_eq!(
            q.escape(true),
            vec![QueueCommand::ClearQueue, QueueCommand::Abort]
        );
        assert!(q.is_empty());
        assert_eq!(q.escape(true), vec![QueueCommand::Abort], "nothing queued");
        assert_eq!(q.escape(false), vec![], "nothing queued, nothing running");
    }

    #[test]
    fn a_long_message_is_clipped_to_one_line() {
        let long = "please check the logs on the server\nand then the backup, and tell me which one is slower today";
        let mut q = SteerQueue::default();
        q.update(s(&[long]), s(&[]));
        let chip = &q.chips()[0];
        assert!(chip.words.chars().count() <= CHIP_CHARS);
        assert!(chip.words.ends_with('\u{2026}') && !chip.words.contains('\n'));
        assert_eq!(chip.full, long);
    }

    #[test]
    fn the_clock_ticks_only_while_a_turn_runs() {
        let mut clock = TurnClock::default();
        assert_eq!(clock.next_redraw(10.0), None, "no turn: nothing scheduled");
        assert_eq!(clock.words(10.0), None);
        clock.start(100.0);
        assert!(clock.running());
        assert_eq!(clock.words(112.3).as_deref(), Some("working 12s"));
        let due = clock.next_redraw(112.3).expect("a tick while running");
        assert!((due - 0.7).abs() < 1e-9, "{due}");
        clock.finish(164.0);
        assert!(!clock.running());
        assert_eq!(clock.next_redraw(170.0), None, "frozen: nothing scheduled");
        assert_eq!(clock.words(900.0).as_deref(), Some("worked 1m4s"));
    }

    #[test]
    fn durations_read_in_seconds_minutes_and_hours() {
        assert_eq!(duration_words(4.9), "4s");
        assert_eq!(duration_words(64.0), "1m4s");
        assert_eq!(duration_words(3720.0), "1h2m");
        assert_eq!(duration_words(-3.0), "0s");
        assert_eq!(duration_words(f64::NAN), "0s");
    }

    #[test]
    fn a_clock_without_end_asks_for_no_redraw_and_no_room_is_no_words() {
        let mut clock = TurnClock::default();
        clock.start(0.0);
        assert_eq!(clock.next_redraw(f64::INFINITY), None);
        assert_eq!(clock.next_redraw(0.25), Some(0.75));
        assert_eq!(clip_words("two words", 0), "");
        assert_eq!(clip_words("two words", 1), "\u{2026}");
    }
}
