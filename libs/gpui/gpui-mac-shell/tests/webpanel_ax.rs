//! A web panel's page in the window's accessibility tree, live.
//!
//! The showdown put a WKWebView child in a GPUI window and found its `AXWebArea` absent from the window's tree:
//! gpui-fast's AccessKit adapter answers for the content view. `vulpine_gpui_mac_shell::webpanel::live` joins the page
//! under the panel's node. This test opens one window with one panel (the kit's sample page) on screen, never focused,
//! and reads its tree from OUTSIDE the process with an accessibility-tree reader (`GLYPH_AX` names its binary),
//! the way a screen reader reads it:
//!
//! 1. **joined**: the node whose AXIdentifier is `webpanel.forecast` holds an `AXWebArea`, and inside it the page's
//!    heading ("Five-day forecast") as an element of its own (the page's tree, not only its frame);
//! 2. **placed**: the web area's frame equals the panel node's frame (within 1 pt), before and after the window is
//!    resized and moved (the element follows its bounds from the frames GPUI draws, the surface keeps to the top);
//! 3. **at rest**: once settled, GPUI lays the panel out in at most `IDLE_FRAMES` frames over 10 s (the element never
//!    asks for a frame of its own). The verdict is the frame count alone: WebKit's machinery shares the window's
//!    process and wakes it 1.2 to 11.9 times a second with no frame drawn, so the wakeups and the footprint are
//!    recorded, never judged (a display link left running is the idle row);
//! 4. **animating**: the page's **Start animation** button, pressed through the tree, starts a
//!    requestAnimationFrame loop that writes its rate into the page's title; the web area must read 50 fps or more
//!    (the page animates on its own surface while GPUI has nothing to draw), and the window's wakeups are recorded.
//!
//! `WEBPANEL_AX_JOIN=0` opens the same panel without the join (the spike's path): the canary, which must FAIL at
//! step 1. Exit 0 PASS, 1 FAIL, 3 BLOCKED (no reader, no grant, the page never loaded, the display asleep, the
//! screen locked);
//! `WEBPANEL_AX_OUT=<file>` writes the receipt as JSON. Nothing audible, no network (the outside link is never
//! followed), no focus taken.

#[cfg(target_os = "macos")]
fn main() {
    std::process::exit(macos::run());
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("webpanel_ax: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2_app_kit::NSWindow;
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use serde_json::{json, Value};
    use vulpine_gpui_components::a11y::labeled;
    use vulpine_gpui_components::gpui::{
        div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render,
        Role, Styled, Window, WindowBounds, WindowOptions,
    };
    use vulpine_gpui_components::theme::{ink, rgb, Tone};
    use vulpine_gpui_mac_shell::webpanel::live::{panel, PanelOptions, WebPanel};
    use vulpine_gpui_mac_shell::webpanel::{ax_identifier, sample_page, Source, SAMPLE_HEADING};

    const KEY: &str = "forecast";
    const PANEL_NAME: &str = "Forecast page";
    /// GPUI frames that lay the panel out in the 10 s at rest: the verdict (a window event such as an app switch may
    /// cost one or two). The process's wakeups are recorded beside it, never judged: WebKit's machinery shares the
    /// process and wakes it for the session around it (1.2 to 11.9 a second with someone at the Mac, 0 frames drawn).
    const IDLE_FRAMES: u64 = 2;

    /// The at-rest verdict over GPUI's own frames: None when the window stayed at rest, else why not.
    pub fn rest_verdict(frames: u64, _wakeups_per_s: f64) -> Option<String> {
        (frames > IDLE_FRAMES)
            .then(|| format!("the window drew {frames} GPUI frames at rest (limit {IDLE_FRAMES})"))
    }

    /// The verdict's own cases: WebKit's wakeups with no frame drawn are at rest; frames are not.
    fn rest_selftest() {
        assert_eq!(
            rest_verdict(0, 11.9),
            None,
            "a web panel at rest: 11.9 wakeups/s, 0 frames"
        );
        assert_eq!(
            rest_verdict(0, 25.0),
            None,
            "a busier session around the window"
        );
        assert_eq!(rest_verdict(2, 1.2), None, "an app switch's frame or two");
        assert!(
            rest_verdict(600, 60.0).is_some(),
            "the mutant: a frame every vsync"
        );
        assert!(
            rest_verdict(40, 1.0).is_some(),
            "frames are the verdict even when the process sleeps"
        );
    }
    /// The frames may differ by this many points (the AX frames are rounded by each side).
    const FRAME_SLACK: f64 = 1.0;
    /// The page's button that starts its animation, and the rate the animation must hold (a 60 Hz panel draws 60).
    const ANIMATE_BUTTON: &str = "Start animation";
    const MIN_PAGE_FPS: f64 = 50.0;

    #[repr(C)]
    struct RusageInfoV4 {
        uuid: [u8; 16],
        // [2] pkg_idle_wkups, [3] interrupt_wkups, [7] phys_footprint.
        fields: [u64; 35],
    }

    #[link(name = "proc")]
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfoV4) -> i32;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayIsAsleep(display: u32) -> u32;
    }

    fn own_wakeups() -> Option<(u64, f64)> {
        let mut info = RusageInfoV4 {
            uuid: [0; 16],
            fields: [0; 35],
        };
        // SAFETY: flavor 4 is RUSAGE_INFO_V4, whose layout the struct mirrors; the buffer outlives the call.
        let rc = unsafe { proc_pid_rusage(std::process::id() as i32, 4, &mut info) };
        (rc == 0).then(|| {
            let _ = info.uuid;
            (
                info.fields[2] + info.fields[3],
                info.fields[7] as f64 / 1_048_576.0,
            )
        })
    }

    struct Shared {
        /// The window's NSWindow (a pointer as usize), set once it opens.
        ns_window: AtomicUsize,
        done: Mutex<Option<(i32, Value)>>,
    }

    struct View {
        web: WebPanel,
    }

    impl Render for View {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .p(px(20.0))
                .bg(rgb(vulpine_gpui_components::theme::SLATE_950))
                .text_color(ink(Tone::Plain))
                .child(labeled("title", Role::Heading, "Web panel test").child("Web panel test"))
                .child(
                    div()
                        // As wide as the window: a resize changes the element's own bounds, not only its place.
                        .w_full()
                        .h(px(300.0))
                        .flex_none()
                        .rounded(px(6.0))
                        .bg(rgb(vulpine_gpui_components::theme::SLATE_900))
                        .child(panel("panel", PANEL_NAME, &self.web).size_full()),
                )
        }
    }

    /// Every node of the reader's `tree --json` dump, with its depth-first path.
    fn walk<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
        out.push(node);
        if let Some(kids) = node.get("children").and_then(Value::as_array) {
            for k in kids {
                walk(k, out);
            }
        }
    }

    fn find_by<'a>(root: &'a Value, pred: &dyn Fn(&Value) -> bool) -> Option<&'a Value> {
        let mut all = Vec::new();
        walk(root, &mut all);
        all.into_iter().find(|n| pred(n))
    }

    fn frame(n: &Value) -> Option<[f64; 4]> {
        let f = n.get("frame")?.as_array()?;
        Some([
            f.first()?.as_f64()?,
            f.get(1)?.as_f64()?,
            f.get(2)?.as_f64()?,
            f.get(3)?.as_f64()?,
        ])
    }

    fn mismatch(a: [f64; 4], b: [f64; 4]) -> f64 {
        a.iter()
            .zip(b.iter())
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f64::max)
    }

    /// One read: (the panel node found, the web area under it, the heading inside it, panel frame, web frame).
    fn judge(tree: &Value) -> Value {
        let id = ax_identifier(KEY);
        let panel = find_by(tree, &|n| {
            n.get("identifier").and_then(Value::as_str) == Some(id.as_str())
        });
        let web = panel.and_then(|p| {
            find_by(p, &|n| {
                n.get("role").and_then(Value::as_str) == Some("AXWebArea")
            })
        });
        let heading = web.and_then(|w| {
            find_by(w, &|n| {
                n.get("role").and_then(Value::as_str) != Some("AXWebArea")
                    && n.get("label")
                        .and_then(Value::as_str)
                        .is_some_and(|l| l.contains(SAMPLE_HEADING))
            })
        });
        // Anywhere in the window at all (the canary's page is on screen, only not in the tree).
        let anywhere = find_by(tree, &|n| {
            n.get("role").and_then(Value::as_str) == Some("AXWebArea")
        })
        .is_some();
        // The panel's last child is the web view the join appended; its frame is the WKWebView's own. The web area
        // is the document: its origin and width are the view's, its height the page's (taller when it scrolls).
        let view = panel
            .and_then(|p| p.get("children"))
            .and_then(Value::as_array)
            .and_then(|kids| kids.last());
        let (pf, vf, wf) = (
            panel.and_then(frame),
            view.and_then(frame),
            web.and_then(frame),
        );
        let off = match (pf, vf, wf) {
            (Some(p), Some(v), Some(w)) => {
                Some(mismatch(p, v).max(mismatch([p[0], p[1], p[2], 0.0], [w[0], w[1], w[2], 0.0])))
            }
            _ => None,
        };
        json!({
            "panel_node": panel.is_some(),
            "panel_label": panel.and_then(|p| p.get("label")).cloned(),
            "web_area_under_panel": web.is_some(),
            "web_area_anywhere": anywhere,
            "path": panel.map(|p| path_to(p, "AXWebArea")),
            "heading_in_page": heading.map(|h| h.get("role").cloned()),
            "page_nodes": web.map(|w| { let mut all = Vec::new(); walk(w, &mut all); all.len() }),
            "window_frame": find_by(tree, &|n| n.get("role").and_then(Value::as_str) == Some("AXWindow")).and_then(frame),
            "panel_frame": pf,
            "web_view_frame": vf,
            "web_frame": wf,
            "frame_off_pt": off,
        })
    }

    /// The roles from `node` down to the first descendant whose role is `role`.
    fn path_to(node: &Value, role: &str) -> Vec<String> {
        fn go(n: &Value, role: &str, trail: &mut Vec<String>) -> bool {
            trail.push(
                n.get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
                    .to_string(),
            );
            if trail.len() > 1 && n.get("role").and_then(Value::as_str) == Some(role) {
                return true;
            }
            for k in n
                .get("children")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if go(k, role, trail) {
                    return true;
                }
            }
            trail.pop();
            false
        }
        let mut trail = Vec::new();
        go(node, role, &mut trail);
        trail
    }

    fn passes(read: &Value) -> bool {
        read["web_area_under_panel"] == true
            && !read["heading_in_page"].is_null()
            && read["frame_off_pt"]
                .as_f64()
                .is_some_and(|off| off <= FRAME_SLACK)
    }

    /// The reader's `tree <pid> --json`; Err(BLOCKED reason) when it cannot read.
    fn read_tree(glyph_ax: &str) -> Result<Value, String> {
        let out = Command::new(glyph_ax)
            .args([
                "tree",
                &std::process::id().to_string(),
                "--json",
                "--wait-ax",
                "8",
            ])
            .output()
            .map_err(|e| format!("the tree reader: {e}"))?;
        match out.status.code() {
            Some(0) => {}
            Some(4) => return Err("the tree reader has no Accessibility grant here".into()),
            other => {
                return Err(format!(
                    "the tree reader exited {other:?}: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ))
            }
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let start = text.find('{').ok_or("the tree reader printed no JSON")?;
        let end = text.rfind('}').ok_or("the tree reader printed no JSON")?;
        serde_json::from_str(&text[start..=end]).map_err(|e| format!("the tree reader's JSON: {e}"))
    }

    /// The reader: waits for the page, reads, asks for a reshape, reads again, counts the rest. Returns (exit, receipt).
    fn reader(
        shared: Arc<Shared>,
        loaded: Arc<vulpine_gpui_mac_shell::webpanel::live::PanelCounts>,
    ) -> (i32, Value) {
        let join = std::env::var("WEBPANEL_AX_JOIN").map_or(true, |v| v != "0");
        let blocked = |why: String| (3, json!({"verdict": "BLOCKED", "why": why, "join": join}));
        let Ok(glyph_ax) = std::env::var("GLYPH_AX") else {
            return blocked(
                "GLYPH_AX is not set: name an accessibility-tree reader (not shipped with this library)".into(),
            );
        };
        // SAFETY: plain CoreGraphics reads with no arguments to keep alive.
        if unsafe { CGDisplayIsAsleep(CGMainDisplayID()) } != 0 {
            return blocked("the display is asleep".into());
        }
        let start = Instant::now();
        while !loaded.loaded.load(Relaxed) {
            if start.elapsed() > Duration::from_secs(20) {
                return blocked("the page did not finish loading in 20 s".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let load_ms = start.elapsed().as_millis();
        std::thread::sleep(Duration::from_millis(500));
        let first = match read_tree(&glyph_ax) {
            Ok(tree) => judge(&tree),
            Err(why) => return blocked(why),
        };
        if first["window_frame"].is_null() {
            // No window in the app's tree at all: the session is locked or the window is not on screen (a reader
            // sees nothing then, joined or not), so this run says nothing about the join.
            return blocked(
                "no window in the app's tree (a locked screen, or the window is not on screen)"
                    .into(),
            );
        }
        let mut receipt = json!({
            "join": join,
            "page_loaded_ms": load_ms,
            "first": first,
        });
        if !passes(&first) {
            receipt["verdict"] = json!("FAIL");
            receipt["why"] =
                json!("the page's web area is not under the panel's node (or its frame is off)");
            return (1, receipt);
        }
        // Resize (narrower and shorter) and move the window; the page must follow its element.
        reshape(shared.ns_window.load(Relaxed), 640.0, 420.0, 40.0, -30.0);
        std::thread::sleep(Duration::from_millis(1200));
        let second = match read_tree(&glyph_ax) {
            Ok(tree) => judge(&tree),
            Err(why) => return blocked(why),
        };
        receipt["after_resize_and_move"] = second.clone();
        // The window moved (so the page's screen origin did) and narrowed (so the element's width did).
        let field = |read: &Value, i: usize| read["web_view_frame"][i].as_f64();
        let moved = field(&first, 0) != field(&second, 0) && field(&first, 1) != field(&second, 1);
        let resized = field(&first, 2) != field(&second, 2);
        receipt["web_frame_moved"] = json!(moved);
        receipt["web_frame_resized"] = json!(resized);
        if !passes(&second) || !moved || !resized {
            receipt["verdict"] = json!("FAIL");
            receipt["why"] = json!("after the resize and move the page is not on its element");
            return (1, receipt);
        }
        // At rest: settle, then count the window process's wakeups (nothing in this test wakes it: the reader is
        // its own thread asleep, and the main thread has no timer).
        std::thread::sleep(Duration::from_secs(6));
        let window_s = 10.0;
        let a = own_wakeups();
        let frames_a = loaded.frames.load(Relaxed);
        std::thread::sleep(Duration::from_secs_f64(window_s));
        let b = own_wakeups();
        let frames = loaded.frames.load(Relaxed) - frames_a;
        let (rate, mib) = match (a, b) {
            (Some((wa, _)), Some((wb, mib))) => ((wb - wa) as f64 / window_s, mib),
            _ => return blocked("proc_pid_rusage failed".into()),
        };
        receipt["idle"] = json!({
            "frames": frames,
            "frames_limit": IDLE_FRAMES,
            "wakeups_per_s": (rate * 10.0).round() / 10.0,
            "wakeups_judged": false,
            "footprint_mib": (mib * 10.0).round() / 10.0,
            "window_s": window_s,
        });
        if let Some(why) = rest_verdict(frames, rate) {
            receipt["verdict"] = json!("FAIL");
            receipt["why"] = json!(why);
            return (1, receipt);
        }
        // Animating: the page's own button (pressed through the tree, as an assistive client presses it) starts a
        // requestAnimationFrame loop that writes its rate into the page's title, which the web area reads back.
        // GPUI has nothing to draw meanwhile: the page animates on its own surface.
        let pressed = Command::new(&glyph_ax)
            .args([
                "press",
                &std::process::id().to_string(),
                ANIMATE_BUTTON,
                "--yes",
            ])
            .output()
            .is_ok_and(|o| o.status.success());
        if !pressed {
            return blocked(format!("the tree reader could not press {ANIMATE_BUTTON}"));
        }
        std::thread::sleep(Duration::from_secs(2));
        let a = own_wakeups();
        std::thread::sleep(Duration::from_secs(5));
        let b = own_wakeups();
        let animating_rate = match (a, b) {
            (Some((wa, _)), Some((wb, _))) => (wb - wa) as f64 / 5.0,
            _ => return blocked("proc_pid_rusage failed".into()),
        };
        let fps = match read_tree(&glyph_ax) {
            Ok(tree) => page_fps(&tree),
            Err(why) => return blocked(why),
        };
        receipt["animating"] = json!({
            "page_fps": fps,
            "window_wakeups_per_s": (animating_rate * 10.0).round() / 10.0,
            "limit_fps": MIN_PAGE_FPS,
        });
        if fps.is_none_or(|f| f < MIN_PAGE_FPS) {
            receipt["verdict"] = json!("FAIL");
            receipt["why"] =
                json!("the page does not animate at the display's rate inside the panel");
            return (1, receipt);
        }
        receipt["verdict"] = json!("PASS");
        (0, receipt)
    }

    /// The page's own frame rate, from its web area's title (`Animating at N fps`).
    fn page_fps(tree: &Value) -> Option<f64> {
        let web = find_by(tree, &|n| {
            n.get("role").and_then(Value::as_str) == Some("AXWebArea")
        })?;
        let label = web.get("label")?.as_str()?;
        label
            .strip_prefix("Animating at ")?
            .strip_suffix(" fps")?
            .parse()
            .ok()
    }

    /// The test's page: the kit's sample page with a button that starts a requestAnimationFrame loop, which writes
    /// its rate into the page's title once a second (the web area's label).
    fn test_page() -> String {
        let script = format!(
            "<button id=\"go\">{ANIMATE_BUTTON}</button><div id=\"spin\" style=\"width:24px;height:24px;\
             background:#38bdf8\"></div><script>\
             document.getElementById('go').onclick=function(){{var n=0,t0=performance.now(),s=t0;\
             function f(t){{n++;document.getElementById('spin').style.transform='rotate('+(t/4)+'deg)';\
             if(t-s>=1000){{document.title='Animating at '+Math.round(n*1000/(t-t0))+' fps';s=t;}}\
             requestAnimationFrame(f);}}requestAnimationFrame(f);}};</script></main>"
        );
        sample_page().replace("</main>", &script)
    }

    unsafe extern "C" {
        static _dispatch_main_q: u8;
        fn dispatch_async_f(
            queue: *const u8,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
    }

    struct Reshape {
        ns_window: usize,
        w: f64,
        h: f64,
        dx: f64,
        dy: f64,
    }

    extern "C" fn reshape_on_main(context: *mut c_void) {
        // SAFETY: the box `reshape` leaked for this one call.
        let r = unsafe { Box::from_raw(context as *mut Reshape) };
        // SAFETY: the window's NSWindow, alive for the test's life, on the main thread (the main queue).
        let ns = unsafe { &*(r.ns_window as *const NSWindow) };
        let frame = ns.frame();
        let content = ns.contentRectForFrameRect(frame);
        let chrome = frame.size.height - content.size.height;
        let next = NSRect::new(
            NSPoint::new(
                frame.origin.x + r.dx,
                frame.origin.y + r.dy + (frame.size.height - r.h - chrome),
            ),
            NSSize::new(r.w, r.h + chrome),
        );
        ns.setFrame_display(next, true);
    }

    /// Resizes the window to `w` x `h` (content points), keeping its top, and moves it by `dx`, `dy` (AppKit's
    /// axes), as a user's drag would: from the main queue, outside any GPUI update (AppKit calls GPUI's resize
    /// handler synchronously, and it cannot update a window that an update already holds).
    fn reshape(ns_window: usize, w: f64, h: f64, dx: f64, dy: f64) {
        if ns_window == 0 {
            return;
        }
        let context = Box::into_raw(Box::new(Reshape {
            ns_window,
            w,
            h,
            dx,
            dy,
        }));
        // SAFETY: the main queue is libdispatch's static object; `reshape_on_main` frees the context.
        unsafe {
            dispatch_async_f(
                &raw const _dispatch_main_q,
                context as *mut c_void,
                reshape_on_main,
            )
        };
    }

    pub fn run() -> i32 {
        rest_selftest();
        let shared = Arc::new(Shared {
            ns_window: AtomicUsize::new(0),
            done: Mutex::new(None),
        });
        let join = std::env::var("WEBPANEL_AX_JOIN").map_or(true, |v| v != "0");
        let app_shared = shared.clone();
        vulpine_gpui_components::gpui_platform::application().run(move |cx: &mut App| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            vulpine_gpui_mac_shell::appkit::accessory();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(80.0), px(80.0)),
                    size: size(px(760.0), px(480.0)),
                })),
                focus: false,
                show: true,
                ..Default::default()
            };
            let counts = Arc::new(Mutex::new(None));
            let counts_in = counts.clone();
            let window_shared = app_shared.clone();
            let opened = cx.open_window(options, move |window, cx| {
                let _ = vulpine_gpui_mac_shell::appkit::window_number(window, true);
                if let Some(ns) = vulpine_gpui_mac_shell::appkit::ns_window(window) {
                    // The window outlives the test (it ends by exiting), so a plain pointer is enough.
                    window_shared
                        .ns_window
                        .store(Retained::into_raw(ns) as usize, Relaxed);
                }
                let mut o = PanelOptions::new(KEY, Source::html(test_page()));
                o.join_ax = join;
                let web = WebPanel::open(o, window).expect("the web panel opens");
                *counts_in.lock().unwrap() = Some(web.counts());
                cx.new(|_| View { web })
            });
            if opened.is_err() {
                *app_shared.done.lock().unwrap() = Some((
                    3,
                    json!({"verdict": "BLOCKED", "why": "open_window failed"}),
                ));
                finish(&app_shared);
            }
            let loaded = counts.lock().unwrap().clone().expect("counts");
            let reader_shared = app_shared.clone();
            std::thread::spawn(move || {
                let result = reader(reader_shared.clone(), loaded);
                *reader_shared.done.lock().unwrap() = Some(result);
                finish(&reader_shared);
            });
        });
        // GPUI's quit ends the process from inside `run`; `finish` exits first.
        finish(&shared)
    }

    /// Prints and writes the receipt, then exits with its code (GPUI's run never returns here).
    fn finish(shared: &Shared) -> ! {
        let (code, receipt) = shared.done.lock().unwrap().take().unwrap_or((
            3,
            json!({"verdict": "BLOCKED", "why": "the app ended early"}),
        ));
        println!(
            "webpanel_ax: {}",
            serde_json::to_string_pretty(&receipt).unwrap_or_default()
        );
        if let Ok(path) = std::env::var("WEBPANEL_AX_OUT")
            && let Err(e) = std::fs::write(
                &path,
                serde_json::to_string_pretty(&receipt).unwrap_or_default(),
            )
        {
            eprintln!("webpanel_ax: {path}: {e}");
        }
        std::process::exit(code)
    }
}
