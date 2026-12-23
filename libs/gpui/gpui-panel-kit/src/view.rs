//! The view half of the contract (feature `view`): the [`Panel`] a folder declares and the [`Input`] it draws from.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, rgb, AnyElement, App, Div, ElementId, InteractiveElement, Rgba, Role, SharedString,
    Stateful, StatefulInteractiveElement, Window,
};
use serde_json::Value;

use crate::Manifest;

/// One panel: its manifest and its two functions. A folder's `panel.rs` declares it as `pub static PANEL`.
pub struct Panel {
    pub manifest: Manifest,
    /// The body the host draws under its header. Draw from `input` only; ask for no frame at rest (a panel that moves
    /// stops moving under [`Input::reduced_motion`]).
    pub render: fn(&Input<'_>, &mut Window, &mut App) -> AnyElement,
    /// Every word `render` draws for this input, in reading order: the host's tests read the panel through it (its
    /// copy rules, its parity with the drawn tree), never through the pixels.
    pub words: fn(&Input<'_>) -> Vec<String>,
}

/// The host's answers, by feed name.
pub trait Feeds {
    /// The last answer of `name`, or `None` before its first.
    fn value(&self, name: &str) -> Option<&Value>;
    /// Whether the last attempt to read `name` failed (its value, if any, is an older one).
    fn failing(&self, _name: &str) -> bool {
        false
    }
    /// A number that changes exactly when `name`'s answer does, if the host keeps one (`None`: the host compares
    /// the answers themselves; a process panel is sent a feed only when it changed).
    fn stamp(&self, _name: &str) -> Option<u64> {
        None
    }
}

/// A JSON object as feeds, its keys the names (a test's fixture, or a host with nothing else to hand).
impl Feeds for serde_json::Map<String, Value> {
    fn value(&self, name: &str) -> Option<&Value> {
        self.get(name)
    }
}

/// The host's memory of a panel's folding sections ([`crate::Fold`]), by the section's id: whether one is open, and a
/// press that flips it. The host scopes it to the panel it draws and keeps the choice as its own pages keep theirs (the
/// Admin: per page, in the user's folds file, written by a live window only).
pub trait Folds {
    /// Whether section `id` is open: the kept choice, else `default_open`.
    fn open(&self, id: &str, default_open: bool) -> bool;
    /// Keeps a press: section `id` is now `open`.
    fn set(&self, id: &str, open: bool);
}

thread_local! {
    static PRESSED: RefCell<Vec<(String, bool)>> = const { RefCell::new(Vec::new()) };
}

/// The folds of a host that keeps none of its own (a test, a gallery): the presses on this thread, in memory only.
/// They are keyed by the section's bare id, not by panel: two panels drawn on one thread with these folds share a
/// section of the same id. A host that draws more than one panel passes each its own [`Folds`], scoped to the panel
/// (the Admin keys them by its page).
#[derive(Clone, Copy, Debug, Default)]
pub struct ThreadFolds;

impl ThreadFolds {
    /// Forgets every press (a test's clean start).
    pub fn reset() {
        PRESSED.with(|p| p.borrow_mut().clear());
    }
}

impl Folds for ThreadFolds {
    fn open(&self, id: &str, default_open: bool) -> bool {
        PRESSED.with(|p| {
            p.borrow()
                .iter()
                .find(|(k, _)| k == id)
                .map_or(default_open, |(_, open)| *open)
        })
    }

    fn set(&self, id: &str, open: bool) {
        PRESSED.with(|p| {
            let mut p = p.borrow_mut();
            p.retain(|(k, _)| k != id);
            p.push((id.to_string(), open));
        });
    }
}

/// The host's way to another of its pages, for a panel's read-only jump (a machine's "Open in Fleet"): the host
/// names the pages it can open and opens one with a row on it chosen. It only moves the person's view; it never
/// writes. A host with no pages of its own ([`NoLinks`]: a test, a gallery) offers none, and the panel draws no jump.
pub trait Links {
    /// Whether the host can open its page `page` (its id).
    fn offers(&self, page: &str) -> bool;
    /// Opens page `page` with row `row` on it chosen (a machine's name on the Fleet page), if it can.
    fn open(&self, page: &str, row: Option<&str>, cx: &mut App);
}

/// The links of a host with no pages of its own: none offered.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLinks;

impl Links for NoLinks {
    fn offers(&self, _page: &str) -> bool {
        false
    }

    fn open(&self, _page: &str, _row: Option<&str>, _cx: &mut App) {}
}

/// A feed as the panel sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FeedState<'a> {
    /// It has not answered yet.
    Waiting,
    /// Its last answer, read on the last try.
    Fresh(&'a Value),
    /// Its last answer, kept after the last try failed.
    Stale(&'a Value),
}

/// The host's colors, by what each is for (the host fills them from its theme on every draw, so a panel follows the
/// window's look and its light and high-contrast forms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    /// The page and the cards.
    pub ground: Rgba,
    /// The inner cards and wells.
    pub sunken: Rgba,
    /// A row or a control on a card.
    pub raised: Rgba,
    /// Lines between rows.
    pub line: Rgba,
    /// A card's edge.
    pub edge: Rgba,
    /// Body words.
    pub text: Rgba,
    /// Headings and figures.
    pub strong: Rgba,
    /// Secondary words.
    pub soft: Rgba,
    /// Counts and eyebrows.
    pub muted: Rgba,
    pub accent: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    pub info: Rgba,
}

impl Tones {
    /// Slate on dark: the tones of a host that brings none (a test, a gallery).
    pub fn slate() -> Tones {
        Tones {
            ground: rgb(0x0f172a),
            sunken: rgb(0x020617),
            raised: rgb(0x131c31),
            line: rgb(0x1e293b),
            edge: rgb(0x334155),
            text: rgb(0xe2e8f0),
            strong: rgb(0xf1f5f9),
            soft: rgb(0xcbd5e1),
            muted: rgb(0x64748b),
            accent: rgb(0xa5b4fc),
            good: rgb(0x6ee7b7),
            warn: rgb(0xfcd34d),
            bad: rgb(0xfda4af),
            info: rgb(0x7dd3fc),
        }
    }
}

/// The host's type: two families and five sizes, in points (no text under 11).
#[derive(Clone, Debug, PartialEq)]
pub struct Fonts {
    pub sans: SharedString,
    pub mono: SharedString,
    pub title: f32,
    pub heading: f32,
    pub body: f32,
    pub small: f32,
    pub tiny: f32,
}

impl Fonts {
    /// The system's families at the sizes of a host that brings none.
    pub fn system() -> Fonts {
        Fonts {
            sans: ".AppleSystemUIFont".into(),
            mono: "Menlo".into(),
            title: 20.0,
            heading: 14.0,
            body: 13.0,
            small: 12.0,
            tiny: 11.0,
        }
    }
}

/// What a panel draws from: the feeds, the host's tones and type, the clock, the reduced-motion answer and the host's
/// memory of the panel's folds.
pub struct Input<'a> {
    feeds: &'a dyn Feeds,
    folds: Rc<dyn Folds>,
    links: Rc<dyn Links>,
    pub tones: Tones,
    pub fonts: Fonts,
    /// The host's clock at its last answer, ms since the epoch (0: none yet).
    pub now_ms: u64,
    /// Monotonic presentation time, not the time of the last read.
    /// Hosts without a frame clock get the settled plot.
    pub animation_secs: Option<f64>,
    /// The person asked for reduced motion: draw still.
    pub reduced_motion: bool,
    /// The host's local time as minutes east of UTC at [`Input::now_ms`] (0: UTC, or a host that brings none), so a
    /// panel names an hour of the person's day from a UTC stamp in a feed.
    pub utc_offset_minutes: i32,
}

impl<'a> Input<'a> {
    /// `feeds` in slate, on the system's type, at no clock, with motion, its folds kept on this thread
    /// ([`ThreadFolds`]).
    pub fn new(feeds: &'a dyn Feeds) -> Input<'a> {
        Input {
            feeds,
            folds: Rc::new(ThreadFolds),
            links: Rc::new(NoLinks),
            tones: Tones::slate(),
            fonts: Fonts::system(),
            now_ms: 0,
            animation_secs: None,
            reduced_motion: false,
            utc_offset_minutes: 0,
        }
    }

    pub fn with_utc_offset_minutes(self, utc_offset_minutes: i32) -> Input<'a> {
        Input {
            utc_offset_minutes,
            ..self
        }
    }

    /// The local hour of the day (0 to 23) of `ms` since the epoch, at the host's offset. The offset is the one at
    /// [`Input::now_ms`], applied to every stamp: across a clock change (summer time starting or ending), the hours of a
    /// week before it come out one hour off.
    pub fn local_hour(&self, ms: u64) -> u8 {
        let minutes = (ms / 60_000) as i64 + i64::from(self.utc_offset_minutes);
        (minutes.rem_euclid(24 * 60) / 60) as u8
    }

    pub fn with_tones(self, tones: Tones) -> Input<'a> {
        Input { tones, ..self }
    }

    pub fn with_fonts(self, fonts: Fonts) -> Input<'a> {
        Input { fonts, ..self }
    }

    pub fn at_ms(self, now_ms: u64) -> Input<'a> {
        Input { now_ms, ..self }
    }

    pub fn with_animation_secs(self, seconds: f64) -> Input<'a> {
        Input {
            animation_secs: Some(seconds),
            ..self
        }
    }

    /// A stale answer is a still, never a fresh event.
    pub fn plot_time(&self, stale: bool) -> Option<f64> {
        self.animation_secs
            .filter(|t| t.is_finite() && !self.reduced_motion && !stale)
    }

    pub fn with_reduced_motion(self, reduced_motion: bool) -> Input<'a> {
        Input {
            reduced_motion,
            ..self
        }
    }

    /// The host's memory of this panel's folds.
    pub fn with_folds(self, folds: Rc<dyn Folds>) -> Input<'a> {
        Input { folds, ..self }
    }

    /// The host's other pages, for a read-only jump ([`Links`]).
    pub fn with_links(self, links: Rc<dyn Links>) -> Input<'a> {
        Input { links, ..self }
    }

    /// The host's other pages (a jump's press keeps a handle).
    pub fn links(&self) -> Rc<dyn Links> {
        self.links.clone()
    }

    /// The host's memory of this panel's folds (a fold's press keeps a handle).
    pub fn folds(&self) -> Rc<dyn Folds> {
        self.folds.clone()
    }

    /// Feed `name` as it stands.
    pub fn state(&self, name: &str) -> FeedState<'a> {
        match self.feeds.value(name) {
            None => FeedState::Waiting,
            Some(value) if self.feeds.failing(name) => FeedState::Stale(value),
            Some(value) => FeedState::Fresh(value),
        }
    }

    /// Feed `name`'s stamp (see [`Feeds::stamp`]).
    pub fn stamp(&self, name: &str) -> Option<u64> {
        self.feeds.stamp(name)
    }

    /// Feed `name`'s last answer.
    pub fn value(&self, name: &str) -> Option<&'a Value> {
        self.feeds.value(name)
    }

    /// The value at a JSON pointer (`/components/0/state`) in feed `name`'s last answer.
    pub fn at(&self, name: &str, pointer: &str) -> Option<&'a Value> {
        self.value(name)?.pointer(pointer)
    }

    /// The array at `pointer` in feed `name` (empty when it is missing or not an array).
    pub fn list(&self, name: &str, pointer: &str) -> &'a [Value] {
        self.at(name, pointer)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// The words at `pointer` in feed `name`: a string as it is, a number or a boolean written out, else `None`.
    pub fn text(&self, name: &str, pointer: &str) -> Option<String> {
        words_of(self.at(name, pointer)?)
    }
}

/// A JSON leaf in words: a string as it is, a number or a boolean written out; `None` for null, an array or an object.
pub fn words_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// A node a screen reader finds: an element with an id, a role and a stable name (put live readings in the words it
/// holds, never in its name). The host's gate refuses an unnamed control.
pub fn named(id: impl Into<ElementId>, role: Role, name: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).role(role).aria_label(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_host_with_no_pages_offers_no_jump_and_a_hosts_links_reach_the_panel() {
        struct Fleet;
        impl Links for Fleet {
            fn offers(&self, page: &str) -> bool {
                page == "fleet"
            }
            fn open(&self, _: &str, _: Option<&str>, _: &mut App) {}
        }
        let feeds = serde_json::Map::new();
        let input = Input::new(&feeds);
        assert!(!input.links().offers("fleet"), "a gallery offers no page");
        let input = input.with_links(Rc::new(Fleet));
        assert!(input.links().offers("fleet") && !input.links().offers("reach"));
    }

    #[test]
    fn a_feed_is_waiting_fresh_or_stale() {
        struct Failing(serde_json::Map<String, Value>);
        impl Feeds for Failing {
            fn value(&self, name: &str) -> Option<&Value> {
                self.0.get(name)
            }
            fn failing(&self, name: &str) -> bool {
                name == "old"
            }
        }
        let feeds = Failing(
            json!({"new": {"n": 1}, "old": {"n": 2}})
                .as_object()
                .unwrap()
                .clone(),
        );
        let input = Input::new(&feeds);
        assert_eq!(input.state("none"), FeedState::Waiting);
        assert_eq!(input.state("new"), FeedState::Fresh(&json!({"n": 1})));
        assert_eq!(input.state("old"), FeedState::Stale(&json!({"n": 2})));
    }

    #[test]
    fn a_hosts_folds_are_the_inputs_and_a_thread_keeps_them_without_one() {
        struct Kept(RefCell<Vec<(String, bool)>>);
        impl Folds for Kept {
            fn open(&self, id: &str, default_open: bool) -> bool {
                self.0
                    .borrow()
                    .iter()
                    .find(|(k, _)| k == id)
                    .map_or(default_open, |(_, o)| *o)
            }
            fn set(&self, id: &str, open: bool) {
                self.0.borrow_mut().push((id.to_string(), open));
            }
        }
        let feeds = serde_json::Map::new();
        ThreadFolds::reset();
        let plain = Input::new(&feeds);
        assert!(!plain.folds().open("voice", false), "closed at first");
        plain.folds().set("voice", true);
        assert!(
            Input::new(&feeds).folds().open("voice", false),
            "a press is kept for the next draw"
        );
        ThreadFolds::reset();
        let kept = Rc::new(Kept(RefCell::new(vec![("brain".into(), true)])));
        let hosted = Input::new(&feeds).with_folds(kept.clone());
        assert!(hosted.folds().open("brain", false), "the host's choice");
        hosted.folds().set("house", true);
        assert_eq!(kept.0.borrow().last(), Some(&("house".to_string(), true)));
        assert!(
            !Input::new(&feeds).folds().open("house", false),
            "a hosted press is the host's, not the thread's"
        );
    }

    #[test]
    fn pointers_lists_and_words_read_the_json_and_nothing_else() {
        let feeds =
            json!({"health": {"parts": [{"name": "brain", "up": true, "ms": 12}], "note": null}})
                .as_object()
                .unwrap()
                .clone();
        let input = Input::new(&feeds).at_ms(5).with_reduced_motion(true);
        assert_eq!(input.list("health", "/parts").len(), 1);
        assert!(input.list("health", "/note").is_empty());
        assert!(input.list("nothing", "/parts").is_empty());
        assert_eq!(
            input.text("health", "/parts/0/name").as_deref(),
            Some("brain")
        );
        assert_eq!(input.text("health", "/parts/0/up").as_deref(), Some("true"));
        assert_eq!(input.text("health", "/parts/0/ms").as_deref(), Some("12"));
        assert_eq!(input.text("health", "/note"), None);
        assert_eq!((input.now_ms, input.reduced_motion), (5, true));
    }

    #[test]
    fn the_hour_of_a_stamp_is_named_at_the_hosts_offset() {
        let feeds = serde_json::Map::new();
        // UTC.
        let one_pm_utc = 1_792_069_200_000;
        let utc = Input::new(&feeds);
        assert_eq!(utc.utc_offset_minutes, 0);
        assert_eq!(utc.local_hour(one_pm_utc), 13);
        let mountain = Input::new(&feeds).with_utc_offset_minutes(-7 * 60);
        assert_eq!(mountain.local_hour(one_pm_utc), 6);
        // Across midnight both ways, and a half-hour zone.
        assert_eq!(mountain.local_hour(one_pm_utc - 8 * 3_600_000), 22);
        let east = Input::new(&feeds).with_utc_offset_minutes(11 * 60);
        assert_eq!(east.local_hour(one_pm_utc), 0);
        let india = Input::new(&feeds).with_utc_offset_minutes(330);
        assert_eq!(india.local_hour(one_pm_utc), 18);
    }
}
