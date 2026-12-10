//! A web panel whose WebContent process stops, live.
//!
//! The panel names the reason and loads its page again (`vulpine_gpui_mac_shell::webpanel::termination`). This test opens one
//! window with one panel (the kit's sample page) on screen, never focused, waits for the page, finds the page's
//! WebContent process (`WebPanel::content_pid`, WebKit's `_webProcessIdentifier`) and ends it with SIGKILL, the way
//! an out-of-memory kill or a crash ends it. Then, within `WAIT`:
//!
//! 1. **heard**: the panel counted one termination, and WebKit's private callback gave its reason (a crash, 3);
//! 2. **recovered**: the panel reloaded its page, a second page load finished, and a new WebContent process runs.
//!
//! `WEBPANEL_TERMINATE_RECOVER=0` opens the same panel with recovery off: the canary, which must FAIL at step 2.
//! Exit 0 PASS, 1 FAIL, 3 BLOCKED (the page never loaded, no WebContent pid, the kill refused, the screen locked).
//! `WEBPANEL_TERMINATE_OUT=<file>` writes the receipt as JSON. Nothing audible, no network, no focus taken; the only
//! process it ends is the WebContent process WebKit started for this test's own panel.

#[cfg(target_os = "macos")]
fn main() {
    std::process::exit(macos::run());
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("webpanel_terminate: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use serde_json::{json, Value};
    use vulpine_gpui_components::gpui::{
        div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render,
        Styled, Window, WindowBounds, WindowOptions,
    };
    use vulpine_gpui_mac_shell::webpanel::live::{panel, PanelCounts, PanelOptions, WebPanel};
    use vulpine_gpui_mac_shell::webpanel::termination::Reason;
    use vulpine_gpui_mac_shell::webpanel::{sample_page, Source};

    const KEY: &str = "terminate";
    /// How long each step may take (a WebContent relaunch and a page load take well under a second here).
    const WAIT: Duration = Duration::from_secs(10);

    thread_local! {
        /// The panel, on the main thread (a WebPanel is not Send): the kill and the reads run there.
        static PANEL: RefCell<Option<WebPanel>> = const { RefCell::new(None) };
    }

    struct Shared {
        /// The WebContent pid the main thread found (0 none yet, -1 none to find), and the kill's result.
        pid: AtomicI32,
        killed: AtomicI32,
        /// The pid after the reload (0 until read).
        pid_after: AtomicI32,
        termination: Mutex<Option<String>>,
        done: Mutex<Option<(i32, Value)>>,
    }

    struct View {
        web: WebPanel,
    }

    impl Render for View {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .p(px(16.0))
                .bg(vulpine_gpui_components::theme::rgb(
                    vulpine_gpui_components::theme::SLATE_950,
                ))
                .child(
                    div()
                        .w_full()
                        .h(px(260.0))
                        .child(panel("panel", "Terminate test page", &self.web).size_full()),
                )
        }
    }

    unsafe extern "C" {
        static _dispatch_main_q: u8;
        fn dispatch_async_f(
            queue: *const u8,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn kill(pid: i32, sig: i32) -> i32;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayIsAsleep(display: u32) -> u32;
    }

    /// Runs `work` on the main queue with the shared state.
    fn on_main(shared: &Arc<Shared>, work: extern "C" fn(*mut c_void)) {
        let context = Arc::into_raw(shared.clone()) as *mut c_void;
        // SAFETY: the main queue is libdispatch's static object; `work` takes the Arc back.
        unsafe { dispatch_async_f(&raw const _dispatch_main_q, context, work) };
    }

    extern "C" fn kill_on_main(context: *mut c_void) {
        // SAFETY: the Arc `on_main` leaked for this call.
        let shared = unsafe { Arc::from_raw(context as *const Shared) };
        let pid = PANEL.with(|p| p.borrow().as_ref().and_then(WebPanel::content_pid));
        let Some(pid) = pid else {
            shared.pid.store(-1, Relaxed);
            return;
        };
        shared.pid.store(pid, Relaxed);
        // SAFETY: SIGKILL (9) to the WebContent process WebKit started for this test's own panel.
        let rc = unsafe { kill(pid, 9) };
        shared.killed.store(if rc == 0 { 1 } else { -1 }, Relaxed);
    }

    extern "C" fn read_on_main(context: *mut c_void) {
        // SAFETY: the Arc `on_main` leaked for this call.
        let shared = unsafe { Arc::from_raw(context as *const Shared) };
        PANEL.with(|p| {
            if let Some(web) = p.borrow().as_ref() {
                shared
                    .pid_after
                    .store(web.content_pid().unwrap_or(-1), Relaxed);
                *shared.termination.lock().unwrap() = web.termination().map(|e| e.line());
            }
        });
    }

    fn wait_for(cond: impl Fn() -> bool) -> bool {
        let t0 = Instant::now();
        while t0.elapsed() < WAIT {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        cond()
    }

    fn reader(shared: Arc<Shared>, counts: Arc<PanelCounts>, recover: bool) -> (i32, Value) {
        let blocked = |why: &str| {
            (
                3,
                json!({"verdict": "BLOCKED", "why": why, "recover": recover}),
            )
        };
        // SAFETY: plain CoreGraphics queries.
        if unsafe { CGDisplayIsAsleep(CGMainDisplayID()) } != 0 {
            return blocked("the display is asleep");
        }
        if !wait_for(|| counts.loads.load(Relaxed) >= 1) {
            return blocked("the page never loaded");
        }
        std::thread::sleep(Duration::from_millis(300));
        on_main(&shared, kill_on_main);
        if !wait_for(|| {
            shared.pid.load(Relaxed) != 0 && shared.killed.load(Relaxed) != 0
                || shared.pid.load(Relaxed) == -1
        }) {
            return blocked("the main thread never answered");
        }
        let pid = shared.pid.load(Relaxed);
        if pid == -1 {
            return blocked("no WebContent pid (_webProcessIdentifier)");
        }
        if shared.killed.load(Relaxed) != 1 {
            return blocked("the kill was refused");
        }
        let t_kill = Instant::now();
        let heard = wait_for(|| counts.terminated.load(Relaxed) >= 1);
        let heard_ms = t_kill.elapsed().as_millis() as u64;
        let raw = counts.last_reason.load(Relaxed);
        let reason = Reason::from_raw((raw >= 0).then_some(raw));
        let reloaded = heard && wait_for(|| counts.loads.load(Relaxed) >= 2);
        let reload_ms = t_kill.elapsed().as_millis() as u64;
        if !reloaded {
            // the canary's path: give a late reload its chance before judging
            std::thread::sleep(Duration::from_secs(1));
        }
        on_main(&shared, read_on_main);
        let _ = wait_for(|| shared.pid_after.load(Relaxed) != 0);
        let pid_after = shared.pid_after.load(Relaxed);
        let mut receipt = json!({
            "recover": recover,
            "webcontent_pid": pid,
            "heard": heard,
            "heard_ms": heard_ms,
            "terminations": counts.terminated.load(Relaxed),
            "reason_raw": raw,
            "reason": reason.slug(),
            "words": shared.termination.lock().unwrap().clone(),
            "reloads": counts.reloaded.load(Relaxed),
            "page_loads": counts.loads.load(Relaxed),
            "reloaded_ms": reloaded.then_some(reload_ms),
            "webcontent_pid_after": pid_after,
        });
        let fail = |receipt: &mut Value, why: &str| {
            receipt["verdict"] = json!("FAIL");
            receipt["why"] = json!(why);
        };
        if !heard || counts.terminated.load(Relaxed) != 1 {
            fail(&mut receipt, "the panel did not count one termination");
            return (1, receipt);
        }
        if reason == Reason::Unreported {
            fail(&mut receipt, "WebKit's private callback gave no reason");
            return (1, receipt);
        }
        if !reloaded || pid_after <= 0 || pid_after == pid {
            fail(
                &mut receipt,
                "the page did not load again in a new WebContent process",
            );
            return (1, receipt);
        }
        receipt["verdict"] = json!("PASS");
        (0, receipt)
    }

    pub fn run() -> i32 {
        let recover = std::env::var("WEBPANEL_TERMINATE_RECOVER").map_or(true, |v| v != "0");
        let shared = Arc::new(Shared {
            pid: AtomicI32::new(0),
            killed: AtomicI32::new(0),
            pid_after: AtomicI32::new(0),
            termination: Mutex::new(None),
            done: Mutex::new(None),
        });
        let app_shared = shared.clone();
        vulpine_gpui_components::gpui_platform::application().run(move |cx: &mut App| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            vulpine_gpui_mac_shell::appkit::accessory();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(100.0), px(100.0)),
                    size: size(px(560.0), px(320.0)),
                })),
                focus: false,
                show: true,
                ..Default::default()
            };
            let counts = Arc::new(Mutex::new(None));
            let counts_in = counts.clone();
            let opened = cx.open_window(options, move |window, cx| {
                let mut o = PanelOptions::new(KEY, Source::html(sample_page()));
                o.recover = recover;
                let web = WebPanel::open(o, window).expect("the web panel opens");
                *counts_in.lock().unwrap() = Some(web.counts());
                PANEL.with(|p| *p.borrow_mut() = Some(web.clone()));
                cx.new(|_| View { web })
            });
            if opened.is_err() {
                *app_shared.done.lock().unwrap() = Some((
                    3,
                    json!({"verdict": "BLOCKED", "why": "open_window failed"}),
                ));
                finish(&app_shared);
            }
            let counts = counts.lock().unwrap().clone().expect("counts");
            let reader_shared = app_shared.clone();
            std::thread::spawn(move || {
                let result = reader(reader_shared.clone(), counts, recover);
                *reader_shared.done.lock().unwrap() = Some(result);
                finish(&reader_shared);
            });
        });
        finish(&shared)
    }

    /// Prints and writes the receipt, then exits with its code (GPUI's run never returns here).
    fn finish(shared: &Shared) -> ! {
        let (code, receipt) = shared.done.lock().unwrap().take().unwrap_or((
            3,
            json!({"verdict": "BLOCKED", "why": "the app ended early"}),
        ));
        let text = serde_json::to_string_pretty(&receipt).unwrap_or_default();
        println!("webpanel_terminate: {text}");
        if let Ok(path) = std::env::var("WEBPANEL_TERMINATE_OUT")
            && let Err(e) = std::fs::write(&path, &text)
        {
            eprintln!("webpanel_terminate: {path}: {e}");
        }
        std::process::exit(code)
    }
}
