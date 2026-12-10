//! A panel that hides when it stops being key (an earlier conversation window did):
//! `window_policy::WindowPolicy::hiding_on_key_loss` through a running AppKit loop.
//!
//! Two GPUI panels open without focus: one under `WindowPolicy::PANEL.hiding_on_key_loss()`, one under
//! `WindowPolicy::PANEL` (the control). AppKit's own `NSWindowDidResignKeyNotification` is posted for each, as AppKit
//! posts it when a key window loses key status (never by making a window key: that would take the keyboard from the app
//! in front):
//!
//! - without an owner's hide, the hiding panel is ordered out; with one, the owner's hide runs instead (once);
//! - a panel already off screen hides nothing again; the control panel stays on screen;
//! - once its policy is dropped the panel no longer hides.
//!
//! AppKit wants the main thread: the test is its own `main` (`harness = false`). It never takes the foreground.

#[cfg(target_os = "macos")]
#[path = "support/session.rs"]
mod session;

#[cfg(target_os = "macos")]
fn main() {
    session::skip_without_session("key_loss");
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("key_loss: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSWindow, NSWindowDidResignKeyNotification, NSWorkspace};
    use objc2_foundation::NSNotificationCenter;
    use vulpine_gpui_components::gpui::{
        div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render,
        Styled, Window,
    };
    use vulpine_gpui_mac_shell::window_policy::{self, OverlayWindow, WindowPolicy};

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child("key loss test")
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

    /// What AppKit posts when `window` stops being key.
    fn resign(window: &NSWindow) {
        let object: &AnyObject = window;
        // SAFETY: AppKit's own notification name, posted on the main thread for a live window.
        unsafe {
            NSNotificationCenter::defaultCenter()
                .postNotificationName_object(NSWindowDidResignKeyNotification, Some(object));
        }
    }

    pub fn run() {
        vulpine_gpui_mac_shell::appkit::accessory_application().run(|cx: &mut App| {
            vulpine_gpui_mac_shell::appkit::accessory();
            let mut handles = Vec::new();
            for x in [80.0, 440.0] {
                let bounds = Bounds {
                    origin: point(px(x), px(80.0)),
                    size: size(px(320.0), px(200.0)),
                };
                match cx.open_window(window_policy::overlay_options(bounds), |_, cx| {
                    cx.new(|_| Blank)
                }) {
                    Ok(handle) => handles.push(handle),
                    Err(err) => {
                        println!("FAIL  open_window: {err}");
                        std::process::exit(1);
                    }
                }
            }
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let mut windows: Vec<Retained<NSWindow>> = Vec::new();
                for handle in &handles {
                    let ns = cx
                        .update_window((*handle).into(), |_, window, _| {
                            vulpine_gpui_mac_shell::appkit::ns_window(window)
                        })
                        .ok()
                        .flatten();
                    match ns {
                        Some(ns) => windows.push(ns),
                        None => {
                            println!("FAIL  no NSWindow behind a GPUI window");
                            std::process::exit(1);
                        }
                    }
                }
                let mut r = Report::default();
                let attach = |ns: &Retained<NSWindow>, policy| {
                    OverlayWindow::attach_with(ns.clone(), policy).unwrap_or_else(|err| {
                        println!("FAIL  attach_with: {err}");
                        std::process::exit(1)
                    })
                };
                let hiding = attach(&windows[0], WindowPolicy::PANEL.hiding_on_key_loss());
                let control = attach(&windows[1], WindowPolicy::PANEL);
                r.check(
                    "the hiding panel's policy is the panel's with the option on",
                    hiding.policy().hide_on_key_loss && !control.policy().hide_on_key_loss,
                    (hiding.policy(), control.policy()),
                );
                r.check(
                    "both panels are on screen",
                    windows[0].isVisible() && windows[1].isVisible(),
                    (windows[0].isVisible(), windows[1].isVisible()),
                );

                // No owner's hide: the kit orders the panel out.
                resign(&windows[0]);
                r.check(
                    "losing key hides the panel (ordered out)",
                    !windows[0].isVisible() && hiding.key_losses() == 1,
                    (windows[0].isVisible(), hiding.key_losses()),
                );
                resign(&windows[0]);
                r.check(
                    "a panel off screen hides nothing again",
                    hiding.key_losses() == 1,
                    hiding.key_losses(),
                );

                // The owner's hide runs instead.
                hiding.show();
                let hides = Rc::new(Cell::new(0u32));
                let (count, ns) = (hides.clone(), windows[0].clone());
                hiding.on_key_loss(move || {
                    count.set(count.get() + 1);
                    ns.orderOut(None);
                });
                resign(&windows[0]);
                r.check(
                    "with an owner, its hide runs once",
                    hides.get() == 1 && hiding.key_losses() == 2 && !windows[0].isVisible(),
                    (hides.get(), hiding.key_losses(), windows[0].isVisible()),
                );

                // The control.
                resign(&windows[1]);
                r.check(
                    "without the option a panel stays on screen",
                    windows[1].isVisible() && control.key_losses() == 0,
                    (windows[1].isVisible(), control.key_losses()),
                );

                // Dropped: the observer goes with the policy.
                drop(hiding);
                windows[0].orderFrontRegardless();
                resign(&windows[0]);
                r.check(
                    "a dropped policy hides nothing",
                    windows[0].isVisible() && hides.get() == 1,
                    (windows[0].isVisible(), hides.get()),
                );
                drop(control);

                let front = NSWorkspace::sharedWorkspace()
                    .frontmostApplication()
                    .map(|app| app.processIdentifier());
                if front == Some(std::process::id() as i32) {
                    println!("FAIL  this process became the frontmost app");
                    r.failed.push("frontmost".into());
                }
                println!("key_loss: {} passed, {} failed", r.passed, r.failed.len());
                std::process::exit(if r.failed.is_empty() { 0 } else { 1 });
            })
            .detach();
        });
    }
}
