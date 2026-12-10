//! Closing the main window leaves the app running with its status item, through a running AppKit loop.
//!
//! One GPUI window under `tray_app::hide_on_close` and the status item from `tray_app::install`. AppKit's own close
//! (`performClose:`, the close button's action) orders the window out: the GPUI window is still open, still the app's
//! only window, and not on screen, and the status item is in the menu bar with its mark, Show and Quit. A new mark
//! rebuilds the menu once (the same mark again changes nothing); Show orders the window front; Quit quits the app,
//! which ends this test. The item draws the app's own glyph (an 18 pt template image), dimmed while the mark says so,
//! and keeps it across marks; separators set the status line, Show and Quit apart. The app's own items sit between the
//! status line and Show with AppKit's checkmark, rebuild only when they change, and a pick of one runs the app's
//! handler with its id.
//!
//! AppKit wants the main thread: the test is its own `main` (`harness = false`). It never activates the app (an
//! Accessory app, `focus: false`, Show without activation).

#[cfg(target_os = "macos")]
#[path = "support/session.rs"]
mod session;

#[cfg(target_os = "macos")]
fn main() {
    session::skip_without_session("tray_app");
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("tray_app: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use objc2_app_kit::{NSWindow, NSWindowAnimationBehavior, NSWorkspace};
    use vulpine_gpui_components::gpui::{
        div, point, px, size, App, AppContext, Bounds, IntoElement, Render, Window, WindowBounds,
        WindowOptions,
    };
    use vulpine_gpui_mac_shell::tray_app::{self, TrayAppSpec, TrayMark, QUIT, SHOW};

    /// The window's alpha, read outside GPUI's update.
    fn alpha(ns: &NSWindow) -> f64 {
        ns.alphaValue()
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

        /// Prints the tally (and whether this process took the front) and exits with it.
        fn finish(&self) -> ! {
            let front = NSWorkspace::sharedWorkspace()
                .frontmostApplication()
                .map(|app| app.processIdentifier());
            let took_front = front == Some(std::process::id() as i32);
            if took_front {
                println!("FAIL  this process became the frontmost app");
            }
            let failed = self.failed.len() + usize::from(took_front);
            println!("tray_app: {} passed, {failed} failed", self.passed);
            std::process::exit(if failed == 0 { 0 } else { 1 });
        }
    }

    struct Blank;

    impl Render for Blank {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut vulpine_gpui_components::gpui::Context<Self>,
        ) -> impl IntoElement {
            div()
        }
    }

    fn spec() -> TrayAppSpec {
        TrayAppSpec {
            label: "Tray app test".into(),
            show_title: "Show the window".into(),
            quit_title: "Quit the test".into(),
            mark: TrayMark::new("circle.dotted", "checking").dimmed(),
            // a diamond with a square hole, 18 pt at 2x
            glyph: vulpine_gpui_mac_shell::tray::TemplateGlyph::from_path(
                "M5 0L10 5L5 10L0 5ZM4 4L6 4L6 6L4 6Z",
                10.0,
                18,
                2,
            ),
            activate_on_show: false,
        }
    }

    pub fn run() {
        vulpine_gpui_mac_shell::appkit::accessory_application().run(|cx: &mut App| {
            vulpine_gpui_mac_shell::appkit::accessory();
            let report = Rc::new(RefCell::new(Report::default()));
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(80.0), px(80.0)),
                    size: size(px(320.0), px(200.0)),
                })),
                focus: false,
                ..Default::default()
            };
            let opened = cx.open_window(options, |window, cx| {
                tray_app::hide_on_close(window, cx);
                cx.new(|_| Blank)
            });
            let handle = match opened {
                Ok(handle) => handle,
                Err(err) => {
                    println!("FAIL  open_window: {err}");
                    std::process::exit(1);
                }
            };
            let window = handle.into();
            if let Err(err) = tray_app::install(window, spec(), cx) {
                println!("FAIL  the status item: {err}");
                std::process::exit(1);
            }
            // Quit is the last step: the tally is printed when the app quits.
            let at_quit = report.clone();
            cx.on_app_quit(move |_| -> std::future::Ready<()> {
                let mut r = at_quit.borrow_mut();
                r.check("Quit quits the app", true, "quit");
                r.finish()
            })
            .detach();

            cx.spawn(async move |cx| {
                let executor = cx.background_executor().clone();
                let pause = move |ms| executor.timer(Duration::from_millis(ms));
                pause(400).await;
                let shown = cx
                    .update_window(window, |_, window, _| tray_app::is_shown(window))
                    .ok()
                    .flatten();
                report
                    .borrow_mut()
                    .check("the window opens on screen", shown == Some(true), shown);

                // The close button's own action, made outside GPUI's update (it asks GPUI whether to close).
                let ns = cx
                    .update_window(window, |_, window, _| {
                        vulpine_gpui_mac_shell::appkit::ns_window(window)
                    })
                    .ok()
                    .flatten();
                let Some(ns) = ns else {
                    println!("FAIL  no NSWindow behind the GPUI window");
                    std::process::exit(1);
                };
                ns.performClose(None);
                pause(400).await;
                {
                    let mut r = report.borrow_mut();
                    let after = cx
                        .update_window(window, |_, window, _| tray_app::is_shown(window))
                        .ok();
                    r.check(
                        "after the close the GPUI window is still open",
                        after.is_some(),
                        after,
                    );
                    r.check(
                        "after the close the window is off screen",
                        after.flatten() == Some(false),
                        after,
                    );
                    // AppKit adds no exit of its own (no fade of a picture of the window), and the window left clear,
                    // so nothing of it shows until a show makes it whole.
                    r.check(
                        "AppKit orders the window out unanimated (animationBehavior None)",
                        ns.animationBehavior() == NSWindowAnimationBehavior::None,
                        ns.animationBehavior(),
                    );
                    r.check(
                        "the close leaves the window clear (alpha 0)",
                        alpha(&ns) == 0.0,
                        alpha(&ns),
                    );
                    let windows = cx.update(|cx| cx.windows().len());
                    r.check("the app still holds its one window", windows == 1, windows);
                    let back = cx.update(|cx| tray_app::read_back(cx));
                    println!("tray {back:?}");
                    let back = back.unwrap_or_else(|| {
                        println!("FAIL  no status item after the close");
                        std::process::exit(1);
                    });
                    r.check(
                        "the status item is in the menu bar with a template glyph",
                        back.has_image && back.template,
                        (back.has_image, back.template),
                    );
                    r.check(
                        "the status button is named for its mark",
                        back.label.as_deref() == Some("Tray app test: checking"),
                        &back.label,
                    );
                    let titles: Vec<(&str, bool)> = back
                        .items
                        .iter()
                        .map(|(title, _, enabled)| (title.as_str(), *enabled))
                        .collect();
                    r.check(
                        "the menu is the mark's line (disabled), a line, Show, a line, Quit",
                        titles
                            == [
                                ("checking", false),
                                ("", false),
                                ("Show the window", true),
                                ("", false),
                                ("Quit the test", true),
                            ],
                        &titles,
                    );
                    r.check(
                        "the item draws the app's glyph at 18 pt",
                        back.image_points == Some((18, 18)),
                        back.image_points,
                    );
                    r.check(
                        "a dimmed mark draws the glyph dimmed",
                        back.dimmed,
                        back.dimmed,
                    );
                }

                // A new mark: one rebuild; the same mark again: none.
                let before = cx.update(|cx| tray_app::read_back(cx).map(|b| b.generation));
                let up = TrayMark::new("circle.fill", "up");
                cx.update(|cx| tray_app::set_mark(up.clone(), cx));
                let after_up = cx.update(|cx| tray_app::read_back(cx));
                cx.update(|cx| tray_app::set_mark(up.clone(), cx));
                let again = cx.update(|cx| tray_app::read_back(cx).map(|b| b.generation));
                {
                    let mut r = report.borrow_mut();
                    let up_back = after_up.clone();
                    r.check(
                        "a new mark renames the button and the status line",
                        up_back.as_ref().is_some_and(|b| {
                            b.label.as_deref() == Some("Tray app test: up")
                                && b.items.first().map(|i| i.0.as_str()) == Some("up")
                                && b.template
                        }),
                        &up_back,
                    );
                    r.check(
                        "a lit mark keeps the app's glyph and lights it",
                        up_back
                            .as_ref()
                            .is_some_and(|b| b.image_points == Some((18, 18)) && !b.dimmed),
                        &up_back,
                    );
                    r.check(
                        "a new mark rebuilds the menu once",
                        after_up.as_ref().map(|b| b.generation) == before.map(|g| g + 1),
                        (before, after_up.map(|b| b.generation)),
                    );
                    r.check(
                        "the same mark again changes nothing",
                        again == before.map(|g| g + 1),
                        again,
                    );
                }

                // Show orders the window front again (without activating the app).
                let picked = cx.update(|cx| tray_app::pick(SHOW, cx));
                pause(400).await;
                let shown = cx
                    .update_window(window, |_, window, _| tray_app::is_shown(window))
                    .ok()
                    .flatten();
                report.borrow_mut().check(
                    "Show puts the window back on screen",
                    picked && shown == Some(true),
                    (picked, shown),
                );
                report.borrow_mut().check(
                    "Show puts the window back whole (alpha 1)",
                    alpha(&ns) == 1.0,
                    alpha(&ns),
                );

                // The caller's own hide (Close Window on the main window).
                let _ = cx.update_window(window, |_, window, cx| tray_app::hide(window, cx));
                pause(400).await;
                let shown = cx
                    .update_window(window, |_, window, _| tray_app::is_shown(window))
                    .ok()
                    .flatten();
                report.borrow_mut().check(
                    "hide orders the window out",
                    shown == Some(false),
                    shown,
                );
                report.borrow_mut().check(
                    "hide leaves the window clear (alpha 0)",
                    alpha(&ns) == 0.0,
                    alpha(&ns),
                );

                // The app's own toggles, a checkmark on the one that is on; a pick runs the handler with its id.
                let picked_ids = Rc::new(RefCell::new(Vec::<String>::new()));
                let into = picked_ids.clone();
                cx.update(|cx| {
                    tray_app::on_item(move |id, _| into.borrow_mut().push(id.to_string()), cx)
                });
                let own = vec![
                    vulpine_gpui_mac_shell::tray::TrayItem::new(
                        "satellite-mute:room-1",
                        "Puck: Mute mic",
                    )
                    .checked(true),
                    vulpine_gpui_mac_shell::tray::TrayItem::new(
                        "satellite-off:room-1",
                        "Puck: Turn off",
                    ),
                ];
                let before = cx.update(|cx| tray_app::read_back(cx).map(|b| b.generation));
                cx.update(|cx| tray_app::set_items(own.clone(), cx));
                cx.update(|cx| tray_app::set_items(own.clone(), cx));
                let back = cx.update(|cx| tray_app::read_back(cx));
                let picked = cx.update(|cx| tray_app::pick("satellite-off:room-1", cx));
                pause(400).await;
                {
                    let mut r = report.borrow_mut();
                    let titles: Vec<&str> = back
                        .as_ref()
                        .map(|b| b.items.iter().map(|i| i.0.as_str()).collect())
                        .unwrap_or_default();
                    r.check(
                        "the app's own items sit between the status line and Show",
                        titles
                            == [
                                "up",
                                "",
                                "Puck: Mute mic",
                                "Puck: Turn off",
                                "",
                                "Show the window",
                                "",
                                "Quit the test",
                            ],
                        &titles,
                    );
                    r.check(
                        "the item that is on draws its checkmark",
                        back.as_ref().map(|b| b.checked.clone())
                            == Some(vec!["Puck: Mute mic".to_string()]),
                        back.as_ref().map(|b| &b.checked),
                    );
                    r.check(
                        "the same items again rebuild nothing",
                        back.as_ref().map(|b| b.generation) == before.map(|g| g + 1),
                        (before, back.as_ref().map(|b| b.generation)),
                    );
                    let seen = picked_ids.borrow().clone();
                    r.check(
                        "a pick of an own item runs the handler with its id",
                        picked && seen == ["satellite-off:room-1"],
                        (picked, seen),
                    );
                }

                // Quit: the quit observer prints the tally and exits.
                let picked = cx.update(|cx| tray_app::pick(QUIT, cx));
                report.borrow_mut().check("Quit is a pick", picked, picked);
                pause(3000).await;
                report
                    .borrow_mut()
                    .check("Quit quits the app", false, "still running after 3 s");
                report.borrow().finish();
            })
            .detach();
        });
    }
}
