//! The hold-to-talk key: key down and key up of one key, as a press and a release.
//!
//! An NSEvent GLOBAL monitor (the key pressed while another app is frontmost) and a LOCAL monitor (while this app's
//! window is key), never Carbon `RegisterEventHotKey`: aerofi documents the Carbon path failing inside self-drawn
//! terminals (aerofi's ARCHITECTURE.md:48-52), and Carbon cannot see the Globe key at all. The key
//! is either an ordinary key code ([`HoldKey::Key`], e.g. F18) or the Globe/fn key ([`HoldKey::Globe`]: a
//! flagsChanged of key code 63 with and without the function flag, the Glyph's globectl reading).
//!
//! The edges follow the Glyph's hold gate: a key repeat while held is no edge, a release without a press is ignored,
//! and a hotkey dropped mid-hold synthesizes the release, so a lost key-up never leaves a hold open.
//!
//! TCC: a local monitor needs no grant. Apple documents that key events reach a GLOBAL monitor only when the process is
//! trusted for Accessibility; since macOS 10.15 the listen-only event path is also opened by Input Monitoring.
//! [`grants`] reads Input Monitoring without prompting. Vulpine asks no Accessibility of its own, so nothing
//! here reads or asks it; spawned by the Glyph (a sidecar), the responsible process is the Glyph, which holds Input
//! Monitoring for globectl.
//!
//! Main thread only. Dropping the [`HoldHotkey`] removes both monitors: nothing stays registered after it.
//!
//! [`chord`] is the toggle's sibling: one key with exact modifiers (the conversation window's ⌘⌥Space), one fire per
//! press, registered with the window server first (no grant), the two monitors as the fallback.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType};

pub mod chord;
pub mod registered;
pub mod tap;
pub use chord::{Chord, ChordHotkey, ChordPath};

/// F18: a key no keyboard layout types a character with, a common hold-to-talk choice.
pub const F18: u16 = 79;
/// The Globe/fn key's code in a flagsChanged event.
pub const GLOBE_KEYCODE: u16 = 63;

/// Which key holds to talk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldKey {
    /// The Globe/fn key (flagsChanged, key code 63).
    Globe,
    /// An ordinary key by its virtual key code (key down and key up).
    Key(u16),
}

/// A hold's two edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldEdge {
    Pressed,
    Released,
}

/// A key event as the edge logic reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    Down { keycode: u16, repeat: bool },
    Up { keycode: u16 },
    FlagsChanged { keycode: u16, function: bool },
}

/// The edge logic: one hold at a time, opened by the key's press and closed by its release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldEdges {
    key: HoldKey,
    down: bool,
}

impl HoldEdges {
    pub fn new(key: HoldKey) -> Self {
        HoldEdges { key, down: false }
    }

    pub fn is_down(&self) -> bool {
        self.down
    }

    /// The edge `event` makes, if any.
    pub fn feed(&mut self, event: KeyEvent) -> Option<HoldEdge> {
        let pressed = match (self.key, event) {
            (HoldKey::Key(key), KeyEvent::Down { keycode, .. }) if keycode == key => true,
            (HoldKey::Key(key), KeyEvent::Up { keycode }) if keycode == key => false,
            (HoldKey::Globe, KeyEvent::FlagsChanged { keycode, function })
                if keycode == GLOBE_KEYCODE =>
            {
                function
            }
            _ => return None,
        };
        if pressed == self.down {
            // A repeat while held, or a release with no press.
            return None;
        }
        self.down = pressed;
        Some(if pressed {
            HoldEdge::Pressed
        } else {
            HoldEdge::Released
        })
    }

    /// The source went away mid-hold: the release to synthesize, if a hold is open.
    pub fn lost(&mut self) -> Option<HoldEdge> {
        if self.down {
            self.down = false;
            Some(HoldEdge::Released)
        } else {
            None
        }
    }

    /// Whether this app should swallow `event` (an ordinary hold key's own down and up, so holding it in this app's
    /// window types nothing and beeps nothing; modifier changes always pass on).
    pub fn consumes(&self, event: KeyEvent) -> bool {
        match (self.key, event) {
            (HoldKey::Key(key), KeyEvent::Down { keycode, .. } | KeyEvent::Up { keycode }) => {
                keycode == key
            }
            _ => false,
        }
    }
}

/// Read an NSEvent as a [`KeyEvent`]; anything but a key down, key up or flags change is `None`.
pub fn key_event(event: &NSEvent) -> Option<KeyEvent> {
    let kind = event.r#type();
    if kind == NSEventType::KeyDown {
        Some(KeyEvent::Down {
            keycode: event.keyCode(),
            repeat: event.isARepeat(),
        })
    } else if kind == NSEventType::KeyUp {
        Some(KeyEvent::Up {
            keycode: event.keyCode(),
        })
    } else if kind == NSEventType::FlagsChanged {
        Some(KeyEvent::FlagsChanged {
            keycode: event.keyCode(),
            function: event
                .modifierFlags()
                .contains(NSEventModifierFlags::Function),
        })
    } else {
        None
    }
}

/// The TCC grant this process holds that a global key monitor can use (read without prompting).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorGrants {
    /// `CGPreflightListenEventAccess()` (Input Monitoring).
    pub input_monitoring: bool,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
}

/// Read the grant (the call does not prompt).
pub fn grants() -> MonitorGrants {
    // SAFETY: an argument-free read.
    unsafe {
        MonitorGrants {
            input_monitoring: CGPreflightListenEventAccess(),
        }
    }
}

/// A hold-to-talk key, live while this value lives.
pub struct HoldHotkey {
    state: Rc<RefCell<HoldEdges>>,
    on_edge: Rc<dyn Fn(HoldEdge)>,
    global: Option<Retained<AnyObject>>,
    local: Option<Retained<AnyObject>>,
}

impl HoldHotkey {
    /// Watch `key` through a global and a local NSEvent monitor; every edge calls `on_edge` on the main thread,
    /// from AppKit's event dispatch (outside any GPUI update; hand GPUI work to a spawned task).
    pub fn install(key: HoldKey, on_edge: impl Fn(HoldEdge) + 'static) -> HoldHotkey {
        let state = Rc::new(RefCell::new(HoldEdges::new(key)));
        let on_edge: Rc<dyn Fn(HoldEdge)> = Rc::new(on_edge);
        let mask = NSEventMask::KeyDown | NSEventMask::KeyUp | NSEventMask::FlagsChanged;

        let (edges, sink) = (state.clone(), on_edge.clone());
        let global = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit hands the monitor a live event.
            let Some(event) = key_event(unsafe { event.as_ref() }) else {
                return;
            };
            let edge = edges.borrow_mut().feed(event);
            if let Some(edge) = edge {
                sink(edge);
            }
        });
        let global = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global);

        let (edges, sink) = (state.clone(), on_edge.clone());
        let local = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit hands the monitor a live event.
            let Some(read) = key_event(unsafe { event.as_ref() }) else {
                return event.as_ptr();
            };
            let (edge, consume) = {
                let mut edges = edges.borrow_mut();
                (edges.feed(read), edges.consumes(read))
            };
            if let Some(edge) = edge {
                sink(edge);
            }
            if consume {
                std::ptr::null_mut()
            } else {
                event.as_ptr()
            }
        });
        // SAFETY: the block returns the event it was given, or null to swallow it.
        let local = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) };

        HoldHotkey {
            state,
            on_edge,
            global,
            local,
        }
    }

    /// Whether a hold is open now.
    pub fn is_held(&self) -> bool {
        self.state.borrow().is_down()
    }

    /// Whether AppKit gave a global monitor (it does with or without a grant; without one it hears no keys).
    pub fn global_installed(&self) -> bool {
        self.global.is_some()
    }

    pub fn local_installed(&self) -> bool {
        self.local.is_some()
    }
}

impl Drop for HoldHotkey {
    fn drop(&mut self) {
        for monitor in [self.global.take(), self.local.take()]
            .into_iter()
            .flatten()
        {
            // SAFETY: a monitor NSEvent returned.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
        let lost = self.state.borrow_mut().lost();
        if let Some(edge) = lost {
            (self.on_edge)(edge);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn down(keycode: u16) -> KeyEvent {
        KeyEvent::Down {
            keycode,
            repeat: false,
        }
    }

    #[test]
    fn a_key_press_and_release_with_repeats_and_strays() {
        let mut edges = HoldEdges::new(HoldKey::Key(F18));
        assert_eq!(
            edges.feed(KeyEvent::Up { keycode: F18 }),
            None,
            "a stray up"
        );
        assert_eq!(edges.feed(down(F18)), Some(HoldEdge::Pressed));
        assert_eq!(
            edges.feed(KeyEvent::Down {
                keycode: F18,
                repeat: true
            }),
            None
        );
        assert_eq!(edges.feed(down(0)), None, "another key");
        assert_eq!(edges.feed(KeyEvent::Up { keycode: 0 }), None);
        assert_eq!(
            edges.feed(KeyEvent::Up { keycode: F18 }),
            Some(HoldEdge::Released)
        );
        assert_eq!(edges.feed(KeyEvent::Up { keycode: F18 }), None);
    }

    #[test]
    fn the_globe_key_reads_flags_changed_63() {
        let mut edges = HoldEdges::new(HoldKey::Globe);
        let flags = |keycode, function| KeyEvent::FlagsChanged { keycode, function };
        assert_eq!(edges.feed(flags(56, true)), None, "shift with fn held");
        assert_eq!(
            edges.feed(flags(GLOBE_KEYCODE, true)),
            Some(HoldEdge::Pressed)
        );
        assert_eq!(edges.feed(flags(GLOBE_KEYCODE, true)), None);
        assert_eq!(
            edges.feed(down(F18)),
            None,
            "a key down is not the Globe key"
        );
        assert_eq!(
            edges.feed(flags(GLOBE_KEYCODE, false)),
            Some(HoldEdge::Released)
        );
    }

    #[test]
    fn a_lost_source_releases_an_open_hold_once() {
        let mut edges = HoldEdges::new(HoldKey::Key(F18));
        assert_eq!(edges.lost(), None);
        edges.feed(down(F18));
        assert_eq!(edges.lost(), Some(HoldEdge::Released));
        assert_eq!(edges.lost(), None);
    }

    #[test]
    fn only_an_ordinary_hold_key_is_swallowed() {
        let key = HoldEdges::new(HoldKey::Key(F18));
        assert!(key.consumes(down(F18)));
        assert!(key.consumes(KeyEvent::Up { keycode: F18 }));
        assert!(!key.consumes(down(0)));
        let globe = HoldEdges::new(HoldKey::Globe);
        assert!(!globe.consumes(KeyEvent::FlagsChanged {
            keycode: GLOBE_KEYCODE,
            function: true
        }));
    }
}
