//! The tray and the hold-to-talk key, through a running AppKit loop.
//!
//! - `tray_menu_snapshot`: an NSStatusItem whose menu is built from a generation-stamped snapshot; the template flag,
//!   the accessibility label, the titles and tags read back from AppKit; a pick reaches the callback by the item's
//!   id; a rebuild keeps the ids and refuses a stale generation's tag. The status item is removed at the end.
//! - `hold_key_edges`: synthesized key events (F18 down, a repeat, up, a stray up; the Globe key's flagsChanged)
//!   posted into THIS app's own event queue (never the system's: nothing reaches another app) reach the local
//!   monitor and come out as one press and one release; dropping the hotkey removes its monitors, and a drop
//!   mid-hold synthesizes the release.
//!
//! AppKit wants the main thread: the test is its own `main` (`harness = false`). It never activates the app.

#[cfg(target_os = "macos")]
#[path = "support/session.rs"]
mod session;

#[cfg(target_os = "macos")]
fn main() {
    session::skip_without_session("tray_hotkey");
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("tray_hotkey: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWorkspace};
    use objc2_foundation::{NSPoint, NSString};
    use vulpine_gpui_components::gpui::App;
    use vulpine_gpui_mac_shell::hotkey::{self, HoldEdge, HoldHotkey, HoldKey};
    use vulpine_gpui_mac_shell::tray::{self, Tray, TrayItem};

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

    const F18: u16 = 79;
    const GLOBE: u16 = 63;
    const SHIFT: u16 = 56;

    fn post(kind: NSEventType, keycode: u16, flags: NSEventModifierFlags, repeat: bool) {
        let mtm = MainThreadMarker::new().expect("main thread");
        let characters = if kind == NSEventType::FlagsChanged {
            NSString::from_str("")
        } else {
            NSString::from_str("\u{F715}")
        };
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

    fn tray_menu_snapshot(r: &mut Report) {
        let first = tray::conversation_menu();
        r.check(
            "the menu is Open conversation window, then Quit",
            first
                .items()
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>()
                == ["Open conversation window", "Quit"],
            first.items(),
        );
        let picks = Rc::new(RefCell::new(Vec::<String>::new()));
        let seen = picks.clone();
        let tray = match Tray::new("Vulpine", "waveform", first.clone(), move |id| {
            seen.borrow_mut().push(id.to_string())
        }) {
            Ok(tray) => tray,
            Err(err) => {
                r.check("the tray opens", false, err.to_string());
                return;
            }
        };
        let back = tray.read_back();
        println!("tray {back:?}");
        r.check(
            "the tray glyph is a template image",
            back.template,
            back.template,
        );
        r.check(
            "the status button is labeled for AX",
            back.label.as_deref() == Some("Vulpine"),
            &back.label,
        );
        r.check(
            "the menu reads back its titles",
            back.items
                .iter()
                .map(|(title, _, _)| title.as_str())
                .collect::<Vec<_>>()
                == ["Open conversation window", "Quit"],
            &back.items,
        );
        r.check(
            "each item carries its snapshot tag",
            back.items
                .iter()
                .enumerate()
                .all(|(i, (_, tag, _))| *tag == first.tag(i)),
            &back.items,
        );
        // A drawn template image (a dot-matrix readout's alpha) replaces the symbol
        let (w, h) = (6u32, 4u32);
        let alpha: Vec<u8> = (0..w * h)
            .map(|i| if i % 3 == 0 { 255 } else { 0 })
            .collect();
        let drawn = tray.set_template_alpha(w, h, 2, &alpha);
        let back_drawn = tray.read_back();
        r.check(
            "a drawn readout shows as a template image",
            drawn && back_drawn.has_image && back_drawn.template,
            (drawn, back_drawn.has_image, back_drawn.template),
        );
        r.check(
            "bytes that are not the image's size draw nothing",
            !tray.set_template_alpha(w, h, 2, &alpha[1..]),
            "refused",
        );
        tray.pick_at(0);
        r.check(
            "a pick reaches the callback by id",
            *picks.borrow() == ["open-conversation"],
            picks.borrow().clone(),
        );

        let second = first.next(vec![
            TrayItem::new("open-conversation", "Open conversation window"),
            TrayItem::new("show-overlay", "Show overlay").disabled(),
            TrayItem::new("quit", "Quit"),
        ]);
        tray.update(second.clone());
        let back = tray.read_back();
        r.check(
            "a rebuild bumps the generation",
            back.generation == first.generation() + 1,
            back.generation,
        );
        r.check(
            "a rebuild keeps the ids",
            back.items
                .iter()
                .map(|(_, tag, _)| second.resolve(*tag).unwrap_or("?").to_string())
                .collect::<Vec<_>>()
                == ["open-conversation", "show-overlay", "quit"],
            &back.items,
        );
        r.check(
            "a disabled item reads back disabled",
            back.items.get(1).is_some_and(|(_, _, enabled)| !enabled),
            &back.items,
        );
        r.check(
            "the template flag survives the rebuild",
            back.template,
            back.template,
        );
        r.check(
            "a stale generation's tag is refused",
            second.resolve(first.tag(0)).is_none(),
            second.resolve(first.tag(0)),
        );
        tray.pick_at(2);
        r.check(
            "the rebuilt menu picks by id",
            picks.borrow().last().map(String::as_str) == Some("quit"),
            picks.borrow().clone(),
        );
        // A click reports the item's anchor instead of opening the menu; the menu stays the tray's.
        let mut tray = tray;
        let anchors = Rc::new(RefCell::new(Vec::<tray::anchor::DropPoint>::new()));
        let kept = anchors.clone();
        let took = tray.on_click(move |anchor| kept.borrow_mut().push(anchor));
        r.check("the click is taken from the menu", took, took);
        let at = tray.anchor();
        println!("tray anchor {at:?}");
        tray.click();
        r.check(
            "a click reports one anchor, under the menu bar's top",
            anchors.borrow().len() == 1
                && anchors.borrow()[0].bottom_y > 0.0
                && anchors.borrow()[0].center_x.is_finite(),
            anchors.borrow().clone(),
        );
        r.check(
            "the anchor read back is the click's",
            at == anchors.borrow().first().copied(),
            (at, anchors.borrow().clone()),
        );
        r.check(
            "the menu is kept for a right-click",
            tray.read_back().items.len() == 3,
            tray.read_back().items,
        );
        drop(tray);
    }

    type Edges = Rc<RefCell<Vec<HoldEdge>>>;

    fn recorder() -> (Edges, impl Fn(HoldEdge) + 'static) {
        let edges: Edges = Rc::new(RefCell::new(Vec::new()));
        let sink = edges.clone();
        (edges, move |edge| sink.borrow_mut().push(edge))
    }

    pub fn run() {
        vulpine_gpui_mac_shell::appkit::accessory_application().run(|cx: &mut App| {
            vulpine_gpui_mac_shell::appkit::accessory();
            let report = Rc::new(RefCell::new(Report::default()));
            tray_menu_snapshot(&mut report.borrow_mut());

            let grants = hotkey::grants();
            println!("grants {grants:?} (read only, never prompted)");

            let (f18_edges, f18_sink) = recorder();
            let f18 = HoldHotkey::install(HoldKey::Key(F18), f18_sink);
            let (globe_edges, globe_sink) = recorder();
            let globe = HoldHotkey::install(HoldKey::Globe, globe_sink);
            {
                let mut r = report.borrow_mut();
                r.check(
                    "the local monitor is installed",
                    f18.local_installed(),
                    f18.local_installed(),
                );
                println!("global monitor installed: {}", f18.global_installed());
            }
            let none = NSEventModifierFlags::empty();
            let function = NSEventModifierFlags::Function;
            post(NSEventType::KeyDown, F18, none, false);
            post(NSEventType::KeyDown, F18, none, true);
            post(NSEventType::KeyUp, F18, none, false);
            post(NSEventType::KeyUp, F18, none, false);
            post(NSEventType::FlagsChanged, SHIFT, function, false);
            post(NSEventType::FlagsChanged, GLOBE, function, false);
            post(NSEventType::FlagsChanged, GLOBE, none, false);

            let report = report.clone();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                {
                    let mut r = report.borrow_mut();
                    r.check(
                        "F18: one press and one release (the repeat and the stray up are no edges)",
                        *f18_edges.borrow() == [HoldEdge::Pressed, HoldEdge::Released],
                        f18_edges.borrow().clone(),
                    );
                    r.check(
                        "Globe: flagsChanged 63 with and without the fn flag is one press and one release",
                        *globe_edges.borrow() == [HoldEdge::Pressed, HoldEdge::Released],
                        globe_edges.borrow().clone(),
                    );
                }
                drop(f18);
                drop(globe);
                post(NSEventType::KeyDown, F18, NSEventModifierFlags::empty(), false);
                let (held_edges, held_sink) = recorder();
                let held = HoldHotkey::install(HoldKey::Key(F18), held_sink);
                post(NSEventType::KeyDown, F18, NSEventModifierFlags::empty(), false);
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                {
                    let mut r = report.borrow_mut();
                    r.check(
                        "a dropped hotkey hears nothing",
                        f18_edges.borrow().len() == 2,
                        f18_edges.borrow().clone(),
                    );
                    r.check(
                        "a fresh hotkey sees the press",
                        *held_edges.borrow() == [HoldEdge::Pressed] && held.is_held(),
                        held_edges.borrow().clone(),
                    );
                }
                drop(held);
                {
                    let mut r = report.borrow_mut();
                    r.check(
                        "a drop mid-hold synthesizes the release",
                        *held_edges.borrow() == [HoldEdge::Pressed, HoldEdge::Released],
                        held_edges.borrow().clone(),
                    );
                }
                // The frontmost app's pid, not NSApp.isActive (a terminal's child reads the terminal's activation).
                let front = NSWorkspace::sharedWorkspace()
                    .frontmostApplication()
                    .map(|app| app.processIdentifier());
                let took_front = front == Some(std::process::id() as i32);
                let r = report.borrow();
                let failed = r.failed.len() + usize::from(took_front);
                if took_front {
                    println!("FAIL  this process became the frontmost app");
                }
                println!("tray_hotkey: {} passed, {failed} failed", r.passed);
                std::process::exit(if failed == 0 { 0 } else { 1 });
            })
            .detach();
        });
    }
}
