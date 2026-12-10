//! The panel's view-model: what a conversation shows, in words and states, with no protocol in it.
//!
//! An app maps its own events into [`PanelEvent`]s and applies them to a [`Transcript`] (the phone app), or builds
//! the pieces itself from a reducer it already has (the macOS window builds them from its envelope's nodes). Every
//! type here is plain data: the words are already words (a tool's name is its label, a card is typed blocks), so
//! the view draws them as they are.

use crate::blocks::{self, TextBlock};

/// Where the user's line is: still being heard, sent and waiting for its echo, or settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineState {
    /// A partial transcript: the words may still change.
    Hearing,
    /// A typed line on its way.
    Sending,
    /// The final words.
    Settled,
}

/// What the user said (or typed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserLine {
    pub text: String,
    pub state: LineState,
    /// A short note under the bubble ("heard", "typed · sending").
    pub note: Option<String>,
}

/// Where a reply is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReplyState {
    Waiting,
    Streaming,
    Done,
    Interrupted,
}

impl ReplyState {
    /// The word the reply's head shows.
    pub fn word(self) -> &'static str {
        match self {
            ReplyState::Waiting => "waiting",
            ReplyState::Streaming => "replying",
            ReplyState::Done => "reply",
            ReplyState::Interrupted => "interrupted",
        }
    }

    /// The state as its description reads ("waiting", "streaming", "done", "interrupted").
    pub fn as_str(self) -> &'static str {
        match self {
            ReplyState::Waiting => "waiting",
            ReplyState::Streaming => "streaming",
            ReplyState::Done => "done",
            ReplyState::Interrupted => "interrupted",
        }
    }
}

/// The assistant's reply: its state, the voice that read it when it is not the usual one, and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub state: ReplyState,
    /// A badge naming the voice ("door", "operator"); `None` for the usual voice.
    pub voice: Option<String>,
    pub text: String,
}

impl Reply {
    /// The reply's words cut into blocks.
    pub fn blocks(&self) -> Vec<TextBlock> {
        blocks::blocks(&self.text)
    }
}

/// Where a tool call is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChipState {
    Running,
    Ok,
    Error,
}

/// One tool call, as a chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    /// What the chip says ("web search · 120 ms"): words, never a wire name.
    pub words: String,
    pub state: ChipState,
    /// The chip's reading for assistive technology, when it has one.
    pub value: Option<String>,
    /// A longer note for assistive technology.
    pub note: Option<String>,
}

impl Chip {
    pub fn new(words: impl Into<String>, state: ChipState) -> Self {
        Chip {
            words: words.into(),
            state,
            value: None,
            note: None,
        }
    }
}

/// A question the assistant asks back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub title: String,
    pub options: Vec<String>,
    pub note: Option<String>,
}

/// One labeled value of a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

/// One bar of a card's bar block.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub label: String,
    pub value: f64,
}

/// One labeled series of a line block: its values in order (x is the index).
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub label: String,
    pub values: Vec<f64>,
}

/// One row of a links block: its label, a detail line and where it points (none: plain words). Drawing a row never
/// opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRow {
    pub label: String,
    pub detail: Option<String>,
    pub url: Option<String>,
}

/// A picture a card shows, by the host's key for its pixels (a content hash), with the words that stand for it. The
/// pixels are not in the card: the host puts them in the picture store (`pictures`, with the view) when they arrive,
/// so a card never changes because its picture came, and a host without them still draws the words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub key: String,
    pub alt: String,
}

/// One already-typed block of a card.
#[derive(Clone, Debug, PartialEq)]
pub enum CardBlock {
    /// A paragraph.
    Text(String),
    /// Labeled values, one per row.
    Facts(Vec<Fact>),
    /// A table: its header and its rows of cells.
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    /// Bars scaled to the largest value.
    Bars(Vec<Bar>),
    /// Lines over a shared value range, one per series; a sparkline is one small line without labels.
    Line { series: Vec<Series>, spark: bool },
    /// Rows of links, each with its destination's host shown; drawing never opens one.
    Links(Vec<LinkRow>),
    /// A picture, drawn from the picture store by its key, else its words.
    Picture(Picture),
}

/// A card a tool showed: a title, a one-line summary and its blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub title: String,
    pub summary: Option<String>,
    pub blocks: Vec<CardBlock>,
}

/// One turn: what the user said, the tools that ran, the reply, the cards and a question asked back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// The host's id for the turn, once it named one (a reply's turn id).
    pub key: Option<String>,
    pub user: Option<UserLine>,
    pub chips: Vec<Chip>,
    pub reply: Option<Reply>,
    pub cards: Vec<Card>,
    pub ask: Option<Ask>,
}

/// What a transcript entry is.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A turn (boxed: it is far larger than the other entries).
    Turn(Box<Turn>),
    /// A rule between sessions, with its words.
    Divider(String),
    /// An error the host reported: its code and its words.
    Notice { code: String, words: String },
}

/// One entry of the transcript, with an id that stays the same while the entry lives.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub item: Item,
}

/// Whether the input row takes words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputMode {
    /// Nothing can be typed; the words say why.
    ReadOnly(String),
    /// The draft can be edited and sent.
    Open,
}

/// The input row's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub mode: InputMode,
    /// What has been typed and not sent.
    pub draft: String,
    /// What an empty draft shows.
    pub placeholder: String,
}

impl Input {
    /// An input row that only says why nothing can be typed.
    pub fn read_only(words: impl Into<String>) -> Self {
        Input {
            mode: InputMode::ReadOnly(words.into()),
            draft: String::new(),
            placeholder: String::new(),
        }
    }

    /// An input row that takes words.
    pub fn open(placeholder: impl Into<String>) -> Self {
        Input {
            mode: InputMode::Open,
            draft: String::new(),
            placeholder: placeholder.into(),
        }
    }
}

/// Whether a heard line is final.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Heard {
    Partial,
    Final,
}

/// One change to a transcript, in the panel's own words: an app maps its protocol's events to these.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelEvent {
    /// The session's phase word ("listening", "thinking", "idle").
    Phase(String),
    /// The user's words as heard so far, or final.
    Heard { text: String, heard: Heard },
    /// A revision of one identified utterance, including corrections after its reply starts.
    HeardFor {
        turn: String,
        text: String,
        heard: Heard,
    },
    /// A line the user typed, on its way.
    Sent { text: String },
    /// The newest typed line was accepted, so it leaves "sending". A stand-in accepts at once; a real send
    /// accepts when the gateway does.
    Landed,
    /// The reply to the open turn started; `turn` is the host's id for it.
    ReplyStarted { turn: String, voice: Option<String> },
    /// More words of a reply.
    ReplyDelta { turn: String, text: String },
    /// A reply finished.
    ReplyDone { turn: String },
    /// The newest reply was cut off.
    Interrupted,
    /// A tool call started in the open turn.
    ToolStarted { words: String },
    /// The newest running tool call ended.
    ToolEnded { state: ChipState, ms: Option<u64> },
    /// A finished tool call, reported once.
    Tool { words: String, state: ChipState },
    /// A card for the open turn.
    Card(Card),
    /// A question asked back in the open turn.
    Ask(Ask),
    /// An error.
    Notice { code: String, words: String },
    /// A rule between sessions.
    Divider(String),
}

/// The conversation as the panel shows it: the entries, oldest first, and the phase word.
#[derive(Clone, Debug, PartialEq)]
pub struct Transcript {
    entries: Vec<Entry>,
    phase: String,
    next_id: u64,
    keep: usize,
}

/// How many entries a transcript keeps by default (the oldest go first).
pub const KEEP: usize = 200;

impl Default for Transcript {
    fn default() -> Self {
        Transcript::new()
    }
}

impl Transcript {
    /// An empty transcript that keeps the newest [`KEEP`] entries.
    pub fn new() -> Self {
        Transcript::keeping(KEEP)
    }

    /// An empty transcript that keeps the newest `keep` entries (at least one).
    pub fn keeping(keep: usize) -> Self {
        Transcript {
            entries: Vec::new(),
            phase: "idle".to_string(),
            next_id: 0,
            keep: keep.max(1),
        }
    }

    /// The entries, oldest first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The session's phase word.
    pub fn phase(&self) -> &str {
        &self.phase
    }

    /// The turns, oldest first.
    pub fn turns(&self) -> impl Iterator<Item = &Turn> {
        self.entries.iter().filter_map(|entry| match &entry.item {
            Item::Turn(turn) => Some(turn.as_ref()),
            _ => None,
        })
    }

    /// Puts whole turns a host kept (an earlier conversation, read back after a relaunch) at the end, as they are.
    /// Returns how many went in. The keep limit holds: the oldest go first.
    pub fn restore(&mut self, turns: impl IntoIterator<Item = Turn>) -> usize {
        let mut count = 0;
        for turn in turns {
            self.push(Item::Turn(Box::new(turn)));
            count += 1;
        }
        count
    }

    /// Puts whole turns a host kept in front of what is there (an earlier conversation a host could only read after
    /// newer turns began). Returns how many went in. The keep limit holds: the oldest of them are left out.
    pub fn restore_before(&mut self, turns: impl IntoIterator<Item = Turn>) -> usize {
        let room = self.keep.saturating_sub(self.entries.len());
        let mut older: Vec<Turn> = turns.into_iter().collect();
        let extra = older.len().saturating_sub(room);
        older.drain(..extra);
        let count = older.len();
        let mut front = Vec::with_capacity(count);
        for turn in older {
            front.push(Entry {
                id: self.next_id,
                item: Item::Turn(Box::new(turn)),
            });
            self.next_id += 1;
        }
        self.entries.splice(0..0, front);
        count
    }

    /// Empties the transcript (a host's "clear conversation"); the phase word stays. Returns whether anything went.
    pub fn clear(&mut self) -> bool {
        let had = !self.entries.is_empty();
        self.entries.clear();
        had
    }

    /// Applies one event. Returns whether anything the panel shows changed.
    pub fn apply(&mut self, event: PanelEvent) -> bool {
        match event {
            PanelEvent::Phase(word) => {
                let moved = self.phase != word;
                self.phase = word;
                moved
            }
            PanelEvent::Heard { text, heard } => {
                let state = match heard {
                    Heard::Partial => LineState::Hearing,
                    Heard::Final => LineState::Settled,
                };
                self.user_line(text, state, "heard");
                true
            }
            PanelEvent::HeardFor {
                turn: key,
                text,
                heard,
            } => {
                let at = self.entries.iter().rposition(
                    |entry| matches!(&entry.item, Item::Turn(turn) if turn.key.as_ref() == Some(&key)),
                ).unwrap_or_else(|| self.push(Item::Turn(Box::new(Turn {
                    key: Some(key),
                    ..Turn::default()
                }))));
                self.turn_mut(at).user = Some(UserLine {
                    text,
                    state: match heard {
                        Heard::Partial => LineState::Hearing,
                        Heard::Final => LineState::Settled,
                    },
                    note: Some("heard".into()),
                });
                true
            }
            PanelEvent::Sent { text } => {
                self.user_line(text, LineState::Sending, "typed · sending");
                true
            }
            PanelEvent::Landed => self.land_typed(),
            PanelEvent::ReplyStarted { turn, voice } => {
                let at = self.turn_for(&turn);
                let reply = self.turn_mut(at).reply.get_or_insert_with(|| Reply {
                    state: ReplyState::Waiting,
                    voice: None,
                    text: String::new(),
                });
                if reply.state == ReplyState::Waiting {
                    reply.state = ReplyState::Streaming;
                }
                reply.voice = voice;
                true
            }
            PanelEvent::ReplyDelta { turn, text } => {
                let at = self.turn_for(&turn);
                let reply = self.turn_mut(at).reply.get_or_insert_with(|| Reply {
                    state: ReplyState::Streaming,
                    voice: None,
                    text: String::new(),
                });
                reply.text.push_str(&text);
                if reply.state == ReplyState::Waiting {
                    reply.state = ReplyState::Streaming;
                }
                true
            }
            PanelEvent::ReplyDone { turn } => {
                let at = self.turn_for(&turn);
                let reply = self.turn_mut(at).reply.get_or_insert_with(|| Reply {
                    state: ReplyState::Done,
                    voice: None,
                    text: String::new(),
                });
                if reply.state != ReplyState::Interrupted {
                    reply.state = ReplyState::Done;
                }
                true
            }
            PanelEvent::Interrupted => self.interrupt(),
            PanelEvent::ToolStarted { words } => {
                let at = self.open_turn();
                self.turn_mut(at)
                    .chips
                    .push(Chip::new(words, ChipState::Running));
                true
            }
            PanelEvent::ToolEnded { state, ms } => {
                let Some(chip) = self.last_turn_mut().and_then(|turn| {
                    turn.chips
                        .iter_mut()
                        .rev()
                        .find(|c| c.state == ChipState::Running)
                }) else {
                    return false;
                };
                chip.state = state;
                if let Some(ms) = ms {
                    chip.words = format!("{} · {ms} ms", chip.words);
                }
                true
            }
            PanelEvent::Tool { words, state } => {
                let at = self.open_turn();
                self.turn_mut(at).chips.push(Chip::new(words, state));
                true
            }
            PanelEvent::Card(card) => {
                let at = self.open_turn();
                let cards = &mut self.turn_mut(at).cards;
                match cards.iter_mut().find(|c| c.title == card.title) {
                    Some(same) => *same = card,
                    None => cards.push(card),
                }
                true
            }
            PanelEvent::Ask(ask) => {
                let at = self.open_turn();
                self.turn_mut(at).ask = Some(ask);
                true
            }
            PanelEvent::Notice { code, words } => {
                self.push(Item::Notice { code, words });
                true
            }
            PanelEvent::Divider(words) => {
                self.push(Item::Divider(words));
                true
            }
        }
    }

    fn push(&mut self, item: Item) -> usize {
        self.entries.push(Entry {
            id: self.next_id,
            item,
        });
        self.next_id += 1;
        if self.entries.len() > self.keep {
            let extra = self.entries.len() - self.keep;
            self.entries.drain(..extra);
        }
        self.entries.len() - 1
    }

    fn turn(&self, at: usize) -> &Turn {
        match &self.entries[at].item {
            Item::Turn(turn) => turn,
            other => unreachable!("entry {at} is not a turn: {other:?}"),
        }
    }

    fn turn_mut(&mut self, at: usize) -> &mut Turn {
        match &mut self.entries[at].item {
            Item::Turn(turn) => turn,
            other => unreachable!("entry {at} is not a turn: {other:?}"),
        }
    }

    fn last_turn_at(&self) -> Option<usize> {
        self.entries
            .iter()
            .rposition(|entry| matches!(entry.item, Item::Turn(_)))
    }

    fn last_turn_mut(&mut self) -> Option<&mut Turn> {
        let at = self.last_turn_at()?;
        Some(self.turn_mut(at))
    }

    /// The newest turn, or a new one when there is none.
    fn open_turn(&mut self) -> usize {
        match self.last_turn_at() {
            Some(at) => at,
            None => self.push(Item::Turn(Box::default())),
        }
    }

    /// The turn the host calls `key`; else the newest turn not yet named, which takes the name; else a new turn.
    fn turn_for(&mut self, key: &str) -> usize {
        let named = self.entries.iter().rposition(
            |entry| matches!(&entry.item, Item::Turn(turn) if turn.key.as_deref() == Some(key)),
        );
        if let Some(at) = named {
            return at;
        }
        let at = match self.last_turn_at() {
            Some(at) if self.turn(at).key.is_none() => at,
            _ => self.push(Item::Turn(Box::default())),
        };
        self.turn_mut(at).key = Some(key.to_string());
        at
    }

    /// The newest typed line was accepted: it leaves "sending" and the note reads "typed". Nothing changes when
    /// the newest line is not on its way.
    fn land_typed(&mut self) -> bool {
        let Some(at) = self.last_turn_at() else {
            return false;
        };
        let Some(line) = self.turn_mut(at).user.as_mut() else {
            return false;
        };
        if line.state != LineState::Sending {
            return false;
        }
        line.state = LineState::Settled;
        line.note = Some("typed".to_string());
        true
    }

    /// The user's words land in the newest turn while it has no reply and its line is not settled; else they open a
    /// new turn.
    fn user_line(&mut self, text: String, state: LineState, note: &str) {
        let open = self.last_turn_at().filter(|&at| {
            let turn = self.turn(at);
            turn.reply.is_none()
                && turn.chips.is_empty()
                && turn
                    .user
                    .as_ref()
                    .is_none_or(|line| line.state != LineState::Settled)
        });
        let at = match open {
            Some(at) => at,
            None => self.push(Item::Turn(Box::default())),
        };
        self.turn_mut(at).user = Some(UserLine {
            text,
            state,
            note: Some(note.to_string()),
        });
    }

    fn interrupt(&mut self) -> bool {
        let Some(reply) = self
            .entries
            .iter_mut()
            .rev()
            .find_map(|entry| match &mut entry.item {
                Item::Turn(turn) => turn.reply.as_mut(),
                _ => None,
            })
        else {
            return false;
        };
        if reply.state == ReplyState::Interrupted {
            return false;
        }
        reply.state = ReplyState::Interrupted;
        true
    }
}
