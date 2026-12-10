//! A toggle chord: one key with exact modifiers, such as the conversation window's ⌘⌥Space, as one fire per press. The
//! conversation window's chord is a REGISTERED global hotkey ([`ChordPath::Registered`], [`super::registered`]): no
//! Accessibility or Input Monitoring grant, and the app in front never gets it. The tiers below it are the fallback for
//! a chord another process already holds.
//!
//! - The chord is written as convo-freya's `--hotkey` was (global-hotkey's words): `alt+shift+space`,
//!   `cmd+ctrl+f`, `f18`. Modifiers: `alt`/`option`, `shift`, `cmd`/`command`/`super`/`meta`, `ctrl`/`control`.
//! - A press fires once: a key repeat while held is no fire, the modifiers must match exactly (Caps Lock, fn and
//!   the keypad flag are ignored), and the key's release re-arms it.
//! - The LOCAL monitor swallows the chord's own key down and up, so the chord typed while this app's window is key
//!   types nothing. The GLOBAL monitor cannot swallow (AppKit hands it a copy): with another app frontmost, that app
//!   also receives the key. Carbon's `RegisterEventHotKey` swallowed it.
//! - So [`ChordHotkey::install`] takes the first of four tiers the process's grants allow:
//!   1. [`ChordPath::Registered`]: `RegisterEventHotKey`, no grant, swallowed everywhere; no monitor or tap is
//!      opened when it holds.
//!   2. [`ChordPath::Tap`]: a FILTER event tap ([`super::tap`]): the window server hands it the key before any
//!      application and it drops the chord's own down, repeats and up, so the frontmost app never sees them. An
//!      active tap is opened only to a process trusted for Accessibility.
//!   3. [`ChordPath::Listen`]: a LISTEN-ONLY event tap, opened with Input Monitoring alone: the chord works over any
//!      app, and that app gets it too (a listen-only tap cannot drop an event).
//!   4. [`ChordPath::Monitors`]: the NSEvent global monitor, the last resort (AppKit hands it key events only for a
//!      process trusted for Accessibility, so without either grant the chord works only while this app is key).
//!
//! TCC: a local monitor needs no grant. Spawned by the Glyph (a sidecar), the responsible process is the Glyph, so
//! the Glyph's grants choose the tier: Input Monitoring (dictation's) gives tier 3, Accessibility as well tier 2; the registered tier 1 needs neither.

use std::cell::RefCell;
use std::fmt;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType};

use super::registered::Registered;
use super::tap::{KeyTap, TapError, TapEvent, TapMode};

/// The modifiers a chord names (the others an event may carry are ignored).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub command: bool,
    pub option: bool,
    pub control: bool,
    pub shift: bool,
}

impl Mods {
    /// The modifiers an NSEvent carries.
    pub fn of(flags: NSEventModifierFlags) -> Mods {
        Mods {
            command: flags.contains(NSEventModifierFlags::Command),
            option: flags.contains(NSEventModifierFlags::Option),
            control: flags.contains(NSEventModifierFlags::Control),
            shift: flags.contains(NSEventModifierFlags::Shift),
        }
    }

    /// The NSEvent flags for these modifiers (a synthesized event's).
    pub fn flags(self) -> NSEventModifierFlags {
        let mut flags = NSEventModifierFlags::empty();
        for (on, flag) in [
            (self.command, NSEventModifierFlags::Command),
            (self.option, NSEventModifierFlags::Option),
            (self.control, NSEventModifierFlags::Control),
            (self.shift, NSEventModifierFlags::Shift),
        ] {
            if on {
                flags |= flag;
            }
        }
        flags
    }
}

/// A key with its modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub keycode: u16,
    pub mods: Mods,
}

/// The conversation window's toggle: ⌘⌥Space (⌥⌘Space is gone).
pub const CONVERSATION_TOGGLE: &str = "cmd+alt+space";

/// macOS virtual key codes (Carbon's `kVK_*`, US ANSI positions) by the names a chord uses.
const KEYS: &[(&str, u16)] = &[
    ("a", 0x00),
    ("s", 0x01),
    ("d", 0x02),
    ("f", 0x03),
    ("h", 0x04),
    ("g", 0x05),
    ("z", 0x06),
    ("x", 0x07),
    ("c", 0x08),
    ("v", 0x09),
    ("b", 0x0B),
    ("q", 0x0C),
    ("w", 0x0D),
    ("e", 0x0E),
    ("r", 0x0F),
    ("y", 0x10),
    ("t", 0x11),
    ("1", 0x12),
    ("2", 0x13),
    ("3", 0x14),
    ("4", 0x15),
    ("6", 0x16),
    ("5", 0x17),
    ("9", 0x19),
    ("7", 0x1A),
    ("8", 0x1C),
    ("0", 0x1D),
    ("o", 0x1F),
    ("u", 0x20),
    ("i", 0x22),
    ("p", 0x23),
    ("return", 0x24),
    ("enter", 0x24),
    ("l", 0x25),
    ("j", 0x26),
    ("k", 0x28),
    ("n", 0x2D),
    ("m", 0x2E),
    ("tab", 0x30),
    ("space", 0x31),
    ("escape", 0x35),
    ("f1", 0x7A),
    ("f2", 0x78),
    ("f3", 0x63),
    ("f4", 0x76),
    ("f5", 0x60),
    ("f6", 0x61),
    ("f7", 0x62),
    ("f8", 0x64),
    ("f9", 0x65),
    ("f10", 0x6D),
    ("f11", 0x67),
    ("f12", 0x6F),
    ("f13", 0x69),
    ("f14", 0x6B),
    ("f15", 0x71),
    ("f16", 0x6A),
    ("f17", 0x40),
    ("f18", 0x4F),
    ("f19", 0x50),
    ("f20", 0x5A),
];

/// The key code a chord's key name stands for.
pub fn keycode(name: &str) -> Option<u16> {
    KEYS.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, code)| *code)
}

impl Chord {
    /// `alt+shift+space`: modifiers then one key, `+` between, any case.
    pub fn parse(text: &str) -> Result<Chord, String> {
        let parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let (key, mods_words) = parts
            .split_last()
            .filter(|(key, _)| !key.is_empty())
            .ok_or_else(|| {
                format!("{text:?}: a chord is modifiers and a key, like alt+shift+space")
            })?;
        let mut mods = Mods::default();
        for word in mods_words {
            let slot = match word.to_ascii_lowercase().as_str() {
                "alt" | "option" | "opt" => &mut mods.option,
                "shift" => &mut mods.shift,
                "cmd" | "command" | "super" | "meta" => &mut mods.command,
                "ctrl" | "control" => &mut mods.control,
                other => return Err(format!("{text:?}: {other:?} is not a modifier")),
            };
            if *slot {
                return Err(format!("{text:?}: {word} twice"));
            }
            *slot = true;
        }
        let keycode =
            keycode(key).ok_or_else(|| format!("{text:?}: {key:?} is not a key this kit knows"))?;
        Ok(Chord { keycode, mods })
    }
}

impl Chord {
    /// The chord as a Mac menu writes it: ⌃⌥⇧⌘ in that order, then the key (`⌥⌘Space`, `⌃⌘F`, `F18`): what a chip
    /// shows.
    pub fn symbols(&self) -> String {
        let m = self.mods;
        let mut out = String::new();
        for (on, glyph) in [
            (m.control, '⌃'),
            (m.option, '⌥'),
            (m.shift, '⇧'),
            (m.command, '⌘'),
        ] {
            if on {
                out.push(glyph);
            }
        }
        let key = KEYS
            .iter()
            .find(|(_, code)| *code == self.keycode)
            .map(|(name, _)| *name)
            .unwrap_or("?");
        let mut letters = key.chars();
        if let Some(first) = letters.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(letters);
        }
        out
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.mods;
        for (on, word) in [
            (m.control, "ctrl"),
            (m.option, "alt"),
            (m.shift, "shift"),
            (m.command, "cmd"),
        ] {
            if on {
                write!(f, "{word}+")?;
            }
        }
        let key = KEYS
            .iter()
            .find(|(_, code)| *code == self.keycode)
            .map(|(name, _)| *name)
            .unwrap_or("?");
        write!(f, "{key}")
    }
}

/// A key event as the chord reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordEvent {
    Down {
        keycode: u16,
        mods: Mods,
        repeat: bool,
    },
    Up {
        keycode: u16,
    },
}

/// Read an NSEvent as a [`ChordEvent`]; anything but a key down or up is `None`.
pub fn chord_event(event: &NSEvent) -> Option<ChordEvent> {
    let kind = event.r#type();
    if kind == NSEventType::KeyDown {
        Some(ChordEvent::Down {
            keycode: event.keyCode(),
            mods: Mods::of(event.modifierFlags()),
            repeat: event.isARepeat(),
        })
    } else if kind == NSEventType::KeyUp {
        Some(ChordEvent::Up {
            keycode: event.keyCode(),
        })
    } else {
        None
    }
}

impl ChordEvent {
    /// A tap's key event as the chord reads it.
    pub fn from_tap(event: &TapEvent) -> ChordEvent {
        if event.down {
            ChordEvent::Down {
                keycode: event.keycode,
                mods: Mods::of(NSEventModifierFlags(event.flags as usize)),
                repeat: event.repeat,
            }
        } else {
            ChordEvent::Up {
                keycode: event.keycode,
            }
        }
    }
}

/// The fire logic: one fire per press of the chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChordEdges {
    chord: Chord,
    down: bool,
}

impl ChordEdges {
    pub fn new(chord: Chord) -> Self {
        ChordEdges { chord, down: false }
    }

    /// Whether `event` fires the chord. A matching press fires once; its repeats and its release do not.
    pub fn feed(&mut self, event: ChordEvent) -> bool {
        match event {
            ChordEvent::Down {
                keycode,
                mods,
                repeat,
            } if keycode == self.chord.keycode => {
                if mods != self.chord.mods {
                    return false;
                }
                let fire = !self.down && !repeat;
                self.down = true;
                fire
            }
            ChordEvent::Up { keycode } if keycode == self.chord.keycode => {
                self.down = false;
                false
            }
            _ => false,
        }
    }

    /// Whether this app swallows `event` (seen BEFORE [`ChordEdges::feed`]): the chord's own press, its repeats and
    /// the release of a press it took. The key without the chord's modifiers passes on.
    pub fn consumes(&self, event: ChordEvent) -> bool {
        match event {
            ChordEvent::Down { keycode, mods, .. } => {
                keycode == self.chord.keycode && mods == self.chord.mods
            }
            ChordEvent::Up { keycode } => keycode == self.chord.keycode && self.down,
        }
    }

    /// Both answers for one event, in their order (whether it is swallowed is judged before the fire moves the
    /// state): `(fired, swallowed)`. The tap and the local monitor share it.
    pub fn judge(&mut self, event: ChordEvent) -> (bool, bool) {
        let swallowed = self.consumes(event);
        (self.feed(event), swallowed)
    }
}

/// How the chord reaches this app with another app frontmost (the tiers, best first).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordPath {
    /// A registered global hotkey (`RegisterEventHotKey`): no grant, and the frontmost app never gets the chord.
    Registered,
    /// A filter event tap (Accessibility): the chord is swallowed everywhere; the frontmost app never sees it.
    Tap,
    /// A listen-only event tap (Input Monitoring): the chord works over any app, and that app gets it too.
    Listen,
    /// An NSEvent global monitor (both taps refused, or not asked for): the frontmost app also gets the chord, and
    /// without Accessibility AppKit hands the monitor no key at all.
    Monitors,
}

impl ChordPath {
    /// Every tier, best first: what [`ChordHotkey::install`] tries.
    pub const TIERS: [ChordPath; 4] = [
        ChordPath::Registered,
        ChordPath::Tap,
        ChordPath::Listen,
        ChordPath::Monitors,
    ];

    /// The word a log line or a chip's description uses.
    pub fn word(self) -> &'static str {
        match self {
            ChordPath::Registered => "registered hotkey",
            ChordPath::Tap => "event tap",
            ChordPath::Listen => "listen-only event tap",
            ChordPath::Monitors => "global monitor",
        }
    }

    /// The word a flag names the tier by (`tap`, `listen`, `monitors`).
    pub fn flag_word(self) -> &'static str {
        match self {
            ChordPath::Registered => "registered",
            ChordPath::Tap => "tap",
            ChordPath::Listen => "listen",
            ChordPath::Monitors => "monitors",
        }
    }

    /// The tier a flag word names.
    pub fn from_flag_word(word: &str) -> Option<ChordPath> {
        ChordPath::TIERS
            .into_iter()
            .find(|path| path.flag_word() == word)
    }
}

/// A toggle chord, live while this value lives.
pub struct ChordHotkey {
    chord: Chord,
    fires: Rc<RefCell<u64>>,
    path: ChordPath,
    /// Why there is no filter tap, when the window server refused one (the first refusal of the tiers tried).
    refused: Option<TapError>,
    tap: Option<KeyTap>,
    registered: Option<Registered>,
    global: Option<Retained<AnyObject>>,
    local: Option<Retained<AnyObject>>,
}

impl ChordHotkey {
    /// Watch `chord` through the best tier the grants allow ([`ChordPath::TIERS`]: a filter tap that swallows it
    /// everywhere, else a listen-only tap, else a global NSEvent monitor) and a local monitor; each press calls
    /// `on_fire` on the main thread, from the window server's or AppKit's dispatch (outside any GPUI update; hand
    /// GPUI work to a channel or a spawned task).
    pub fn install(chord: Chord, on_fire: impl Fn() + 'static) -> ChordHotkey {
        ChordHotkey::install_tiers(chord, on_fire, &ChordPath::TIERS)
    }

    /// The path alone: a global and a local NSEvent monitor, no tap (the frontmost app also gets the chord).
    pub fn install_monitors(chord: Chord, on_fire: impl Fn() + 'static) -> ChordHotkey {
        ChordHotkey::install_tiers(chord, on_fire, &[ChordPath::Monitors])
    }

    /// The first of `tiers`, in order, that the window server opens (the global monitor always opens; an empty list
    /// is the global monitor). A test, or a window's diagnostic flag, names the tiers to try.
    pub fn install_tiers(
        chord: Chord,
        on_fire: impl Fn() + 'static,
        tiers: &[ChordPath],
    ) -> ChordHotkey {
        let state = Rc::new(RefCell::new(ChordEdges::new(chord)));
        let fires = Rc::new(RefCell::new(0u64));
        let on_fire: Rc<dyn Fn()> = Rc::new(on_fire);
        let mask = NSEventMask::KeyDown | NSEventMask::KeyUp;
        let fire = {
            let (sink, count) = (on_fire, fires.clone());
            Rc::new(move || {
                *count.borrow_mut() += 1;
                sink();
            })
        };

        // The taps first, best first. A filter tap sees the key before any app (this one too) and drops the chord's
        // own events; a listen-only one sees a copy (its answer is ignored).
        let mut refused = None;
        let mut tap = None;
        let mut path = ChordPath::Monitors;
        // The registered tier first: when the window server takes the chord, no tap or monitor is opened at all.
        if tiers.contains(&ChordPath::Registered)
            && let Ok(registered) = Registered::register(chord, fire.clone())
        {
            return ChordHotkey {
                chord,
                fires,
                path: ChordPath::Registered,
                refused: None,
                tap: None,
                registered: Some(registered),
                global: None,
                local: None,
            };
        }
        for tier in tiers.iter().copied() {
            let mode = match tier {
                ChordPath::Registered => continue,
                ChordPath::Tap => TapMode::Filter,
                ChordPath::Listen => TapMode::Listen,
                ChordPath::Monitors => break,
            };
            let (edges, fire) = (state.clone(), fire.clone());
            match KeyTap::install(mode, move |event| {
                let (fired, swallowed) = edges.borrow_mut().judge(ChordEvent::from_tap(event));
                if fired {
                    fire();
                }
                swallowed
            }) {
                Ok(opened) => {
                    tap = Some(opened);
                    path = tier;
                    break;
                }
                Err(err) => {
                    refused.get_or_insert(err);
                }
            }
        }

        // Without a tap, a global monitor hears the chord over another app (that app gets it too).
        let global = if tap.is_none() {
            let (edges, fire) = (state.clone(), fire.clone());
            let global = RcBlock::new(move |event: NonNull<NSEvent>| {
                // SAFETY: AppKit hands the monitor a live event.
                let Some(event) = chord_event(unsafe { event.as_ref() }) else {
                    return;
                };
                let fired = edges.borrow_mut().feed(event);
                if fired {
                    fire();
                }
            });
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global)
        } else {
            None
        };

        // The local monitor: events posted into this app's own queue never pass a tap; a key the filter tap dropped
        // never reaches it, and a key the listen-only tap also saw finds the press taken (one state), so nothing
        // fires twice.
        let (edges, fire) = (state, fire);
        let local = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit hands the monitor a live event.
            let Some(read) = chord_event(unsafe { event.as_ref() }) else {
                return event.as_ptr();
            };
            let (fired, consume) = edges.borrow_mut().judge(read);
            if fired {
                fire();
            }
            if consume {
                std::ptr::null_mut()
            } else {
                event.as_ptr()
            }
        });
        // SAFETY: the block returns the event it was given, or null to swallow it.
        let local = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) };

        ChordHotkey {
            chord,
            fires,
            path,
            refused,
            tap,
            registered: None,
            global,
            local,
        }
    }

    pub fn chord(&self) -> Chord {
        self.chord
    }

    /// How the chord reaches this app over another app: swallowed by the filter tap, heard by the listen-only tap,
    /// or heard by a global monitor.
    pub fn path(&self) -> ChordPath {
        self.path
    }

    /// Why the window server refused a tap, if it did (the first refusal: the filter tap's, when it was tried).
    pub fn refused(&self) -> Option<TapError> {
        self.refused
    }

    /// The tap (filter or listen-only), while the chord has one.
    pub fn tap(&self) -> Option<&KeyTap> {
        self.tap.as_ref()
    }

    /// How many presses fired.
    pub fn fires(&self) -> u64 {
        *self.fires.borrow()
    }

    /// Whether AppKit gave a global monitor (it does with or without a grant; without one it hears no keys).
    pub fn global_installed(&self) -> bool {
        self.global.is_some()
    }

    pub fn local_installed(&self) -> bool {
        self.local.is_some()
    }
}

impl Drop for ChordHotkey {
    fn drop(&mut self) {
        self.tap.take();
        self.registered.take();
        for monitor in [self.global.take(), self.local.take()]
            .into_iter()
            .flatten()
        {
            // SAFETY: a monitor NSEvent returned.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mods the old toggle used; the edge tests below keep exercising a two-modifier chord.
    fn opt_shift() -> Mods {
        Mods {
            option: true,
            shift: true,
            ..Mods::default()
        }
    }

    fn cmd_opt() -> Mods {
        Mods {
            command: true,
            option: true,
            ..Mods::default()
        }
    }

    fn down(keycode: u16, mods: Mods, repeat: bool) -> ChordEvent {
        ChordEvent::Down {
            keycode,
            mods,
            repeat,
        }
    }

    #[test]
    fn the_conversation_toggle_parses() {
        let chord = Chord::parse(CONVERSATION_TOGGLE).unwrap();
        assert_eq!(chord.keycode, 0x31);
        assert_eq!(chord.mods, cmd_opt());
        assert_eq!(chord.to_string(), "alt+cmd+space");
        assert_eq!(Chord::parse("Command+Option+Space").unwrap(), chord);
        assert_eq!(Chord::parse("f18").unwrap().keycode, crate::hotkey::F18);
        assert_eq!(
            Chord::parse("cmd+ctrl+f").unwrap().to_string(),
            "ctrl+cmd+f"
        );
        for refused in [
            "",
            "alt+",
            "alt+shift+alt+space",
            "hyper+space",
            "alt+shift+spacebar",
        ] {
            assert!(Chord::parse(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_press_fires_once_and_its_release_rearms() {
        let mut edges = ChordEdges::new(Chord::parse("alt+shift+space").unwrap());
        let space = 0x31;
        assert!(
            !edges.feed(down(space, Mods::default(), false)),
            "space alone"
        );
        assert!(
            !edges.feed(down(
                space,
                Mods {
                    command: true,
                    ..opt_shift()
                },
                false
            )),
            "a modifier too many"
        );
        assert!(edges.feed(down(space, opt_shift(), false)));
        assert!(!edges.feed(down(space, opt_shift(), true)), "a repeat");
        assert!(!edges.feed(down(space, opt_shift(), false)), "still held");
        assert!(!edges.feed(ChordEvent::Up { keycode: 0x00 }), "another key");
        assert!(!edges.feed(ChordEvent::Up { keycode: space }));
        assert!(edges.feed(down(space, opt_shift(), false)), "re-armed");
    }

    #[test]
    fn only_the_chords_own_keys_are_swallowed() {
        let mut edges = ChordEdges::new(Chord::parse("alt+shift+space").unwrap());
        let space = 0x31;
        assert!(!edges.consumes(down(space, Mods::default(), false)));
        assert!(
            !edges.consumes(ChordEvent::Up { keycode: space }),
            "no press taken"
        );
        assert!(edges.consumes(down(space, opt_shift(), false)));
        edges.feed(down(space, opt_shift(), false));
        assert!(edges.consumes(ChordEvent::Up { keycode: space }));
        assert!(!edges.consumes(down(0x00, opt_shift(), false)));
    }

    #[test]
    fn the_tiers_go_best_first_and_by_their_flag_words() {
        assert_eq!(
            ChordPath::TIERS,
            [
                ChordPath::Registered,
                ChordPath::Tap,
                ChordPath::Listen,
                ChordPath::Monitors
            ]
        );
        for path in ChordPath::TIERS {
            assert_eq!(ChordPath::from_flag_word(path.flag_word()), Some(path));
        }
        assert_eq!(ChordPath::from_flag_word("carbon"), None);
        assert_eq!(ChordPath::Registered.flag_word(), "registered");
    }

    #[test]
    fn the_chip_writes_the_chord_as_a_menu_does() {
        let chord = |text| Chord::parse(text).unwrap().symbols();
        assert_eq!(chord(CONVERSATION_TOGGLE), "⌥⌘Space");
        assert_eq!(chord("cmd+ctrl+f"), "⌃⌘F");
        assert_eq!(chord("f18"), "F18");
        assert_eq!(chord("ctrl+alt+shift+cmd+escape"), "⌃⌥⇧⌘Escape");
    }

    #[test]
    fn a_tap_event_is_judged_like_a_monitors() {
        use super::super::tap::TapEvent;
        let chord = Chord::parse("alt+shift+space").unwrap();
        let mut edges = ChordEdges::new(chord);
        let tap = |down, flags: NSEventModifierFlags, repeat| TapEvent {
            down,
            keycode: 0x31,
            flags: flags.0 as u64 | 0x100,
            repeat,
            user_data: 0,
        };
        let mods = opt_shift().flags();
        assert_eq!(
            edges.judge(ChordEvent::from_tap(&tap(true, mods, false))),
            (true, true),
            "the press fires and is swallowed"
        );
        assert_eq!(
            edges.judge(ChordEvent::from_tap(&tap(true, mods, true))),
            (false, true),
            "its repeat is swallowed and fires nothing"
        );
        assert_eq!(
            edges.judge(ChordEvent::from_tap(&tap(false, mods, false))),
            (false, true),
            "the release of a press it took is swallowed"
        );
        let shift = NSEventModifierFlags::Shift;
        assert_eq!(
            edges.judge(ChordEvent::from_tap(&tap(true, shift, false))),
            (false, false),
            "shift and space passes on"
        );
        assert_eq!(
            edges.judge(ChordEvent::from_tap(&tap(false, shift, false))),
            (false, false),
            "and so does its release"
        );
    }

    /// The default chord is ⌘⌥Space and `install` REGISTERS it (no tap, no monitor, no grant).
    #[test]
    fn the_default_chord_is_registered_not_tapped() {
        assert_eq!(CONVERSATION_TOGGLE, "cmd+alt+space");
        assert!(
            Chord::parse("alt+shift+space").is_ok(),
            "still a parseable chord for a --hotkey override"
        );
        let chord = Chord::parse("ctrl+alt+shift+cmd+f16").unwrap();
        let hotkey = ChordHotkey::install(chord, || {});
        assert_eq!(hotkey.path(), ChordPath::Registered);
        assert!(hotkey.tap().is_none() && hotkey.refused().is_none());
        assert!(!hotkey.global_installed() && !hotkey.local_installed());
        // Held by this process, a second install falls to the next tier instead of failing.
        let second =
            ChordHotkey::install_tiers(chord, || {}, &[ChordPath::Registered, ChordPath::Monitors]);
        assert_eq!(second.path(), ChordPath::Monitors);
    }

    #[test]
    fn the_flags_round_trip() {
        let mods = Mods {
            command: true,
            control: true,
            ..opt_shift()
        };
        assert_eq!(Mods::of(mods.flags()), mods);
        assert_eq!(
            Mods::of(
                NSEventModifierFlags::CapsLock
                    | NSEventModifierFlags::Function
                    | opt_shift().flags()
            ),
            opt_shift(),
            "caps lock and fn are ignored"
        );
    }
}
