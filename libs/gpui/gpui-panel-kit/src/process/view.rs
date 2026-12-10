//! The GPUI half of a process panel (features `process` and `view`): one entity per program, [`ProcessPanel`], which
//! the host draws as a child view. A frame, a status or a table that arrives notifies this entity alone, once per batch
//! of at most [`MAX_MESSAGES_PER_UPDATE`]; nothing asks for a frame at rest (a picture paints only when the program sends
//! one). The program starts the first time the host draws one of its pages, and again only after one of its pages
//! is opened anew ([`ProcessPanel::opened`]), so a crash never restarts in a loop; it stops when its page closes
//! ([`ProcessPanel::closed`]), and everything it showed goes with it.
//!
//! Before a start the panel is checked ([`super::trust`]): a folder or file others may write is refused, and a
//! program the person has not trusted as it is now (its fingerprint) shows only a card asking them to, with nothing of
//! the program shown and nothing started until they press its button. What the program logs, and the lines it sends
//! that are not messages, reach the host's log stripped of control characters and at most
//! [`LOG_LINES_PER_MINUTE`] a minute.
//!
//! The program's messages wake the window at most [`super::MAX_WAKES_PER_SECOND`] times a second (the rest wait in the
//! queue and arrive in the next batch); a program that crashes or goes over a limit while its page is open rests and
//! starts again, at most [`super::MAX_RESTARTS`] times until the page is opened anew, and the notice says what it used
//! and when it starts again. A profile the kernel refuses fails the start (tried on `/usr/bin/true` first), so the
//! decision to restart never reads what the program wrote.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, img, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, RenderImage, Rgba, Role, StatefulInteractiveElement, Styled,
    StyledImage, Task, Window,
};

use super::supervise::{Breach, Restarts, WakeGate};
use super::trust::{check_permissions, fingerprint, prompt_words, TrustStore, TRUST_BUTTON};
use super::wire::{self, Out, Tone};
use super::{
    spawn_lazy, Event, ProcessHandle, ProcessManifest, Shown, Stopping, MAX_MESSAGES_PER_UPDATE,
    NO_PICTURE, WAITING,
};
use crate::{named, Fonts, Input, Tones};

/// The host's colors as `#rrggbb` by role, for the program's `initialize` (so a frame can match the window).
pub fn tone_hexes(tones: &Tones) -> Vec<(&'static str, String)> {
    let hex = |c: Rgba| {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
    };
    [
        ("ground", tones.ground),
        ("sunken", tones.sunken),
        ("raised", tones.raised),
        ("line", tones.line),
        ("edge", tones.edge),
        ("text", tones.text),
        ("strong", tones.strong),
        ("soft", tones.soft),
        ("muted", tones.muted),
        ("accent", tones.accent),
        ("good", tones.good),
        ("warn", tones.warn),
        ("bad", tones.bad),
        ("info", tones.info),
    ]
    .into_iter()
    .map(|(role, color)| (role, hex(color)))
    .collect()
}

/// What the host drew last: the page, its colors and type, and the reduced-motion answer.
struct Drawn {
    panel: String,
    tones: Tones,
    fonts: Fonts,
    reduced_motion: bool,
}

/// Where the program stands with the person.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    /// Not checked yet (checked at the first start).
    Unchecked,
    /// Its folder breaks a rule (others may change it, a file is missing): it never starts.
    Refused(Vec<String>),
    /// Not trusted as it is now: the page asks, with this fingerprint.
    Asking(String),
    /// Trusted as it is now.
    Trusted(String),
}

/// The most log lines one program puts in the host's log in a minute (the rest are counted, then said once).
pub const LOG_LINES_PER_MINUTE: u32 = 20;

/// The host's log, throttled and cleaned of control characters.
struct LogGate {
    since: Instant,
    lines: u32,
    held: u32,
}

impl LogGate {
    fn new() -> LogGate {
        LogGate {
            since: Instant::now(),
            lines: 0,
            held: 0,
        }
    }

    fn line(&mut self, id: &str, text: &str) {
        if self.since.elapsed() >= Duration::from_secs(60) {
            if self.held > 0 {
                eprintln!("process panel {}: {} more lines held", clean(id), self.held);
            }
            *self = LogGate::new();
        }
        if self.lines < LOG_LINES_PER_MINUTE {
            self.lines += 1;
            eprintln!("process panel {}: {}", clean(id), clean(text));
        } else {
            self.held += 1;
        }
    }
}

/// A program's words for the host's log: no control characters (a terminal escape, a forged line), at most 200.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// One program and everything it shows, as a GPUI entity.
pub struct ProcessPanel {
    manifest: Arc<ProcessManifest>,
    dir: PathBuf,
    host: String,
    handle: ProcessHandle,
    shown: Shown<Arc<RenderImage>>,
    pump: Option<Task<()>>,
    drawn: Option<Drawn>,
    /// Whether the program may start: until its first start, then again after each open of one of its pages.
    may_start: bool,
    /// The page the host shows now, if it is one of this program's.
    open: Option<String>,
    /// What each feed was when it was last sent: the host's stamp, or the line itself.
    sent: HashMap<String, Sent>,
    reduced_motion: Option<bool>,
    trust: Arc<dyn TrustStore>,
    gate: Gate,
    /// Each start's number: events of an earlier program are dropped.
    generation: u64,
    log: LogGate,
    /// The limit the running program went over (its exit follows), the restarts left, and the rest under way.
    breach: Option<Breach>,
    restarts: Restarts,
    rest: Option<Task<()>>,
}

#[derive(PartialEq)]
enum Sent {
    Stamp(u64),
    Line(String),
}

impl ProcessPanel {
    /// `manifest`'s program in `dir`, not started; `host` is the name it is told it runs in, `trust` where the person's
    /// yes is kept.
    pub fn new(
        manifest: ProcessManifest,
        dir: PathBuf,
        host: impl Into<String>,
        trust: Arc<dyn TrustStore>,
    ) -> ProcessPanel {
        let handle = spawn_lazy(&manifest, &dir);
        let shown = Shown::new(&manifest);
        ProcessPanel {
            manifest: Arc::new(manifest),
            dir,
            host: host.into(),
            handle,
            shown,
            pump: None,
            drawn: None,
            may_start: true,
            open: None,
            sent: HashMap::new(),
            reduced_motion: None,
            trust,
            gate: Gate::Unchecked,
            generation: 0,
            log: LogGate::new(),
            breach: None,
            restarts: Restarts::default(),
            rest: None,
        }
    }

    /// Whether the page asks the person to trust the program (nothing of it shows and nothing runs meanwhile).
    pub fn asking(&self) -> bool {
        matches!(self.gate, Gate::Asking(_))
    }

    /// Asks the program to exit for the app's quit (its stdin closes); the host waits with
    /// [`super::finish_stopping`] and kills what remains.
    pub fn begin_stop(&mut self) -> Option<Stopping> {
        self.generation += 1;
        self.pump = None;
        self.rest = None;
        self.handle.begin_stop()
    }

    pub fn manifest(&self) -> &ProcessManifest {
        &self.manifest
    }

    /// What it shows now.
    pub fn shown(&self) -> &Shown<Arc<RenderImage>> {
        &self.shown
    }

    pub fn is_running(&self) -> bool {
        self.handle.is_running()
    }

    /// Every word page `panel` draws, in reading order.
    pub fn words(&self, panel: &str) -> Vec<String> {
        match &self.gate {
            Gate::Asking(_) => prompt_words(&self.manifest),
            Gate::Refused(problems) => refused_words(&self.manifest, problems),
            Gate::Unchecked | Gate::Trusted(_) => self.shown.words(panel),
        }
    }

    /// The host opened page `panel` (a page change): the program may start again, and a running one hears it.
    pub fn opened(&mut self, panel: &str) {
        self.may_start = true;
        if self.open.as_deref() != Some(panel) {
            self.open = Some(panel.to_string());
            self.restarts.reset();
            if self.handle.is_running() {
                let _ = self.handle.send(wire::panel_open(panel));
            }
        }
    }

    /// The host left page `panel`: the program hears it, then stops (its stdin closes; its group is killed after the
    /// grace), and everything it showed goes. It starts again when one of its pages opens.
    pub fn closed(&mut self, panel: &str, cx: &mut Context<Self>) {
        if self.open.as_deref() != Some(panel) {
            return;
        }
        self.open = None;
        self.rest = None;
        if self.handle.is_running() {
            let _ = self.handle.send(wire::panel_close(panel));
            self.handle.stop();
            self.generation += 1;
            self.pump = None;
            for frame in self.shown.on_exit_clear(true, Some(0), "") {
                cx.drop_image(frame, None);
            }
            cx.notify();
        }
    }

    /// The host draws page `panel` from `input` this frame: the program starts if it may, hears every feed of the page
    /// whose answer changed, and the page is drawn in the host's colors and type.
    pub fn drawing(&mut self, panel: &str, input: &Input<'_>, cx: &mut Context<Self>) {
        if self.open.is_none() {
            self.open = Some(panel.to_string());
        }
        if !self.handle.is_running() && self.may_start {
            self.try_start(panel, input.tones, input.reduced_motion, cx);
        }
        if self.handle.is_running() {
            if self.reduced_motion != Some(input.reduced_motion) {
                if self.reduced_motion.is_some() {
                    let _ = self.handle.send(wire::reduced_motion(input.reduced_motion));
                }
                self.reduced_motion = Some(input.reduced_motion);
            }
            let feeds = self
                .manifest
                .panel(panel)
                .map(|p| p.feeds.clone())
                .unwrap_or_default();
            for name in feeds {
                let Some(value) = input.value(&name) else {
                    continue;
                };
                let line = wire::feed(&name, value);
                let now = match input.stamp(&name) {
                    Some(stamp) => Sent::Stamp(stamp),
                    None => Sent::Line(line.clone()),
                };
                if self.sent.get(&name) != Some(&now) {
                    let _ = self.handle.send(line);
                    self.sent.insert(name, now);
                }
            }
        }
        self.drawn = Some(Drawn {
            panel: panel.to_string(),
            tones: input.tones,
            fonts: input.fonts.clone(),
            reduced_motion: input.reduced_motion,
        });
    }

    /// The folder checked, then the person's trust: a refused folder never starts, an untrusted program asks.
    fn try_start(
        &mut self,
        panel: &str,
        tones: Tones,
        reduced_motion: bool,
        cx: &mut Context<Self>,
    ) {
        self.may_start = false;
        let problems = check_permissions(&self.dir, &self.manifest);
        if !problems.is_empty() {
            self.gate = Gate::Refused(problems);
            return;
        }
        match fingerprint(&self.dir, &self.manifest) {
            Err(why) => self.gate = Gate::Refused(vec![why]),
            Ok(now) if self.trust.trusted(&self.manifest.id, &now) => {
                self.gate = Gate::Trusted(now);
                self.start(panel, tones, reduced_motion, cx);
            }
            Ok(now) => self.gate = Gate::Asking(now),
        }
    }

    /// The person pressed the trust button: kept (as the program is now) and started.
    fn trust_and_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Gate::Asking(asked) = &self.gate else {
            return;
        };
        let asked = asked.clone();
        // The folder may have changed hands or modes while the card was up.
        let problems = check_permissions(&self.dir, &self.manifest);
        if !problems.is_empty() {
            self.gate = Gate::Refused(problems);
            cx.notify();
            return;
        }
        match fingerprint(&self.dir, &self.manifest) {
            // It changed while the card was up: ask about what is there now.
            Ok(now) if now != asked => self.gate = Gate::Asking(now),
            Ok(now) => {
                self.trust.trust(&self.manifest.id, &now);
                self.gate = Gate::Trusted(now);
                if let Some(drawn) = &self.drawn {
                    let (panel, tones, rm) =
                        (drawn.panel.clone(), drawn.tones, drawn.reduced_motion);
                    self.start(&panel, tones, rm, cx);
                }
            }
            Err(why) => self.gate = Gate::Refused(vec![why]),
        }
        cx.notify();
        // The host draws again, so the page's feeds are sent at once.
        window.refresh();
    }

    fn start(&mut self, panel: &str, tones: Tones, reduced_motion: bool, cx: &mut Context<Self>) {
        self.may_start = false;
        let hello = wire::initialize(
            &self.host,
            &self.manifest.id,
            &self.dir,
            reduced_motion,
            &tone_hexes(&tones),
        );
        match self.handle.start(hello) {
            Ok(Some(events)) => {
                self.generation += 1;
                let generation = self.generation;
                self.shown.started();
                self.sent.clear();
                self.reduced_motion = Some(reduced_motion);
                let _ = self.handle.send(wire::panel_open(panel));
                self.pump = Some(cx.spawn(async move |this, cx| {
                    let mut wakes = WakeGate::default();
                    while let Ok(first) = events.recv().await {
                        let mut batch = vec![first];
                        while batch.len() < MAX_MESSAGES_PER_UPDATE {
                            match events.try_recv() {
                                Ok(event) => batch.push(event),
                                Err(_) => break,
                            }
                        }
                        if this
                            .update(cx, |p, cx| {
                                if p.generation == generation {
                                    p.apply(batch, cx);
                                }
                            })
                            .is_err()
                        {
                            return;
                        }
                        // At most four wakes a second; what arrives meanwhile waits for the next batch.
                        wakes.woke(Instant::now());
                        let wait = wakes.wait(Instant::now());
                        if !wait.is_zero() {
                            cx.background_executor().timer(wait).await;
                        }
                    }
                }));
            }
            Ok(None) => {}
            Err(why) => self.shown.could_not_start(&why),
        }
    }

    /// One batch from the program, applied; one notify when anything shown changed. The program stopped with an error
    /// or over a limit while its page is open: it rests, then starts again, until [`super::MAX_RESTARTS`] restarts were
    /// made; then it stays stopped until one of its pages opens anew.
    fn rest_then_restart(&mut self, cx: &mut Context<Self>) {
        let mut said = self
            .shown
            .notice()
            .map(|n| n.text.trim_end().to_string())
            .unwrap_or_default();
        if !said.is_empty() && !said.ends_with(['.', '!', '?']) {
            said.push('.');
        }
        let Some(rest) = self.restarts.next_rest() else {
            self.shown.note(
                &format!(
                    "{said} It stopped {} times, so it stays stopped until its page opens again.",
                    self.restarts.done() + 1
                ),
                Tone::Bad,
            );
            return;
        };
        self.shown.note(
            &format!("{said} It starts again in {} s.", rest.as_secs()),
            Tone::Warn,
        );
        let generation = self.generation;
        self.rest = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(rest).await;
            let _ = this.update(cx, |p, cx| {
                let still = p.generation == generation && p.open.is_some();
                if still
                    && !p.handle.is_running()
                    && matches!(p.gate, Gate::Trusted(_))
                    && let Some(drawn) = &p.drawn
                {
                    let (panel, tones, rm) =
                        (drawn.panel.clone(), drawn.tones, drawn.reduced_motion);
                    p.start(&panel, tones, rm, cx);
                    // The host draws again, so the page's feeds are sent at once.
                    cx.refresh_windows();
                }
                cx.notify();
            });
        }));
    }

    fn apply(&mut self, batch: Vec<Event>, cx: &mut Context<Self>) {
        let mut changed = false;
        let id = self.manifest.id.clone();
        for event in batch {
            match event {
                Event::Out(Out::Log { message }) => self.log.line(&id, &message),
                Event::Out(out) => changed |= self.shown.apply(out),
                Event::Frame { view_id } => match self.handle.take_frame(&view_id) {
                    Some(Ok(picture)) => {
                        let Some(frame) =
                            image::RgbaImage::from_raw(picture.width, picture.height, picture.bgra)
                        else {
                            continue;
                        };
                        let texture = Arc::new(RenderImage::new(vec![image::Frame::new(frame)]));
                        if let Ok(previous) = self.shown.set_frame(&view_id, texture) {
                            // The replaced frame's texture leaves every window's atlas (a stream would fill it).
                            if let Some(previous) = previous {
                                cx.drop_image(previous, None);
                            }
                            changed = true;
                        }
                    }
                    Some(Err(why)) => self
                        .log
                        .line(&id, &format!("a frame for {view_id:?} dropped: {why}")),
                    None => {}
                },
                Event::Malformed(line) => self.log.line(&id, &format!("not a message: {line}")),
                Event::Limit(over) => {
                    self.log.line(&id, &format!("over its limit: {over:?}"));
                    self.breach = Some(over);
                }
                Event::Exited {
                    success,
                    code,
                    stderr_tail,
                } => {
                    self.handle.exited();
                    for frame in self.shown.on_exit_clear(success, code, &stderr_tail) {
                        cx.drop_image(frame, None);
                    }
                    self.log.line(&id, &format!("exited ({code:?})"));
                    let over = self.breach.take();
                    if let Some(over) = over {
                        self.shown.note(&over.words(&self.manifest.name), Tone::Bad);
                    }
                    // A crash or a limit while the page is open rests, then starts again. A profile the kernel
                    // refuses never got here (it fails the start), so nothing the program says decides it.
                    if super::supervise::restarts_after(success, over.is_some())
                        && self.open.is_some()
                    {
                        self.rest_then_restart(cx);
                    }
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }
}

/// What a refused page says: why, and how to fix it.
fn refused_words(manifest: &ProcessManifest, problems: &[String]) -> Vec<String> {
    let mut out = vec![format!("{} does not start:", manifest.name)];
    out.extend(problems.iter().map(|p| clean(p)));
    out
}

fn tone_color(tones: &Tones, tone: Tone) -> Rgba {
    match tone {
        Tone::Plain => tones.text,
        Tone::Good => tones.good,
        Tone::Warn => tones.warn,
        Tone::Bad => tones.bad,
        Tone::Info => tones.info,
    }
}

impl ProcessPanel {
    /// The card that asks the person to trust the program (or says why it does not start).
    fn gate_card(
        &self,
        tones: &Tones,
        fonts: &Fonts,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.manifest.id.clone();
        let (words, asking) = match &self.gate {
            Gate::Asking(_) => (prompt_words(&self.manifest), true),
            Gate::Refused(problems) => (refused_words(&self.manifest, problems), false),
            Gate::Unchecked | Gate::Trusted(_) => return None,
        };
        let lines = if asking {
            &words[..words.len() - 1]
        } else {
            &words[..]
        };
        let card = named(format!("{id}-trust"), Role::Group, "Trust this program")
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(16.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(if asking { tones.warn } else { tones.bad })
            .bg(tones.sunken)
            .text_size(px(fonts.body))
            .text_color(tones.text)
            .children(lines.iter().enumerate().map(|(i, line)| {
                let el = div().child(line.clone());
                if i == 0 {
                    el.text_color(tones.strong)
                        .font_weight(FontWeight::SEMIBOLD)
                } else {
                    el
                }
            }));
        let card = if asking {
            card.child(
                named(format!("{id}-trust-button"), Role::Button, TRUST_BUTTON)
                    .focusable()
                    .tab_stop(true)
                    .mt(px(4.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(tones.edge)
                    .bg(tones.raised)
                    .text_color(tones.strong)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.trust_and_start(window, cx)))
                    .child(TRUST_BUTTON),
            )
        } else {
            card
        };
        Some(card.into_any_element())
    }

    /// Page `panel` drawn in `tones` and `fonts`.
    pub fn body(
        &self,
        panel: &str,
        tones: &Tones,
        fonts: &Fonts,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(card) = self.gate_card(tones, fonts, cx) {
            return card;
        }
        let id = self.manifest.id.clone();
        let card = |key: &str, name: String| {
            named(format!("{id}-{key}"), Role::Group, name)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(16.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(tones.edge)
                .bg(tones.sunken)
        };
        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .text_size(px(fonts.body))
            .text_color(tones.text);
        let statuses: Vec<_> = self.shown.statuses(panel).collect();
        if !statuses.is_empty() {
            page = page.child(
                card("status", "Status".into()).children(statuses.into_iter().map(|line| {
                    let words = line.text.clone().unwrap_or_else(|| WAITING.into());
                    let color = if line.text.is_some() {
                        tone_color(tones, line.tone)
                    } else {
                        tones.muted
                    };
                    named(
                        format!("{id}-status-{}", line.id),
                        Role::Status,
                        line.label.clone(),
                    )
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().size(px(8.0)).rounded(px(4.0)).bg(color))
                    .child(div().text_color(tones.soft).child(line.label.clone()))
                    .child(
                        div()
                            .text_color(tones.strong)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(words),
                    )
                })),
            );
        }
        for view in self.shown.views(panel) {
            let spec = &view.spec;
            let (w, h) = (spec.width as f32, spec.height as f32);
            let frame = div()
                .w_full()
                .max_w(px(w))
                .aspect_ratio(w / h)
                .rounded(px(6.0))
                .overflow_hidden()
                .bg(tones.ground);
            let frame = match &view.frame {
                Some(texture) => frame.child(
                    img(texture.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
                None => frame
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(tones.muted)
                    .child(NO_PICTURE),
            };
            page = page.child(
                card(&format!("view-{}", spec.id), spec.title.clone())
                    .child(
                        div()
                            .text_size(px(fonts.heading))
                            .text_color(tones.strong)
                            .child(spec.title.clone()),
                    )
                    .child(
                        named(
                            format!("{id}-picture-{}", spec.id),
                            Role::Image,
                            spec.title.clone(),
                        )
                        .child(frame),
                    ),
            );
        }
        for table in self.shown.tables(panel) {
            let mut c = card(&format!("table-{}", table.id), table.title.clone());
            if !table.title.is_empty() {
                c = c.child(
                    div()
                        .text_size(px(fonts.heading))
                        .text_color(tones.strong)
                        .child(table.title.clone()),
                );
            }
            page = page.child(c.children(table.rows.iter().map(|row| {
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .gap(px(12.0))
                    .py(px(4.0))
                    .border_t_1()
                    .border_color(tones.line)
                    .child(div().text_color(tones.soft).child(row.label.clone()))
                    .child(
                        div()
                            .text_color(tone_color(tones, row.tone))
                            .child(row.value.clone()),
                    )
            })));
        }
        if let Some(notice) = self.shown.notice() {
            page = page.child(
                named(format!("{id}-notice"), Role::Status, "Notice")
                    .text_color(tone_color(tones, notice.tone))
                    .child(notice.text.clone()),
            );
        }
        page.child(
            div()
                .text_size(px(fonts.small))
                .text_color(tones.muted)
                .child(self.shown.run_line()),
        )
        .into_any_element()
    }
}

impl Render for ProcessPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(drawn) = &self.drawn else {
            return div().into_any_element();
        };
        let (panel, tones, fonts) = (drawn.panel.clone(), drawn.tones, drawn.fonts.clone());
        self.body(&panel, &tones, &fonts, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_programs_log_line_loses_its_control_characters_and_its_length() {
        assert_eq!(
            clean("a\u{1b}[31mred\u{7}\nforged line\r"),
            "a[31mredforged line"
        );
        assert_eq!(clean(&"x".repeat(500)).len(), 200);
    }

    #[test]
    fn the_log_holds_lines_past_the_minutes_budget() {
        let mut log = LogGate::new();
        for _ in 0..(LOG_LINES_PER_MINUTE + 7) {
            log.line("sky", "hello");
        }
        assert_eq!((log.lines, log.held), (LOG_LINES_PER_MINUTE, 7));
    }
}
