//! A closed kit window is freed before the next one opens, every kind.
//!
//! Found a closed GPUI window alive until the app's next AppKit activity: gpui-fast-macos autoreleases the NSWindow in
//! its close task, and an Accessory app that is not frontmost takes no event to drain that pool. The kit posts one
//! application-defined event after every close (`vulpine_gpui_mac_shell::close`, installed by
//! `vulpine_gpui_mac_shell::close::install`). One wake frees only the kit's no-focus float: AppKit's close animation
//! holds the other windows past the first wake, so the kit
//! wakes again while a closed window is alive. The kinds of window here, one each:
//!
//! - `float`: the kit's no-focus float (the gate's ax-cycle, the gallery, `--no-focus` runs): floating level, the
//!   mouse passes through, not animated by AppKit;
//! - `normal`: a titled window at the normal level that takes the mouse (the Admin pop-outs' window),
//!   `animationBehavior` Default;
//! - `panel`: GPUI's PopUp panel under `window_policy::WindowPolicy::PANEL`, level 101, every click its own
//!   (the conversation window), `animationBehavior` UtilityWindow.
//!
//! Through a running AppKit loop, an Accessory app (as the gate's ax-cycle and the gallery run) opens and closes a
//! small window `VULPINE_CLOSE_RELEASE_CYCLES` times (4 by default) per kind, twice:
//!
//! 1. the control, with the wake off: what plain GPUI does here. A closed window still alive half a second after its
//!    close is a LINGER. The control only shows whether this run can see one (with another app frontmost: 4 of 4
//!    floats, views and layers lingered);
//! 2. with the wake on: every window, GPUI's view in it and its CAMetalLayer must be gone half a second after its
//!    close, before the next window opens (exit 1 if one is alive).
//!
//! Each row also records when the window was seen gone (looked at every 10 ms), and each phase the process's
//! footprint after its last close and the kit's wakes (`close::stats`). It also checks that every window had a
//! layer to watch, that the process never became the frontmost app, and that no close was given up on. AppKit wants
//! the main thread: the test is its own `main` (`harness = false`). Each window shows for 0.3 s at 240 x 120 without
//! focus. A control that lingered nowhere is printed as BLOCKED for that kind (this run cannot tell the wake from
//! luck); the exit is then the wake phase's alone. `VULPINE_CLOSE_RELEASE_KINDS=float,panel` runs a subset (default: every
//! kind); `VULPINE_CLOSE_RELEASE_OUT=<file>` writes the rows as JSON (the receipt's numbers).

#[cfg(target_os = "macos")]
#[path = "show/mod.rs"]
mod show;

#[path = "support/screen.rs"]
mod screen;

#[cfg(target_os = "macos")]
fn main() {
    screen::skip_without_session("close_release");
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("close_release: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::time::{Duration, Instant};

    use serde_json::json;
    use vulpine_gpui_components::gpui::{
        div, point, px, size, AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Context,
        IntoElement, ParentElement, Render, Styled, TitlebarOptions, Window, WindowBounds,
        WindowKind, WindowOptions,
    };
    use vulpine_gpui_mac_shell::close::{self, Released, Remains, Stats};
    use vulpine_gpui_mac_shell::focus;
    use vulpine_gpui_mac_shell::window_policy::{OverlayWindow, WindowPolicy};

    use super::show::{self, checks, hud};

    /// The stamp stays on the HUD this long before the row exits.
    const STAMP_HOLD_MS: u64 = 1200;

    /// The show's record of what the windows themselves painted (their cards' words), judged per window.
    #[derive(Clone)]
    struct Words {
        reg: hud::Registry,
        props: std::rc::Rc<std::cell::RefCell<checks::Props>>,
    }

    impl Words {
        fn judge(&self, state: &str) {
            let painted = std::mem::take(&mut *self.reg.borrow_mut());
            if !painted.labels.is_empty() {
                checks::eval_text(
                    &mut self.props.borrow_mut(),
                    state,
                    &painted.labels,
                    &painted.containers,
                );
            }
        }
    }

    /// How long after a close a window is judged.
    const JUDGE_AFTER: Duration = Duration::from_millis(500);

    /// The kinds of window a kit app closes (the module's list).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Kind {
        Float,
        Normal,
        Panel,
    }

    impl Kind {
        const ALL: [Kind; 3] = [Kind::Float, Kind::Normal, Kind::Panel];

        fn name(self) -> &'static str {
            match self {
                Kind::Float => "float",
                Kind::Normal => "normal",
                Kind::Panel => "panel",
            }
        }

        fn options(self, cycle: usize) -> WindowOptions {
            let bounds = Some(WindowBounds::Windowed(Bounds {
                origin: point(px(40.0), px(40.0)),
                size: size(px(240.0), px(120.0)),
            }));
            match self {
                Kind::Float | Kind::Normal => WindowOptions {
                    window_bounds: bounds,
                    titlebar: Some(TitlebarOptions {
                        title: Some(format!("vulpine · close {} {cycle}", self.name()).into()),
                        ..Default::default()
                    }),
                    focus: false,
                    show: true,
                    ..Default::default()
                },
                Kind::Panel => WindowOptions {
                    window_bounds: bounds,
                    titlebar: None,
                    kind: WindowKind::PopUp,
                    focus: false,
                    show: true,
                    is_resizable: false,
                    ..Default::default()
                },
            }
        }
    }

    fn kinds() -> Vec<Kind> {
        match std::env::var("VULPINE_CLOSE_RELEASE_KINDS") {
            Ok(list) if !list.trim().is_empty() => Kind::ALL
                .into_iter()
                .filter(|k| list.split(',').any(|w| w.trim() == k.name()))
                .collect(),
            _ => Kind::ALL.to_vec(),
        }
    }

    fn cycles() -> usize {
        std::env::var("VULPINE_CLOSE_RELEASE_CYCLES")
            .ok()
            .and_then(|n| n.parse().ok())
            .filter(|n| *n > 0)
            .unwrap_or(4)
    }

    /// This process's footprint in MiB (`proc_pid_rusage`'s `ri_phys_footprint`).
    fn footprint_mib() -> Option<f64> {
        unsafe extern "C" {
            fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
        }
        // rusage_info_v2: the uuid (two words), then user, system, idle wakeups, interrupt wakeups, pageins, wired,
        // resident, phys_footprint.
        let mut info = [0u64; 32];
        // SAFETY: RUSAGE_INFO_V2 (2) fills 25 words of the 32 given; the pid is this process's.
        let rc = unsafe { proc_pid_rusage(std::process::id() as i32, 2, info.as_mut_ptr()) };
        (rc == 0).then(|| info[9] as f64 / (1024.0 * 1024.0))
    }

    /// What each window shows: in the show a card naming its kind, its cycle and whether the kit's wake is on; in the
    /// rollback the old line.
    struct Blank {
        card: Option<(Kind, usize, bool, hud::Registry)>,
    }

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            use checks::{Align, Role};
            use vulpine_gpui_components::theme::{self, rgb};
            let Some((kind, cycle, wake, reg)) = &self.card else {
                return div()
                    .size_full()
                    .child("close release test")
                    .into_any_element();
            };
            let (title, ink) = match kind {
                Kind::Float => ("Float window", theme::SKY_300),
                Kind::Normal => ("Normal window", theme::EMERALD_300),
                Kind::Panel => ("Panel window", theme::AMBER_300),
            };
            div()
                .size_full()
                .relative()
                .bg(rgb(theme::SLATE_950))
                .border_2()
                .border_color(rgb(ink))
                .flex()
                .flex_col()
                .justify_center()
                .px(px(12.0))
                .gap(px(2.0))
                .child(hud::container(reg, "card"))
                .child(hud::label(
                    reg,
                    hud::Text::new("title", "card", title, Role::Title, 24.0)
                        .align(Align::Center)
                        .color(theme::SLATE_100),
                ))
                .child(hud::label(
                    reg,
                    hud::Text::new(
                        "cycle",
                        "card",
                        format!(
                            "Cycle {cycle} of {} · wake {}",
                            cycles(),
                            if *wake { "on" } else { "off" }
                        ),
                        Role::Note,
                        14.0,
                    )
                    .align(Align::Center)
                    .color(ink),
                ))
                .into_any_element()
        }
    }

    async fn sleep(cx: &AsyncApp, duration: Duration) {
        cx.background_executor().timer(duration).await;
    }

    /// One window's close.
    struct Row {
        alive: Remains,
        had_layer: bool,
        took_focus: bool,
        /// When the window, its view and its layer were first seen gone after the close (None: not within
        /// [`JUDGE_AFTER`]).
        gone_ms: Option<u64>,
    }

    /// One phase of one kind: `cycles()` opens and closes; its rows, the footprint after its last close and the
    /// kit's wakes over it.
    async fn phase(
        cx: &mut AsyncApp,
        kind: Kind,
        wake: bool,
        hud: &mut show::Hud,
        words: Option<&Words>,
    ) -> (Vec<Row>, Option<f64>, Stats) {
        cx.update(|cx| close::set_enabled(cx, wake));
        let before = cx.update(|cx| close::stats(cx));
        let mut rows = Vec::new();
        for cycle in 1..=cycles() {
            let mut watch = None;
            hud.step(
                cycle,
                cycles(),
                &format!(
                    "{}: is the {} window freed 0.5 s after it closes?",
                    if wake { "Wake on" } else { "Control, wake off" },
                    kind.name()
                ),
                0.8,
            );
            let card = words.map(|w| (kind, cycle, wake, w.reg.clone()));
            let opened = cx.update(|cx| {
                cx.open_window(kind.options(cycle), |window, cx| {
                    vulpine_gpui_mac_shell::appkit::window_number(window, kind == Kind::Float);
                    watch = Released::of(window);
                    cx.new(|_| Blank { card })
                })
            });
            let Ok(handle) = opened else {
                rows.push(Row {
                    alive: Remains::default(),
                    had_layer: false,
                    took_focus: false,
                    gone_ms: None,
                });
                continue;
            };
            let handle: AnyWindowHandle = handle.into();
            // The conversation window's policy, applied outside GPUI's update as the conversation window does, and
            // dropped before the close (the window's owner lets go of it with the window).
            let overlay = if kind == Kind::Panel {
                cx.update_window(handle, |_, w, _| {
                    vulpine_gpui_mac_shell::appkit::ns_window(w)
                })
                .ok()
                .flatten()
                .and_then(|ns| OverlayWindow::attach_with(ns, WindowPolicy::PANEL).ok())
                .inspect(|o| o.set_interactive(true))
            } else {
                None
            };
            sleep(cx, Duration::from_millis(300)).await;
            if let Some(w) = words {
                w.judge(&format!("{} cycle {cycle}", kind.name()));
            }
            drop(overlay);
            let _ = cx.update_window(handle, |_, window, _| window.remove_window());
            let closed = Instant::now();
            let mut gone_ms = None;
            while closed.elapsed() < JUDGE_AFTER {
                sleep(cx, Duration::from_millis(10)).await;
                if gone_ms.is_none() && watch.as_ref().is_some_and(|w| !w.alive().any()) {
                    gone_ms = Some(closed.elapsed().as_millis() as u64);
                }
            }
            let took_focus = cx.update(|_| focus::is_frontmost());
            let (alive, had_layer) = watch
                .as_ref()
                .map(|w| (w.alive(), w.has_layer()))
                .unwrap_or((Remains::default(), false));
            println!(
                "{} {:6} cycle {cycle}: alive 0.5 s after close {alive:?}, gone at {}, layer watched {had_layer}",
                if wake { "wake   " } else { "control" },
                kind.name(),
                gone_ms.map_or("-".to_string(), |ms| format!("{ms} ms")),
            );
            let lingering =
                rows.iter().filter(|r| r.alive.any()).count() + usize::from(alive.any());
            hud.measures(&[
                (
                    "gone after",
                    format!(
                        "cycle {cycle}: {}",
                        gone_ms.map_or_else(
                            || "still alive".to_string(),
                            |ms| show::checks::ms(ms as f64)
                        )
                    ),
                ),
                (
                    "lingering",
                    format!(
                        "{lingering} of {cycle} so far, wake {}",
                        if wake { "on" } else { "off" }
                    ),
                ),
            ]);
            rows.push(Row {
                alive,
                had_layer,
                took_focus,
                gone_ms,
            });
        }
        let after = cx.update(|cx| close::stats(cx));
        let stats = Stats {
            closes: after.closes - before.closes,
            wakes: after.wakes - before.wakes,
            given_up: after.given_up - before.given_up,
        };
        (rows, footprint_mib(), stats)
    }

    fn phase_json(rows: &[Row], footprint: Option<f64>, stats: Stats) -> serde_json::Value {
        json!({
            "alive_after_close": rows.iter().filter(|r| r.alive.any()).count(),
            "gone_ms": rows.iter().map(|r| r.gone_ms).collect::<Vec<_>>(),
            "footprint_mib_after_last_close": footprint.map(|f| (f * 10.0).round() / 10.0),
            "stats": stats,
        })
    }

    /// What each kind is, for the HUD.
    fn kind_words(kind: Kind) -> &'static str {
        match kind {
            Kind::Float => "The kit's no-focus float: floating, the mouse passes through, not animated by AppKit.",
            Kind::Normal => "A titled window at the normal level that takes the mouse, as the Admin's pop-outs are.",
            Kind::Panel => "GPUI's pop-up panel under the conversation window's policy, which AppKit animates on close.",
        }
    }

    pub fn run() {
        let (mode, mut hud) = show::begin("close_release");
        let shows = mode.shows();
        let words = shows.then(|| Words {
            reg: hud::Registry::default(),
            props: Default::default(),
        });
        focus::application(true).run(move |cx: &mut App| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            cx.spawn(async move |cx| {
                let cycles = cycles();
                let all = kinds();
                let mut failed = Vec::new();
                let mut summary = Vec::new();
                let mut report = serde_json::Map::new();
                for (k, kind) in all.iter().copied().enumerate() {
                    hud.case(k + 1, all.len(), kind.name(), kind_words(kind));
                    let (control, control_mib, control_stats) =
                        phase(cx, kind, false, &mut hud, words.as_ref()).await;
                    // Let the control's windows go before the measured phase begins.
                    cx.update(|_| close::wake());
                    sleep(cx, Duration::from_millis(300)).await;
                    cx.update(|_| close::wake());
                    sleep(cx, Duration::from_millis(300)).await;
                    let lingered = control.iter().filter(|r| r.alive.any()).count();
                    let (rows, wake_mib, stats) =
                        phase(cx, kind, true, &mut hud, words.as_ref()).await;
                    let alive: Vec<usize> = rows
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.alive.any())
                        .map(|(i, _)| i + 1)
                        .collect();
                    let layers = rows.iter().filter(|r| r.had_layer).count();
                    let name = kind.name();
                    if !alive.is_empty() {
                        failed.push(format!(
                            "{name}: with the wake, cycle(s) {alive:?} still alive 0.5 s after the close"
                        ));
                    }
                    if layers != cycles {
                        failed.push(format!("{name}: {layers} of {cycles} windows had a layer to watch"));
                    }
                    if rows.iter().chain(&control).any(|r| r.took_focus) {
                        failed.push(format!("{name}: this process became the frontmost app"));
                    }
                    if stats.given_up > 0 {
                        failed.push(format!("{name}: the kit gave up on {} close(s)", stats.given_up));
                    }
                    let slowest = rows.iter().filter_map(|r| r.gone_ms).max();
                    summary.push(format!(
                        "close_release {name}: control lingered in {lingered} of {cycles} cycles; with the wake {} of \
                         {cycles} alive after close (gone by {} ms at the latest, {} wakes for {} closes); \
                         footprint after the last close {} MiB without the wake, {} MiB with it; {layers} layers \
                         watched",
                        alive.len(),
                        slowest.map_or("-".to_string(), |ms| ms.to_string()),
                        stats.wakes,
                        stats.closes,
                        control_mib.map_or("-".to_string(), |m| format!("{m:.1}")),
                        wake_mib.map_or("-".to_string(), |m| format!("{m:.1}")),
                    ));
                    if lingered == 0 {
                        summary.push(format!(
                            "BLOCKED  {name}: the control lingered nowhere: this run cannot tell the wake from luck \
                             (another app frontmost shows it)"
                        ));
                    }
                    report.insert(
                        name.to_string(),
                        json!({
                            "cycles": cycles,
                            "control": phase_json(&control, control_mib, control_stats),
                            "wake": phase_json(&rows, wake_mib, stats),
                        }),
                    );
                }
                // the show: the HUD's words and the windows' own cards, held to the text properties
                let own = if failed.is_empty() { "PASS" } else { "FAIL" };
                let painted = words.as_ref().map(|w| w.props.borrow().clone());
                let end = show::end_row(
                    mode,
                    hud,
                    own,
                    failed,
                    Vec::new(),
                    None,
                    painted.as_ref(),
                    Duration::from_millis(STAMP_HOLD_MS),
                );
                let (result, text_verdict) = (end.result, end.text_verdict);
                let failed: Vec<String> = end.fails.into_iter().chain(end.blocked).collect();
                for line in &summary {
                    println!("{line}");
                }
                for f in &failed {
                    println!("FAIL  {f}");
                }
                if let Ok(path) = std::env::var("VULPINE_CLOSE_RELEASE_OUT") {
                    let doc = json!({
                        "schema": "vulpine.native-kit.close-release.v1",
                        "result": result,
                        "show": {"mode": mode.word(), "text_verdict": text_verdict},
                        "fails": failed,
                        "kinds": report,
                    });
                    if let Err(err) = std::fs::write(&path, format!("{doc:#}\n")) {
                        println!("close_release: {path}: {err}");
                    }
                }
                println!("close_release: {result} ({} mode)", mode.word());
                std::process::exit(show::exit_code(mode, result));
            })
            .detach();
        });
    }
}
