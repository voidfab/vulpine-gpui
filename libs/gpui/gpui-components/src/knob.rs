//! An arc knob: a 270 degree arc you drag up or down, 200 px for the whole range and a tenth of that with Shift held, a
//! bipolar mode that fills from the middle, a readout drawn through the caller's format function and typed through its
//! parse function, and the caller told at most every 33 ms while a drag moves. One drag is one [`Edit`]
//! ([`crate::gesture`]): the caller records it (an undo entry, a confirm card), never each pixel.
//!
//! - [`KnobState`]: the knob's retained state (an `Entity` the caller keeps, `Window::use_keyed_state` in a view): the
//!   gesture, the drag, the preview it draws while dragging, the typed text and the two shaped captions;
//! - [`knob`]: the builder; the knob is a `Role::Slider` node named by the caller, its value the readout, so a screen
//!   reader and the keyboard reach it (Up / Right a step up, Down / Left a step down, Page Up / Page Down ten steps,
//!   Home / End the ends; digits type a value, Return sends it, Escape drops it or cancels a drag);
//! - [`drag_position`], [`Range`]: the arithmetic, pure.
//!
//! Library-shaped: no vulpine type; the value, its range and its words are the caller's. Event-driven: a knob at rest
//! asks for no frame; a drag redraws the window only when its position moved.
//!
//! Ported from meliora (`src/ui/components/knob.rs`: the arc, the drag and Shift scales, the bipolar fill, the 33 ms
//! push and its trailing flush, the shaped-caption cache keyed by text, colour, font, size and scale; Apache-2.0, the
//! licence in `libs/gpui/gpui-components/LICENSE-meliora`). Changed here: a value in the caller's range with a step in
//! place of meliora's 0..1, the kit's tokens in place of its theme, the four-phase gesture, keyboard steps and an
//! inline typed value in place of its textbox, and the knob labeled as a slider. Its icon licences are not taken.
//! Look note from meliora's `backdrop_pipeline.rs`: a blurred backdrop behind controls lost four rounds to a sharp one.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    point, px, App, Bounds, CursorStyle, DispatchPhase, Element, ElementId, Entity, Font,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement, IntoElement,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, PathBuilder, Pixels, Point, Rgba, Role, ShapedLine, SharedString, Style, Styled,
    Subscription, TextAlign, TextRun, Window,
};

use crate::a11y::{labeled, Name};
use crate::gesture::{Edit, Gesture};
use crate::theme::{self, ink, rgb, Tone};

/// The knob's box: the label over the arc, the readout under it.
pub const WIDTH: f32 = 72.0;
const LABEL_HEIGHT: f32 = 16.0;
const DIAMETER: f32 = 40.0;
const LABEL_GAP: f32 = 2.0;
const ARC_RADIUS: f32 = 17.5;
const READOUT_HEIGHT: f32 = 20.0;
const READOUT_OFFSET: f32 = LABEL_HEIGHT + LABEL_GAP + DIAMETER + LABEL_GAP;
/// The knob's height.
pub const HEIGHT: f32 = READOUT_OFFSET + READOUT_HEIGHT;
/// A vertical drag of this many points sweeps the whole range.
pub const DRAG_PIXELS: f32 = 200.0;
/// Shift's scale on a drag or a scroll: a tenth.
pub const SHIFT_SCALE: f32 = 0.1;
/// The most often a drag tells the caller (about 30 a second); the release always tells the last value.
pub const PUSH_INTERVAL: Duration = Duration::from_millis(33);
const ARC_STROKE: f32 = 2.5;
const TICK_STROKE: f32 = 2.0;
const CAPTION_SIZE: f32 = 12.0;

/// The arc runs from seven o'clock clockwise to five o'clock, zero at twelve.
const ARC_START: f32 = -3.0 * std::f32::consts::FRAC_PI_4;
const ARC_SWEEP: f32 = 3.0 * std::f32::consts::FRAC_PI_2;

/// The caller's range: the value's ends and its step (0 for none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Range {
    pub const fn new(min: f64, max: f64, step: f64) -> Self {
        Self { min, max, step }
    }

    /// The value's place along the arc, 0 at `min` and 1 at `max`.
    pub fn position(&self, value: f64) -> f32 {
        let span = self.max - self.min;
        if span <= 0.0 {
            return 0.0;
        }
        ((value - self.min) / span).clamp(0.0, 1.0) as f32
    }

    /// The value at `position` (0..1), snapped to the step and held to the ends.
    pub fn value(&self, position: f32) -> f64 {
        self.snap(self.min + f64::from(position.clamp(0.0, 1.0)) * (self.max - self.min))
    }

    /// `value` on the step's grid (its multiples, so a minimum off the grid still leaves the round values reachable),
    /// held to the ends.
    pub fn snap(&self, value: f64) -> f64 {
        let held = value.clamp(self.min, self.max);
        if self.step > 0.0 {
            ((held / self.step).round() * self.step).clamp(self.min, self.max)
        } else {
            held
        }
    }

    /// One keyboard step: the step, or a hundredth of the range when there is none.
    pub fn nudge(&self) -> f64 {
        if self.step > 0.0 {
            self.step
        } else {
            (self.max - self.min) / 100.0
        }
    }
}

/// A drag's scale: the whole range per [`DRAG_PIXELS`], or [`SHIFT_SCALE`] of it with Shift held.
pub fn drag_scale(fine: bool) -> f32 {
    if fine {
        SHIFT_SCALE
    } else {
        1.0
    }
}

/// The position after a vertical drag from `start_y` to `y` (up is more), from `start` (0..1).
pub fn drag_position(start: f32, start_y: f32, y: f32, fine: bool) -> f32 {
    (start + (start_y - y) / DRAG_PIXELS * drag_scale(fine)).clamp(0.0, 1.0)
}

/// Whether a drag's new value is told now: none told yet, or [`PUSH_INTERVAL`] since the last, and a value that
/// differs from the last told.
pub fn push_due(last: Option<(Instant, f64)>, now: Instant, value: f64) -> bool {
    match last {
        None => true,
        Some((at, told)) => told != value && now.duration_since(at) >= PUSH_INTERVAL,
    }
}

/// What a key does to a focused knob.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyAct {
    /// Move by this many steps (Up / Right +1, Down / Left -1, Page Up / Page Down +-10).
    Steps(f64),
    /// Home or End: an end of the range.
    To(f64),
    /// A character of a typed value.
    Type(char),
    /// Backspace in a typed value.
    Erase,
    /// Return: send the typed value.
    Send,
    /// Escape: drop the typed value, or cancel a drag.
    Drop,
}

/// The key's act, by its name (`Keystroke::key`) and the typed character; a held Cmd, Ctrl or Alt acts on nothing.
pub fn key_act(key: &str, typed: Option<&str>, range: &Range, command: bool) -> Option<KeyAct> {
    if command {
        return None;
    }
    Some(match key {
        "up" | "right" => KeyAct::Steps(1.0),
        "down" | "left" => KeyAct::Steps(-1.0),
        "pageup" => KeyAct::Steps(10.0),
        "pagedown" => KeyAct::Steps(-10.0),
        "home" => KeyAct::To(range.min),
        "end" => KeyAct::To(range.max),
        "backspace" => KeyAct::Erase,
        "enter" => KeyAct::Send,
        "escape" => KeyAct::Drop,
        _ => {
            let c = typed.and_then(|t| {
                let mut chars = t.chars();
                let c = chars.next()?;
                chars.next().is_none().then_some(c)
            })?;
            // Digits, a sign, a separator, and the letters and space of a unit ("5 min", "64 KiB").
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ',' | ' ') {
                KeyAct::Type(c)
            } else {
                return None;
            }
        }
    })
}

/// A shaped caption kept between frames: a caption whose text, colour, font, size and scale are the same is never
/// shaped again (a drag changes the readout and misses on purpose).
struct Caption {
    text: SharedString,
    color: Rgba,
    font: Font,
    scale: f32,
    line: ShapedLine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    start_y: f32,
    start: f32,
    fine: bool,
}

/// One knob's retained state (keep it with `Window::use_keyed_state`).
#[derive(Default)]
pub struct KnobState {
    gesture: Gesture<f64>,
    drag: Option<Drag>,
    /// The value a drag is at, drawn in place of the caller's until the release.
    preview: Option<f64>,
    /// The last value a drag told, and when.
    told: Option<(Instant, f64)>,
    /// A value being typed, and whether the last Return could not read it.
    typing: Option<String>,
    refused: bool,
    label: Option<Caption>,
    readout: Option<Caption>,
    /// The last (value, formatted words): a knob at rest formats nothing per frame.
    readout_text: Option<(f64, SharedString)>,
    /// While a drag is under way: Escape, seen before any binding or focus path takes it (a keystroke interceptor,
    /// dropped at the release).
    escape: Option<Subscription>,
}

impl KnobState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a drag is under way.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The text being typed, if any.
    pub fn typing(&self) -> Option<&str> {
        self.typing.as_deref()
    }

    /// The value drawn: a drag's preview, else `value`.
    pub fn shown(&self, value: f64) -> f64 {
        self.preview.unwrap_or(value)
    }

    /// A press at `y` on a knob at `value`: a drag opens (an earlier drag whose release was lost is committed first
    /// and returned). Typing is dropped.
    pub fn press(&mut self, y: f32, value: f64, range: &Range, fine: bool) -> Option<Edit<f64>> {
        // A drag whose release was lost ends where it was: the next one starts there, not at the caller's older value.
        let value = if self.drag.is_some() {
            self.preview.unwrap_or(value)
        } else {
            value
        };
        let lost = self.gesture.on_capture_press();
        self.typing = None;
        self.refused = false;
        let settled = self.gesture.begin(value);
        self.drag = Some(Drag {
            start_y: y,
            start: range.position(value),
            fine,
        });
        self.preview = Some(value);
        self.told = None;
        lost.or(settled)
    }

    /// A move to `y` with Shift `fine`: the value now (Some when it moved), and whether the caller is told now.
    pub fn moved(
        &mut self,
        y: f32,
        fine: bool,
        range: &Range,
        now: Instant,
    ) -> Option<(f64, bool)> {
        let drag = self.drag?;
        // Shift pressed or released mid-drag re-bases the drag, so the value stays put and the new scale applies
        // to what follows.
        let drag = if fine != drag.fine {
            let here = drag_position(drag.start, drag.start_y, y, drag.fine);
            let rebased = Drag {
                start_y: y,
                start: here,
                fine,
            };
            self.drag = Some(rebased);
            rebased
        } else {
            drag
        };
        let value = range.value(drag_position(drag.start, drag.start_y, y, drag.fine));
        if self.preview == Some(value) {
            return None;
        }
        if !self.gesture.update(value) {
            return None;
        }
        self.preview = Some(value);
        let due = push_due(self.told, now, value);
        if due {
            self.told = Some((now, value));
        }
        Some((value, due))
    }

    /// The release: the value to tell if the last move was held back by the push interval, and the drag's one edit.
    pub fn release(&mut self) -> (Option<f64>, Option<Edit<f64>>) {
        if self.drag.take().is_none() {
            self.gesture.on_capture_press();
            return (None, None);
        }
        let last = self.preview.take();
        let flush = match (last, self.told) {
            (Some(v), Some((_, told))) if v != told => Some(v),
            (Some(v), None) => Some(v),
            _ => None,
        };
        self.told = None;
        (flush, self.gesture.commit())
    }

    /// Escape during a drag: the value the drag started from (tell it back), no edit.
    pub fn cancel(&mut self) -> Option<f64> {
        self.drag = None;
        self.preview = None;
        self.told = None;
        self.gesture.cancel()
    }

    /// A key on the focused knob at `value`: the edit it makes (a step, an end, a typed value sent), if any. A typed
    /// value `parse` cannot read is kept, marked refused, until the next key.
    pub fn key(
        &mut self,
        act: KeyAct,
        value: f64,
        range: &Range,
        parse: Option<ParseRef<'_>>,
    ) -> Option<Edit<f64>> {
        let to = |v: f64| {
            let v = range.snap(v);
            (v != value).then_some(Edit { from: value, to: v })
        };
        // A typed value is the person's number: held to the ends, never moved onto the grid.
        let typed = |v: f64| {
            let v = v.clamp(range.min, range.max);
            (v != value).then_some(Edit { from: value, to: v })
        };
        match act {
            KeyAct::Steps(n) if self.typing.is_none() => to(value + n * range.nudge()),
            KeyAct::To(v) if self.typing.is_none() => to(v),
            KeyAct::Type(c) => {
                parse?;
                self.refused = false;
                self.typing.get_or_insert_with(String::new).push(c);
                None
            }
            KeyAct::Erase => {
                self.refused = false;
                if let Some(text) = &mut self.typing {
                    text.pop();
                }
                None
            }
            KeyAct::Send => {
                let text = self.typing.clone()?;
                match parse.and_then(|p| p(text.trim())) {
                    Some(v) if v.is_finite() => {
                        self.typing = None;
                        self.refused = false;
                        typed(v)
                    }
                    _ => {
                        self.refused = true;
                        None
                    }
                }
            }
            KeyAct::Drop => {
                self.typing = None;
                self.refused = false;
                None
            }
            _ => None,
        }
    }
}

type Format = Rc<dyn Fn(f64) -> SharedString>;
/// A borrowed parse function ([`KnobState::key`]).
pub type ParseRef<'a> = &'a dyn Fn(&str) -> Option<f64>;
type Parse = Rc<dyn Fn(&str) -> Option<f64>>;
type OnChange = Rc<dyn Fn(f64, &mut Window, &mut App)>;
type OnCommit = Rc<dyn Fn(Edit<f64>, &mut Window, &mut App)>;

/// A knob, built by [`knob`].
pub struct Knob {
    id: SharedString,
    name: Name,
    state: Entity<KnobState>,
    value: f64,
    range: Range,
    label: Option<SharedString>,
    bipolar: bool,
    default: Option<f64>,
    disabled: bool,
    width: f32,
    scale: f32,
    format: Format,
    parse: Option<Parse>,
    on_change: Option<OnChange>,
    on_commit: Option<OnCommit>,
}

/// A knob named `name` (stable: "Model idle timeout"; the reading is its value) at `value` in `range`, its state the
/// caller's `state`.
pub fn knob(
    id: impl Into<SharedString>,
    name: impl Into<Name>,
    state: &Entity<KnobState>,
    value: f64,
    range: Range,
) -> Knob {
    Knob {
        id: id.into(),
        name: name.into(),
        state: state.clone(),
        value,
        range,
        label: None,
        bipolar: false,
        default: None,
        disabled: false,
        width: WIDTH,
        scale: 1.0,
        format: Rc::new(|v| format!("{v:.2}").into()),
        parse: None,
        on_change: None,
        on_commit: None,
    }
}

impl Knob {
    /// The caption over the arc.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Fill from the middle (a pan, a trim): the arc's zero is at twelve o'clock.
    pub fn bipolar(mut self) -> Self {
        self.bipolar = true;
        self
    }

    /// The value a right click returns to (one edit).
    pub fn default_value(mut self, value: f64) -> Self {
        self.default = Some(value);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The knob's width in points (its captions are centred in it).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(DIAMETER + 8.0);
        self
    }

    /// The whole knob drawn `scale` times as large: its box, the arc, the strokes and both captions, for a knob that is
    /// the subject of a stage and not one of a row. The drag keeps its travel ([`DRAG_PIXELS`] for the range), so a
    /// large knob is no slower to turn. 1 is the knob as it was.
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale.clamp(0.5, 8.0);
        self
    }

    /// The readout's words for a value.
    pub fn format(mut self, format: impl Fn(f64) -> SharedString + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }

    /// Reads a typed value; without one, the knob takes no typing.
    pub fn parse(mut self, parse: impl Fn(&str) -> Option<f64> + 'static) -> Self {
        self.parse = Some(Rc::new(parse));
        self
    }

    /// Told while a drag moves (at most every [`PUSH_INTERVAL`], and the last value at the release), and when a
    /// cancel restores the start: a live preview, nothing to record.
    pub fn on_change(mut self, f: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Told once per finished drag, key step, typed value or right click: the one edit to record.
    pub fn on_commit(mut self, f: impl Fn(Edit<f64>, &mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(f));
        self
    }
}

/// The readout's words, with the typed text and a caret while typing.
fn readout_words(state: &KnobState, value: f64, format: &Format) -> SharedString {
    match &state.typing {
        Some(text) => format!("{text}\u{258f}").into(),
        None => format(state.shown(value)),
    }
}

impl IntoElement for Knob {
    type Element = gpui::Stateful<gpui::Div>;

    fn into_element(self) -> Self::Element {
        let Knob {
            id,
            name,
            state,
            value,
            range,
            label,
            bipolar,
            default,
            disabled,
            width,
            scale,
            format,
            parse,
            on_change,
            on_commit,
        } = self;
        let keys = {
            let state = state.clone();
            let parse = parse.clone();
            let on_commit = on_commit.clone();
            move |ev: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if disabled {
                    return;
                }
                let m = ev.keystroke.modifiers;
                let Some(act) = key_act(
                    &ev.keystroke.key,
                    ev.keystroke.key_char.as_deref(),
                    &range,
                    m.platform || m.control || m.alt,
                ) else {
                    return;
                };
                if act == KeyAct::Drop && state.read(cx).dragging() {
                    // The capture-phase Escape (paint) cancels a drag; this is the typed value's.
                    return;
                }
                let edit = state.update(cx, |s, _| s.key(act, value, &range, parse.as_deref()));
                cx.stop_propagation();
                window.refresh();
                if let (Some(edit), Some(f)) = (edit, on_commit.as_ref()) {
                    f(edit, window, cx);
                }
            }
        };
        let dial = Dial {
            id: ElementId::Name(format!("{id}-arc").into()),
            state,
            value,
            range,
            label,
            bipolar,
            default,
            disabled,
            width,
            scale,
            format,
            on_change,
            on_commit,
        };
        labeled(ElementId::Name(id), Role::Slider, name)
            .flex_none()
            .w(px(width * scale))
            .h(px(HEIGHT * scale))
            .rounded(px(theme::RADIUS - 2.0))
            .on_key_down(keys)
            .child(dial)
            .into_element()
    }
}

/// The painted half: the arc, the captions, the pointer.
struct Dial {
    id: ElementId,
    state: Entity<KnobState>,
    value: f64,
    range: Range,
    label: Option<SharedString>,
    bipolar: bool,
    default: Option<f64>,
    disabled: bool,
    width: f32,
    scale: f32,
    format: Format,
    on_change: Option<OnChange>,
    on_commit: Option<OnCommit>,
}

pub struct DialPrepaint {
    hitbox: Hitbox,
    label: Option<ShapedLine>,
    readout: ShapedLine,
}

fn arc_point(center: Point<Pixels>, radius: f32, angle: f32) -> Point<Pixels> {
    point(
        center.x + px(radius * angle.sin()),
        center.y - px(radius * angle.cos()),
    )
}

/// An arc as cubic segments of at most 90 degrees, angles in radians clockwise from twelve o'clock.
fn arc_path(builder: &mut PathBuilder, center: Point<Pixels>, radius: f32, from: f32, to: f32) {
    let sweep = to - from;
    if sweep.abs() < f32::EPSILON {
        return;
    }
    builder.move_to(arc_point(center, radius, from));
    let segments = (sweep.abs() / std::f32::consts::FRAC_PI_2).ceil() as u32;
    for i in 1..=segments {
        let a = from + sweep * (i - 1) as f32 / segments as f32;
        let b = from + sweep * i as f32 / segments as f32;
        let k = 4.0 / 3.0 * ((b - a) / 4.0).tan() * radius;
        let start = arc_point(center, radius, a);
        let end = arc_point(center, radius, b);
        builder.cubic_bezier_to(
            end,
            point(start.x + px(a.cos() * k), start.y + px(a.sin() * k)),
            point(end.x - px(b.cos() * k), end.y - px(b.sin() * k)),
        );
    }
}

fn stroke(window: &mut Window, color: Rgba, width: f32, build: impl FnOnce(&mut PathBuilder)) {
    let mut builder = PathBuilder::stroke(px(width));
    build(&mut builder);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn shape(
    window: &mut Window,
    text: SharedString,
    color: Rgba,
    font: Font,
    size: f32,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font,
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(size), &[run], None)
}

/// The cached caption in `slot` while its key holds, else shaped again and kept. `scale` is the window's scale times
/// the knob's own, so a knob drawn larger shapes its captions at that size and never reuses a smaller one's.
fn caption(
    slot: &mut Option<Caption>,
    text: SharedString,
    color: Rgba,
    font: Font,
    scale: f32,
    size: f32,
    window: &mut Window,
) -> ShapedLine {
    if let Some(c) = slot
        && c.text == text
        && c.color == color
        && c.font == font
        && c.scale == scale
    {
        return c.line.clone();
    }
    let line = shape(window, text.clone(), color, font.clone(), size);
    *slot = Some(Caption {
        text,
        color,
        font,
        scale,
        line: line.clone(),
    });
    line
}

fn centered(
    line: &ShapedLine,
    bounds: Bounds<Pixels>,
    top: Pixels,
    line_height: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let x = bounds.origin.x + (bounds.size.width - line.width) / 2.0;
    // A caption that fails to paint (a font back end's lapse) leaves the arc drawn; nothing is logged per frame.
    let _ = line.paint(
        point(x, top),
        px(line_height),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

impl Element for Dial {
    type RequestLayoutState = ();
    type PrepaintState = DialPrepaint;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = px(self.width * self.scale).into();
        style.size.height = px(HEIGHT * self.scale).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> DialPrepaint {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let (label_ink, readout_ink) = if self.disabled {
            (ink(Tone::Muted), ink(Tone::Muted))
        } else {
            let s = self.state.read(cx);
            let readout = if s.refused {
                ink(Tone::Bad)
            } else if s.typing.is_some() {
                ink(Tone::Accent)
            } else {
                ink(Tone::Plain)
            };
            (ink(Tone::Muted), readout)
        };
        let font = window.text_style().font();
        let scale = window.scale_factor() * self.scale;
        let size = CAPTION_SIZE * self.scale;
        let (value, format, label_text) = (self.value, self.format.clone(), self.label.clone());
        self.state.update(cx, |s, _| {
            let label = label_text.map(|text| {
                caption(
                    &mut s.label,
                    text,
                    label_ink,
                    font.clone(),
                    scale,
                    size,
                    window,
                )
            });
            let words = if s.typing.is_some() {
                readout_words(s, value, &format)
            } else {
                let shown = s.shown(value);
                match &s.readout_text {
                    Some((v, words)) if *v == shown => words.clone(),
                    _ => {
                        let words = format(shown);
                        s.readout_text = Some((shown, words.clone()));
                        words
                    }
                }
            };
            let readout = caption(
                &mut s.readout,
                words,
                readout_ink,
                font,
                scale,
                size,
                window,
            );
            DialPrepaint {
                hitbox,
                label,
                readout,
            }
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut DialPrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let center = point(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + px((LABEL_HEIGHT + LABEL_GAP + DIAMETER / 2.0) * self.scale),
        );
        // every fixed length of the dial, at the knob's scale (1: the lengths as they are named)
        let k = self.scale;
        let angle = |p: f32| ARC_START + ARC_SWEEP * p;
        let shown = self.state.read(cx).shown(self.value);
        let position = self.range.position(shown);
        let from = if self.bipolar { 0.5 } else { 0.0 };
        let (track, fill, tick) = if self.disabled {
            (
                rgb(theme::SLATE_800),
                rgb(theme::SLATE_500),
                rgb(theme::SLATE_500),
            )
        } else {
            (rgb(theme::SLATE_700), ink(Tone::Accent), ink(Tone::Strong))
        };
        stroke(window, track, ARC_STROKE * k, |b| {
            arc_path(b, center, ARC_RADIUS * k, ARC_START, ARC_START + ARC_SWEEP)
        });
        stroke(window, fill, ARC_STROKE * k, |b| {
            arc_path(b, center, ARC_RADIUS * k, angle(from), angle(position))
        });
        stroke(window, tick, TICK_STROKE * k, |b| {
            b.move_to(arc_point(center, (ARC_RADIUS - 4.0) * k, angle(position)));
            b.line_to(arc_point(center, (ARC_RADIUS + 3.0) * k, angle(position)));
        });
        if let Some(label) = prepaint.label.take() {
            let top = bounds.origin.y + px(k);
            centered(&label, bounds, top, 14.0 * k, window, cx);
        }
        let readout_top = bounds.origin.y + px((READOUT_OFFSET + 2.0) * k);
        centered(&prepaint.readout, bounds, readout_top, 14.0 * k, window, cx);

        if self.disabled {
            return;
        }
        window.set_cursor_style(CursorStyle::ResizeUpDown, &prepaint.hitbox);
        let hitbox = prepaint.hitbox.clone();
        let state = self.state.clone();
        let (value, range, default) = (self.value, self.range, self.default);
        let on_change = self.on_change.clone();
        let on_commit = self.on_commit.clone();
        let tell: Tell = Rc::new(RefCell::new((on_change, on_commit)));

        {
            // Capture: a press anywhere but on this knob ends a drag whose release was lost (the press on the knob
            // itself commits it in [`KnobState::press`]).
            let (state, hitbox, tell) = (state.clone(), hitbox.clone(), tell.clone());
            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || !state.read(cx).dragging() {
                    return;
                }
                if ev.button != MouseButton::Left || !hitbox.is_hovered(window) {
                    finish(&state, &tell, window, cx);
                }
            });
        }
        {
            let (state, hitbox, tell) = (state.clone(), hitbox.clone(), tell.clone());
            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                    return;
                }
                // No prevent_default here: the knob's node takes the focus on this press (GPUI's focus-on-press runs
                // after it), so a drag's Escape and the keys reach it.
                match ev.button {
                    MouseButton::Left => {
                        let y: f32 = ev.position.y.into();
                        let lost =
                            state.update(cx, |s, _| s.press(y, value, &range, ev.modifiers.shift));
                        let escape = {
                            let (weak, tell) = (state.downgrade(), tell.clone());
                            cx.intercept_keystrokes(move |key, window, cx| {
                                if key.keystroke.key != "escape" {
                                    return;
                                }
                                let Some(state) = weak.upgrade() else {
                                    return;
                                };
                                if !state.read(cx).dragging() {
                                    return;
                                }
                                let (start, sub) =
                                    state.update(cx, |s, _| (s.cancel(), s.escape.take()));
                                // Not dropped inside its own callback.
                                cx.defer(move |_| drop(sub));
                                cx.stop_propagation();
                                window.refresh();
                                if let (Some(v), Some(f)) = (start, tell.borrow().0.clone()) {
                                    f(v, window, cx);
                                }
                            })
                        };
                        state.update(cx, |s, _| s.escape = Some(escape));
                        if let (Some(edit), Some(f)) = (lost, tell.borrow().1.clone()) {
                            f(edit, window, cx);
                        }
                        window.refresh();
                    }
                    MouseButton::Right => {
                        if let (Some(d), Some(f)) = (default, tell.borrow().1.clone()) {
                            let d = range.snap(d);
                            if d != value {
                                f(Edit { from: value, to: d }, window, cx);
                            }
                        }
                    }
                    _ => {}
                }
            });
        }
        {
            let (state, tell) = (state.clone(), tell.clone());
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !state.read(cx).dragging() {
                    return;
                }
                // A move with no button held: the release was lost; the drag ends where it was.
                if ev.pressed_button != Some(MouseButton::Left) {
                    finish(&state, &tell, window, cx);
                    return;
                }
                let y: f32 = ev.position.y.into();
                let moved = state.update(cx, |s, _| {
                    s.moved(y, ev.modifiers.shift, &range, Instant::now())
                });
                if let Some((v, due)) = moved {
                    window.refresh();
                    if due && let Some(f) = tell.borrow().0.clone() {
                        f(v, window, cx);
                    }
                }
            });
        }
        {
            // Capture: no element under the pointer can swallow the release.
            let (state, tell) = (state.clone(), tell.clone());
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || !state.read(cx).dragging() {
                    return;
                }
                finish(&state, &tell, window, cx);
            });
        }
    }
}

/// What a knob tells its caller: the live value and the one edit.
type Tell = Rc<RefCell<(Option<OnChange>, Option<OnCommit>)>>;

/// Ends the drag under way: the value a push held back is told, the drag's one edit recorded, Escape let go.
fn finish(state: &Entity<KnobState>, tell: &Tell, window: &mut Window, cx: &mut App) {
    let (flush, edit) = state.update(cx, |s, _| {
        s.escape = None;
        s.release()
    });
    let (change, commit) = tell.borrow().clone();
    if let (Some(v), Some(f)) = (flush, change) {
        f(v, window, cx);
    }
    if let (Some(edit), Some(f)) = (edit, commit) {
        f(edit, window, cx);
    }
    window.refresh();
}

#[cfg(test)]
#[path = "knob_tests.rs"]
mod tests;
