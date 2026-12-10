/// When this child started and its measured window, for `draw`.
static WINDOW: std::sync::OnceLock<(Instant, Duration, Duration)> = std::sync::OnceLock::new();
/// GPUI frames the child's window drew inside the measured window (its root view renders once a frame).
static DRAWS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Counts one frame if it falls in the measured window.
fn draw() {
    if let Some((from, settle, window)) = WINDOW.get() {
        let since = from.elapsed();
        if since >= *settle && since < *settle + *window {
            DRAWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// The gallery inside a view that counts the window's frames (gpui-component's `Root` around it, as before).
struct Counted {
    inner: vulpine_gpui_components::gpui::Entity<Gallery>,
}

impl Render for Counted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        draw();
        div().size_full().child(self.inner.clone())
    }
}

/// The focus trail at rest, held the way the Admin holds it: a shell that attaches a
/// [`FocusTrail`](vulpine_gpui_components::focus_trail::FocusTrail) once and lays its blaze over the window, and a page
/// (a child view) of three labeled, ringed controls, each wrapped in a spot. Nothing is focused and nothing moves, so
/// the window must sleep like the bare one; both views count their renders as the window's frames.
struct TrailShell {
    page: vulpine_gpui_components::gpui::Entity<TrailPage>,
    trail: vulpine_gpui_components::focus_trail::FocusTrail,
    attached: bool,
}

impl Render for TrailShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draw();
        if !self.attached {
            self.trail.attach(window, cx);
            self.attached = true;
        }
        div()
            .size_full()
            .relative()
            .bg(vulpine_gpui_components::gpui::rgb(0x0f172a))
            .child(self.page.clone())
            .child(vulpine_gpui_components::focus_trail::layer(
                &self.trail,
                vulpine_gpui_components::gpui::rgb(0xff7a3d),
            ))
    }
}

struct TrailPage;

impl Render for TrailPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use vulpine_gpui_components::focus_ring::Ringed;
        draw();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(16.0))
            .children((0..3_usize).map(|i| {
                let control = vulpine_gpui_components::a11y::labeled(
                    ("trail-spot", i),
                    vulpine_gpui_components::gpui::Role::Button,
                    format!("Control {}", i + 1),
                )
                .w(px(120.0))
                .h(px(28.0))
                .bg(vulpine_gpui_components::gpui::rgb(0x1e293b))
                .ringed(Some(vulpine_gpui_components::gpui::rgb(0xff7a3d)))
                .child(format!("Control {}", i + 1));
                vulpine_gpui_components::focus_trail::spot(("trail-spot", i), control)
            }))
    }
}

struct Bare;

impl Render for Bare {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        draw();
        div()
            .size_full()
            .bg(vulpine_gpui_components::gpui::rgb(0x0f172a))
            .text_color(vulpine_gpui_components::gpui::rgb(0xe2e8f0))
            .child("a plain gpui-fast window at rest")
    }
}

/// A box that moves one point a frame, asking for the next frame every time it draws.
struct Canary {
    frames: u64,
    counted: u64,
    from: Instant,
    settle: Duration,
    window: Duration,
}

impl Render for Canary {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        let since = self.from.elapsed();
        if since >= self.settle && since < self.settle + self.window {
            self.counted += 1;
        }
        window.request_animation_frame();
        let x = (self.frames % 240) as f32;
        div()
            .size_full()
            .bg(vulpine_gpui_components::gpui::rgb(0x0f172a))
            .child(
                div()
                    .absolute()
                    .top(px(40.0))
                    .left(px(x))
                    .size(px(48.0))
                    .bg(vulpine_gpui_components::gpui::rgb(0x38bdf8)),
            )
    }
}

/// A line that changes only when the view is notified; it records how long each notify took to be drawn.
struct Wake {
    asked: Option<Instant>,
    sent: u64,
    drawn: u64,
    worst_ms: f64,
}

impl Render for Wake {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if let Some(at) = self.asked.take() {
            self.drawn += 1;
            self.worst_ms = self.worst_ms.max(at.elapsed().as_secs_f64() * 1000.0);
        }
        div()
            .size_full()
            .bg(vulpine_gpui_components::gpui::rgb(0x0f172a))
            .text_color(vulpine_gpui_components::gpui::rgb(0xe2e8f0))
            .child(format!("notifies drawn: {}", self.drawn))
    }
}

/// A counter notified from a timer between frames; it counts its frames in the window and the longest gap.
struct Stream {
    pushed: u64,
    counted: u64,
    last: Option<Instant>,
    gap_ms: f64,
    from: Instant,
    settle: Duration,
    window: Duration,
}

impl Render for Stream {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let since = now - self.from;
        if since >= self.settle && since < self.settle + self.window {
            self.counted += 1;
            if let Some(last) = self.last {
                self.gap_ms = self.gap_ms.max((now - last).as_secs_f64() * 1000.0);
            }
            self.last = Some(now);
            super::stream_gap::stall_once(since, self.settle, self.window);
        }
        div()
            .size_full()
            .bg(vulpine_gpui_components::gpui::rgb(0x0f172a))
            .text_color(vulpine_gpui_components::gpui::rgb(0xe2e8f0))
            .child(format!("lines: {}", self.pushed))
    }
}

/// The fault cases' line (`recover`, `session`): it changes only when notified and records how long each notify
/// took to be drawn, from the notify, or from the session notification once one was posted (`from`).
#[derive(Default)]
struct Faulted {
    asked: Option<Instant>,
    from: Option<Instant>,
    sent: u64,
    drawn: u64,
    /// `session`: notifies still undrawn when the session notification was posted (the dud stopped the link).
    held: u64,
    worst_ms: f64,
    /// Each notify: when it was sent (the injector's clock, ms) and how long it took to draw (null if the next
    /// notify came first).
    notifies: Vec<(f64, Option<f64>)>,
}

impl Render for Faulted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if let Some(at) = self.asked.take() {
            self.drawn += 1;
            let from = self.from.take().unwrap_or(at);
            let ms = from.elapsed().as_secs_f64() * 1000.0;
            self.worst_ms = self.worst_ms.max(ms);
            if let Some(last) = self.notifies.last_mut() {
                last.1 = Some((ms * 10.0).round() / 10.0);
            }
        }
        div()
            .size_full()
            .bg(vulpine_gpui_components::gpui::rgb(0x1e1b4b))
            .text_color(vulpine_gpui_components::gpui::rgb(0xe2e8f0))
            .child(format!("drawn after a faulted start: {}", self.drawn))
    }
}

/// The `show` child's line: each show's latency, from the notify to the `on_next_frame` callback registered by the
/// render that drew it.
#[derive(Default)]
struct Shown {
    pending: Option<Instant>,
    sent: u64,
    shows_ms: std::rc::Rc<std::cell::RefCell<Vec<f64>>>,
    /// The window's display's refresh rate (`NSScreen.maximumFramesPerSecond`), for the limit.
    max_fps: Option<isize>,
    /// How long each show's `orderFrontRegardless` itself took, inside the show's latency: AppKit's window management
    /// makes a synchronous window-server fence there, which a busy window server answers whole frames late. A FAIL
    /// names this share, so a miss carried by the window server is told from one GPUI adds.
    fronts_ms: Vec<f64>,
}

impl Render for Shown {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if let Some(at) = self.pending.take() {
            let shows = self.shows_ms.clone();
            window.on_next_frame(move |_, _| {
                let ms = at.elapsed().as_secs_f64() * 1000.0;
                shows.borrow_mut().push((ms * 100.0).round() / 100.0);
            });
        }
        div()
            .size_full()
            .bg(vulpine_gpui_components::gpui::rgb(0x0f172a))
            .text_color(vulpine_gpui_components::gpui::rgb(0xe2e8f0))
            .child(format!("shows sent: {}", self.sent))
    }
}
