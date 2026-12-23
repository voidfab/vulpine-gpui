//! A held-press confirm: the High risk tier's gesture beside Cmd+Return ([`super::risk`]). The press has to be held
//! for its whole duration ([`HoldTuning::duration_ms`], 1.8 s) while a ring of dots fills; letting go drains the ring
//! at [`HoldTuning::release_rate`] times the fill rate, not resetting it, so a stray click never confirms and a short
//! slip costs little. Behavior after interior's hold-to-confirm (interior.dev, MIT, Copyright (c) 2026 ozzy;
//! TypeScript, so only the behavior transfers: no code is taken).
//!
//! - [`HoldState`]: the state machine, pure: `Idle -> Holding -> Releasing -> Committed`, stepped by the frame time
//!   ([`HoldState::step`]). A blur, a hidden window, a pointer cancel or a pointer that drifts past
//!   [`HoldTuning::tolerance_px`] lets go (and drains); Escape resets at once. Reduce Motion makes it a plain
//!   confirm: the press commits.
//! - [`ring_dots`]: the ring's dots in a box, lit clockwise from the top, one dot a step.
//! - [`HoldConfirm`]: the control as a view: a `Role::Button` named by the caller, the ring beside its words, Space or
//!   Return held from the keyboard, and the caller's commit. 0 frames at rest; a frame each step only while it fills or
//!   drains (at most [`HoldTuning::duration_ms`]).
//!
//! Library-shaped: words, colors and a callback in; no caller type.

use std::rc::Rc;
use std::time::Instant;

use gpui::{
    canvas, div, fill, point, px, size, App, Bounds, Context, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Render, Rgba, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

/// The hold's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoldTuning {
    /// How long the press is held to confirm, ms.
    pub duration_ms: f32,
    /// The ring's dots (the fill's steps).
    pub steps: u16,
    /// How many times faster than it filled the ring drains once let go.
    pub release_rate: f32,
    /// How far (points) the pointer may drift from where it pressed before the hold lets go.
    pub tolerance_px: f32,
}

impl Default for HoldTuning {
    fn default() -> HoldTuning {
        HoldTuning {
            duration_ms: 1800.0,
            steps: 20,
            release_rate: 2.5,
            tolerance_px: 10.0,
        }
    }
}

/// Where a hold is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldPhase {
    Idle,
    Holding,
    Releasing,
    Committed,
}

impl HoldPhase {
    /// The phase's word, the control's value for a screen reader.
    pub const fn word(self) -> &'static str {
        match self {
            HoldPhase::Idle => "not held",
            HoldPhase::Holding => "holding",
            HoldPhase::Releasing => "letting go",
            HoldPhase::Committed => "confirmed",
        }
    }
}

/// The longest frame a step counts, ms (a stalled window does not leap the ring forward or back).
pub const MAX_STEP_MS: f32 = 64.0;

/// A hold's state: where it is, how much is filled, and where the pointer pressed.
#[derive(Clone, Debug, PartialEq)]
pub struct HoldState {
    hold: HoldTuning,
    phase: HoldPhase,
    elapsed_ms: f32,
    origin: Option<(f32, f32)>,
    reduced: bool,
}

impl HoldState {
    /// An idle hold of `hold`.
    pub fn new(hold: HoldTuning) -> HoldState {
        HoldState {
            hold,
            phase: HoldPhase::Idle,
            elapsed_ms: 0.0,
            origin: None,
            reduced: false,
        }
    }

    /// Reduce Motion on (or off): a press then commits at once, as a plain confirm.
    pub fn reduced(mut self, on: bool) -> HoldState {
        self.reduced = on;
        self
    }

    /// Reduce Motion switched while it shows.
    pub fn set_reduced(&mut self, on: bool) {
        self.reduced = on;
    }

    pub fn hold(&self) -> HoldTuning {
        self.hold
    }

    pub fn phase(&self) -> HoldPhase {
        self.phase
    }

    /// How much is held, ms (0 at rest, the duration once committed).
    pub fn elapsed_ms(&self) -> f32 {
        self.elapsed_ms
    }

    /// The share filled, 0..1.
    pub fn fill(&self) -> f32 {
        if self.hold.duration_ms <= 0.0 {
            return if self.phase == HoldPhase::Committed {
                1.0
            } else {
                0.0
            };
        }
        (self.elapsed_ms / self.hold.duration_ms).clamp(0.0, 1.0)
    }

    /// The ring's lit dots.
    pub fn lit(&self) -> u16 {
        if self.phase == HoldPhase::Committed {
            return self.hold.steps;
        }
        // The share in steps, floored (a step lights once it is wholly held), never past the last.
        let steps = f32::from(self.hold.steps);
        ((self.fill() * steps).floor() as u16).min(self.hold.steps)
    }

    /// Whether the next frame is wanted (filling or draining); nothing at rest or once committed.
    pub fn needs_frame(&self) -> bool {
        matches!(self.phase, HoldPhase::Holding | HoldPhase::Releasing)
    }

    /// A press (the pointer at `at`, or a key: `None`). From idle or draining it holds (on from where the drain is);
    /// a committed hold takes no press until [`HoldState::reset`].
    pub fn press(&mut self, at: Option<(f32, f32)>) -> HoldPhase {
        match self.phase {
            HoldPhase::Committed | HoldPhase::Holding => {}
            HoldPhase::Idle | HoldPhase::Releasing if self.reduced => {
                self.elapsed_ms = self.hold.duration_ms;
                self.origin = None;
                self.phase = HoldPhase::Committed;
            }
            HoldPhase::Idle | HoldPhase::Releasing => {
                self.origin = at;
                self.phase = HoldPhase::Holding;
            }
        }
        self.phase
    }

    /// The press ended (pointer up, key up): a hold drains from where it is.
    pub fn release(&mut self) -> HoldPhase {
        if self.phase == HoldPhase::Holding {
            self.origin = None;
            self.phase = if self.elapsed_ms > 0.0 {
                HoldPhase::Releasing
            } else {
                HoldPhase::Idle
            };
        }
        self.phase
    }

    /// The window lost focus.
    pub fn blur(&mut self) -> HoldPhase {
        self.release()
    }

    /// The window was hidden.
    pub fn hidden(&mut self) -> HoldPhase {
        self.release()
    }

    /// The platform canceled the pointer.
    pub fn cancel(&mut self) -> HoldPhase {
        self.release()
    }

    /// The pointer moved to `at`: past the tolerance from where it pressed, the hold lets go.
    pub fn moved(&mut self, at: (f32, f32)) -> HoldPhase {
        if let (HoldPhase::Holding, Some((x, y))) = (self.phase, self.origin)
            && (at.0 - x).hypot(at.1 - y) > self.hold.tolerance_px
        {
            return self.release();
        }
        self.phase
    }

    /// Escape: holding or draining, it is idle at once.
    pub fn escape(&mut self) -> HoldPhase {
        if matches!(self.phase, HoldPhase::Holding | HoldPhase::Releasing) {
            self.reset();
        }
        self.phase
    }

    /// Back to idle (a committed hold, for its next use).
    pub fn reset(&mut self) {
        self.phase = HoldPhase::Idle;
        self.elapsed_ms = 0.0;
        self.origin = None;
    }

    /// One frame of `dt_ms`: a hold fills, a release drains (at the release rate), and the phase that follows.
    pub fn step(&mut self, dt_ms: f32) -> HoldPhase {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return self.phase;
        }
        let dt = dt_ms.min(MAX_STEP_MS);
        match self.phase {
            HoldPhase::Holding => {
                self.elapsed_ms += dt;
                if self.elapsed_ms >= self.hold.duration_ms {
                    self.elapsed_ms = self.hold.duration_ms;
                    self.origin = None;
                    self.phase = HoldPhase::Committed;
                }
            }
            HoldPhase::Releasing => {
                self.elapsed_ms -= dt * self.hold.release_rate;
                if self.elapsed_ms <= 0.0 {
                    self.reset();
                }
            }
            HoldPhase::Idle | HoldPhase::Committed => {}
        }
        self.phase
    }
}

/// One of the ring's dots, in px from its box's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingDot {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub lit: bool,
}

/// The ring's `steps` dots of radius `r` in a `w` x `h` box: the first at the top, clockwise, the first `lit` lit.
pub fn ring_dots(steps: u16, lit: u16, w: f32, h: f32, r: f32) -> Vec<RingDot> {
    let ring = (w.min(h) / 2.0 - r).max(0.0);
    let (cx, cy) = (w / 2.0, h / 2.0);
    (0..steps)
        .map(|i| {
            // From straight up, clockwise on screen (y grows down).
            let a = -std::f32::consts::FRAC_PI_2
                + std::f32::consts::TAU * f32::from(i) / f32::from(steps.max(1));
            RingDot {
                x: cx + ring * a.cos(),
                y: cy + ring * a.sin(),
                r,
                lit: i < lit,
            }
        })
        .collect()
}

/// The control's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoldColors {
    /// An unlit dot.
    pub track: Rgba,
    /// A lit dot.
    pub lit: Rgba,
    /// The words.
    pub ink: Rgba,
    /// The control's ground and its edge.
    pub ground: Rgba,
    pub edge: Rgba,
}

/// The ring's side, points.
pub const RING_SIDE: f32 = 26.0;
/// A dot's radius, points.
pub const DOT_R: f32 = 1.6;

/// Whether a held press lets go because its window is not the key window. Only on the wall clock: a manual clock is a
/// host's script (a test or a capture), whose window is never the key window, so it would never fill.
pub fn lets_go_unfocused(manual_clock: bool, phase: HoldPhase, window_active: bool) -> bool {
    !manual_clock && phase == HoldPhase::Holding && !window_active
}

#[derive(Clone, Copy, Debug)]
enum Clock {
    /// The wall clock: the last frame's moment while it moves.
    Live(Option<Instant>),
    /// Moved by hand ([`HoldConfirm::advance`]): a test or a capture.
    Manual,
}

type Commit = Rc<dyn Fn(&mut Window, &mut App)>;

/// The held-press control: a `Role::Button` named `name`, the ring and `words` ("Hold to revoke").
pub struct HoldConfirm {
    id: SharedString,
    name: SharedString,
    words: SharedString,
    state: HoldState,
    colors: HoldColors,
    focus: FocusHandle,
    clock: Clock,
    on_commit: Option<Commit>,
    fired: bool,
    frames_asked: u64,
}

impl HoldConfirm {
    /// A control `id`, named `name` for a screen reader, saying `words`, in `colors`, with the default [`HoldTuning`].
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        words: impl Into<SharedString>,
        colors: HoldColors,
        cx: &mut Context<Self>,
    ) -> HoldConfirm {
        HoldConfirm {
            id: id.into(),
            name: name.into(),
            words: words.into(),
            state: HoldState::new(HoldTuning::default()),
            colors,
            focus: cx.focus_handle(),
            clock: Clock::Live(None),
            on_commit: None,
            fired: false,
            frames_asked: 0,
        }
    }

    /// Other numbers than [`HoldTuning::default`].
    pub fn with_hold(mut self, hold: HoldTuning) -> HoldConfirm {
        self.state = HoldState::new(hold);
        self
    }

    /// What a completed hold does (called once per hold, after the frame that filled the ring).
    pub fn on_commit(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> HoldConfirm {
        self.on_commit = Some(Rc::new(f));
        self
    }

    /// A clock moved by hand ([`HoldConfirm::advance`]), for a test or a capture.
    pub fn with_manual_clock(mut self) -> HoldConfirm {
        self.clock = Clock::Manual;
        self
    }

    /// The state, read.
    pub fn state(&self) -> &HoldState {
        &self.state
    }

    /// Frames asked for since it was made (the rest proof's counter).
    pub fn frames_asked(&self) -> u64 {
        self.frames_asked
    }

    /// A press from a host (a capture's script): as the pointer pressing at `at`.
    pub fn press(&mut self, at: Option<(f32, f32)>, cx: &mut Context<Self>) {
        self.state.press(at);
        if let Clock::Live(last) = &mut self.clock {
            *last = None;
        }
        cx.notify();
    }

    /// The press ended.
    pub fn release(&mut self, cx: &mut Context<Self>) {
        self.state.release();
        cx.notify();
    }

    /// The manual clock moved on by `dt_ms` (a live clock ignores it).
    pub fn advance(&mut self, dt_ms: f32, cx: &mut Context<Self>) {
        if matches!(self.clock, Clock::Manual) {
            self.state.step(dt_ms);
            cx.notify();
        }
    }

    /// Ready for another hold (a committed one stays full until then).
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.state.reset();
        self.fired = false;
        cx.notify();
    }

    fn tick(&mut self) {
        if let Clock::Live(last) = &mut self.clock {
            let now = Instant::now();
            if let Some(then) = last.replace(now) {
                self.state
                    .step(now.duration_since(then).as_secs_f32() * 1000.0);
            }
            if !self.state.needs_frame() {
                *last = None;
            }
        }
    }
}

fn is_press_key(key: &str) -> bool {
    matches!(key, "space" | "enter")
}

impl Render for HoldConfirm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.state.set_reduced(cx.reduce_motion());
        let manual = matches!(self.clock, Clock::Manual);
        if lets_go_unfocused(manual, self.state.phase(), window.is_window_active()) {
            self.state.blur();
        }
        self.tick();
        if self.state.needs_frame() && matches!(self.clock, Clock::Live(_)) {
            self.frames_asked += 1;
            window.request_animation_frame();
        }
        if self.state.phase() == HoldPhase::Committed && !self.fired {
            self.fired = true;
            if let Some(commit) = self.on_commit.clone() {
                window.defer(cx, move |window, cx| commit(window, cx));
            }
        }
        let (hold, lit, colors) = (self.state.hold(), self.state.lit(), self.colors);
        let words = match self.state.phase() {
            HoldPhase::Holding => SharedString::from("Keep holding"),
            _ => self.words.clone(),
        };
        div()
            .id(self.id.clone())
            .track_focus(&self.focus)
            .role(Role::Button)
            .aria_label(self.name.clone())
            .aria_value(self.state.phase().word())
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(colors.ground)
            .border_1()
            .border_color(colors.edge)
            .text_color(colors.ink)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.press(Some((f32::from(e.position.x), f32::from(e.position.y))), cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.release(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.release(cx)),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.state.phase() == HoldPhase::Holding {
                    let before = this.state.phase();
                    if this
                        .state
                        .moved((f32::from(e.position.x), f32::from(e.position.y)))
                        != before
                    {
                        cx.notify();
                    }
                }
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                let key = e.keystroke.key.as_str();
                if key == "escape" {
                    this.state.escape();
                    cx.notify();
                } else if is_press_key(key) && !e.is_held && !e.keystroke.modifiers.modified() {
                    this.press(None, cx);
                }
            }))
            .on_key_up(cx.listener(|this, e: &KeyUpEvent, _, cx| {
                if is_press_key(e.keystroke.key.as_str()) {
                    this.release(cx);
                }
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        for d in ring_dots(hold.steps, lit, w, h, DOT_R) {
                            let r = px(d.r);
                            let at =
                                point(bounds.origin.x + px(d.x) - r, bounds.origin.y + px(d.y) - r);
                            let color = if d.lit { colors.lit } else { colors.track };
                            window.paint_quad(
                                fill(Bounds::new(at, size(r * 2.0, r * 2.0)), color)
                                    .corner_radii(r),
                            );
                        }
                    },
                )
                .w(px(RING_SIDE))
                .h(px(RING_SIDE))
                .flex_none(),
            )
            .child(words)
    }
}

#[cfg(test)]
#[path = "hold_tests.rs"]
mod tests;
