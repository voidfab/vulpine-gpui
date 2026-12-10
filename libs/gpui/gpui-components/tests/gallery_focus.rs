//! The kit gallery launched in the background never takes the focus, and says so truthfully.
//!
//! The gallery's app as `kit-gallery --no-focus` makes it (`vulpine_gpui_mac_shell::focus::application(true)`), its window as the
//! example opens it (`focus: false`, floated by `appkit::window_number`), run from the terminal cargo was started
//! in. Checked through a running AppKit loop:
//!
//! - the app is an Accessory app from its first moment: the policy reads Accessory in the run callback, before any
//!   window (with `appkit::accessory()` called from the callback, as the gallery did, it read Regular there);
//! - the focus check is the frontmost pid: half a second after the window opened, `focus::read()` says not focused
//!   and `appkit::app_is_active()` agrees, whatever `NSApp.isActive` reads (printed: a terminal's child reads its
//!   terminal's activation there, so with the terminal frontmost the old check said "active");
//! - this process never became the frontmost application.
//!
//! AppKit wants the main thread: the test is its own `main` (`harness = false`). The window shows for about a second
//! at 480 x 300 without taking focus or clicks.

#[cfg(target_os = "macos")]
#[path = "show/mod.rs"]
mod show;

#[path = "support/screen.rs"]
mod screen;

#[cfg(target_os = "macos")]
fn main() {
    screen::skip_without_session("gallery_focus");
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("gallery_focus: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::time::Duration;

    use vulpine_gpui_components::gallery::Gallery;
    use vulpine_gpui_components::gpui::{
        point, px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
    };
    use vulpine_gpui_components::gpui_component::Root;
    use vulpine_gpui_mac_shell::focus;

    use super::show;

    /// The stamp stays on the HUD this long, the gallery still open, before the row exits.
    const STAMP_HOLD_MS: u64 = 1200;

    pub fn run() {
        let (mode, mut hud) = show::begin("gallery_focus");
        focus::application(true).run(move |cx: &mut App| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            let first = focus::read();
            // What the gallery used to do here. A no-op on an Accessory app; on any other it keeps this test from
            // ever taking the foreground while it reports the failure.
            vulpine_gpui_mac_shell::appkit::accessory();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(60.0), px(60.0)),
                    size: size(px(480.0), px(300.0)),
                })),
                titlebar: Some(TitlebarOptions {
                    title: Some("vulpine · gallery focus test".into()),
                    ..Default::default()
                }),
                focus: false,
                show: true,
                ..Default::default()
            };
            let opened = cx.open_window(options, |window, cx| {
                vulpine_gpui_mac_shell::appkit::window_number(window, true);
                let gallery = cx.new(|_| Gallery::new(None));
                cx.new(|cx| Root::new(gallery, window, cx))
            });
            hud.case(
                1,
                1,
                "background launch",
                "The gallery opens without focus, as kit-gallery --no-focus does; 0.5 s later the frontmost app is read.",
            );
            hud.step(1, 1, "Reading the frontmost app in 0.5 s", 0.5);
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let later = cx.update(|_| focus::read());
                let old_said_active = later.ns_app_active;
                let kit_said_active = cx.update(|_| vulpine_gpui_mac_shell::appkit::app_is_active());
                println!("first moment: {first:?}");
                println!("after 0.5 s:  {later:?}");
                let mut failed = Vec::new();
                let mut check = |what: &str, ok: bool| {
                    println!("{}  {what}", if ok { "ok  " } else { "FAIL" });
                    if !ok {
                        failed.push(what.to_string());
                    }
                };
                check("the window opened", opened.is_ok());
                check(
                    "an Accessory app from its first moment (before any window)",
                    first.accessory,
                );
                check("still an Accessory app with its window open", later.accessory);
                check(
                    "the focus check reads not focused (this pid is not the frontmost app's)",
                    !later.focused && later.frontmost_pid != Some(later.pid),
                );
                check(
                    "appkit::app_is_active agrees with the frontmost pid",
                    !kit_said_active,
                );
                println!(
                    "NSApp.isActive read {old_said_active} (the old check; a terminal's child reads its terminal's \
                     activation there)"
                );
                hud.measures(&[(
                    "frontmost",
                    if later.focused || later.frontmost_pid == Some(later.pid) {
                        "yes".to_string()
                    } else {
                        "no".to_string()
                    },
                )]);
                let own = if failed.is_empty() { "PASS" } else { "FAIL" };
                let end = show::end_row(
                    mode,
                    hud,
                    own,
                    failed.clone(),
                    Vec::new(),
                    None,
                    None,
                    Duration::from_millis(STAMP_HOLD_MS),
                );
                let result = end.result;
                for line in end.fails.iter().chain(end.blocked.iter()) {
                    if line.starts_with("show") {
                        println!("FAIL  {line}");
                    }
                }
                println!(
                    "gallery_focus: {} failed{} ({} mode, {result})",
                    failed.len(),
                    if failed.is_empty() { "" } else { ": " },
                    mode.word()
                );
                std::process::exit(show::exit_code(mode, result));
            })
            .detach();
        });
    }
}
