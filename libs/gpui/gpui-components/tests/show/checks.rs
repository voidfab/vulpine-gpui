//! The show's properties: named checks evaluated on every state of a run, each with a planted canary that must be
//! reported or the run is INVALID. The native counterpart of the harness's explore tier (bombadil's `always` properties
//! over Vigil): bombadil cannot drive a GPUI window, so the kit's on-screen rows evaluate these themselves. Pure:
//! numbers and pixels in, findings out.
//!
//! | property             | holds when                                                                          |
//! |----------------------|-------------------------------------------------------------------------------------|
//! | `modelCentred`       | the drawn silhouette's box centre sits within [`CENTRE_TOL`] of the view's centre    |
//! | `modelFillsView`     | the silhouette fills [`FILL_MIN`] to [`FILL_MAX`] of the view and touches no edge   |
//! | `shaderOnOffShown`   | a row that shows a look (lighting, a shader) measured it both off and on            |
//! | `textWithinComponent`| every text run sits inside its label's box, and the box inside its container        |
//! | `textCentred`        | a centred label's text centre is within [`CENTRE_PX`] of its box's centre           |
//! | `noElementOverlap`   | no two text runs in one container intersect                                         |
//! | `numbersFormatted`   | a number carries a spaced unit at that unit's precision; a live number is tabular   |
//! | `textFormatted`      | casing by role, no doubled or edge spaces, and a size on the one type scale         |
//! | `movesWhenPlaying`   | while the model sways, consecutive frames differ (not a frozen clip)                |
//! | `noTeleport`         | the model's centre never jumps more than 0.22 of the view's half-width in a frame   |
//! | `staysInView`        | the model is drawn on every frame of the sway and never reaches the view's edge     |
//!
//! The pixel checks (framing, motion, a perceptual compare) are the kit's library, `vulpine_gpui_components::show_bar`;
//! the motion three follow diorama's per-entity frame recorder (FROZEN / TELEPORT / OFFSCREEN).

#![allow(dead_code)]

use std::collections::BTreeMap;

use serde_json::{json, Value};

pub const MODEL_CENTRED: &str = "modelCentred";
pub const MODEL_FILLS_VIEW: &str = "modelFillsView";
pub const SHADER_ON_OFF_SHOWN: &str = "shaderOnOffShown";
pub const TEXT_WITHIN_COMPONENT: &str = "textWithinComponent";
pub const TEXT_CENTRED: &str = "textCentred";
pub const NO_ELEMENT_OVERLAP: &str = "noElementOverlap";
pub const NUMBERS_FORMATTED: &str = "numbersFormatted";
pub const TEXT_FORMATTED: &str = "textFormatted";
pub use vulpine_gpui_components::show_bar::motion::{
    MOVES_WHEN_PLAYING, NO_TELEPORT, STAYS_IN_VIEW,
};

/// Every property, in the order a receipt lists them.
pub const PROPERTIES: [&str; 11] = [
    MODEL_CENTRED,
    MODEL_FILLS_VIEW,
    SHADER_ON_OFF_SHOWN,
    MOVES_WHEN_PLAYING,
    NO_TELEPORT,
    STAYS_IN_VIEW,
    TEXT_WITHIN_COMPONENT,
    TEXT_CENTRED,
    NO_ELEMENT_OVERLAP,
    NUMBERS_FORMATTED,
    TEXT_FORMATTED,
];

/// The text properties the HUD evaluates on every frame it paints.
pub const TEXT_PROPERTIES: [&str; 5] = [
    TEXT_WITHIN_COMPONENT,
    TEXT_CENTRED,
    NO_ELEMENT_OVERLAP,
    NUMBERS_FORMATTED,
    TEXT_FORMATTED,
];

/// The model properties a row with a model evaluates on every size, look and pose, and over its sway.
pub const MODEL_PROPERTIES: [&str; 6] = [
    MODEL_CENTRED,
    MODEL_FILLS_VIEW,
    SHADER_ON_OFF_SHOWN,
    MOVES_WHEN_PLAYING,
    NO_TELEPORT,
    STAYS_IN_VIEW,
];

/// The silhouette's centre may sit this share of the view's width (height) off its centre.
pub const CENTRE_TOL: f32 = 0.04;
/// The silhouette's larger side must cover at least this share of the view's matching side (not tiny)...
pub const FILL_MIN: f32 = 0.40;
/// ...and at most this share (room around it), touching no edge (not cropped).
pub const FILL_MAX: f32 = 0.92;
/// A centred text run may sit this many pixels off its box's centre.
pub const CENTRE_PX: f32 = 0.75;
/// Layout rounding a text run may pass its box by before it bleeds.
pub const SLACK_PX: f32 = 0.5;
/// The one type scale (points): stamp, title, heading, body, data, small.
pub const TYPE_SCALE: [f32; 6] = [34.0, 24.0, 17.0, 15.0, 14.0, 12.0];

// ---------------------------------------------------------------- the run's record

/// One run's property record: how many states each property was evaluated on, and what failed where.
#[derive(Clone, Debug, Default)]
pub struct Props {
    pub evals: BTreeMap<String, u64>,
    pub fails: BTreeMap<String, Vec<String>>,
}

impl Props {
    /// One property on one state: `Err` is a violation, worded.
    pub fn eval(&mut self, property: &str, state: &str, result: Result<(), String>) {
        *self.evals.entry(property.to_string()).or_default() += 1;
        if let Err(why) = result {
            let fails = self.fails.entry(property.to_string()).or_default();
            // a property failing on every frame says so once a state, and at most 20 times
            if fails.len() < 20 {
                fails.push(format!("{state}: {why}"));
            }
        }
    }

    pub fn failed(&self, property: &str) -> bool {
        self.fails.get(property).is_some_and(|f| !f.is_empty())
    }

    pub fn merge(&mut self, other: &Props) {
        for (k, n) in &other.evals {
            *self.evals.entry(k.clone()).or_default() += n;
        }
        for (k, f) in &other.fails {
            let mine = self.fails.entry(k.clone()).or_default();
            for line in f {
                if mine.len() < 20 {
                    mine.push(line.clone());
                }
            }
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"evals": self.evals, "fails": self.fails})
    }

    pub fn from_json(v: &Value) -> Props {
        let mut p = Props::default();
        if let Some(evals) = v["evals"].as_object() {
            for (k, n) in evals {
                p.evals.insert(k.clone(), n.as_u64().unwrap_or(0));
            }
        }
        if let Some(fails) = v["fails"].as_object() {
            for (k, f) in fails {
                let lines = f
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|l| l.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                p.fails.insert(k.clone(), lines);
            }
        }
        p
    }
}

/// The verdict over a run's properties: `run` evaluated on the real states, `canary` on the planted ones.
/// INVALID when a property's canary reported nothing (the check is blind) or the property was never evaluated;
/// FAIL when a real state broke one; else PASS. Returns (verdict, lines).
pub fn verdict(properties: &[&str], run: &Props, canary: &Props) -> (&'static str, Vec<String>) {
    let mut invalid = Vec::new();
    let mut fails = Vec::new();
    for p in properties {
        if !canary.failed(p) {
            invalid.push(format!(
                "{p}: its planted canary was not reported (the check is blind)"
            ));
        }
        if run.evals.get(*p).copied().unwrap_or(0) == 0 {
            invalid.push(format!("{p}: evaluated on no state"));
        }
        for line in run.fails.get(*p).into_iter().flatten() {
            fails.push(format!("{p}: {line}"));
        }
    }
    if !invalid.is_empty() {
        ("INVALID", invalid.into_iter().chain(fails).collect())
    } else if !fails.is_empty() {
        ("FAIL", fails)
    } else {
        ("PASS", Vec::new())
    }
}

// ---------------------------------------------------------------- the model's framing and motion

// The pixel checks live in the kit's library (`vulpine_gpui_components::show_bar`), shared with a
// host's showcase tiles; these names keep the rows' words.
pub use vulpine_gpui_components::show_bar::framing::Silhouette;
pub use vulpine_gpui_components::show_bar::motion::{
    Limits as MotionLimits, Sample as MotionSample,
};

/// The rows' framing bar, the library's [`vulpine_gpui_components::show_bar::framing::Framing::SHOW`].
const FRAMING: vulpine_gpui_components::show_bar::framing::Framing =
    vulpine_gpui_components::show_bar::framing::Framing {
        centre_tol: CENTRE_TOL,
        fill_min: FILL_MIN,
        fill_max: FILL_MAX,
    };

/// `modelCentred` on one state.
pub fn model_centred(s: &Silhouette) -> Result<(), String> {
    vulpine_gpui_components::show_bar::framing::model_centred(s, &FRAMING)
}

/// `modelFillsView` on one state.
pub fn model_fills_view(s: &Silhouette) -> Result<(), String> {
    vulpine_gpui_components::show_bar::framing::model_fills_view(s, &FRAMING)
}

/// `shaderOnOffShown`: `measured` holds every (look, on) pair a row drew and measured; each look the row declares
/// must appear both off and on.
pub fn shader_on_off_shown(looks: &[&str], measured: &[(String, bool)]) -> Result<(), String> {
    vulpine_gpui_components::show_bar::framing::shader_on_off_shown(looks, measured)
}

/// The three motion properties over one sampled window (diorama's FROZEN / TELEPORT / OFFSCREEN), each evaluated
/// once on `state`.
pub fn eval_motion(props: &mut Props, state: &str, samples: &[MotionSample]) {
    for (name, finding) in
        vulpine_gpui_components::show_bar::motion::evaluate(samples, &MotionLimits::DIORAMA)
    {
        props.eval(name, state, finding);
    }
}

// ---------------------------------------------------------------- text

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, o: &Rect, slack: f32) -> bool {
        o.x >= self.x - slack
            && o.y >= self.y - slack
            && o.x + o.w <= self.x + self.w + slack
            && o.y + o.h <= self.y + self.h + slack
    }

    /// The area two rectangles share.
    pub fn overlap(&self, o: &Rect) -> f32 {
        let w = (self.x + self.w).min(o.x + o.w) - self.x.max(o.x);
        let h = (self.y + self.h).min(o.y + o.h) - self.y.max(o.y);
        if w > 0.0 && h > 0.0 {
            w * h
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// What a label is for: its casing and face follow from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// PASS, FAIL: all capitals.
    Stamp,
    /// A row's name or a heading: starts with a capital.
    Title,
    /// A sentence: starts with a capital.
    Claim,
    /// A small label over a value (STEP, LIVE): all capitals.
    Kicker,
    /// A live measurement: numbers in a tabular face.
    Measure,
    /// What a measurement means: starts lower case or a capital, free.
    Note,
}

/// One text run as the HUD laid it out and painted it.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelBox {
    pub id: String,
    pub container: String,
    pub text: String,
    pub role: Role,
    pub align: Align,
    /// The label's own box (its element's bounds).
    pub slot: Rect,
    /// The shaped run where it was painted.
    pub ink: Rect,
    pub size: f32,
    /// Tabular figures (the mono face, or `tnum`).
    pub tabular: bool,
    /// The run changes while the row runs (a counter, a countdown).
    pub live: bool,
}

/// Where a run is painted in `slot` for `align` (`width` its shaped width, `line` its line height).
pub fn place(slot: Rect, width: f32, line: f32, align: Align) -> Rect {
    let x = match align {
        Align::Start => slot.x,
        Align::Center => slot.x + (slot.w - width) / 2.0,
        Align::End => slot.x + slot.w - width,
    };
    Rect {
        x,
        y: slot.y + (slot.h - line) / 2.0,
        w: width,
        h: line,
    }
}

/// `textWithinComponent`: the run inside its box, the box inside its container.
pub fn text_within_component(
    l: &LabelBox,
    containers: &BTreeMap<String, Rect>,
) -> Result<(), String> {
    if !l.slot.contains(&l.ink, SLACK_PX) {
        return Err(format!(
            "'{}' bleeds: its text is {} px wide in a {} px box",
            l.id,
            l.ink.w.round(),
            l.slot.w.round()
        ));
    }
    // every run also sits inside its window, when the window's bounds were recorded
    if let Some(w) = containers.get("window")
        && !w.contains(&l.slot, SLACK_PX)
    {
        return Err(format!("'{}' sits outside its window", l.id));
    }
    match containers.get(&l.container) {
        None => Err(format!(
            "'{}' names no laid-out container '{}'",
            l.id, l.container
        )),
        Some(c) if !c.contains(&l.slot, SLACK_PX) => Err(format!(
            "'{}' sits outside its container '{}'",
            l.id, l.container
        )),
        Some(_) => Ok(()),
    }
}

/// Greedy word wrap of `text` to `width`, `measure` giving a run's width. A number and its unit wrap as one word
/// ("0.0 s" never breaks after "0.0"). A single word wider than `width` stays whole on its own line (the
/// properties then report it).
pub fn wrap_with(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let core = word.trim_end_matches([',', ';', ')', ':']);
        match words.last_mut() {
            Some(prev)
                if prev.ends_with(|c: char| c.is_ascii_digit())
                    && UNITS.iter().any(|(u, _)| *u == core) =>
            {
                prev.push(' ');
                prev.push_str(word);
            }
            _ => words.push(word.to_string()),
        }
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in &words {
        let candidate = if current.is_empty() {
            word.clone()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && measure(&candidate) > width {
            lines.push(std::mem::take(&mut current));
            current = word.clone();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Whether a value `value_w` wide fits beside its name's box (`name_w`, then `gap`) in a row `inner` wide; when it
/// does not, the HUD sets the value on lines of its own under the name.
pub fn value_beside(value_w: f32, name_w: f32, gap: f32, inner: f32) -> bool {
    value_w <= inner - name_w - gap - SLACK_PX
}

/// `textCentred`: a centred run's centre on its box's centre.
pub fn text_centred(l: &LabelBox) -> Result<(), String> {
    if l.align != Align::Center {
        return Ok(());
    }
    let off = (l.ink.x + l.ink.w / 2.0) - (l.slot.x + l.slot.w / 2.0);
    if off.abs() > CENTRE_PX {
        return Err(format!(
            "'{}' is {} px off its box's centre",
            l.id,
            (off * 10.0).round() / 10.0
        ));
    }
    Ok(())
}

/// `noElementOverlap`: no two runs in one container share area.
pub fn no_element_overlap(labels: &[LabelBox]) -> Result<(), String> {
    for (i, a) in labels.iter().enumerate() {
        for b in &labels[i + 1..] {
            if a.container == b.container && a.ink.overlap(&b.ink) > 1.0 {
                return Err(format!("'{}' and '{}' overlap", a.id, b.id));
            }
        }
    }
    Ok(())
}

/// A unit the HUD prints and its precision (decimals).
pub const UNITS: [(&str, &[usize]); 9] = [
    ("pt", &[0, 2]),
    ("px", &[0]),
    ("ms", &[0]),
    ("s", &[0, 1]),
    ("fps", &[1]),
    ("%", &[0, 1]),
    ("MiB", &[1]),
    ("Hz", &[0]),
    ("wakeups/s", &[1]),
];

/// `numbersFormatted` on one run: every number is followed by a space and either a unit at that unit's precision,
/// `×` (a size's first half), or a word (a count, integers only); a live run with digits is tabular.
pub fn numbers_formatted(l: &LabelBox) -> Result<(), String> {
    let t = l.text.as_str();
    let has_digit = t.chars().any(|c| c.is_ascii_digit());
    if has_digit && l.live && !l.tabular {
        return Err(format!(
            "'{}' updates its numbers in a proportional face",
            l.id
        ));
    }
    let bytes = t.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit()
            || (i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.'))
        {
            i += 1;
            continue;
        }
        // a number: digits, then maybe '.' and digits
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let mut decimals = 0;
        if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
                decimals += 1;
            }
        }
        let number = &t[start..i];
        let rest = &t[i..];
        // a unit glued on ("12pt"); a name that starts with a digit ("3D") is not a number
        let glued: String = rest
            .chars()
            .take_while(|c| c.is_alphabetic() || *c == '%' || *c == '/')
            .collect();
        if UNITS.iter().any(|(u, _)| *u == glued) {
            return Err(format!("'{}': '{number}' has its unit glued on", l.id));
        }
        if !glued.is_empty() {
            continue;
        }
        let word: String = rest
            .strip_prefix(' ')
            .unwrap_or("")
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != ',' && *c != ')' && *c != ';' && *c != '·')
            .collect();
        match UNITS.iter().find(|(u, _)| *u == word) {
            Some((unit, precisions)) if !precisions.contains(&decimals) => {
                return Err(format!(
                    "'{}': '{number} {unit}' has {decimals} decimals (want {precisions:?})",
                    l.id
                ));
            }
            Some(_) => {}
            None if decimals > 0 => {
                return Err(format!("'{}': '{number}' has decimals and no unit", l.id));
            }
            None => {}
        }
    }
    Ok(())
}

/// `textFormatted` on one run: casing by role, no doubled or edge spaces, a size on the type scale.
pub fn text_formatted(l: &LabelBox) -> Result<(), String> {
    let t = l.text.as_str();
    if t != t.trim() || t.contains("  ") {
        return Err(format!("'{}' has doubled or edge spaces", l.id));
    }
    if !TYPE_SCALE.iter().any(|s| (s - l.size).abs() < 0.01) {
        return Err(format!(
            "'{}' is set at {} pt, off the type scale",
            l.id, l.size
        ));
    }
    let first = t.chars().find(|c| c.is_alphabetic());
    match l.role {
        Role::Stamp | Role::Kicker if t.chars().any(char::is_lowercase) => {
            Err(format!("'{}' ({:?}) must be all capitals", l.id, l.role))
        }
        Role::Title | Role::Claim if first.is_some_and(char::is_lowercase) => Err(format!(
            "'{}' ({:?}) must start with a capital",
            l.id, l.role
        )),
        _ => Ok(()),
    }
}

/// Every text property over one painted state.
pub fn eval_text(
    props: &mut Props,
    state: &str,
    labels: &[LabelBox],
    containers: &BTreeMap<String, Rect>,
) {
    // a run painted on more than one frame since the last judgement counts once, as last painted
    let mut last: Vec<LabelBox> = Vec::new();
    for l in labels.iter().rev() {
        if !last
            .iter()
            .any(|k| k.id == l.id && k.container == l.container)
        {
            last.push(l.clone());
        }
    }
    last.reverse();
    let labels = &last[..];
    let each = |p: &mut Props, name: &str, f: &dyn Fn(&LabelBox) -> Result<(), String>| {
        let first_fail = labels.iter().map(f).find(Result::is_err).unwrap_or(Ok(()));
        p.eval(name, state, first_fail);
    };
    each(props, TEXT_WITHIN_COMPONENT, &|l| {
        text_within_component(l, containers)
    });
    each(props, TEXT_CENTRED, &text_centred);
    props.eval(NO_ELEMENT_OVERLAP, state, no_element_overlap(labels));
    each(props, NUMBERS_FORMATTED, &numbers_formatted);
    each(props, TEXT_FORMATTED, &text_formatted);
}

// ---------------------------------------------------------------- the formats

/// Points at 2 decimals (an offset).
pub fn pt(v: f64) -> String {
    format!("{v:.2} pt")
}

/// A size in whole points.
pub fn size_pt(w: f64, h: f64) -> String {
    format!("{w:.0} × {h:.0} pt")
}

pub fn ms(v: f64) -> String {
    format!("{v:.0} ms")
}

pub fn secs(v: f64) -> String {
    format!("{v:.1} s")
}

pub fn fps(v: f64) -> String {
    format!("{v:.1} fps")
}

pub fn pct(v: f32) -> String {
    format!("{v:.1} %")
}

pub fn mib(v: f64) -> String {
    format!("{v:.1} MiB")
}

pub fn wakeups(v: f64) -> String {
    format!("{v:.1} wakeups/s")
}

/// A count and its noun, singular or plural.
pub fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

// ---------------------------------------------------------------- self-tests: each check catches its plant

fn label(id: &str, text: &str, role: Role, slot: Rect, width: f32) -> LabelBox {
    LabelBox {
        id: id.into(),
        container: "card".into(),
        text: text.into(),
        role,
        align: Align::Start,
        slot,
        ink: place(slot, width, slot.h, Align::Start),
        size: 15.0,
        tabular: true,
        live: false,
    }
}

/// A disk of `r` px at `(cx, cy)` on the ground, `w` x `h` RGBA.
pub fn disk(w: u32, h: u32, cx: f32, cy: f32, r: f32, ground: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let inside = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) <= r;
            let c = if inside { [240, 140, 40] } else { ground };
            out.extend([c[0], c[1], c[2], 255]);
        }
    }
    out
}

/// The checks' own cases: a clean state passes each, and each planted defect is reported by its property. Panics
/// (the row's self-test) when a check is blind.
pub fn selftest() {
    let g = [16, 26, 48];
    let s =
        |cx: f32, cy: f32, r: f32| Silhouette::measure(&disk(200, 100, cx, cy, r, g), 200, 100, g);
    let centred = s(100.0, 50.0, 30.0);
    assert!(
        model_centred(&centred).is_ok() && model_fills_view(&centred).is_ok(),
        "{centred:?}"
    );
    assert!(
        model_centred(&s(130.0, 50.0, 30.0)).is_err(),
        "an off-centre model passed"
    );
    assert!(
        model_fills_view(&s(100.0, 50.0, 8.0)).is_err(),
        "a tiny model passed"
    );
    assert!(
        model_fills_view(&s(100.0, 50.0, 70.0)).is_err(),
        "a cropped model passed"
    );
    assert!(model_centred(&Silhouette::measure(
        &disk(10, 10, 0.0, 0.0, 0.0, g),
        10,
        10,
        g
    ))
    .is_err());
    assert!(shader_on_off_shown(
        &["lighting"],
        &[("lighting".into(), false), ("lighting".into(), true)]
    )
    .is_ok());
    assert!(shader_on_off_shown(&["lighting"], &[("lighting".into(), true)]).is_err());
    // motion over a sampled window: a sway passes; a frozen clip, a skipped pose and a drift out are each reported
    let window = |at: &dyn Fn(usize) -> f32| -> Vec<MotionSample> {
        (0..24)
            .map(|i| {
                let x = 100.0 + 12.0 * (i as f32 * 0.5).sin();
                let px = disk(200, 100, at(i) + x, 50.0, 30.0, g);
                let pic = vulpine_gpui_components::show_bar::Picture::new(&px, 200, 100);
                MotionSample::measure(i as f64 / 12.0, pic, g, &[])
            })
            .collect()
    };
    let only = |samples: &[MotionSample], name: &str| -> Result<(), String> {
        let mut p = Props::default();
        eval_motion(&mut p, "w", samples);
        match p.fails.get(name) {
            Some(f) if !f.is_empty() => Err(f.join("; ")),
            _ => Ok(()),
        }
    };
    let sway = window(&|_| 0.0);
    for p in [MOVES_WHEN_PLAYING, NO_TELEPORT, STAYS_IN_VIEW] {
        assert_eq!(only(&sway, p), Ok(()), "{p} failed a sway");
    }
    let frozen: Vec<MotionSample> = window(&|_| 0.0)
        .into_iter()
        .take(1)
        .cycle()
        .take(12)
        .collect();
    assert!(
        only(&frozen, MOVES_WHEN_PLAYING).is_err(),
        "a frozen clip passed"
    );
    let skipped = window(&|i| if i == 9 { 45.0 } else { 0.0 });
    assert!(
        only(&skipped, NO_TELEPORT).is_err(),
        "a skipped pose passed"
    );
    let drift = window(&|i| 4.0 * i as f32);
    assert!(
        only(&drift, STAYS_IN_VIEW).is_err(),
        "a drift out of view passed"
    );

    let card = Rect {
        x: 0.0,
        y: 0.0,
        w: 300.0,
        h: 200.0,
    };
    let containers: BTreeMap<String, Rect> = [("card".to_string(), card)].into();
    let slot = Rect {
        x: 10.0,
        y: 10.0,
        w: 200.0,
        h: 20.0,
    };
    let ok = label(
        "ok",
        "Fixed view 0.00 pt off its slot",
        Role::Claim,
        slot,
        180.0,
    );
    assert!(text_within_component(&ok, &containers).is_ok());
    assert!(
        text_within_component(&label("bleed", "x", Role::Note, slot, 260.0), &containers).is_err()
    );
    let outside = label("out", "x", Role::Note, Rect { x: 290.0, ..slot }, 10.0);
    assert!(text_within_component(&outside, &containers).is_err());
    let mut centred_l = ok.clone();
    centred_l.align = Align::Center;
    centred_l.ink = place(slot, 100.0, 20.0, Align::Center);
    assert!(text_centred(&centred_l).is_ok());
    centred_l.ink.x += 6.0;
    assert!(
        text_centred(&centred_l).is_err(),
        "a mis-centred label passed"
    );
    let other = label("other", "y", Role::Note, Rect { y: 15.0, ..slot }, 50.0);
    assert!(
        no_element_overlap(&[ok.clone(), other]).is_err(),
        "an overlap passed"
    );
    let below = label("below", "y", Role::Note, Rect { y: 40.0, ..slot }, 50.0);
    assert!(no_element_overlap(&[ok.clone(), below]).is_ok());

    for good in [
        "0.00 pt off",
        "720 × 560 pt",
        "59.8 fps",
        "step 3 of 7",
        "450 ms",
        "12.0 %",
        "2.4 wakeups/s",
        "4 windows",
        "3D views",
    ] {
        let l = label("n", good, Role::Measure, slot, 10.0);
        assert!(
            numbers_formatted(&l).is_ok(),
            "{good}: {:?}",
            numbers_formatted(&l)
        );
    }
    for bad in ["12.3456 pt", "12pt", "0.5 frames", "3.14", "450.0 ms"] {
        let l = label("n", bad, Role::Measure, slot, 10.0);
        assert!(numbers_formatted(&l).is_err(), "{bad} passed");
    }
    let mut proportional = label("p", "59.8 fps", Role::Measure, slot, 10.0);
    proportional.tabular = false;
    proportional.live = true;
    assert!(
        numbers_formatted(&proportional).is_err(),
        "a live proportional number passed"
    );
    assert!(text_formatted(&label("s", "PASS", Role::Stamp, slot, 10.0)).is_ok());
    assert!(text_formatted(&label("s", "pass", Role::Stamp, slot, 10.0)).is_err());
    assert!(text_formatted(&label("c", "the view", Role::Claim, slot, 10.0)).is_err());
    assert!(text_formatted(&label("d", "Two  spaces", Role::Note, slot, 10.0)).is_err());
    let mut off_scale = label("z", "Odd", Role::Note, slot, 10.0);
    off_scale.size = 13.5;
    assert!(text_formatted(&off_scale).is_err());

    let mut run = Props::default();
    let mut canary = Props::default();
    for p in PROPERTIES {
        run.eval(p, "s", Ok(()));
        canary.eval(p, "planted", Err("caught".into()));
    }
    assert_eq!(verdict(&PROPERTIES, &run, &canary).0, "PASS");
    let mut blind = canary.clone();
    blind.fails.remove(TEXT_CENTRED);
    assert_eq!(verdict(&PROPERTIES, &run, &blind).0, "INVALID");
    let mut broken = run.clone();
    broken.eval(MODEL_CENTRED, "720 × 560 pt", Err("off".into()));
    assert_eq!(verdict(&PROPERTIES, &broken, &canary).0, "FAIL");
    assert_eq!(
        verdict(&PROPERTIES, &Props::default(), &canary).0,
        "INVALID"
    );
}
