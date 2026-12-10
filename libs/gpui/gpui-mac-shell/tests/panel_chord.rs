//! The conversation window's kit pieces through a running AppKit loop.
//!
//! - `panel_policy`: a GPUI pop-up under `window_policy::WindowPolicy::PANEL`, every flag read back from the NSWindow:
//!   the non-activating panel style, level 101 (under the overlay's 1000), every Space, `sharingType` read-only (a
//!   capture shows it, unlike the overlay), every click taken (`ignoresMouseEvents` off at any pointer, no
//!   click-through), key only once made interactive, never main.
//! - `toggle_chord`: synthesized key events (Space alone, ⌘⌥Space, its repeat and release, ⌘⌘⌥Space) posted into
//!   THIS app's own event queue (never the system's: nothing reaches another app) reach the chord's local monitor
//!   and fire twice, once per press; the chord's own events are swallowed; dropping the hotkey removes its monitors.
//!
//! AppKit wants the main thread: the test is its own `main` (`harness = false`). It never takes the foreground
//! (checked against the frontmost app's pid) and never moves the pointer.

#[cfg(target_os = "macos")]
#[path = "support/session.rs"]
mod session;

#[cfg(target_os = "macos")]
fn main() {
    session::skip_without_session("panel_chord");
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("panel_chord: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::Duration;

    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWindowCollectionBehavior,
        NSWorkspace,
    };
    use objc2_foundation::{NSPoint, NSString};
    use vulpine_gpui_components::gpui::{
        div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render,
        Styled, Window,
    };
    use vulpine_gpui_mac_shell::hotkey::chord::{Mods, CONVERSATION_TOGGLE};
    use vulpine_gpui_mac_shell::hotkey::{Chord, ChordHotkey};
    use vulpine_gpui_mac_shell::window_policy::{self, OverlayWindow, WindowPolicy};

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child("panel policy test")
        }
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

    // NSPopUpMenuWindowLevel; NSWindowSharingReadOnly; Borderless (0) | NonactivatingPanel (1 << 7).
    const LEVEL: isize = 101;
    const SHARING_READ_ONLY: usize = 1;
    const STYLE_BITS: usize = 1 << 7;
    const SPACE: u16 = 0x31;

    fn post(kind: NSEventType, keycode: u16, flags: NSEventModifierFlags, repeat: bool) {
        let mtm = MainThreadMarker::new().expect("main thread");
        let characters = NSString::from_str(" ");
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind,
            NSPoint::new(0.0, 0.0),
            flags,
            0.0,
            0,
            None,
            &characters,
            &characters,
            repeat,
            keycode,
        )
        .expect("a synthesized key event");
        // The app's own queue: the event is dispatched by this process's run loop and nowhere else.
        NSApplication::sharedApplication(mtm).postEvent_atStart(&event, false);
    }

    fn panel_policy(overlay: &OverlayWindow, r: &mut Report) {
        let back = overlay.read_back();
        println!("readback {back:?}");
        r.check(
            "the policy is the panel's",
            overlay.policy() == WindowPolicy::PANEL,
            overlay.policy(),
        );
        r.check("an NSPanel", back.is_panel, &back.class);
        r.check(
            "borderless and non-activating",
            back.style_mask == STYLE_BITS,
            back.style_mask,
        );
        r.check(
            "level 101, under the overlay's 1000",
            back.level == LEVEL,
            back.level,
        );
        let behavior = NSWindowCollectionBehavior(back.collection_behavior);
        r.check(
            "every Space, stationary, out of the cycle, beside a full-screen app",
            behavior.contains(NSWindowCollectionBehavior::CanJoinAllSpaces)
                && behavior.contains(NSWindowCollectionBehavior::Stationary)
                && behavior.contains(NSWindowCollectionBehavior::IgnoresCycle)
                && behavior.contains(NSWindowCollectionBehavior::FullScreenAuxiliary),
            back.collection_behavior,
        );
        r.check(
            "a capture shows it (sharingType read-only)",
            back.sharing_type == SHARING_READ_ONLY,
            back.sharing_type,
        );
        r.check(
            "takes clicks",
            !back.ignores_mouse_events,
            back.ignores_mouse_events,
        );
        for at in [NSPoint::new(-500.0, -500.0), NSPoint::new(100.0, 100.0)] {
            let passes = overlay.track_cursor(at);
            r.check(
                "no click-through at any pointer (a panel takes every click)",
                !passes && !overlay.ns_window().ignoresMouseEvents(),
                passes,
            );
        }
        r.check(
            "never key until interactive",
            !back.can_become_key,
            back.can_become_key,
        );
        r.check("never main", !back.can_become_main, back.can_become_main);
        overlay.set_interactive(true);
        let back = overlay.read_back();
        r.check(
            "interactive: may become key, still never main",
            back.can_become_key && !back.can_become_main,
            (back.can_become_key, back.can_become_main),
        );
        overlay.reassert();
        r.check(
            "a reassertion keeps the panel's level and capture",
            overlay.read_back().level == LEVEL
                && overlay.read_back().sharing_type == SHARING_READ_ONLY,
            overlay.read_back(),
        );
    }

    pub fn run() {
        vulpine_gpui_mac_shell::appkit::accessory_application().run(|cx: &mut App| {
            vulpine_gpui_mac_shell::appkit::accessory();
            let bounds = Bounds {
                origin: point(px(80.0), px(80.0)),
                size: size(px(320.0), px(200.0)),
            };
            let opened = cx.open_window(window_policy::overlay_options(bounds), |_, cx| {
                cx.new(|_| Blank)
            });
            let Ok(handle) = opened else {
                println!("FAIL  open_window");
                std::process::exit(1);
            };
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let ns = cx
                    .update_window(handle.into(), |_, window, _| {
                        vulpine_gpui_mac_shell::appkit::ns_window(window)
                    })
                    .ok()
                    .flatten();
                let Some(ns) = ns else {
                    println!("FAIL  no NSWindow behind the GPUI window");
                    std::process::exit(1);
                };
                let report = Rc::new(RefCell::new(Report::default()));
                let overlay = match OverlayWindow::attach_with(ns, WindowPolicy::PANEL) {
                    Ok(overlay) => overlay,
                    Err(err) => {
                        println!("FAIL  attach_with: {err}");
                        std::process::exit(1);
                    }
                };
                panel_policy(&overlay, &mut report.borrow_mut());

                let chord = Chord::parse(CONVERSATION_TOGGLE).expect("the toggle parses");
                let fired = Rc::new(Cell::new(0u32));
                let sink = fired.clone();
                let hotkey = ChordHotkey::install_monitors(chord, move || sink.set(sink.get() + 1));
                report.borrow_mut().check(
                    "the chord's local monitor is installed",
                    hotkey.local_installed(),
                    hotkey.local_installed(),
                );
                println!("global monitor installed: {}", hotkey.global_installed());
                let none = NSEventModifierFlags::empty();
                let opt_shift = Mods {
                    command: true,
                    option: true,
                    ..Mods::default()
                }
                .flags();
                let too_many = opt_shift | NSEventModifierFlags::Shift;
                post(NSEventType::KeyDown, SPACE, none, false);
                post(NSEventType::KeyUp, SPACE, none, false);
                post(NSEventType::KeyDown, SPACE, opt_shift, false);
                post(NSEventType::KeyDown, SPACE, opt_shift, true);
                post(NSEventType::KeyUp, SPACE, opt_shift, false);
                post(NSEventType::KeyDown, SPACE, too_many, false);
                post(NSEventType::KeyUp, SPACE, too_many, false);
                post(NSEventType::KeyDown, SPACE, opt_shift, false);
                post(NSEventType::KeyUp, SPACE, opt_shift, false);
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                {
                    let mut r = report.borrow_mut();
                    r.check(
                        "⌘⌥Space fires once per press through the monitors (Space alone, the repeat and ⌘⌘⌥Space do not)",
                        fired.get() == 2 && hotkey.fires() == 2,
                        (fired.get(), hotkey.fires()),
                    );
                }
                drop(hotkey);
                post(NSEventType::KeyDown, SPACE, opt_shift, false);
                post(NSEventType::KeyUp, SPACE, opt_shift, false);
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let front = NSWorkspace::sharedWorkspace()
                    .frontmostApplication()
                    .map(|app| app.processIdentifier());
                let took_front = front == Some(std::process::id() as i32);
                let r = &mut report.borrow_mut();
                r.check(
                    "a dropped chord hears nothing",
                    fired.get() == 2,
                    fired.get(),
                );
                drop(overlay);
                let failed = r.failed.len() + usize::from(took_front);
                if took_front {
                    println!("FAIL  this process became the frontmost app");
                }
                println!("panel_chord: {} passed, {failed} failed", r.passed);
                std::process::exit(if failed == 0 { 0 } else { 1 });
            })
            .detach();
        });
    }
}
