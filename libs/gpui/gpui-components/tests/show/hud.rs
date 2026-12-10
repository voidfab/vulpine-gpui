//! The show's HUD: a window of its own process beside the row's windows, so no count a row takes (copywatch, wakeups,
//! frames, live windows) ever includes it. An Accessory app that never takes focus or clicks.
//!
//! The row's process starts it (`Hud::start`: this same test binary with `VULPINE_SHOW_HUD=<test>`) and writes one
//! JSON line at a time on its stdin: `case`, `step` (with a hold the HUD counts down), `measures` (each live number
//! formatted with its unit), `stamp` (PASS, FAIL, BLOCKED or INVALID, and why), `report` and `quit`. The HUD draws
//! every text run through [`label`], which shapes it, paints it where its alignment puts it and records where: after
//! every frame the five text properties (`checks::TEXT_PROPERTIES`) are evaluated on what was painted. Its first
//! frame also paints a canary card (invisible ink): a bleeding run, two overlapping runs, a mis-centred run, a
//! badly formatted number and a lower-case stamp, which must each be reported, or the run is INVALID. `report`
//! (and `quit`) answer on stdout with both records.

#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use vulpine_gpui_components::gpui::{
    self, canvas, div, point, px, size, App, AppContext, Bounds, Context, FontWeight, IntoElement,
    ParentElement, Pixels, Render, SharedString, Styled, TextAlign, TextRun, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};
use vulpine_gpui_components::theme::{self, rgb};

use super::checks::{self, Align, LabelBox, Props, Rect, Role};
use super::rows;

/// The variable that makes a test binary the HUD; its value names the row.
pub const HUD_ENV: &str = "VULPINE_SHOW_HUD";
pub const HUD_W: f32 = 480.0;
pub const HUD_H: f32 = 720.0;
/// The strip along the bottom of the screen, for a row whose windows take the rest of it.
pub const STRIP_W: f32 = 1360.0;
pub const STRIP_H: f32 = 260.0;
/// A live number's name box and the gap before its value.
const NAME_W: f32 = 124.0;
const NAME_GAP: f32 = 12.0;
const PAD: f32 = 20.0;
/// The type scale (checks::TYPE_SCALE): stamp, title, heading, body, data, small.
const STAMP: f32 = 34.0;
const TITLE: f32 = 24.0;
const HEADING: f32 = 17.0;
const BODY: f32 = 15.0;
const DATA: f32 = 14.0;
const SMALL: f32 = 12.0;
/// The HUD draws while a countdown runs, this often.
const TICK: Duration = Duration::from_millis(33);

// ---------------------------------------------------------------- the row's side

/// The row's handle on its HUD. Inert (every call does nothing) when the show is off.
pub struct Hud {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    replies: Option<mpsc::Receiver<Value>>,
}

impl Hud {
    pub fn off() -> Hud {
        Hud {
            child: None,
            stdin: None,
            replies: None,
        }
    }

    /// Starts the HUD for `test` at the right of the screen: this binary again, as the HUD.
    pub fn start(test: &str, mode: &str) -> Hud {
        let Ok(exe) = std::env::current_exe() else {
            return Hud::off();
        };
        let spawned = Command::new(exe)
            .env(HUD_ENV, test)
            .env_remove("DYLD_INSERT_LIBRARIES")
            .env_remove("VULPINE_SURFACE3D_CHILD")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn();
        let Ok(mut child) = spawned else {
            eprintln!("show: the HUD did not start");
            return Hud::off();
        };
        let stdin = child.stdin.take();
        let (tx, rx) = mpsc::channel();
        if let Some(out) = child.stdout.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        let _ = tx.send(v);
                    }
                }
            });
        }
        let mut hud = Hud {
            child: Some(child),
            stdin,
            replies: Some(rx),
        };
        hud.send(json!({"row": test, "mode": mode}));
        hud
    }

    pub fn on(&self) -> bool {
        self.stdin.is_some()
    }

    pub fn send(&mut self, v: Value) {
        if let Some(stdin) = self.stdin.as_mut()
            && writeln!(stdin, "{v}").and_then(|()| stdin.flush()).is_err()
        {
            self.stdin = None;
        }
    }

    /// A case of the row: its place, its name and what it does.
    pub fn case(&mut self, n: usize, of: usize, name: &str, words: &str) {
        self.send(json!({"case": {"n": n, "of": of, "name": name, "words": words}}));
    }

    /// A step of the case, held for `hold_s` (the HUD counts it down).
    pub fn step(&mut self, n: usize, of: usize, words: &str, hold_s: f64) {
        self.send(json!({"step": {"n": n, "of": of, "words": words, "hold_s": hold_s}}));
    }

    /// Live numbers by the row's measure names, each already formatted with its unit.
    pub fn measures(&mut self, values: &[(&str, String)]) {
        let map: serde_json::Map<String, Value> = values
            .iter()
            .map(|(k, v)| (k.to_string(), json!(v)))
            .collect();
        self.send(json!({ "measures": map }));
    }

    pub fn stamp(&mut self, stamp: &str, why: &[String]) {
        self.send(json!({"stamp": stamp, "why": why}));
    }

    fn reply(&mut self, wait: Duration) -> Option<(Props, Props)> {
        let rx = self.replies.as_ref()?;
        let until = Instant::now() + wait;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(v) if v.get("report").is_some() => {
                    return Some((
                        Props::from_json(&v["report"]["run"]),
                        Props::from_json(&v["report"]["canary"]),
                    ));
                }
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        None
    }

    /// The text properties so far: (the run's, the canary's). None when the HUD is off or did not answer.
    pub fn report(&mut self) -> Option<(Props, Props)> {
        if !self.on() {
            return None;
        }
        self.send(json!("report"));
        self.reply(Duration::from_secs(3))
    }

    /// Holds the last picture (the stamp) for `hold`, quits the HUD and returns its final record.
    pub fn finish(mut self, hold: Duration) -> Option<(Props, Props)> {
        if !self.on() {
            return None;
        }
        std::thread::sleep(hold);
        self.send(json!("quit"));
        let last = self.reply(Duration::from_secs(3));
        self.stdin = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
        last
    }
}

impl Drop for Hud {
    fn drop(&mut self) {
        self.stdin = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// ---------------------------------------------------------------- the checked text run

/// What one frame painted: its containers and its runs.
#[derive(Default)]
pub struct Painted {
    pub containers: BTreeMap<String, Rect>,
    pub labels: Vec<LabelBox>,
}

pub type Registry = Rc<RefCell<Painted>>;

fn rect(b: Bounds<Pixels>) -> Rect {
    Rect {
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        w: f32::from(b.size.width),
        h: f32::from(b.size.height),
    }
}

/// The line height for a size on the scale.
fn line(size: f32) -> f32 {
    (size * 1.35).round()
}

fn face(role: Role, size: f32) -> gpui::Font {
    let mono = matches!(role, Role::Measure | Role::Kicker);
    let mut f = gpui::font(if mono { theme::MONO } else { theme::SANS });
    if matches!(role, Role::Stamp | Role::Title) || size >= TITLE {
        f.weight = FontWeight::BOLD;
    }
    f
}

/// One checked text run.
#[derive(Clone)]
pub struct Text {
    pub id: String,
    pub container: String,
    pub text: String,
    pub role: Role,
    pub align: Align,
    pub size: f32,
    pub color: u32,
    pub live: bool,
    /// The canary only: ink this far right of where its alignment puts it.
    pub plant_dx: f32,
    /// The canary only: invisible ink.
    pub hidden: bool,
}

impl Text {
    pub fn new(id: &str, container: &str, text: impl Into<String>, role: Role, size: f32) -> Text {
        Text {
            id: id.into(),
            container: container.into(),
            text: text.into(),
            role,
            align: Align::Start,
            size,
            color: theme::SLATE_200,
            live: false,
            plant_dx: 0.0,
            hidden: false,
        }
    }

    pub fn align(mut self, align: Align) -> Text {
        self.align = align;
        self
    }

    pub fn color(mut self, hex: u32) -> Text {
        self.color = hex;
        self
    }

    pub fn live(mut self) -> Text {
        self.live = true;
        self
    }
}

/// The element: a box one line tall (its width from the layout) whose run is shaped, painted and recorded.
pub fn label(reg: &Registry, t: Text) -> impl IntoElement {
    let reg = reg.clone();
    let h = line(t.size);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let font = face(t.role, t.size);
            let mut ink = rgb(t.color);
            if t.hidden {
                ink.a = 0.0;
            }
            let run = TextRun {
                len: t.text.len(),
                font,
                color: ink.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(
                SharedString::from(t.text.clone()),
                px(t.size),
                &[run],
                None,
            );
            let slot = rect(bounds);
            let mut placed = checks::place(slot, f32::from(shaped.width()), h, t.align);
            placed.x += t.plant_dx;
            let _ = shaped.paint(
                point(px(placed.x), px(placed.y)),
                px(h),
                TextAlign::Left,
                None,
                window,
                cx,
            );
            reg.borrow_mut().labels.push(LabelBox {
                id: t.id.clone(),
                container: t.container.clone(),
                text: t.text.clone(),
                role: t.role,
                align: t.align,
                slot,
                ink: placed,
                size: t.size,
                tabular: matches!(t.role, Role::Measure | Role::Kicker),
                live: t.live,
            });
        },
    )
    .w_full()
    .h(px(h))
}

/// A container's bounds, recorded: put it inside the container (made `relative`) as its first child.
pub fn container(reg: &Registry, id: &str) -> impl IntoElement {
    let reg = reg.clone();
    let id = id.to_string();
    canvas(
        |_, _, _| {},
        move |bounds, (), _, _| {
            reg.borrow_mut().containers.insert(id.clone(), rect(bounds));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Greedy word wrap of `text` to `width` px at `size` in `role`'s face.
/// A run's shaped width at `size` in `role`'s face.
pub fn measure(window: &Window, text: &str, role: Role, size: f32) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: face(role, size),
        color: rgb(theme::SLATE_200).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        window
            .text_system()
            .shape_line(SharedString::from(text.to_string()), px(size), &[run], None)
            .width(),
    )
}

/// Greedy word wrap of `text` to `width` px at `size` in `role`'s face (`checks::wrap_with`).
pub fn wrap(window: &Window, text: &str, role: Role, size: f32, width: f32) -> Vec<String> {
    checks::wrap_with(text, width, |s| measure(window, s, role, size))
}

// ---------------------------------------------------------------- the HUD's side

struct Step {
    n: u64,
    of: u64,
    words: String,
    hold_s: f64,
    since: Instant,
}

pub struct HudView {
    reg: Registry,
    test: String,
    reel: bool,
    case: Option<Value>,
    step: Option<Step>,
    measures: BTreeMap<String, String>,
    stamp: Option<(String, Vec<String>)>,
    run: Props,
    canary: Props,
    /// The canary card is painted on the first frame, judged on the next, then gone.
    canary_state: u8,
    state_name: String,
}

fn stamp_colors(stamp: &str) -> (u32, u32) {
    match stamp {
        "PASS" => (theme::EMERALD_300, theme::EMERALD_950),
        "FAIL" => (theme::ROSE_300, theme::ROSE_950),
        "BLOCKED" | "INVALID" => (theme::AMBER_300, theme::AMBER_950),
        _ => (theme::SLATE_300, theme::SLATE_800),
    }
}

impl HudView {
    fn new(test: &str) -> HudView {
        HudView {
            reg: Rc::new(RefCell::new(Painted::default())),
            test: test.to_string(),
            reel: false,
            case: None,
            step: None,
            measures: BTreeMap::new(),
            stamp: None,
            run: Props::default(),
            canary: Props::default(),
            canary_state: 0,
            state_name: "opening".into(),
        }
    }

    /// Judges what the last frame painted (every frame is a state).
    fn judge_painted(&mut self) {
        let painted = std::mem::take(&mut *self.reg.borrow_mut());
        if painted.labels.is_empty() {
            return;
        }
        let (planted, real): (Vec<LabelBox>, Vec<LabelBox>) = painted
            .labels
            .into_iter()
            .partition(|l| l.container == "canary");
        if !planted.is_empty() {
            checks::eval_text(
                &mut self.canary,
                "canary card",
                &planted,
                &painted.containers,
            );
            self.canary_state = 2;
        }
        checks::eval_text(&mut self.run, &self.state_name, &real, &painted.containers);
    }

    fn report(&mut self) -> Value {
        self.judge_painted();
        json!({"report": {"run": self.run.to_json(), "canary": self.canary.to_json()}})
    }

    /// One line from the row. False on `quit`.
    fn take(&mut self, v: &Value) -> bool {
        if v == "quit" {
            println!("{}", self.report());
            return false;
        }
        if v == "report" {
            println!("{}", self.report());
            return true;
        }
        if let Some(mode) = v["mode"].as_str() {
            self.reel = mode == "reel";
        }
        if let Some(c) = v.get("case") {
            self.case = Some(c.clone());
            self.step = None;
            self.measures.clear();
            self.stamp = None;
            self.state_name = format!("case {}", c["name"].as_str().unwrap_or("?"));
        }
        if let Some(s) = v.get("step") {
            self.step = Some(Step {
                n: s["n"].as_u64().unwrap_or(0),
                of: s["of"].as_u64().unwrap_or(0),
                words: s["words"].as_str().unwrap_or("").to_string(),
                hold_s: s["hold_s"].as_f64().unwrap_or(0.0),
                since: Instant::now(),
            });
            self.state_name = format!(
                "{} step {}",
                self.case
                    .as_ref()
                    .and_then(|c| c["name"].as_str())
                    .unwrap_or("row"),
                s["n"]
            );
        }
        if let Some(m) = v["measures"].as_object() {
            for (k, val) in m {
                self.measures
                    .insert(k.clone(), val.as_str().unwrap_or("").to_string());
            }
        }
        if let Some(s) = v["stamp"].as_str() {
            let why = v["why"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|w| w.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            self.stamp = Some((s.to_string(), why));
            self.state_name = format!("stamp {s}");
        }
        true
    }

    fn counting(&self) -> bool {
        self.step
            .as_ref()
            .is_some_and(|s| s.hold_s > 0.0 && s.since.elapsed().as_secs_f64() < s.hold_s + 0.1)
    }

    /// The canary card: one planted defect for each text property, in invisible ink.
    fn canary_card(&self) -> impl IntoElement {
        let reg = &self.reg;
        let hidden = |mut t: Text| {
            t.hidden = true;
            t
        };
        let mut off_centre = Text::new("canary-centre", "canary", "Off centre", Role::Note, BODY)
            .align(Align::Center);
        off_centre.plant_dx = 9.0;
        div()
            .absolute()
            .top_0()
            .left_0()
            .w(px(200.0))
            .h(px(160.0))
            .flex()
            .flex_col()
            .child(container(reg, "canary"))
            .child(div().w(px(40.0)).child(label(
                reg,
                hidden(Text::new(
                    "canary-bleed",
                    "canary",
                    "A run far too long for its box",
                    Role::Note,
                    BODY,
                )),
            )))
            .child(
                div()
                    .relative()
                    .h(px(line(BODY)))
                    .child(div().absolute().top_0().left_0().w_full().child(label(
                        reg,
                        hidden(Text::new("canary-a", "canary", "Overlap", Role::Note, BODY)),
                    )))
                    .child(div().absolute().top_0().left_0().w_full().child(label(
                        reg,
                        hidden(Text::new("canary-b", "canary", "Overlap", Role::Note, BODY)),
                    ))),
            )
            .child(label(reg, hidden(off_centre)))
            .child(label(
                reg,
                hidden(Text::new(
                    "canary-number",
                    "canary",
                    "12.3456pt",
                    Role::Measure,
                    DATA,
                )),
            ))
            .child(label(
                reg,
                hidden(Text::new(
                    "canary-stamp",
                    "canary",
                    "pass",
                    Role::Stamp,
                    STAMP,
                )),
            ))
    }

    /// The row's name and claim.
    fn head(&self, window: &Window, inner: f32) -> gpui::Div {
        let reg = &self.reg;
        let kicker = format!(
            "NATIVE GATE · {}",
            self.test.replace('_', " ").to_uppercase()
        );
        let kicker = if super::planted("text-case") {
            kicker.to_lowercase()
        } else {
            kicker
        };
        let mut col = div().flex().flex_col().gap(px(6.0)).child(
            div()
                .relative()
                .h(px(line(SMALL)))
                .child(
                    div().absolute().top_0().left_0().w_full().child(label(
                        reg,
                        Text::new("kicker", "hud", kicker.clone(), Role::Kicker, SMALL)
                            .color(theme::EMERALD_300),
                    )),
                )
                .children(super::planted("text-overlap").then(|| {
                    div().absolute().top_0().left_0().w_full().child(label(
                        reg,
                        Text::new("kicker-twin", "hud", kicker, Role::Kicker, SMALL)
                            .color(theme::EMERALD_300),
                    ))
                })),
        );
        if let Some(row) = rows::row(&self.test) {
            for (i, l) in wrap(window, row.title, Role::Title, TITLE, inner)
                .into_iter()
                .enumerate()
            {
                col = col.child(label(
                    reg,
                    Text::new(
                        &format!("title-{i}"),
                        "hud",
                        l,
                        // a wrapped line goes on mid-sentence
                        if i == 0 { Role::Title } else { Role::Note },
                        TITLE,
                    )
                    .color(theme::SLATE_100),
                ));
            }
            for (i, l) in wrap(window, row.claim, Role::Claim, HEADING, inner)
                .into_iter()
                .enumerate()
            {
                col = col.child(label(
                    reg,
                    Text::new(
                        &format!("claim-{i}"),
                        "hud",
                        l,
                        // a wrapped line goes on mid-sentence
                        if i == 0 { Role::Claim } else { Role::Note },
                        HEADING,
                    )
                    .color(theme::SLATE_200),
                ));
            }
        }
        col
    }

    /// The case, its step and the step's countdown.
    fn progress(&self, window: &Window, inner: f32) -> gpui::Div {
        let reg = &self.reg;
        let mut col = div().flex().flex_col().gap(px(6.0));
        if let Some(c) = &self.case {
            let head = format!(
                "CASE {} OF {} · {}",
                c["n"],
                c["of"],
                c["name"].as_str().unwrap_or("").to_uppercase()
            );
            col = col.child(label(
                reg,
                Text::new("case", "hud", head, Role::Kicker, SMALL).color(theme::INDIGO_300),
            ));
            for (i, l) in wrap(
                window,
                c["words"].as_str().unwrap_or(""),
                Role::Note,
                BODY,
                inner,
            )
            .into_iter()
            .enumerate()
            {
                col = col.child(label(
                    reg,
                    Text::new(&format!("case-words-{i}"), "hud", l, Role::Note, BODY),
                ));
            }
        }
        if let Some(s) = &self.step {
            let step = format!("Step {} of {} · {}", s.n, s.of, s.words);
            for (i, l) in wrap(window, &step, Role::Measure, DATA, inner)
                .into_iter()
                .enumerate()
            {
                col = col.child(label(
                    reg,
                    Text::new(&format!("step-{i}"), "hud", l, Role::Measure, DATA)
                        .color(theme::SKY_300)
                        .live(),
                ));
            }
            if s.hold_s > 0.0 {
                let left = (s.hold_s - s.since.elapsed().as_secs_f64()).max(0.0);
                let frac = (1.0 - left / s.hold_s).clamp(0.0, 1.0) as f32;
                col = col
                    .child(
                        div()
                            .h(px(6.0))
                            .w_full()
                            .rounded(px(3.0))
                            .bg(rgb(theme::SLATE_800))
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(frac))
                                    .rounded(px(3.0))
                                    .bg(rgb(theme::SKY_300)),
                            ),
                    )
                    .child(label(
                        reg,
                        Text::new(
                            "countdown",
                            "hud",
                            if super::planted("number-format") {
                                format!("{left:.3}s left in this step")
                            } else {
                                format!("{} left in this step", checks::secs(left))
                            },
                            Role::Measure,
                            SMALL,
                        )
                        .color(theme::SLATE_400)
                        .live(),
                    ));
            }
        }
        col
    }

    /// The live numbers with what they mean, the scene's words (in the column) and the stamp.
    fn numbers(&self, window: &Window, inner: f32, strip: bool) -> gpui::Div {
        let reg = &self.reg;
        let mut col = div().flex().flex_col().gap(px(6.0));
        let Some(row) = rows::row(&self.test) else {
            return col;
        };
        for (i, m) in row.measures.iter().enumerate() {
            let value = self
                .measures
                .get(m.name)
                .cloned()
                .unwrap_or_else(|| "waiting".into());
            let name_w = if super::planted("text-bleed") {
                40.0
            } else {
                NAME_W
            };
            // a value too long for the room beside its name goes on lines of its own under it
            let beside = checks::value_beside(
                measure(window, &value, Role::Measure, DATA),
                name_w,
                NAME_GAP,
                inner,
            );
            let name = div().w(px(name_w)).flex_none().child(label(
                reg,
                Text::new(
                    &format!("measure-{i}"),
                    "hud",
                    m.name.to_string(),
                    Role::Note,
                    BODY,
                )
                .color(theme::SLATE_300),
            ));
            let value_label = |id: String, text: String| {
                label(
                    reg,
                    Text::new(&id, "hud", text, Role::Measure, DATA)
                        .align(Align::End)
                        .color(theme::SKY_300)
                        .live(),
                )
            };
            if beside {
                col = col.child(
                    div().flex().flex_row().gap(px(NAME_GAP)).child(name).child(
                        div()
                            .flex_1()
                            .child(value_label(format!("value-{i}"), value)),
                    ),
                );
            } else {
                col = col.child(name);
                for (j, l) in wrap(window, &value, Role::Measure, DATA, inner)
                    .into_iter()
                    .enumerate()
                {
                    col = col.child(value_label(format!("value-{i}-{j}"), l));
                }
            }
            for (j, l) in wrap(window, m.means, Role::Note, SMALL, inner)
                .into_iter()
                .enumerate()
            {
                col = col.child(label(
                    reg,
                    Text::new(&format!("means-{i}-{j}"), "hud", l, Role::Note, SMALL)
                        .color(theme::SLATE_500),
                ));
            }
        }
        // the scene's words give way to the stamp, so the column never grows past its window
        if !strip && self.stamp.is_none() && !self.reel {
            col = col.child(div().h(px(4.0))).child(label(
                reg,
                Text::new("scene-kicker", "hud", "ON SCREEN", Role::Kicker, SMALL)
                    .color(theme::INDIGO_300),
            ));
            for (i, l) in wrap(window, row.scene, Role::Note, BODY, inner)
                .into_iter()
                .enumerate()
            {
                col = col.child(label(
                    reg,
                    Text::new(&format!("scene-{i}"), "hud", l, Role::Note, BODY),
                ));
            }
        }
        let stamp = if self.reel {
            Some(("REEL".to_string(), vec!["Demo run: no verdict".to_string()]))
        } else {
            self.stamp.clone()
        };
        if let Some((s, why)) = stamp {
            let (ink, ground) = stamp_colors(&s);
            col = col.child(
                div()
                    .relative()
                    .mt(px(4.0))
                    .py(px(4.0))
                    .rounded(px(10.0))
                    .border_2()
                    .border_color(rgb(ink))
                    .bg(rgb(ground))
                    .child(container(reg, "stamp"))
                    .child(label(reg, {
                        let mut t = Text::new("stamp", "stamp", s, Role::Stamp, STAMP)
                            .align(Align::Center)
                            .color(ink);
                        if super::planted("text-off-centre") {
                            t.plant_dx = 9.0;
                        }
                        t
                    })),
            );
            let (reasons, lines) = if strip { (1, 1) } else { (3, 2) };
            for (i, w) in why.iter().take(reasons).enumerate() {
                for (j, l) in wrap(window, w, Role::Note, SMALL, inner)
                    .into_iter()
                    .take(lines)
                    .enumerate()
                {
                    col = col.child(label(
                        reg,
                        Text::new(&format!("why-{i}-{j}"), "hud", l, Role::Note, SMALL).color(ink),
                    ));
                }
            }
        }
        col
    }

    fn body(&self, window: &Window) -> impl IntoElement {
        let layout = Layout::of(&self.test);
        let reg = &self.reg;
        if layout.strip {
            let gap = 24.0;
            let inner = (layout.w - 2.0 * PAD - 2.0 - 2.0 * gap) / 3.0;
            return div()
                .relative()
                .flex()
                .flex_row()
                .gap(px(gap))
                .child(container(reg, "hud"))
                .child(
                    div()
                        .w(px(inner))
                        .flex_none()
                        .child(self.head(window, inner)),
                )
                .child(
                    div()
                        .w(px(inner))
                        .flex_none()
                        .child(self.progress(window, inner)),
                )
                .child(
                    div()
                        .w(px(inner))
                        .flex_none()
                        .child(self.numbers(window, inner, true)),
                );
        }
        let inner = layout.w - 2.0 * PAD - 2.0;
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(container(reg, "hud"))
            .child(self.head(window, inner))
            .child(div().h(px(1.0)).w_full().bg(rgb(theme::SLATE_700)))
            .child(self.progress(window, inner))
            .child(div().h(px(4.0)))
            .child(self.numbers(window, inner, false))
    }
}

/// Where the HUD sits: a column at the right of the screen, or (a row whose windows fill the screen) a strip along
/// its bottom.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub strip: bool,
    pub w: f32,
    pub h: f32,
}

impl Layout {
    pub fn of(test: &str) -> Layout {
        if rows::row(test).is_some_and(|r| r.strip) {
            Layout {
                strip: true,
                w: STRIP_W,
                h: STRIP_H,
            }
        } else {
            Layout {
                strip: false,
                w: HUD_W,
                h: HUD_H,
            }
        }
    }

    /// The window's origin on a display `display` points large.
    fn origin(self, display: (f32, f32)) -> (f32, f32) {
        if self.strip {
            (40.0, (display.1 - self.h - 16.0).max(716.0))
        } else {
            ((display.0 - self.w - 16.0).max(940.0), 80.0)
        }
    }
}

impl Render for HudView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.judge_painted();
        let mut ground = rgb(theme::SLATE_950);
        ground.a = 0.97;
        let mut root = div()
            .size_full()
            .relative()
            .bg(ground)
            .rounded(px(16.0))
            .border_1()
            .border_color(rgb(theme::INDIGO_BORDER))
            .p(px(PAD))
            .child(container(&self.reg, "window"));
        if self.canary_state == 0 {
            self.canary_state = 1;
            root = root.child(self.canary_card());
        }
        root.child(self.body(window))
    }
}

/// When this binary was started as a HUD (`VULPINE_SHOW_HUD`), runs it until `quit` and exits; else returns.
pub fn run_if_asked() {
    let Ok(test) = std::env::var(HUD_ENV) else {
        return;
    };
    vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        vulpine_gpui_mac_shell::appkit::accessory();
        let display = cx
            .primary_display()
            .map(|d| d.bounds())
            .map(|b| (f32::from(b.size.width), f32::from(b.size.height)))
            .unwrap_or((1440.0, 900.0));
        let layout = Layout::of(&test);
        let (x, y) = layout.origin(display);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(x), px(y)),
                size: size(px(layout.w), px(layout.h)),
            })),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            show: true,
            is_resizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let _ = vulpine_gpui_mac_shell::appkit::window_number(window, true);
            let view = cx.new(|_| HudView::new(&test));
            let (tx, rx) = mpsc::channel::<Value>();
            std::thread::spawn(move || {
                for line in std::io::stdin().lock().lines() {
                    let Ok(line) = line else { break };
                    if let Ok(v) = serde_json::from_str::<Value>(&line)
                        && tx.send(v).is_err()
                    {
                        return;
                    }
                }
                let _ = tx.send(json!("quit"));
            });
            view.update(cx, |_, cx| {
                cx.spawn_in(window, async move |this, cx| loop {
                    cx.background_executor().timer(TICK).await;
                    let (mut go_on, mut changed) = (true, false);
                    while let Ok(v) = rx.try_recv() {
                        changed = true;
                        go_on = this.update_in(cx, |h, _, _| h.take(&v)).unwrap_or(false);
                        if !go_on {
                            break;
                        }
                    }
                    if !go_on {
                        let _ = cx.update(|_, cx| cx.quit());
                        break;
                    }
                    let _ = this.update_in(cx, |h, _, cx| {
                        if changed || h.counting() || h.canary_state == 1 {
                            cx.notify();
                        }
                    });
                })
                .detach();
            });
            view
        });
        if let Err(e) = opened {
            eprintln!("show HUD: open_window: {e}");
            println!("{}", json!({"report": null}));
            cx.quit();
        }
    });
    std::process::exit(0);
}
