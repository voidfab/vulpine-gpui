//! A surface3d scene built on its producer thread, live.
//!
//! `View3d::open_on_producer` runs its builder on the view's producer thread, so the scene need not be `Send`
//! (three-rs's `Rc<RefCell>` scene graph). The test is its own `main` (`harness = false`: AppKit wants the main
//! thread) and opens one window without focus (an Accessory app, never activated) holding three views on one `Gpu`:
//!
//! * `local`, opened with `open_on_producer`: its scene holds an `Rc<Cell<u64>>` (not `Send`) that counts the frames
//!   it draws; it draws 20 frames, then answers `Wake::Idle`. Its builder records the thread it ran on.
//! * `sent`, opened with `open_with` (the existing path: a `Send` scene built on the main thread), 20 frames, then
//!   rest.
//! * `broken`, opened with `open_on_producer`, whose builder panics: the view must stop itself and present nothing,
//!   while the window and the other two go on.
//!
//! The checks: the builder ran on the producer thread (its name, not the main thread); `local` presented every frame
//! its `Rc` scene drew (20 or more, the counts equal); `sent` presented 20 or more; `broken` stopped with 0 presents;
//! at rest neither view presents a frame for 600 ms; one `FrameWaker::wake` at rest presents exactly one frame.
//!
//! Verdict: exit 0 PASS, 1 FAIL, 3 BLOCKED (no window, no device, or no frame at all: a sleeping or locked display);
//! `VULPINE_SURFACE3D_PRODUCER_OUT=<file>` writes the receipt as JSON. Nothing audible, no network, no focus taken.
//! `cargo test --release --features view3d --test surface3d_producer` (needs a display).

#[cfg(target_os = "macos")]
#[path = "show/mod.rs"]
mod show;

#[cfg(target_os = "macos")]
fn main() {
    std::process::exit(macos::run());
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("surface3d_producer: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicI32, AtomicU64, Ordering::Relaxed};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use serde_json::{json, Value};
    use vulpine_gpui_components::gpui::{
        div, point, px, rgb, size, App, AppContext, Bounds, Context, IntoElement, ParentElement,
        Render, Styled, Window, WindowBounds, WindowOptions,
    };
    use vulpine_gpui_components::view3d::View3d;
    use vulpine_gpui_surface::{wgpu, Frame, Gpu, Options, Scene3d, Wake};

    use super::show;
    use show::fox::{FoxScene, Look};

    /// Frames each scene draws before it rests.
    const FRAMES: u64 = 20;
    /// The stamp stays on the HUD this long before the row exits.
    const STAMP_HOLD_MS: u64 = 1200;
    /// The views' size, points (the framing check draws the fox at twice it, a 2x display's pixels).
    const VIEW: (f32, f32) = (200.0, 150.0);

    fn clear(frame: &mut Frame<'_>, color: wgpu::Color) {
        frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("surface3d_producer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
    }

    /// The subject: a scene that is not `Send` (it holds an `Rc`), built and drawn on the producer thread.
    struct LocalScene {
        drawn: Rc<Cell<u64>>,
        /// The `Rc`'s count, copied where the main thread can read it.
        seen: Arc<AtomicU64>,
        /// The show: the fox, lit, instead of the flat clear.
        fox: Option<FoxScene>,
    }

    impl Scene3d for LocalScene {
        fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
            let n = self.drawn.get() + 1;
            self.drawn.set(n);
            self.seen.store(n, Relaxed);
            let t = n as f64 / FRAMES as f64;
            match self.fox.as_mut() {
                Some(fox) => fox.paint(frame),
                None => clear(
                    frame,
                    wgpu::Color {
                        r: 0.2 + 0.3 * t.min(1.0),
                        g: 0.35,
                        b: 0.55,
                        a: 1.0,
                    },
                ),
            }
            if n < FRAMES {
                Wake::Frame
            } else {
                Wake::Idle
            }
        }
    }

    /// The control: a `Send` scene through the existing `open_with` path.
    struct SentScene {
        drawn: u64,
        /// The show: the fox, unlit (lighting off beside the local view's on).
        fox: Option<FoxScene>,
    }

    impl Scene3d for SentScene {
        fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
            self.drawn += 1;
            match self.fox.as_mut() {
                Some(fox) => fox.paint(frame),
                None => clear(
                    frame,
                    wgpu::Color {
                        r: 0.15,
                        g: 0.45,
                        b: 0.3,
                        a: 1.0,
                    },
                ),
            }
            if self.drawn < FRAMES {
                Wake::Frame
            } else {
                Wake::Idle
            }
        }
    }

    struct Views {
        local: View3d,
        sent: View3d,
        broken: View3d,
    }

    impl Render for Views {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .flex_row()
                .gap(px(16.0))
                .p(px(16.0))
                .bg(rgb(0x0b1220))
                .child(
                    self.local
                        .element("local", "Scene built on the producer")
                        .w(px(VIEW.0))
                        .h(px(VIEW.1)),
                )
                .child(
                    self.sent
                        .element("sent", "Scene built on the main thread")
                        .w(px(VIEW.0))
                        .h(px(VIEW.1)),
                )
                .child(
                    self.broken
                        .element("broken", "Scene whose builder panics")
                        .w(px(VIEW.0))
                        .h(px(VIEW.1)),
                )
        }
    }

    /// The verdict over the receipt: (result, fails, blocked).
    pub fn judge(r: &Value) -> (&'static str, Vec<String>, Vec<String>) {
        let mut fails = Vec::new();
        let mut blocked = Vec::new();
        let n = |k: &str| r[k].as_u64().unwrap_or(0);
        if n("local_presents") == 0 && n("sent_presents") == 0 {
            blocked.push("no view presented a frame (a sleeping or locked display?)".into());
            return ("BLOCKED", fails, blocked);
        }
        let thread = r["build_thread"].as_str().unwrap_or("");
        if thread != "surface3d-local" {
            fails.push(format!(
                "the builder ran on {thread:?}, not the view's producer thread"
            ));
        }
        if n("local_presents") < FRAMES {
            fails.push(format!(
                "local presented {} frames (< {FRAMES})",
                n("local_presents")
            ));
        }
        if n("local_drawn") != n("local_presents") {
            fails.push(format!(
                "local's Rc scene drew {} frames, the view presented {}",
                n("local_drawn"),
                n("local_presents")
            ));
        }
        if n("sent_presents") < FRAMES {
            fails.push(format!(
                "sent (the open path) presented {} frames (< {FRAMES})",
                n("sent_presents")
            ));
        }
        if r["broken_stopped"].as_bool() != Some(true) || n("broken_presents") != 0 {
            fails.push(format!(
                "broken: stopped {} with {} presents (want stopped, 0)",
                r["broken_stopped"],
                n("broken_presents")
            ));
        }
        if n("local_at_rest") != 0 || n("sent_at_rest") != 0 {
            fails.push(format!(
                "frames at rest over 600 ms: local {}, sent {}",
                n("local_at_rest"),
                n("sent_at_rest")
            ));
        }
        if n("local_after_wake") != 1 {
            fails.push(format!(
                "one wake at rest presented {} frames (want 1)",
                n("local_after_wake")
            ));
        }
        let result = if !fails.is_empty() {
            "FAIL"
        } else if !blocked.is_empty() {
            "BLOCKED"
        } else {
            "PASS"
        };
        (result, fails, blocked)
    }

    fn selftest() {
        let pass = json!({
            "build_thread": "surface3d-local", "local_presents": 21, "local_drawn": 21, "sent_presents": 20,
            "broken_stopped": true, "broken_presents": 0, "local_at_rest": 0, "sent_at_rest": 0,
            "local_after_wake": 1,
        });
        assert_eq!(judge(&pass).0, "PASS");
        let mut main_thread = pass.clone();
        main_thread["build_thread"] = json!("main");
        assert_eq!(judge(&main_thread).0, "FAIL");
        let mut spinning = pass.clone();
        spinning["local_at_rest"] = json!(36);
        assert_eq!(judge(&spinning).0, "FAIL");
        let dark = json!({"local_presents": 0, "sent_presents": 0});
        assert_eq!(judge(&dark).0, "BLOCKED");
    }

    pub fn run() -> i32 {
        let (mode, mut hud) = show::begin("surface3d_producer");
        let shows = mode.shows();
        selftest();
        if shows {
            show::checks::selftest();
        }
        // the show: the fox framed off screen at the views' size, lighting off and on, through its sway
        let model = shows.then(|| {
            hud.case(
                1,
                2,
                "framing",
                "Off screen first: the fox at the views' size, lighting off and on, through its sway, centred and filling the view.",
            );
            show::model_framing(&[((VIEW.0 * 2.0) as u32, (VIEW.1 * 2.0) as u32)])
        });
        let model_verdict = match &model {
            Some(Ok((run, canary))) => {
                show::checks::verdict(&show::checks::MODEL_PROPERTIES, run, canary)
            }
            Some(Err(e)) => (
                "INVALID",
                vec![format!("the framing check did not draw: {e}")],
            ),
            None => ("PASS", Vec::new()),
        };
        hud.case(
            2,
            2,
            "three views",
            "Left: the fox drawn by a scene that holds an Rc, built on its own thread. Middle: a sent scene, lighting off. Right: a builder that panics.",
        );
        let code = Arc::new(AtomicI32::new(3));
        let out = code.clone();
        vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx: &mut App| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            vulpine_gpui_mac_shell::appkit::accessory();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(96.0), px(96.0)),
                    size: size(px(696.0), px(182.0)),
                })),
                focus: false,
                show: true,
                ..Default::default()
            };
            let build_thread: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
            let seen = Arc::new(AtomicU64::new(0));
            let (thread_slot, seen_slot) = (build_thread.clone(), seen.clone());
            let opened = cx.open_window(options, move |window, cx| {
                let _ = vulpine_gpui_mac_shell::appkit::window_number(window, true);
                let fail = |e: vulpine_gpui_surface::Surface3dError| -> ! {
                    eprintln!("surface3d_producer: {e}");
                    std::process::exit(3);
                };
                let gpu = Arc::new(Gpu::for_window(window).unwrap_or_else(|e| fail(e)));
                let named = |name: &str| Options {
                    max_fps: Some(60.0),
                    name: format!("surface3d-{name}"),
                    ..Options::default()
                };
                let local = View3d::open_on_producer_with(
                    window,
                    gpu.clone(),
                    named("local"),
                    move |gpu: &Gpu, format: wgpu::TextureFormat| {
                        if let Ok(mut slot) = thread_slot.lock() {
                            *slot = std::thread::current().name().map(str::to_string);
                        }
                        LocalScene {
                            drawn: Rc::new(Cell::new(0)),
                            seen: seen_slot,
                            fox: shows.then(|| FoxScene::new(gpu, format, Look::On, false, 0.0)),
                        }
                    },
                )
                .unwrap_or_else(|e| fail(e));
                let sent =
                    View3d::open_with(window, gpu.clone(), named("sent"), move |gpu, format| {
                        SentScene {
                            drawn: 0,
                            fox: shows.then(|| FoxScene::new(gpu, format, Look::Off, false, 1.7)),
                        }
                    })
                    .unwrap_or_else(|e| fail(e));
                let broken = View3d::open_on_producer_with(
                    window,
                    gpu.clone(),
                    named("broken"),
                    |_: &Gpu, _: wgpu::TextureFormat| -> LocalScene {
                        panic!("the broken view's builder panics, as planned")
                    },
                )
                .unwrap_or_else(|e| fail(e));
                cx.new(|_| Views {
                    local,
                    sent,
                    broken,
                })
            });
            let handle = match opened {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("surface3d_producer: open_window: {e}");
                    std::process::exit(3);
                }
            };
            cx.spawn(async move |cx| {
                let ms = Duration::from_millis;
                let read = |cx: &mut vulpine_gpui_components::gpui::AsyncApp| {
                    handle
                        .update(cx, |v, _, _| {
                            (v.local.stats(), v.sent.stats(), v.broken.stats())
                        })
                        .ok()
                };
                hud.step(1, 3, "Drawing 20 frames in each view, then resting", 1.5);
                cx.background_executor().timer(ms(1500)).await;
                let Some((l1, s1, b1)) = read(cx) else {
                    cx.update(|cx| cx.quit());
                    return;
                };
                hud.measures(&[(
                    "frames drawn",
                    format!(
                        "Rc scene {} · sent {} · broken {}",
                        l1.presents, s1.presents, b1.presents
                    ),
                )]);
                hud.step(2, 3, "At rest: no view may draw for 600 ms", 0.6);
                cx.background_executor().timer(ms(600)).await;
                let (l2, s2, _) = read(cx).unwrap_or_default();
                hud.step(
                    3,
                    3,
                    "One wake: the Rc scene must draw exactly one frame",
                    0.4,
                );
                let _ = handle.update(cx, |v, _, _| v.local.waker().wake());
                cx.background_executor().timer(ms(400)).await;
                let (l3, _, _) = read(cx).unwrap_or_default();
                hud.measures(&[(
                    "frames at rest",
                    format!(
                        "{} at rest · {} after the wake",
                        (l2.presents + s2.presents).saturating_sub(l1.presents + s1.presents),
                        l3.presents.saturating_sub(l2.presents)
                    ),
                )]);
                // the Rc scene's own count against the view's presents, both read after the wake (at rest)
                let mut receipt = json!({
                    "build_thread": build_thread.lock().ok().and_then(|t| t.clone()),
                    "local_presents": l3.presents,
                    "local_drawn": seen.load(Relaxed),
                    "local_presents_before_rest": l1.presents,
                    "local_configures": l1.configures,
                    "sent_presents": s1.presents,
                    "broken_stopped": b1.stopped,
                    "broken_presents": b1.presents,
                    "local_at_rest": l2.presents.saturating_sub(l1.presents),
                    "sent_at_rest": s2.presents.saturating_sub(s1.presents),
                    "local_after_wake": l3.presents.saturating_sub(l2.presents),
                    "local_stopped": l3.stopped,
                });
                let (own, fails, blocked) = judge(&receipt);
                let end = show::end_row(
                    mode,
                    std::mem::replace(&mut hud, show::Hud::off()),
                    own,
                    fails,
                    blocked,
                    shows.then(|| model_verdict.clone()),
                    None,
                    Duration::from_millis(STAMP_HOLD_MS),
                );
                let (result, fails, blocked) = (end.result, end.fails, end.blocked);
                receipt["show"] = json!({
                    "mode": mode.word(),
                    "model_verdict": model_verdict.0,
                    "text_verdict": end.text_verdict,
                });
                receipt["result"] = json!(result);
                receipt["fails"] = json!(fails);
                receipt["blocked"] = json!(blocked);
                println!("{receipt}");
                if let Ok(path) = std::env::var("VULPINE_SURFACE3D_PRODUCER_OUT") {
                    let _ = std::fs::write(&path, format!("{receipt:#}\n"));
                }
                // GPUI's quit ends the process with status 0 before `run` returns, which made every verdict here
                // a pass to the shell: exit with the verdict's code instead
                out.store(show::exit_code(mode, result), Relaxed);
                std::process::exit(show::exit_code(mode, result));
            })
            .detach();
        });
        code.load(Relaxed)
    }
}
