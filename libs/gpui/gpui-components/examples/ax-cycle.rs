//! ax-cycle: the kit gallery's window opened and closed `--cycles` times (10) on the real AppKit platform, each time
//! with AccessKit switched on by a reader, to prove two defects other GPUI apps showed do not happen on the kit's GPUI
//! (rescoped without VoiceOver):
//!
//! - **the close abort** (tusk `vendor/accesskit_macos/src/subclass.rs:259-267`): accesskit_macos's subclassing adapter
//!   puts the content view's class back when it is dropped, and AppKit's key-value observers registered against the
//!   subclass throw "not registered" on the close, which AppKit turns into an abort.
//! - **the leak per window** (oxideterm `gpui_macos/src/window.rs:1425-1433`): the adapter retains the content
//!   view, which keeps the window state alive, a cycle unless the adapter is dropped with the window. After every
//!   close the run counts the NSWindows and content views still alive through weak references.
//!
//! AccessKit switches on when an assistive client first queries the window: the driver reads the window's tree with an
//! accessibility-tree reader (read-only) until the window reports it active. Nothing here is audible or takes the
//! keyboard: the app is an Accessory app whose windows float without activating it; `--key` also makes each window key
//! (the responder-chain path of tusk's abort) without activating the app, and records that it stayed inactive.
//!
//! It also adds the linger: the kit wakes AppKit after every close (`vulpine_gpui_mac_shell::close`, installed by
//! `vulpine_gpui_mac_shell::close::install`), so the window just closed, its content view and its CAMetalLayer must be
//! gone half a second later, before the next window opens. The report says `close_wake` and counts the layers too
//! (`cycles_whose_layer_is_alive`); `--no-wake` turns the wake off, the control that shows the linger.
//!
//! Flags: `--cycles N`, `--status PATH` (one JSON line per phase, the driver's cue), `--report PATH` (the run's JSON),
//! `--wait-active S` (8: how long a window waits for a reader), `--hold S` (0.3: open and read before the close),
//! `--key`, `--canary-leak` (holds the first window on purpose: the count must report it, or the gate is blind),
//! `--no-wake` (the control: no wake after a close).

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use vulpine_gpui_components::gallery::Gallery;
use vulpine_gpui_components::gpui::{
    point, px, size, App, AppContext, AsyncApp, Bounds, TitlebarOptions, WindowBounds,
    WindowOptions,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_mac_shell::appkit::{self, Liveness};
use vulpine_gpui_mac_shell::close::{self, Released};

#[derive(Clone, Debug)]
struct Flags {
    cycles: usize,
    status: Option<String>,
    report: Option<String>,
    wait_active: f64,
    hold: f64,
    key: bool,
    canary_leak: bool,
    no_wake: bool,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags {
        cycles: 10,
        status: None,
        report: None,
        wait_active: 8.0,
        hold: 0.3,
        key: false,
        canary_leak: false,
        no_wake: false,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--cycles" => {
                flags.cycles = value("--cycles")?.parse().map_err(|_| "--cycles N")?;
                if flags.cycles == 0 {
                    return Err("--cycles counts from 1".into());
                }
            }
            "--status" => flags.status = Some(value("--status")?),
            "--report" => flags.report = Some(value("--report")?),
            "--wait-active" => {
                flags.wait_active = value("--wait-active")?
                    .parse()
                    .map_err(|_| "--wait-active S")?
            }
            "--hold" => flags.hold = value("--hold")?.parse().map_err(|_| "--hold S")?,
            "--key" => flags.key = true,
            "--canary-leak" => flags.canary_leak = true,
            "--no-wake" => flags.no_wake = true,
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(flags)
}

fn status(path: Option<&str>, row: Value) {
    let Some(path) = path else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{row}");
    }
}

async fn sleep(cx: &AsyncApp, seconds: f64) {
    cx.background_executor()
        .timer(Duration::from_secs_f64(seconds))
        .await;
}

async fn run(flags: Flags, cx: &mut AsyncApp) -> Value {
    let started = Instant::now();
    let pid = std::process::id();
    let watches: Rc<RefCell<Vec<Liveness>>> = Rc::default();
    let layers: Rc<RefCell<Vec<Released>>> = Rc::default();
    cx.update(|cx| close::set_enabled(cx, !flags.no_wake));
    let mut cycles = Vec::new();
    for cycle in 1..=flags.cycles {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(80.0), px(80.0)),
                size: size(px(900.0), px(600.0)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("vulpine · ax-cycle {cycle}").into()),
                ..Default::default()
            }),
            focus: false,
            show: true,
            ..Default::default()
        };
        let key = flags.key;
        let w = Rc::clone(&watches);
        let r = Rc::clone(&layers);
        let after_key: Rc<RefCell<Option<(bool, bool)>>> = Rc::default();
        let k = Rc::clone(&after_key);
        let canary = flags.canary_leak && cycle == 1;
        let opened = cx.update(|cx| {
            cx.open_window(options, move |window, cx| {
                appkit::window_number(window, true);
                if key {
                    *k.borrow_mut() = appkit::make_key_without_activating(window);
                }
                if let Some(mut l) = Liveness::of(window) {
                    if canary {
                        l.hold();
                    }
                    w.borrow_mut().push(l);
                }
                if let Some(released) = Released::of(window) {
                    r.borrow_mut().push(released);
                }
                let gallery = cx.new(|_| Gallery::new(None));
                cx.new(|cx| Root::new(gallery, window, cx))
            })
        });
        let Ok(handle) = opened else {
            cycles.push(json!({"cycle": cycle, "error": "open_window failed"}));
            break;
        };
        let any = handle.into();
        status(
            flags.status.as_deref(),
            json!({"cycle": cycle, "phase": "open", "pid": pid, "t_s": started.elapsed().as_secs_f64()}),
        );
        // Wait for a reader to switch AccessKit on (the driver's accessibility read).
        let waited = Instant::now();
        let mut active = false;
        while waited.elapsed().as_secs_f64() < flags.wait_active {
            active = cx
                .update_window(any, |_, window, _| window.is_a11y_active())
                .unwrap_or(false);
            if active {
                break;
            }
            sleep(cx, 0.05).await;
        }
        status(
            flags.status.as_deref(),
            json!({"cycle": cycle, "phase": if active {"active"} else {"never-active"}, "pid": pid}),
        );
        sleep(cx, flags.hold).await;
        let app_active = cx.update(|_| appkit::app_is_active());
        let _ = cx.update_window(any, |_, window, _| window.remove_window());
        // AppKit closes asynchronously (GPUI spawns the close and the autorelease): let the run loop turn.
        sleep(cx, 0.5).await;
        let (windows_alive, views_alive) = watches.borrow().iter().fold((0, 0), |(a, b), l| {
            let (w, v) = l.alive();
            (a + w as usize, b + v as usize)
        });
        let alive_cycles = alive_cycles(&watches.borrow());
        let layer_cycles = layer_cycles(&layers.borrow());
        let gpui_windows = cx.update(|cx| cx.windows().len());
        cycles.push(json!({
            "cycle": cycle,
            "a11y_active_before_close": active,
            "seconds_to_active": waited.elapsed().as_secs_f64(),
            "app_active_while_open": app_active,
            "window_key_after_key": after_key.borrow().map(|(key, _)| key),
            "app_active_after_key": after_key.borrow().map(|(_, active)| active),
            "gpui_windows_after_close": gpui_windows,
            "ns_windows_alive_after_close": windows_alive,
            "content_views_alive_after_close": views_alive,
            "cycles_whose_window_is_alive": alive_cycles,
            "cycles_whose_layer_is_alive": layer_cycles,
        }));
        status(
            flags.status.as_deref(),
            json!({"cycle": cycle, "phase": "closed", "pid": pid, "ns_windows_alive": windows_alive}),
        );
    }
    sleep(cx, 1.0).await;
    let (windows_alive, views_alive) = watches.borrow().iter().fold((0, 0), |(a, b), l| {
        let (w, v) = l.alive();
        (a + w as usize, b + v as usize)
    });
    json!({
        "schema": "vulpine.native-gate.ax-cycle.v1",
        "pins": vulpine_gpui_components::PINS,
        "cycles_asked": flags.cycles,
        "key_window": flags.key,
        "canary_leak": flags.canary_leak,
        "close_wake": !flags.no_wake,
        "cycles": cycles,
        "final": {
            "watched": watches.borrow().len(),
            "ns_windows_alive": windows_alive,
            "content_views_alive": views_alive,
            "cycles_whose_window_is_alive": alive_cycles(&watches.borrow()),
            "layers_watched": layers.borrow().len(),
            "cycles_whose_layer_is_alive": layer_cycles(&layers.borrow()),
        },
        "seconds": started.elapsed().as_secs_f64(),
    })
}

/// The cycles (1-based) whose NSWindow or content view still loads.
fn alive_cycles(watches: &[Liveness]) -> Vec<usize> {
    watches
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            let (w, v) = l.alive();
            w || v
        })
        .map(|(i, _)| i + 1)
        .collect()
}

/// The cycles (1-based, in the order their windows opened) whose CAMetalLayer still loads.
fn layer_cycles(layers: &[Released]) -> Vec<usize> {
    layers
        .iter()
        .enumerate()
        .filter(|(_, r)| r.alive().layer)
        .map(|(i, _)| i + 1)
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = match parse_flags(&args) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("ax-cycle: {e}");
            std::process::exit(2);
        }
    };
    vulpine_gpui_components::gpui_platform::application().run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        appkit::accessory();
        cx.spawn(async move |cx| {
            let report = run(flags.clone(), cx).await;
            let text = serde_json::to_string_pretty(&report).unwrap_or_default();
            match flags.report.as_deref() {
                Some(path) => {
                    if let Err(err) = std::fs::write(path, text) {
                        eprintln!("ax-cycle: --report {path}: {err}");
                    }
                }
                None => println!("{text}"),
            }
            status(flags.status.as_deref(), json!({"phase": "done"}));
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn flags_parse_and_refuse() {
        let f = parse_flags(&args("--cycles 3 --key --hold 0.1")).unwrap();
        assert_eq!(f.cycles, 3);
        assert!(f.key);
        assert!(!f.no_wake);
        assert!(parse_flags(&args("--no-wake")).unwrap().no_wake);
        assert_eq!(f.hold, 0.1);
        assert_eq!(parse_flags(&[]).unwrap().cycles, 10);
        assert!(parse_flags(&args("--cycles 0")).is_err());
        assert!(parse_flags(&args("--loud")).is_err());
    }
}
