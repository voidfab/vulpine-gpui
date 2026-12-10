//! The live seam: a [`Field`] stepped on the window's frames while it moves and drawn as discs, asking for no frame
//! at rest.
//!
//! - **At rest: 0 frames.** Thinking and speaking always move. At rest or listening, the field stops once its weights
//!   and levels have settled and nothing has been heard for [`REST_AFTER`] seconds (the original turns forever; a
//!   window beside your work must not), and the next phase or level starts it again from its own frame.
//! - **Reduce Motion** (the view's own switch or the app's): one still per phase, knobs or palette, settled from a
//!   fresh field of the view's seed (the same input draws the same still, whatever came before). Levels are not
//!   drawn and never wake it: a voice would otherwise redraw the still at the meter's rate.
//! - **The pointer** springs the dots away (the knot folds them, more so in the well) and a click is a barge-in: the
//!   field flashes and the host's callback runs.
//! - **Levels.** The host passes your voice's level and the reply's (0 to 1). One that knows no reply level asks for
//!   [`SeamView::with_stand_in_reply`]: while speaking, a sentence-like stand-in drives the knot (the original demo's).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, fill, point, px, size, App, Bounds, Context, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Render, Rgba, Role,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::field::{Dot, Field, FrameOpts, Pigments};
use super::{Hull, Knobs, Phase, Variant};
use crate::a11y::labeled;

/// Seconds a settled field keeps drawing before it rests.
pub const REST_AFTER: f32 = 1.5;
/// The longest step one frame may take (a frame after a stall does not jump the field).
const MAX_STEP: f32 = 0.1;
/// The clock a still is drawn at (Reduce Motion), as the original.
const STILL_T: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Clock {
    Live(Option<Instant>),
    Manual,
}

type BargeIn = Box<dyn Fn(&mut Window, &mut App)>;
type Now = Rc<dyn Fn() -> Instant>;

/// The Conversation Seam as a GPUI view: the host sets the phase and the levels; the view moves only while they do.
pub struct SeamView {
    seed: u64,
    field: Field,
    /// The last frame's dots, one buffer the paint closure shares (no copy a frame).
    dots: Rc<RefCell<Vec<Dot>>>,
    phase: Phase,
    input: f32,
    output: Option<f32>,
    vad: f32,
    knobs: Option<Knobs>,
    variant: Variant,
    generation: Hull,
    palette: Pigments,
    stand_in_reply: bool,
    name: SharedString,
    clock: Clock,
    /// The live clock's source (`Instant::now` unless a test injects one).
    now: Now,
    t: f32,
    rest_for: f32,
    reduced: bool,
    /// Whether the last render was under Reduce Motion (a switch either way draws a fresh still).
    was_reduced: bool,
    paused: bool,
    /// A change Reduce Motion has not drawn yet.
    unsettled: bool,
    pointer: (f32, f32, f32, f32),
    barge: f32,
    on_barge: Option<BargeIn>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    frames_asked: usize,
}

impl SeamView {
    /// A field at rest, its motes born from `seed`, named "Conversation seam" for a screen reader.
    pub fn new(seed: u64) -> SeamView {
        SeamView {
            seed,
            field: Field::new(seed),
            dots: Rc::default(),
            phase: Phase::Idle,
            input: 0.0,
            output: None,
            vad: 0.0,
            knobs: None,
            variant: Variant::default(),
            generation: Hull::default(),
            palette: Pigments::dark(),
            stand_in_reply: false,
            name: "Conversation seam".into(),
            clock: Clock::Live(None),
            now: Rc::new(Instant::now),
            t: 0.0,
            rest_for: REST_AFTER,
            reduced: false,
            was_reduced: false,
            paused: false,
            unsettled: true,
            pointer: (0.5, 0.5, 0.0, 0.0),
            barge: 0.0,
            on_barge: None,
            bounds: Rc::new(Cell::new(None)),
            frames_asked: 0,
        }
    }

    pub fn with_variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }

    pub fn with_generation(mut self, generation: Hull) -> Self {
        self.generation = generation;
        self
    }

    pub fn with_palette(mut self, palette: Pigments) -> Self {
        self.palette = palette;
        self
    }

    /// The node's name for a screen reader (its value is the phase's words).
    pub fn with_name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    /// Reduce Motion on, whatever the app says.
    pub fn with_reduced_motion(mut self, on: bool) -> Self {
        self.reduced = on;
        self
    }

    /// Time moves only through [`SeamView::advance`] (tests, stills, reels).
    pub fn with_manual_clock(mut self) -> Self {
        self.clock = Clock::Manual;
        self
    }

    /// The live clock reads `now` instead of the wall clock (a test steps time through it).
    pub fn with_clock(mut self, now: impl Fn() -> Instant + 'static) -> Self {
        self.now = Rc::new(now);
        self
    }

    /// While speaking with no reply level given, a sentence-like stand-in drives the knot.
    pub fn with_stand_in_reply(mut self, on: bool) -> Self {
        self.stand_in_reply = on;
        self
    }

    /// A click on the field is a barge-in: it flashes, then `f` runs.
    pub fn on_barge_in(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_barge = Some(Box::new(f));
        self
    }

    fn woke(&mut self, cx: &mut Context<Self>) {
        self.rest_for = 0.0;
        self.unsettled = true;
        cx.notify();
    }

    fn reduced(&self, cx: &Context<Self>) -> bool {
        self.reduced || cx.reduce_motion()
    }

    /// A level moved: the live field wakes; a still under Reduce Motion does not (levels are not drawn there).
    fn heard(&mut self, cx: &mut Context<Self>) {
        if !self.reduced(cx) {
            self.woke(cx);
        }
    }

    pub fn set_phase(&mut self, phase: Phase, cx: &mut Context<Self>) {
        if phase != self.phase {
            self.phase = phase;
            self.woke(cx);
        }
    }

    /// Your voice's level, 0 to 1 (the inside's).
    pub fn set_input(&mut self, level: f32, cx: &mut Context<Self>) {
        let level = level01(level);
        if (level - self.input).abs() > 1e-4 {
            self.input = level;
            self.heard(cx);
        }
    }

    /// The reply's level, 0 to 1 (the knot's), or none: the stand-in while speaking, if asked for, else silence.
    pub fn set_output(&mut self, level: Option<f32>, cx: &mut Context<Self>) {
        let level = level.map(level01);
        if level != self.output {
            self.output = level;
            self.heard(cx);
        }
    }

    /// The speech detector's reading, 0 to 1 (a ring around the inside).
    pub fn set_vad(&mut self, vad: f32, cx: &mut Context<Self>) {
        let vad = level01(vad);
        if (vad - self.vad).abs() > 1e-4 {
            self.vad = vad;
            self.heard(cx);
        }
    }

    /// The field's colours (a host's theme changed between dark and light).
    pub fn set_palette(&mut self, palette: Pigments, cx: &mut Context<Self>) {
        if palette != self.palette {
            self.palette = palette;
            self.woke(cx);
        }
    }

    /// Knobs the host resolved (a board's override, bound readings), or none: the phase's own.
    pub fn set_knobs(&mut self, knobs: Option<Knobs>, cx: &mut Context<Self>) {
        if knobs != self.knobs {
            self.knobs = knobs;
            self.woke(cx);
        }
    }

    /// A hidden host draws nothing: paused, the field asks for no frame and keeps where it was.
    pub fn set_paused(&mut self, paused: bool, cx: &mut Context<Self>) {
        if paused != self.paused {
            self.paused = paused;
            if !paused {
                self.woke(cx);
            }
            if let Clock::Live(last) = &mut self.clock {
                *last = None;
            }
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn field(&self) -> &Field {
        &self.field
    }

    /// The animation frames this view has asked for.
    pub fn frames_asked(&self) -> usize {
        self.frames_asked
    }

    /// `dt` seconds on (a manual clock's only time).
    pub fn advance(&mut self, dt: f32, cx: &mut Context<Self>) {
        let reduced = self.reduced(cx);
        self.tick(dt, reduced);
        cx.notify();
    }

    /// The reply's level now: the host's, the stand-in's or silence.
    fn output_now(&self) -> f32 {
        match (self.output, self.stand_in_reply, self.phase) {
            (Some(v), _, _) => v,
            (None, true, Phase::Speaking) => 0.28 + 0.46 * (self.t * 5.2).sin().abs(),
            (None, true, Phase::Thinking) => 0.07 + 0.05 * (self.t * 2.0).sin(),
            _ => 0.0,
        }
    }

    fn tick(&mut self, dt: f32, reduced: bool) {
        if reduced {
            if self.unsettled {
                // the still: a fresh field settled to the phase in silence, at the original's still clock
                self.t = STILL_T;
                self.field = Field::new(self.seed);
                for _ in 0..180 {
                    self.field.step(
                        1.0 / 60.0,
                        self.phase,
                        0.0,
                        0.0,
                        self.generation,
                        self.knobs,
                    );
                }
                self.unsettled = false;
            }
            return;
        }
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_STEP)
        } else {
            0.0
        };
        self.unsettled = false;
        self.t += dt;
        let output = self.output_now();
        self.field.step(
            dt,
            self.phase,
            self.input,
            output,
            self.generation,
            self.knobs,
        );
        let (x, y, amount, target) = self.pointer;
        let amount = amount + (target - amount) * (1.0 - (-10.0 * dt).exp());
        self.pointer = (
            x,
            y,
            if (amount - target).abs() < 1e-3 {
                target
            } else {
                amount
            },
            target,
        );
        self.barge = (self.barge - dt * 2.4).max(0.0);
        let quiet = matches!(self.phase, Phase::Idle | Phase::Listening)
            && self.input < 0.01
            && output < 0.01;
        let still = self.field.settled(self.phase, self.input, output)
            && self.pointer.2 == self.pointer.3
            && self.barge == 0.0;
        self.rest_for = if quiet && still {
            self.rest_for + dt
        } else {
            0.0
        };
    }

    /// Whether anything moves: never paused, never under Reduce Motion, never once rested.
    pub fn needs_frame(&self) -> bool {
        !self.paused && !self.reduced && self.rest_for < REST_AFTER
    }

    fn opts(&self, reduced: bool) -> FrameOpts {
        let (x, y, amount, _) = self.pointer;
        FrameOpts {
            vad: if reduced { 0.0 } else { self.vad },
            pointer: (x, y, amount),
            barge: self.barge,
            palette: self.palette,
            ..FrameOpts::new(self.variant, self.generation, self.t)
        }
    }

    fn pointed(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(b) = self.bounds.get() {
            let w = f32::from(b.size.width).max(1.0);
            let h = f32::from(b.size.height).max(1.0);
            let x = (f32::from(at.x - b.origin.x) / w).clamp(0.0, 1.0);
            let y = (f32::from(at.y - b.origin.y) / h).clamp(0.0, 1.0);
            self.pointer = (x, y, self.pointer.2, 1.0);
            self.heard(cx);
        }
    }
}

/// The view's square is drawn at this many points and scaled to its bounds (dot sizes are the original's at 360).
const DRAWN_AT: f32 = 360.0;

impl Render for SeamView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced(cx);
        if reduced != self.was_reduced {
            self.was_reduced = reduced;
            self.unsettled = true;
        }
        if let Clock::Live(last) = &mut self.clock {
            let now = (self.now)();
            let dt = last.map_or(0.0, |l| now.duration_since(l).as_secs_f32());
            *last = Some(now);
            if !self.paused {
                self.tick(dt, reduced);
            }
        }
        if !reduced && self.needs_frame() {
            self.frames_asked += 1;
            window.request_animation_frame();
        } else if let Clock::Live(last) = &mut self.clock {
            // at rest: the next change starts from its own frame, not from the time spent resting
            *last = None;
        }
        let opts = self.opts(reduced);
        self.field
            .frame_into(DRAWN_AT, &opts, &mut self.dots.borrow_mut());
        let dots = self.dots.clone();
        let seen = self.bounds.clone();
        labeled("conversation-seam", Role::Image, self.name.clone())
            .aria_value(self.phase.words())
            .size_full()
            .on_mouse_move(
                cx.listener(|this, e: &MouseMoveEvent, _, cx| this.pointed(e.position, cx)),
            )
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                if !*on {
                    this.pointer.3 = 0.0;
                    this.heard(cx);
                }
            }))
            .when(self.on_barge.is_some(), |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, e: &MouseDownEvent, window, cx| {
                        this.pointed(e.position, cx);
                        this.barge = 1.0;
                        this.woke(cx);
                        if let Some(f) = &this.on_barge {
                            f(window, cx);
                        }
                    }),
                )
            })
            .child(
                canvas(
                    move |_, _, _| (),
                    move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                        seen.set(Some(bounds));
                        paint_dots(window, bounds, &dots.borrow(), DRAWN_AT);
                    },
                )
                .size_full(),
            )
    }
}

/// Paints `dots` (drawn at `drawn_at` points square) into the square centred in `bounds`.
pub fn paint_dots(window: &mut Window, bounds: Bounds<Pixels>, dots: &[Dot], drawn_at: f32) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let side = w.min(h);
    let scale = side / drawn_at.max(1.0);
    let ox = f32::from(bounds.origin.x) + (w - side) / 2.0;
    let oy = f32::from(bounds.origin.y) + (h - side) / 2.0;
    // a dot keeps a share of its size as the square shrinks, so a small seam stays legible
    let dot_scale = scale.sqrt().max(scale);
    for d in dots {
        let r = (d.r * dot_scale).max(0.3);
        let color = Rgba {
            r: d.rgb[0].clamp(0.0, 255.0) / 255.0,
            g: d.rgb[1].clamp(0.0, 255.0) / 255.0,
            b: d.rgb[2].clamp(0.0, 255.0) / 255.0,
            a: d.a.clamp(0.0, 1.0),
        };
        let at = point(px(ox + d.x * scale - r), px(oy + d.y * scale - r));
        window.paint_quad(
            fill(Bounds::new(at, size(px(2.0 * r), px(2.0 * r))), color).corner_radii(px(r)),
        );
    }
}

fn level01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
