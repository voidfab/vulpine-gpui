//! overlay-demo: a small floating GPUI panel under the Glyph's overlay policy, with a tray and a hold-to-talk key.
//!
//! The panel (an orb, "Hold F18 to talk" and a labeled **Hold to talk** status) floats on every Space at level 1000
//! without taking focus; only the pill takes clicks, the transparent margin passes them through; no screen capture
//! shows it (`sharingType` none). The tray's menu: **Open conversation window** (a placeholder window; the conversation
//! window draws the real one), **Hide overlay** / **Show overlay** (the menu is rebuilt from a new snapshot), **Quit**.
//! Holding the key turns the orb on and shows the panel; releasing it turns the orb off.
//!
//! Flags: `--hold-key f18|globe` (default f18), `--listening` (start with the orb on, for a screenshot),
//! `--capturable` (sharingType read-only, so `screencapture -l` can take the demo's picture), `--no-tray`,
//! `--exit-after S`, `--window-file PATH` (the pid and the window number), `--show-cycles N` (the show-latency probe,
//! below). The app is always an Accessory app: no Dock icon, never activated by launch.
//!
//! The probe ([panoply](https://github.com/anzal1/panoply)'s shell-test toggle loop, its bench.py and gpui/README.md):
//! stdout carries one JSON line per event. `first_frame` (the wall clock in Unix ms when the first drawn frame's
//! `on_next_frame` ran, for a cold start measured from outside) and `screen` (the panel's display and its refresh rate)
//! always; with `--show-cycles N`, N cycles of a hold: the panel hidden for 250 ms, then the key's press as `on_edge`
//! runs it (the orb turned on, then the panel ordered front), the key released 250 ms later and the panel hidden at 350
//! ms. Each press prints `show` with `ms`: from the press to the `on_next_frame` callback registered by the render that
//! drew it (GPUI has no post-present hook; the callback runs at the next frame request, one vsync after the frame).
//! Then `done`, and the app quits.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use objc2_app_kit::NSWindowSharingType;
use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::elements::status;
use vulpine_gpui_components::gpui::{
    div, point, px, size, App, AppContext, AsyncApp, Bounds, Context, Entity, IntoElement,
    ParentElement, Render, Role, Styled, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::theme::{self, ink, rgb, Tone};
use vulpine_gpui_mac_shell::hotkey::{self, HoldEdge, HoldHotkey, HoldKey};
use vulpine_gpui_mac_shell::tray::{Tray, TrayItem, TrayMenu};
use vulpine_gpui_mac_shell::window_policy::{self, HitRect, OverlayWindow};

/// The window: the pill plus an 8-point transparent margin that passes clicks through.
const WINDOW: (f32, f32) = (400.0, 96.0);
const MARGIN: f32 = 8.0;

#[derive(Clone, Debug)]
struct Flags {
    hold_key: HoldKey,
    listening: bool,
    capturable: bool,
    tray: bool,
    exit_after: Option<f64>,
    window_file: Option<String>,
    show_cycles: Option<u32>,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags {
        hold_key: HoldKey::Key(hotkey::F18),
        listening: false,
        capturable: false,
        tray: true,
        exit_after: None,
        window_file: None,
        show_cycles: None,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--hold-key" => {
                flags.hold_key = match value("--hold-key")?.as_str() {
                    "f18" => HoldKey::Key(hotkey::F18),
                    "globe" => HoldKey::Globe,
                    _ => return Err("--hold-key f18|globe".into()),
                }
            }
            "--listening" => flags.listening = true,
            "--capturable" => flags.capturable = true,
            "--no-tray" => flags.tray = false,
            "--exit-after" => {
                flags.exit_after = Some(
                    value("--exit-after")?
                        .parse()
                        .map_err(|_| "--exit-after S")?,
                )
            }
            "--window-file" => flags.window_file = Some(value("--window-file")?),
            "--show-cycles" => {
                flags.show_cycles = Some(
                    value("--show-cycles")?
                        .parse()
                        .map_err(|_| "--show-cycles N")?,
                )
            }
            // Accepted for the kit's other examples' shape: the overlay never takes focus anyway.
            "--no-focus" => {}
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(flags)
}

fn key_name(key: HoldKey) -> &'static str {
    match key {
        HoldKey::Globe => "Globe",
        HoldKey::Key(_) => "F18",
    }
}

/// The tray's menu: the toggle's title follows the panel.
fn menu_items(visible: bool) -> Vec<TrayItem> {
    vec![
        TrayItem::new("open-conversation", "Open conversation window"),
        TrayItem::new(
            "toggle-overlay",
            if visible {
                "Hide overlay"
            } else {
                "Show overlay"
            },
        ),
        TrayItem::new("quit", "Quit"),
    ]
}

struct Orb {
    listening: bool,
    key: &'static str,
    probe: Probe,
}

/// One probe line on stdout (the probe's only channel; the demo's own messages go to stderr).
fn emit(line: serde_json::Value) {
    println!("{line}");
}

fn unix_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// The probe's state, read by the orb's render: the first frame not reported yet, and a press not drawn yet.
#[derive(Default)]
struct ProbeState {
    first_frame_reported: bool,
    /// The cycle and the instant of a press whose frame is not drawn yet.
    pending_show: Option<(u32, Instant)>,
}

type Probe = Rc<RefCell<ProbeState>>;

/// Called from the orb's render: registers the `on_next_frame` callbacks that report what this frame drew.
fn probe_render(probe: &Probe, window: &mut Window) {
    let mut state = probe.borrow_mut();
    if !state.first_frame_reported {
        state.first_frame_reported = true;
        window.on_next_frame(|_, _| {
            emit(serde_json::json!({"event": "first_frame", "unix_ms": unix_ms()}))
        });
    }
    if let Some((cycle, at)) = state.pending_show.take() {
        window.on_next_frame(move |_, _| {
            let ms = at.elapsed().as_secs_f64() * 1000.0;
            emit(serde_json::json!({"event": "show", "cycle": cycle, "ms": (ms * 100.0).round() / 100.0}));
        });
    }
}

impl Render for Orb {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        probe_render(&self.probe, window);
        let (reading, tone) = if self.listening {
            ("listening", Tone::Ok)
        } else {
            ("idle", Tone::Muted)
        };
        let (fill, edge) = if self.listening {
            (theme::INDIGO_500, theme::INDIGO_300)
        } else {
            (theme::SLATE_800, theme::SLATE_700)
        };
        div().size_full().p(px(MARGIN)).child(
            labeled("overlay", Role::Group, "Vulpine overlay")
                .size_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .px(px(14.0))
                .rounded(px(40.0))
                .bg(rgb(theme::SLATE_900))
                .border_1()
                .border_color(rgb(if self.listening {
                    theme::INDIGO_BORDER
                } else {
                    theme::SLATE_700
                }))
                .font_family(theme::SANS)
                .child(
                    labeled("orb", Role::Image, "Voice orb")
                        .size(px(52.0))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(fill))
                        .border_2()
                        .border_color(rgb(edge)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(theme::SIZE_HEADING))
                                .text_color(ink(Tone::Strong))
                                .child("Vulpine"),
                        )
                        .child(
                            div()
                                .text_size(px(theme::SIZE_SMALL))
                                .text_color(ink(Tone::Muted))
                                .child(format!("Hold {} to talk", self.key)),
                        ),
                )
                .child(div().flex_1())
                .child(status("hold", "Hold to talk", reading, tone)),
        )
    }
}

struct Placeholder;

impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(theme::PAD))
            .bg(rgb(theme::SLATE_950))
            .text_color(ink(Tone::Soft))
            .font_family(theme::SANS)
            .child(
                labeled(
                    "placeholder",
                    Role::Paragraph,
                    "The conversation window opens here",
                )
                .child("The conversation window opens here."),
            )
    }
}

/// What the AppKit callbacks reach: the overlay and the tray, set once the window is up.
#[derive(Default)]
struct Natives {
    overlay: Option<OverlayWindow>,
    tray: Option<Tray>,
    hotkey: Option<HoldHotkey>,
    visible: bool,
}

type Shared = Rc<RefCell<Natives>>;

/// The show-latency probe's cycles (`--show-cycles`): hidden 250 ms, the press (`on_edge`, the hotkey's own path),
/// the release at 250 ms, hidden at 350 ms. The press's instant is taken before the orb is touched.
async fn show_cycles(cycles: u32, orb: Entity<Orb>, natives: Shared, cx: AsyncApp) {
    let timer = |ms: u64| cx.background_executor().timer(Duration::from_millis(ms));
    // Settle first: the link parks once the first frames are drawn.
    timer(1500).await;
    for cycle in 0..cycles {
        set_visible(&natives, false);
        timer(250).await;
        let at = Instant::now();
        cx.update(|cx| {
            orb.update(cx, |orb, _| {
                orb.probe.borrow_mut().pending_show = Some((cycle, at))
            })
        });
        on_edge(HoldEdge::Pressed, &orb, &natives, &cx);
        timer(250).await;
        on_edge(HoldEdge::Released, &orb, &natives, &cx);
        timer(100).await;
    }
    set_visible(&natives, false);
    emit(serde_json::json!({"event": "done", "cycles": cycles}));
}

/// A hold edge: the orb follows the key; a press also brings the panel back.
fn on_edge(edge: HoldEdge, orb: &Entity<Orb>, natives: &Shared, cx: &AsyncApp) {
    let pressed = edge == HoldEdge::Pressed;
    cx.update(|cx| {
        orb.update(cx, |orb, cx| {
            orb.listening = pressed;
            cx.notify();
        })
    });
    if pressed {
        set_visible(natives, true);
    }
}

fn set_visible(natives: &Shared, visible: bool) {
    let mut natives = natives.borrow_mut();
    if natives.visible == visible {
        return;
    }
    natives.visible = visible;
    if let Some(overlay) = natives.overlay.as_ref() {
        if visible {
            overlay.show();
        } else {
            overlay.hide();
        }
    }
    if let Some(tray) = natives.tray.as_ref() {
        // Rebuild from a new snapshot: the ids stay, the tags move to the next generation.
        tray.update(tray.menu().next(menu_items(visible)));
    }
}

fn on_pick(id: &str, natives: &Shared, cx: &AsyncApp) {
    match id {
        "open-conversation" => cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(120.0), px(160.0)),
                    size: size(px(520.0), px(360.0)),
                })),
                titlebar: Some(TitlebarOptions {
                    title: Some("Conversation".into()),
                    ..Default::default()
                }),
                // Shown without activating, like the rest of the demo (a pick never takes the Mac's focus).
                focus: false,
                ..Default::default()
            };
            if let Err(err) = cx.open_window(options, |_, cx| cx.new(|_| Placeholder)) {
                eprintln!("overlay-demo: conversation window: {err}");
            }
        }),
        "toggle-overlay" => {
            let visible = natives.borrow().visible;
            set_visible(natives, !visible);
        }
        "quit" => cx.update(|cx| cx.quit()),
        _ => {}
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = match parse_flags(&args) {
        Ok(flags) => flags,
        Err(err) => {
            eprintln!("overlay-demo: {err}");
            std::process::exit(2);
        }
    };
    vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        vulpine_gpui_mac_shell::appkit::accessory();
        let orb = cx.new(|_| Orb {
            listening: flags.listening,
            key: key_name(flags.hold_key),
            probe: Probe::default(),
        });
        let bounds = Bounds {
            origin: point(px(60.0), px(60.0)),
            size: size(px(WINDOW.0), px(WINDOW.1)),
        };
        let root = orb.clone();
        let handle = match cx.open_window(window_policy::overlay_options(bounds), move |_, _| root)
        {
            Ok(handle) => handle,
            Err(err) => {
                eprintln!("overlay-demo: open_window: {err}");
                cx.quit();
                return;
            }
        };
        let natives: Shared = Rc::new(RefCell::new(Natives::default()));
        let foreground = cx.foreground_executor().clone();
        let flags = flags.clone();
        // Every AppKit call runs here, outside GPUI's update (the window's pointer is read inside it).
        cx.spawn(async move |cx| {
            let ns = cx
                .update_window(handle.into(), |_, window, _| {
                    vulpine_gpui_mac_shell::appkit::ns_window(window)
                })
                .ok()
                .flatten();
            let Some(ns) = ns else {
                eprintln!("overlay-demo: no NSWindow");
                cx.update(|cx| cx.quit());
                return;
            };
            let overlay = match OverlayWindow::attach(ns) {
                Ok(overlay) => overlay,
                Err(err) => {
                    eprintln!("overlay-demo: {err}");
                    cx.update(|cx| cx.quit());
                    return;
                }
            };
            overlay.set_hit_regions(vec![HitRect {
                x: MARGIN as f64,
                y: MARGIN as f64,
                width: (WINDOW.0 - 2.0 * MARGIN) as f64,
                height: (WINDOW.1 - 2.0 * MARGIN) as f64,
            }]);
            if flags.capturable {
                // For the demo's screenshot only: the policy keeps every capture out.
                overlay
                    .ns_window()
                    .setSharingType(NSWindowSharingType::ReadOnly);
            }
            if let Some(path) = flags.window_file.as_deref() {
                let info = serde_json::json!({
                    "pid": std::process::id(),
                    "window_number": overlay.ns_window().windowNumber(),
                });
                if let Err(err) = std::fs::write(path, info.to_string()) {
                    eprintln!("overlay-demo: --window-file {path}: {err}");
                }
            }
            {
                let screen = overlay.ns_window().screen();
                emit(serde_json::json!({
                    "event": "screen",
                    "max_fps": screen.as_ref().map(|s| s.maximumFramesPerSecond()),
                }));
                let mut slot = natives.borrow_mut();
                slot.overlay = Some(overlay);
                slot.visible = true;
            }
            if flags.tray {
                let (shared, async_cx, fg) = (natives.clone(), cx.clone(), foreground.clone());
                let tray = Tray::new(
                    "Vulpine overlay",
                    "waveform",
                    TrayMenu::new(menu_items(true)),
                    {
                        move |id: &str| {
                            // A pick runs inside AppKit's menu dispatch: hand it to a task.
                            let (id, shared, async_cx) =
                                (id.to_string(), shared.clone(), async_cx.clone());
                            fg.spawn(async move { on_pick(&id, &shared, &async_cx) })
                                .detach();
                        }
                    },
                );
                match tray {
                    Ok(tray) => natives.borrow_mut().tray = Some(tray),
                    Err(err) => eprintln!("overlay-demo: tray: {err}"),
                }
            }
            let probed = orb.clone();
            let (shared, async_cx, fg, orb) =
                (natives.clone(), cx.clone(), foreground.clone(), orb.clone());
            let hotkey = HoldHotkey::install(flags.hold_key, move |edge| {
                let (shared, async_cx, orb) = (shared.clone(), async_cx.clone(), orb.clone());
                fg.spawn(async move { on_edge(edge, &orb, &shared, &async_cx) })
                    .detach();
            });
            eprintln!(
                "overlay-demo: hold {} to talk; grants {:?}; global monitor {}",
                key_name(flags.hold_key),
                hotkey::grants(),
                hotkey.global_installed()
            );
            natives.borrow_mut().hotkey = Some(hotkey);
            if let Some(cycles) = flags.show_cycles {
                show_cycles(cycles, probed, natives.clone(), cx.clone()).await;
                natives.borrow_mut().hotkey = None;
                natives.borrow_mut().tray = None;
                cx.update(|cx| cx.quit());
                return;
            }
            if let Some(seconds) = flags.exit_after {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(seconds))
                    .await;
                // Remove the monitors and the status item before quitting.
                natives.borrow_mut().hotkey = None;
                natives.borrow_mut().tray = None;
                cx.update(|cx| cx.quit());
            }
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
        let f = parse_flags(&args(
            "--hold-key globe --listening --exit-after 3 --no-tray",
        ))
        .unwrap();
        assert_eq!(f.hold_key, HoldKey::Globe);
        assert!(f.listening && !f.tray && !f.capturable);
        assert_eq!(f.exit_after, Some(3.0));
        assert_eq!(
            parse_flags(&args("--show-cycles 30")).unwrap().show_cycles,
            Some(30)
        );
        assert!(parse_flags(&args("--show-cycles many")).is_err());
        assert_eq!(
            parse_flags(&args("")).unwrap().hold_key,
            HoldKey::Key(hotkey::F18)
        );
        assert!(parse_flags(&args("--hold-key caps")).is_err());
        assert!(parse_flags(&args("--loud")).is_err());
    }

    #[test]
    fn the_toggle_title_follows_the_panel() {
        assert_eq!(menu_items(true)[1].title, "Hide overlay");
        assert_eq!(menu_items(false)[1].title, "Show overlay");
        assert_eq!(menu_items(false)[1].id, menu_items(true)[1].id);
    }
}
