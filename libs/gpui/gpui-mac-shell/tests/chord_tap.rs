//! The toggle chord never reaches the frontmost app: live, through the window server.
//!
//! The chord heard ⌘⌥Space through an NSEvent global monitor, which AppKit hands a copy, so the app in front typed the
//! key too. `ChordHotkey::install` now puts a filter event tap at the head of the session; this test posts the chord at
//! the HID level, as a keyboard would, and a WITNESS tap at the tail of the annotated session (after every filter, just
//! before the applications: where the frontmost app would get it) records what got through.
//!
//! - control: the path (`install_monitors`): the witness sees the chord's down and up (the witness can see a leak);
//! - the second tier (`install_tiers(.., &[ChordPath::Listen])`, what Input Monitoring alone opens): a
//!   listen-only tap fires once per press, and the chord still reaches the frontmost app's place;
//! - the tap: `install` takes the tap path, fires once for a press with a repeat, and the witness sees none of the
//!   chord's down, repeat or up; a key that is not the chord passes the tap and reaches the witness;
//! - dropped: with the hotkey gone the chord reaches the witness again (nothing stays registered).
//!
//! Every posted key is stamped (`kCGEventSourceUserData`) and the witness drops what it stamped, so no posted key
//! reaches any application in any phase, and the user's own keys pass both taps untouched. The chord is
//! ⌃⌥⇧⌘F19 (the window's ⌘⌥Space takes the same path; F19 types nothing). Without Accessibility (an active tap's
//! grant) or the right to post events the test prints BLOCKED and posts nothing. No window opens; the process never
//! becomes the frontmost app (checked). AppKit's run loop wants the main thread: the test is its own `main`.

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("chord_tap: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::rc::Rc;
    use std::time::Duration;

    use objc2_app_kit::NSWorkspace;
    use vulpine_gpui_components::gpui::App;
    use vulpine_gpui_mac_shell::hotkey::tap::{self, KeyTap, TapEvent, TapMode, FIELD_USER_DATA};
    use vulpine_gpui_mac_shell::hotkey::{Chord, ChordHotkey, ChordPath};

    /// The stamp on every key this test posts.
    const STAMP: i64 = 0x0b02_c40d;
    const CHORD: &str = "ctrl+alt+shift+cmd+f19";
    /// ⌃⌥⇧⌘ as CGEventFlags (the NSEvent bits).
    const HYPER: u64 = (1 << 17) | (1 << 18) | (1 << 19) | (1 << 20);
    const F19: u16 = 0x50;
    const F20: u16 = 0x5A;
    const HID_TAP: u32 = 0;
    const FIELD_AUTOREPEAT: u32 = 8;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> *mut c_void;
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventSetIntegerValueField(event: *mut c_void, field: u32, value: i64);
        fn CGEventPost(tap: u32, event: *mut c_void);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    /// Post one stamped key event at the HID level (what a keyboard does).
    fn post(keycode: u16, down: bool, flags: u64, repeat: bool) {
        // SAFETY: a keyboard event created, filled, posted and released here.
        unsafe {
            let event = CGEventCreateKeyboardEvent(std::ptr::null(), keycode, down);
            assert!(!event.is_null(), "a keyboard event");
            CGEventSetFlags(event, flags);
            CGEventSetIntegerValueField(event, FIELD_USER_DATA, STAMP);
            if repeat {
                CGEventSetIntegerValueField(event, FIELD_AUTOREPEAT, 1);
            }
            CGEventPost(HID_TAP, event);
            CFRelease(event as *const c_void);
        }
    }

    /// The chord's press, a repeat and its release.
    fn press_chord(repeat: bool) {
        post(F19, true, HYPER, false);
        if repeat {
            post(F19, true, HYPER, true);
        }
        post(F19, false, HYPER, false);
    }

    #[derive(Default)]
    struct Report {
        passed: usize,
        failed: Vec<String>,
    }

    impl Report {
        fn check(&mut self, what: &str, ok: bool, seen: impl std::fmt::Debug) {
            if ok {
                self.passed += 1;
                println!("ok    {what}");
            } else {
                println!("FAIL  {what}: saw {seen:?}");
                self.failed.push(what.to_string());
            }
        }
    }

    type Seen = Rc<RefCell<Vec<TapEvent>>>;

    fn chord_keys(seen: &Seen) -> Vec<(bool, bool)> {
        seen.borrow()
            .iter()
            .filter(|e| e.keycode == F19)
            .map(|e| (e.down, e.repeat))
            .collect()
    }

    pub fn run() {
        let grants = tap::grants();
        println!("grants {grants:?}");
        if !grants.accessibility || !grants.post_events {
            println!(
                "chord_tap: BLOCKED: this process may not filter or post keys (Accessibility {}, post events {}); \
                 nothing was posted",
                grants.accessibility, grants.post_events
            );
            return;
        }
        if tap::secure_input() {
            println!(
                "chord_tap: BLOCKED: secure event input is on (a locked screen or a password field): no tap sees a \
                 key; nothing was posted"
            );
            return;
        }
        vulpine_gpui_mac_shell::appkit::accessory_application().run(|cx: &mut App| {
            vulpine_gpui_mac_shell::appkit::accessory();
            let seen: Seen = Rc::new(RefCell::new(Vec::new()));
            let into = seen.clone();
            // The witness: after every filter; records and drops this test's own keys.
            let witness = match KeyTap::install(TapMode::FilterLast, move |event| {
                if event.user_data != STAMP {
                    return false;
                }
                into.borrow_mut().push(*event);
                true
            }) {
                Ok(witness) => witness,
                Err(err) => {
                    println!("chord_tap: BLOCKED: no witness tap ({err}); nothing was posted");
                    std::process::exit(0);
                }
            };
            let chord = Chord::parse(CHORD).expect("the test chord parses");
            cx.spawn(async move |cx| {
                let settle = || cx.background_executor().timer(Duration::from_millis(400));
                let mut r = Report::default();

                // The control: the monitors. The chord gets past them to the witness.
                let fired = Rc::new(Cell::new(0u32));
                let sink = fired.clone();
                let monitors = ChordHotkey::install_monitors(chord, move || sink.set(sink.get() + 1));
                r.check(
                    "control: the monitors' path",
                    monitors.path() == ChordPath::Monitors,
                    monitors.path(),
                );
                press_chord(false);
                settle().await;
                r.check(
                    "control: the chord reaches the frontmost app's place (the witness can see a leak)",
                    chord_keys(&seen) == [(true, false), (false, false)],
                    chord_keys(&seen),
                );
                drop(monitors);
                seen.borrow_mut().clear();

                // The second tier: a listen-only tap. It fires, and the chord passes on.
                let fired = Rc::new(Cell::new(0u32));
                let sink = fired.clone();
                let listen =
                    ChordHotkey::install_tiers(chord, move || sink.set(sink.get() + 1), &[ChordPath::Listen]);
                r.check(
                    "listen: the listen-only tap's path",
                    listen.path() == ChordPath::Listen
                        && listen.tap().is_some_and(|tap| tap.mode() == TapMode::Listen && tap.enabled()),
                    (listen.path(), listen.refused()),
                );
                press_chord(true);
                settle().await;
                r.check(
                    "listen: one press with a repeat fires once",
                    fired.get() == 1 && listen.fires() == 1,
                    (fired.get(), listen.fires()),
                );
                r.check(
                    "listen: the chord still reaches the frontmost app's place (a listen-only tap drops nothing)",
                    chord_keys(&seen) == [(true, false), (true, true), (false, false)],
                    chord_keys(&seen),
                );
                drop(listen);
                seen.borrow_mut().clear();

                // The tap.
                let fired = Rc::new(Cell::new(0u32));
                let sink = fired.clone();
                let hotkey =
                    ChordHotkey::install_tiers(chord, move || sink.set(sink.get() + 1), &[ChordPath::Tap]);
                println!("tap path {:?} refused {:?}", hotkey.path(), hotkey.refused());
                r.check(
                    "install takes the tap path",
                    hotkey.path() == ChordPath::Tap && hotkey.tap().is_some_and(KeyTap::enabled),
                    (hotkey.path(), hotkey.refused()),
                );
                press_chord(true);
                post(F20, false, 0, false);
                settle().await;
                r.check(
                    "the chord's down, repeat and up never reach the frontmost app",
                    chord_keys(&seen).is_empty(),
                    chord_keys(&seen),
                );
                r.check(
                    "one press with a repeat fires once",
                    fired.get() == 1 && hotkey.fires() == 1,
                    (fired.get(), hotkey.fires()),
                );
                r.check(
                    "a key that is not the chord passes the tap",
                    seen.borrow().iter().any(|e| e.keycode == F20 && !e.down),
                    seen.borrow().clone(),
                );
                r.check(
                    "the tap was never disabled",
                    hotkey.tap().is_some_and(|tap| tap.reenabled() == 0),
                    hotkey.tap().map(KeyTap::reenabled),
                );
                press_chord(false);
                settle().await;
                r.check(
                    "a second press fires again and is swallowed too",
                    fired.get() == 2 && chord_keys(&seen).is_empty(),
                    (fired.get(), chord_keys(&seen)),
                );

                // Dropped: nothing stays registered.
                drop(hotkey);
                seen.borrow_mut().clear();
                press_chord(false);
                settle().await;
                r.check(
                    "a dropped chord swallows nothing and fires nothing",
                    chord_keys(&seen).len() == 2 && fired.get() == 2,
                    (chord_keys(&seen), fired.get()),
                );
                drop(witness);

                let front = NSWorkspace::sharedWorkspace()
                    .frontmostApplication()
                    .map(|app| app.processIdentifier());
                if front == Some(std::process::id() as i32) {
                    println!("FAIL  this process became the frontmost app");
                    r.failed.push("frontmost".into());
                }
                println!("chord_tap: {} passed, {} failed", r.passed, r.failed.len());
                std::process::exit(if r.failed.is_empty() { 0 } else { 1 });
            })
            .detach();
        });
    }
}
