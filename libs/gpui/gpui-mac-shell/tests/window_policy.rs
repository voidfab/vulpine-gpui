//! The overlay window policy, read back from AppKit.
//!
//! Opens a GPUI pop-up window without focus (an Accessory app, `focus: false`), applies
//! `vulpine_gpui_mac_shell::window_policy` and reads EVERY flag back from the NSWindow GPUI made: the class, the style
//! mask, the level, the collection behavior, `sharingType`, the panel bits, the key and main rules,
//! `ignoresMouseEvents` per hit region, and the reassertion after a display change. The expected values are the Glyph's
//! policy, written here as literals, not read from the module.
//!
//! AppKit wants the main thread, so this test is its own `main` (`harness = false`). It never takes the foreground
//! (checked against the frontmost app's pid) and never moves the pointer: the hit regions are judged at synthesized
//! screen points.

#[cfg(target_os = "macos")]
#[path = "support/session.rs"]
mod session;

#[cfg(target_os = "macos")]
fn main() {
    session::skip_without_session("window_policy");
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("window_policy: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use objc2_app_kit::{
        NSApplicationDidChangeScreenParametersNotification, NSWindowAnimationBehavior,
        NSWindowCollectionBehavior, NSWindowSharingType, NSWorkspace,
    };
    use objc2_foundation::{NSNotificationCenter, NSPoint, NSRect, NSSize};
    use vulpine_gpui_components::gpui::{
        div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render,
        Styled, Window,
    };
    use vulpine_gpui_mac_shell::window_policy::{self, HitRect, OverlayWindow};

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child("overlay policy test")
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

    // The Glyph's numbers (overlay.rs): NSScreenSaverWindowLevel and NSWindowSharingNone.
    const LEVEL: isize = 1000;
    const BEHAVIOR: NSWindowCollectionBehavior = NSWindowCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces.0
            | NSWindowCollectionBehavior::Stationary.0
            | NSWindowCollectionBehavior::IgnoresCycle.0
            | NSWindowCollectionBehavior::FullScreenAuxiliary.0,
    );
    // The Glyph's face (one level over its sheet), dressed by hand: out of captures.
    const FACE_LEVEL: isize = 1002;
    const FACE: window_policy::WindowPolicy = window_policy::WindowPolicy {
        level: FACE_LEVEL,
        hidden_from_capture: true,
        click_through: true,
        hide_on_key_loss: false,
    };
    // NSWindowStyleMaskBorderless (0) | NSWindowStyleMaskNonactivatingPanel (1 << 7).
    const STYLE_BITS: usize = 1 << 7;

    pub fn run() {
        vulpine_gpui_mac_shell::appkit::accessory_application().run(|cx: &mut App| {
            vulpine_gpui_mac_shell::appkit::accessory();
            let bounds = Bounds {
                origin: point(px(80.0), px(80.0)),
                size: size(px(320.0), px(96.0)),
            };
            let opened = cx.open_window(window_policy::overlay_options(bounds), |_, cx| {
                cx.new(|_| Blank)
            });
            // A second GPUI panel, never put under the policy: GPUI's own answers must stay its.
            let other_bounds = Bounds {
                origin: point(px(80.0), px(220.0)),
                size: size(px(160.0), px(48.0)),
            };
            let other = cx.open_window(window_policy::overlay_options(other_bounds), |_, cx| {
                cx.new(|_| Blank)
            });
            // A third, hidden, dressed by hand as the Glyph's face is (`ServerFlags`).
            let mut face_options = window_policy::overlay_options(Bounds {
                origin: point(px(420.0), px(80.0)),
                size: size(px(96.0), px(96.0)),
            });
            face_options.show = false;
            let face = cx.open_window(face_options, |_, cx| cx.new(|_| Blank));
            let (handle, other, face) = match (opened, other, face) {
                (Ok(handle), Ok(other), Ok(face)) => (handle, other, face),
                _ => {
                    println!("FAIL  open_window");
                    std::process::exit(1);
                }
            };
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                // Only the pointer is read inside GPUI's update; every AppKit call runs outside it.
                let ns = cx
                    .update_window(handle.into(), |_, window, _| {
                        vulpine_gpui_mac_shell::appkit::ns_window(window)
                    })
                    .ok()
                    .flatten();
                let other = cx
                    .update_window(other.into(), |_, window, _| {
                        vulpine_gpui_mac_shell::appkit::ns_window(window)
                    })
                    .ok()
                    .flatten();
                let face = cx
                    .update_window(face.into(), |_, window, _| {
                        vulpine_gpui_mac_shell::appkit::ns_window(window)
                    })
                    .ok()
                    .flatten();
                let (Some(ns), Some(other), Some(face)) = (ns, other, face) else {
                    println!("FAIL  no NSWindow behind the GPUI window");
                    std::process::exit(1);
                };
                let overlay = match OverlayWindow::attach(ns) {
                    Ok(overlay) => overlay,
                    Err(err) => {
                        println!("FAIL  attach: {err}");
                        std::process::exit(1);
                    }
                };
                let report = Rc::new(RefCell::new(Report::default()));
                checks(&overlay, &mut report.borrow_mut());
                let kept = match window_policy::ServerFlags::keep(&face, FACE) {
                    Ok(kept) => kept,
                    Err(err) => {
                        println!("FAIL  ServerFlags::keep: {err}");
                        std::process::exit(1);
                    }
                };
                {
                    let mut r = report.borrow_mut();
                    r.check("a kept window's level (the face's 1002)", face.level() == FACE_LEVEL, face.level());
                    r.check(
                        "a kept window's collection behavior",
                        face.collectionBehavior() == BEHAVIOR,
                        face.collectionBehavior().0,
                    );
                    r.check(
                        "a kept window's sharingType none",
                        face.sharingType() == NSWindowSharingType::None,
                        face.sharingType().0,
                    );
                    r.check("keeping the flags orders nothing in", !face.isVisible(), face.isVisible());
                }
                face.setLevel(0);
                face.setCollectionBehavior(NSWindowCollectionBehavior::Default);
                face.setSharingType(NSWindowSharingType::ReadOnly);
                {
                    // A frame off the top of the screen is AppKit's to constrain on any window but one under the policy
                    // or held (`hold_frame`): those keep the frame they were given.
                    let mut r = report.borrow_mut();
                    if let Some(screen) = other.screen() {
                        let f = screen.frame();
                        let proposed = NSRect::new(
                            NSPoint::new(f.origin.x + 40.0, f.origin.y + f.size.height + 600.0),
                            NSSize::new(160.0, 48.0),
                        );
                        let free = other.constrainFrameRect_toScreen(proposed, Some(&screen));
                        r.check(
                            "AppKit constrains another GPUI panel's frame off the screen's top (the canary)",
                            free != proposed,
                            (free, proposed),
                        );
                        let held = overlay
                            .ns_window()
                            .constrainFrameRect_toScreen(proposed, Some(&screen));
                        r.check(
                            "the overlay keeps the frame it was given",
                            held == proposed,
                            (held, proposed),
                        );
                        let _ = window_policy::hold_frame(&other);
                        let now = other.constrainFrameRect_toScreen(proposed, Some(&screen));
                        r.check(
                            "hold_frame keeps another panel's frame as given",
                            now == proposed && window_policy::holds_frame(&other),
                            (now, proposed),
                        );
                        window_policy::release_frame(&other);
                        let back = other.constrainFrameRect_toScreen(proposed, Some(&screen));
                        r.check(
                            "release_frame gives the constraint back",
                            back == free,
                            (back, free),
                        );
                    } else {
                        r.check("the other panel is on a screen", false, "no screen");
                    }
                    let (key, main) = (other.canBecomeKeyWindow(), other.canBecomeMainWindow());
                    r.check(
                        "another GPUI panel keeps GPUI's key and main answers (YES, YES)",
                        key && main,
                        (key, main),
                    );
                    r.check(
                        "another GPUI panel keeps its own level (NSPopUpWindowLevel 101)",
                        other.level() == 101,
                        other.level(),
                    );
                }
                // The display change: break the window-server flags, post the notification AppKit posts on a
                // reconfiguration, and read them back.
                overlay.ns_window().setLevel(0);
                overlay
                    .ns_window()
                    .setCollectionBehavior(NSWindowCollectionBehavior::Default);
                overlay
                    .ns_window()
                    .setSharingType(NSWindowSharingType::ReadOnly);
                let before = overlay.reasserts();
                unsafe {
                    NSNotificationCenter::defaultCenter().postNotificationName_object(
                        NSApplicationDidChangeScreenParametersNotification,
                        None,
                    );
                }
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                {
                    let mut r = report.borrow_mut();
                    r.check("a display change reasserts a kept window once", kept.reasserts() == 1, kept.reasserts());
                    r.check(
                        "a kept window's flags after the display change",
                        face.level() == FACE_LEVEL
                            && face.collectionBehavior() == BEHAVIOR
                            && face.sharingType() == NSWindowSharingType::None,
                        (face.level(), face.collectionBehavior().0, face.sharingType().0),
                    );
                }
                // Dropped: the next display change leaves the window as it is.
                drop(kept);
                face.setLevel(0);
                unsafe {
                    NSNotificationCenter::defaultCenter().postNotificationName_object(
                        NSApplicationDidChangeScreenParametersNotification,
                        None,
                    );
                }
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                report.borrow_mut().check(
                    "a dropped keeper reasserts nothing",
                    face.level() == 0,
                    face.level(),
                );
                {
                    let mut r = report.borrow_mut();
                    let back = overlay.read_back();
                    r.check(
                        "each display change reasserts once (two posted)",
                        overlay.reasserts() == before + 2,
                        (before, overlay.reasserts()),
                    );
                    r.check(
                        "level after the display change",
                        back.level == LEVEL,
                        back.level,
                    );
                    r.check(
                        "collection behavior after the display change",
                        back.collection_behavior == BEHAVIOR.0,
                        back.collection_behavior,
                    );
                    r.check(
                        "sharingType none after the display change",
                        back.sharing_type == 0,
                        back.sharing_type,
                    );
                }
                // A hide leaves the panel off screen and clear (whatever its surface holds shows nothing); a show puts
                // it back whole.
                overlay.hide();
                {
                    let mut r = report.borrow_mut();
                    let ns = overlay.ns_window();
                    r.check("a hide orders the panel out", !ns.isVisible(), ns.isVisible());
                    r.check(
                        "a hide leaves the panel clear (alpha 0)",
                        ns.alphaValue() == 0.0,
                        ns.alphaValue(),
                    );
                }
                overlay.show();
                {
                    let mut r = report.borrow_mut();
                    let ns = overlay.ns_window();
                    r.check("a show orders the panel in", ns.isVisible(), ns.isVisible());
                    r.check(
                        "a show puts the panel back whole (alpha 1)",
                        ns.alphaValue() == 1.0,
                        ns.alphaValue(),
                    );
                }
                drop(overlay);
                let r = report.borrow();
                println!(
                    "window_policy: {} passed, {} failed",
                    r.passed,
                    r.failed.len()
                );
                std::process::exit(if r.failed.is_empty() { 0 } else { 1 });
            })
            .detach();
        });
    }

    /// The frontmost application's pid. Not `NSApp.isActive`: an unbundled process run from a terminal reads its
    /// terminal's activation there (measured: `isActive` true while `lsappinfo front` named the terminal and not
    /// this pid), so it says nothing about whether this test took the foreground.
    fn frontmost_pid() -> Option<i32> {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map(|app| app.processIdentifier())
    }

    fn checks(overlay: &OverlayWindow, r: &mut Report) {
        let back = overlay.read_back();
        println!("readback {back:?}");
        r.check("the window is an NSPanel", back.is_panel, &back.class);
        // GPUI's PopUp is a panel AppKit animates as a utility window; its order-out faded a picture of the window, a
        // near-black slab, over about 120 ms. Under the policy it never animates.
        let animation = overlay.ns_window().animationBehavior();
        r.check(
            "AppKit orders the panel in and out unanimated (animationBehavior None)",
            animation == NSWindowAnimationBehavior::None,
            animation,
        );
        r.check(
            "style mask is Borderless | NonactivatingPanel",
            back.style_mask == STYLE_BITS,
            back.style_mask,
        );
        r.check(
            "level is NSScreenSaverWindowLevel (1000)",
            back.level == LEVEL,
            back.level,
        );
        r.check(
            "collection behavior is CanJoinAllSpaces | Stationary | IgnoresCycle | FullScreenAuxiliary",
            back.collection_behavior == BEHAVIOR.0,
            back.collection_behavior,
        );
        r.check(
            "sharingType is none",
            back.sharing_type == 0,
            back.sharing_type,
        );
        r.check("floating panel", back.floating_panel, back.floating_panel);
        r.check(
            "becomes key only if needed",
            back.becomes_key_only_if_needed,
            back.becomes_key_only_if_needed,
        );
        r.check(
            "does not hide on deactivate",
            !back.hides_on_deactivate,
            back.hides_on_deactivate,
        );
        r.check("no shadow", !back.has_shadow, back.has_shadow);
        r.check("not opaque", !back.opaque, back.opaque);
        r.check("ordered front (visible)", back.visible, back.visible);
        r.check("never main", !back.can_become_main, back.can_become_main);
        r.check(
            "not key while not interactive",
            !back.can_become_key,
            back.can_become_key,
        );
        r.check(
            "click-through with no hit region",
            back.ignores_mouse_events,
            back.ignores_mouse_events,
        );

        // Hit regions, in window points from the top left: an orb at (12, 12) 72 x 72.
        overlay.set_hit_regions(vec![HitRect {
            x: 12.0,
            y: 12.0,
            width: 72.0,
            height: 72.0,
        }]);
        let frame = overlay.ns_window().frame();
        let top = frame.origin.y + frame.size.height;
        let inside = NSPoint::new(frame.origin.x + 40.0, top - 40.0);
        let padding = NSPoint::new(frame.origin.x + 200.0, top - 40.0);
        let away = NSPoint::new(frame.origin.x - 300.0, top + 300.0);
        overlay.track_cursor(inside);
        let on_orb = overlay.ns_window().ignoresMouseEvents();
        r.check("the orb takes the click", !on_orb, on_orb);
        overlay.track_cursor(padding);
        let on_padding = overlay.ns_window().ignoresMouseEvents();
        r.check("the padding passes it through", on_padding, on_padding);
        overlay.track_cursor(away);
        let off_window = overlay.ns_window().ignoresMouseEvents();
        r.check("off the window passes it through", off_window, off_window);

        // Interactive (the Glyph's Operations panel open): key allowed, never main, never click-through.
        overlay.set_interactive(true);
        overlay.track_cursor(padding);
        let back = overlay.read_back();
        r.check(
            "interactive may become key",
            back.can_become_key,
            back.can_become_key,
        );
        r.check(
            "interactive is still never main",
            !back.can_become_main,
            back.can_become_main,
        );
        r.check(
            "interactive takes clicks everywhere",
            !back.ignores_mouse_events,
            back.ignores_mouse_events,
        );
        overlay.set_interactive(false);
        overlay.track_cursor(padding);
        let back = overlay.read_back();
        r.check("back to not key", !back.can_become_key, back.can_become_key);
        r.check(
            "back to click-through on the padding",
            back.ignores_mouse_events,
            back.ignores_mouse_events,
        );

        // Flush with the top edge: a borderless panel's frame is not clamped under the menu bar.
        let window = overlay.ns_window();
        if let Some(screen) = window.screen() {
            let screen = screen.frame();
            let screen_top = screen.origin.y + screen.size.height;
            let before = window.frame().origin;
            window.setFrameTopLeftPoint(NSPoint::new(screen.origin.x + 80.0, screen_top));
            let after = window.frame();
            let top = after.origin.y + after.size.height;
            r.check(
                "the frame may sit flush with the screen's top edge",
                (top - screen_top).abs() < 0.5,
                (top, screen_top),
            );
            window.setFrameOrigin(before);
        } else {
            r.check("the panel is on a screen", false, "no screen");
        }

        // No focus taken: this process is not the frontmost app and the panel is not key.
        let front = frontmost_pid();
        let this = std::process::id() as i32;
        r.check(
            "this process never became the frontmost app",
            front.is_some_and(|pid| pid != this),
            (front, this),
        );
        r.check("the panel is not key", !back.key, back.key);
    }
}
