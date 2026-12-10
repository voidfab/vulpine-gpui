//! orb3d: the Glyph's orb drawn natively, wgpu on `vulpine_gpui_components::view3d` inside a GPUI window, with a GPUI
//! card drawn above it. It is the native column beside the WebKit-child orb (the same three.js page in a WKWebView
//! child of a GPUI window).
//!
//! The window: the picture (the orb's surface3d view, 1280x720 pt by default; the orb panel is 320x240), a GPUI card
//! over its top left with a probe swatch (drawn `deferred`, so it lands on the overlay surface above the 3D picture),
//! and a footer whose **Phase** buttons set the orb's phase (thinking, listening, speaking, armed, idle). The phase's
//! motion runs at the display's rate while the face moves; once it comes to rest (idle) the producer draws nothing and
//! GPUI draws nothing.
//!
//! Flags: `--phase thinking|listening|speaking|armed|idle` (default thinking), `--picture WxH` (points), `--no-focus`
//! (an Accessory app whose window floats without taking focus), `--exit-after S`, `--frames-dir DIR` (a row a second:
//! frames the orb drew and GPUI renders, to `orb3d-<pid>.jsonl`, and `window-<pid>.json`; the copywatch reads the same
//! flag), `--window-file PATH` (the pid and window number for `screencapture -l`).

mod scene;

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::elements::{button, card, status, toolbar};
use vulpine_gpui_components::gpui::{
    deferred, div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement,
    Render, Role, Styled, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::gpui_component::{Root, Selectable};
use vulpine_gpui_components::theme::{self, rgb, Tone};
use vulpine_gpui_components::view3d::View3d;
use vulpine_gpui_surface::FrameWaker;

use scene::{Inputs, OrbScene, Phase};

const TITLE: &str = "vulpine · the orb on surface3d";
const FOOTER: f32 = 80.0;
/// The footer's toolbar needs this much width, whatever the picture's.
const MIN_WIDTH: f32 = 960.0;
/// The card over the picture's top left (x, y, w, h) and its probe swatch inside it, points: small enough to sit on the
/// 320x240 orb panel.
const CARD: (f32, f32, f32, f32) = (24.0, 24.0, 260.0, 110.0);
const PROBE_AT: (f32, f32, f32, f32) = (200.0, 54.0, 40.0, 40.0);
const PROBE_RGB: u32 = 0x6FD3FF;

static GPUI_RENDERS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq)]
struct Flags {
    phase: Phase,
    picture: (f32, f32),
    no_focus: bool,
    exit_after: Option<f64>,
    frames_dir: Option<String>,
    window_file: Option<String>,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut f = Flags {
        phase: Phase::Thinking,
        picture: (1280.0, 720.0),
        no_focus: false,
        exit_after: None,
        frames_dir: None,
        window_file: None,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--phase" => {
                let v = value("--phase")?;
                f.phase = Phase::parse(&v).ok_or(format!("unknown phase {v}"))?;
            }
            "--picture" => {
                let v = value("--picture")?;
                let (w, h) = v.split_once('x').ok_or("--picture WxH")?;
                f.picture = (
                    w.parse().map_err(|_| "--picture WxH")?,
                    h.parse().map_err(|_| "--picture WxH")?,
                );
                if f.picture.0 < CARD.0 + CARD.2 || f.picture.1 < CARD.1 + CARD.3 {
                    return Err(format!("--picture {v}: smaller than the card over it"));
                }
            }
            "--no-focus" => f.no_focus = true,
            "--exit-after" => {
                f.exit_after = Some(
                    value("--exit-after")?
                        .parse()
                        .map_err(|_| "--exit-after S")?,
                )
            }
            "--frames-dir" => f.frames_dir = Some(value("--frames-dir")?),
            "--window-file" => f.window_file = Some(value("--window-file")?),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(f)
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct OrbWindow {
    orb: View3d,
    waker: FrameWaker,
    inputs: Arc<Mutex<Inputs>>,
    picture: (f32, f32),
}

impl OrbWindow {
    fn phase(&self) -> Phase {
        self.inputs
            .lock()
            .map(|i| i.phase)
            .unwrap_or(Phase::Thinking)
    }
}

fn overlay_card() -> impl IntoElement {
    card("overlay", "GPUI card above the orb")
        .relative()
        .w(px(CARD.2))
        .h(px(CARD.3))
        .child(
            div()
                .w(px(PROBE_AT.0 - 24.0))
                .text_size(px(theme::SIZE_SMALL))
                .text_color(theme::ink(Tone::Soft))
                .child("surface3d: wgpu on a CAMetalLayer, GPUI above"),
        )
        .child(
            labeled("probe-swatch", Role::Image, "Probe swatch")
                .absolute()
                .left(px(PROBE_AT.0))
                .top(px(PROBE_AT.1))
                .w(px(PROBE_AT.2))
                .h(px(PROBE_AT.3))
                .bg(rgb(PROBE_RGB)),
        )
}

impl Render for OrbWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        GPUI_RENDERS.fetch_add(1, Relaxed);
        let current = self.phase();
        let mut phases = toolbar("phases", "Phase");
        for phase in Phase::ALL {
            phases = phases.child(
                button(phase.word(), phase.label(), phase.label())
                    .outline()
                    .selected(phase == current)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Ok(mut i) = this.inputs.lock() {
                            i.phase = phase;
                        }
                        this.waker.wake();
                        cx.notify();
                    })),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::SLATE_950))
            .child(
                div()
                    .relative()
                    .w(px(self.picture.0))
                    .h(px(self.picture.1))
                    .child(self.orb.element("orb", "The orb").size_full())
                    .child(
                        div()
                            .absolute()
                            .left(px(CARD.0))
                            .top(px(CARD.1))
                            .child(deferred(overlay_card())),
                    ),
            )
            .child(
                div()
                    .h(px(FOOTER))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(theme::PAD))
                    .child(phases)
                    .child(status("phase", "Phase", current.label(), Tone::Plain))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_SMALL))
                            .text_color(theme::ink(Tone::Muted))
                            .child("surface3d · gpui-fast 0.1.9 · wgpu 30.0.1"),
                    ),
            )
    }
}

fn content(picture: (f32, f32)) -> (f32, f32) {
    (picture.0.max(MIN_WIDTH), picture.1 + FOOTER)
}

fn write_window_file(path: &str, number: Option<isize>, picture: (f32, f32)) {
    let (w, h) = content(picture);
    let info = serde_json::json!({
        "pid": std::process::id(),
        "window_number": number,
        "content": [w, h],
        "picture": [0.0, 0.0, picture.0, picture.1],
        "probe": {"x": CARD.0 + PROBE_AT.0, "y": CARD.1 + PROBE_AT.1, "w": PROBE_AT.2, "h": PROBE_AT.3,
                  "rgb": format!("#{PROBE_RGB:06X}")},
    });
    if let Err(e) = std::fs::write(path, info.to_string()) {
        eprintln!("orb3d: {path}: {e}");
    }
}

/// A row a second: the frames the orb drew and GPUI's renders, both totals.
fn start_stats(dir: String, frames: Arc<AtomicU64>) {
    let path = format!("{dir}/orb3d-{}.jsonl", std::process::id());
    let _ = std::thread::Builder::new()
        .name("orb3d-stats".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(1));
            let row = serde_json::json!({
                "at_ms": epoch_ms(),
                "frames": frames.load(Relaxed),
                "gpui_renders": GPUI_RENDERS.load(Relaxed),
            });
            let line = format!("{row}\n");
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        });
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = match parse_flags(&args) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("orb3d: {e}");
            std::process::exit(2);
        }
    };
    let app = if flags.no_focus {
        vulpine_gpui_mac_shell::appkit::accessory_application()
    } else {
        vulpine_gpui_components::gpui_platform::application()
    };
    app.run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        if flags.no_focus {
            vulpine_gpui_mac_shell::appkit::accessory();
        }
        let (w, h) = content(flags.picture);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(60.0), px(60.0)),
                size: size(px(w), px(h)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some(TITLE.into()),
                ..Default::default()
            }),
            focus: !flags.no_focus,
            show: true,
            is_resizable: false,
            ..Default::default()
        };
        let window_flags = flags.clone();
        let opened = cx.open_window(options, move |window, cx| {
            let number =
                vulpine_gpui_mac_shell::appkit::window_number(window, window_flags.no_focus);
            let picture = window_flags.picture;
            if let Some(path) = window_flags.window_file.as_deref() {
                write_window_file(path, number, picture);
            }
            if let Some(dir) = window_flags.frames_dir.as_deref() {
                let path = format!("{dir}/window-{}.json", std::process::id());
                write_window_file(&path, number, picture);
            }
            let inputs = Arc::new(Mutex::new(Inputs {
                phase: window_flags.phase,
                audio_enabled: true,
            }));
            let scene_inputs = inputs.clone();
            let frames_dir = window_flags.frames_dir.clone();
            let orb = View3d::open(window, move |gpu, format| {
                let mut scene = OrbScene::new(gpu, format, scene_inputs);
                if let Some(dir) = frames_dir {
                    start_stats(dir, scene.frames.clone());
                }
                move |f: &mut vulpine_gpui_surface::Frame<'_>| scene.draw(f)
            });
            let orb = match orb {
                Ok(orb) => orb,
                Err(e) => {
                    eprintln!("orb3d: {e}");
                    std::process::exit(4);
                }
            };
            let waker = orb.waker();
            let view = cx.new(|_| OrbWindow {
                orb,
                waker,
                inputs,
                picture,
            });
            cx.new(|cx| Root::new(view, window, cx))
        });
        if let Err(e) = opened {
            eprintln!("orb3d: open_window: {e}");
            cx.quit();
            return;
        }
        if let Some(seconds) = flags.exit_after {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(seconds))
                    .await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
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
            "--phase idle --picture 320x240 --no-focus --exit-after 4",
        ))
        .unwrap();
        assert_eq!(f.phase, Phase::Idle);
        assert_eq!(f.picture, (320.0, 240.0));
        assert!(f.no_focus);
        assert_eq!(f.exit_after, Some(4.0));
        let d = parse_flags(&[]).unwrap();
        assert_eq!((d.phase, d.picture), (Phase::Thinking, (1280.0, 720.0)));
        assert!(parse_flags(&args("--phase dancing")).is_err());
        assert!(parse_flags(&args("--picture 200x100")).is_err());
        assert!(parse_flags(&args("--loud")).is_err());
        assert_eq!(content((320.0, 240.0)), (960.0, 320.0));
    }
}
