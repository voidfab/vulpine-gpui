//! presence: enter and exit for what comes and goes (a dropdown's menu, a confirm card, a toast) and a 150 ms hover
//! fade for list rows, on `vulpine_gpui_motion::presence`. Library-shaped: ids, booleans and elements in, no app types.
//!
//! - [`presence`]: the amount to draw and whether to keep the element mounted: an exit stays on screen until its fade
//!   ends, then unmounts. [`Present`] wraps a child in it (fade and a short rise).
//! - [`HoverFade`]: a row that tints in over 150 ms when the pointer is over it and out again when it leaves: a tint
//!   laid over the row ([`HoverFade::new`]), a row's own ground blended to its hover ground ([`HoverFade::ground`]), or
//!   its words' ink blended to their hover ink ([`HoverFade::ink`]). At rest each draws what the row drew before.
//! - 0 frames at rest: a frame is asked only while a fade runs ([`frames_asked`] counts them); Reduce Motion
//!   (`App::reduce_motion`) lands every fade at once.
//! - Without the `presence` feature nothing animates: an element is there while asked, and a hover tints at once.
//! - Two clocks: the fades, a pending line's shimmer and the charts' tally grow-in read [`motion_secs`], a step
//!   clock whose steps are cut to 50 ms, so a stall (a hidden window, a slow frame) costs a fade one capped step
//!   instead of landing it in one frame; ages (a state tile's face, a plan's run, a QR code's arrival, a host's
//!   stamps) read [`clock_secs`] on the wall, so a state ten minutes old reads ten minutes old after an idle window.
//! - [`hold_clock`] pins both clocks (a gate or a capture draws a fade mid-way, the same frame every run).
//! - [`hold_still`]: a host whose own "reduce motion" choice is not GPUI's flag lands every fade at once too; it is the
//!   kit's one such switch: a pending line's shimmer and a QR code's draw-in read it as well.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use gpui::{
    div, px, AnyElement, App, ElementId, IntoElement, ParentElement, Rgba, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
#[cfg(feature = "presence")]
use vulpine_gpui_motion::presence::{Curve, Presence, ENTER_SECS, EXIT_SECS};
#[cfg(feature = "presence")]
use vulpine_gpui_motion::step_clock::Clocks;

use crate::a11y::Node;

/// How far a fade-in rises into place, in points.
pub const RISE: f32 = 6.0;
/// A hover tint's strength at full, of the tint colour's own alpha.
pub const HOVER_STRENGTH: f32 = 0.7;

const LIVE: u64 = u64::MAX;
static HELD: AtomicU64 = AtomicU64::new(LIVE);
static ASKED: AtomicUsize = AtomicUsize::new(0);
static AT_ONCE: AtomicBool = AtomicBool::new(false);
static STILL: AtomicBool = AtomicBool::new(false);

/// A host's own reduced motion (an app with a "reduce motion" choice of its own, beside macOS's) lands every fade
/// at once, as Reduce Motion does. Process-wide; kept apart from [`land_at_once`], which a gate sets.
pub fn hold_still(on: bool) {
    STILL.store(on, Ordering::Relaxed);
}

fn at_once() -> bool {
    AT_ONCE.load(Ordering::Relaxed) || STILL.load(Ordering::Relaxed)
}

/// Lands every fade at once, as Reduce Motion does (a window's native gate sets it so a card or menu that opens in a
/// still is drawn whole, not at the first frame of its enter).
pub fn land_at_once(on: bool) {
    AT_ONCE.store(on, Ordering::Relaxed);
}

/// Pins both clocks at `secs` (`None`: the real clocks again; motion runs on from where it stood). For a gate or a
/// capture, which draws a fade at the moments it names.
pub fn hold_clock(secs: Option<f64>) {
    HELD.store(secs.map_or(LIVE, f64::to_bits), Ordering::Relaxed);
    #[cfg(feature = "presence")]
    if secs.is_none() {
        motion_clock(|clocks, _| clocks.hold(None));
    }
}

/// The process's motion clock (a step clock, `vulpine_gpui_motion::step_clock::Clocks`), read at the wall's now.
#[cfg(feature = "presence")]
fn motion_clock<T>(read: impl FnOnce(&mut Clocks, std::time::Instant) -> T) -> T {
    static CLOCKS: std::sync::Mutex<Clocks> = std::sync::Mutex::new(Clocks::new());
    let mut clocks = CLOCKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    read(&mut clocks, std::time::Instant::now())
}

/// The animation frames the fades have asked for in this process (a gate counts them across draws at rest).
pub fn frames_asked() -> usize {
    ASKED.load(Ordering::Relaxed)
}

/// The age clock, in seconds: the wall since the first read.
#[cfg(feature = "presence")]
fn clock() -> f64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    match HELD.load(Ordering::Relaxed) {
        LIVE => EPOCH
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64(),
        bits => f64::from_bits(bits),
    }
}

/// The motion clock, in seconds: moves on by the wall time between two reads, each step cut to 50 ms.
#[cfg(feature = "presence")]
fn motion() -> f64 {
    match HELD.load(Ordering::Relaxed) {
        LIVE => motion_clock(Clocks::motion_at),
        bits => f64::from_bits(bits),
    }
}

/// The motion clock in milliseconds, for the kit's other timed pieces (a pending line's shimmer), so one
/// [`hold_clock`] pins them all. Without the `presence` feature it stands at 0.
pub(crate) fn clock_ms() -> f64 {
    motion_secs() * 1000.0
}

/// The motion clock in seconds (see the module): what a fade, a shimmer or a grow-in plays on, so a stall costs it one
/// 50 ms step instead of its end. Never an age: a stamp on it reads young after an idle window ([`clock_secs`] tells
/// ages). Without the `presence` feature it stands at 0.
pub fn motion_secs() -> f64 {
    #[cfg(feature = "presence")]
    {
        motion()
    }
    #[cfg(not(feature = "presence"))]
    {
        0.0
    }
}

/// Asks `window` for its next frame on the fades' count ([`frames_asked`]), for the kit's other timed pieces (a QR
/// code drawing in).
pub(crate) fn ask_frame(window: &mut Window) {
    ASKED.fetch_add(1, Ordering::Relaxed);
    window.request_animation_frame();
}

/// The age clock in seconds (the wall since the first read), for a host that stamps a moment on it (when a fresh code
/// arrived, say) and hands the stamp back to a kit element that plays from it or tells its age: it stays true across an
/// idle window. Without the `presence` feature it stands at 0.
pub fn clock_secs() -> f64 {
    #[cfg(feature = "presence")]
    {
        clock()
    }
    #[cfg(not(feature = "presence"))]
    {
        0.0
    }
}

/// Whether the clock is pinned ([`hold_clock`]): a gate or a capture steps it, so nothing schedules a timer.
/// A host's own timed sample reads it too, so it asks no frame while a gate or a capture holds the clock.
pub fn clock_held() -> bool {
    HELD.load(Ordering::Relaxed) != LIVE
}

/// Whether a gate asked every motion to land at once ([`land_at_once`]), whatever the features (the wave band holds a
/// still wave under a window's native gate; the liquid strip lands its indicator at once).
#[cfg(any(feature = "wave-band", feature = "goo"))]
pub(crate) fn gate_lands_at_once() -> bool {
    AT_ONCE.load(Ordering::Relaxed)
}

/// Whether motion lands at once here: Reduce Motion, a gate's [`land_at_once`], or a build without the `presence`
/// feature.
pub fn lands_at_once(cx: &App) -> bool {
    !cfg!(feature = "presence") || cx.reduce_motion() || at_once()
}

/// What to draw of a thing that comes and goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// Draw it at all: asked in, or still fading out.
    pub mounted: bool,
    /// Its opacity, 0 to 1 (and how far it has risen into place).
    pub amount: f32,
}

impl Shown {
    /// Points left to rise: [`RISE`] at 0, none at 1.
    pub fn rise(&self) -> f32 {
        (1.0 - self.amount) * RISE
    }
}

#[cfg(feature = "presence")]
fn live(id: &str, init: Presence, open: bool, window: &mut Window, cx: &mut App) -> Shown {
    let state = window.use_keyed_state(
        ElementId::Name(format!("{id}-presence").into()),
        cx,
        move |_, _| init,
    );
    let now = motion();
    let reduce = cx.reduce_motion() || at_once();
    state.update(cx, |p, _| {
        p.set_reduce_motion(reduce, now);
        p.set_open(open, now);
    });
    let p = state.read(cx);
    if p.needs_frame(now) {
        ASKED.fetch_add(1, Ordering::Relaxed);
        window.request_animation_frame();
    }
    Shown {
        mounted: p.mounted(now),
        #[allow(clippy::cast_possible_truncation)]
        amount: p.amount(now) as f32,
    }
}

/// The presence of the thing keyed `id`: `open` asks it in or out; the answer says whether to draw it and how much.
/// Asks the next frame while it fades and nothing once it rests.
pub fn presence(id: &str, open: bool, window: &mut Window, cx: &mut App) -> Shown {
    #[cfg(feature = "presence")]
    {
        live(
            id,
            Presence::new(Curve::new(ENTER_SECS), Curve::new(EXIT_SECS)),
            open,
            window,
            cx,
        )
    }
    #[cfg(not(feature = "presence"))]
    {
        let _ = (id, window, cx);
        Shown {
            mounted: open,
            amount: if open { 1.0 } else { 0.0 },
        }
    }
}

/// How much of a hover tint to draw: 150 ms in and out ([`HoverFade`]'s clock).
fn hover_amount(id: &str, hovered: bool, window: &mut Window, cx: &mut App) -> f32 {
    #[cfg(feature = "presence")]
    {
        live(id, Presence::hover(), hovered, window, cx).amount
    }
    #[cfg(not(feature = "presence"))]
    {
        let _ = (id, window, cx);
        if hovered {
            1.0
        } else {
            0.0
        }
    }
}

/// What a [`Present`] runs once its exit has ended.
type OnRest = Box<dyn Fn(&mut Window, &mut App)>;

/// A child that fades and rises in when `open`, and fades out (still drawn until the fade ends) when not.
#[derive(IntoElement)]
pub struct Present {
    id: SharedString,
    open: bool,
    child: AnyElement,
    on_rest: Option<OnRest>,
}

impl Present {
    /// Runs `f` (deferred, once per draw) when the exit has ended and the child is gone, so the owner can stop
    /// drawing it (a `write_card` returns nothing then).
    pub fn on_rest(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Present {
        self.on_rest = Some(Box::new(f));
        self
    }

    pub fn new(id: impl Into<SharedString>, open: bool, child: impl IntoElement) -> Present {
        Present {
            id: id.into(),
            open,
            child: child.into_any_element(),
            on_rest: None,
        }
    }
}

impl gpui::RenderOnce for Present {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = presence(&self.id, self.open, window, cx);
        if !shown.mounted {
            if let (false, Some(f)) = (self.open, self.on_rest) {
                window.defer(cx, move |window, cx| f(window, cx));
            }
            return div().into_any_element();
        }
        div()
            .w_full()
            .relative()
            .top(px(shown.rise()))
            .opacity(shown.amount)
            .child(self.child)
            .into_any_element()
    }
}

/// What a [`HoverFade`] changes as the pointer comes and goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Paint {
    /// A tint laid over the row, at [`HOVER_STRENGTH`] of its alpha when whole.
    Tint(Rgba),
    /// The row's own ground, blended from `rest` to `hover` (a row that is opaque at rest).
    Ground { rest: Rgba, hover: Rgba },
    /// The row's words, blended from `rest` to `hover`.
    Ink { rest: Rgba, hover: Rgba },
}

/// `a` to `b` by `t` (0 to 1), channel by channel. Exactly `a` at 0 and `b` at 1.
pub fn blend(a: Rgba, b: Rgba, t: f32) -> Rgba {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let mix = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: mix(a.a, b.a),
    }
}

/// A row that tints while the pointer is over it, fading in and out over 150 ms.
#[derive(IntoElement)]
pub struct HoverFade {
    id: SharedString,
    node: Node,
    paint: Paint,
    /// The ground the row already wears (a live list's wash), under the hover tint.
    ground: Option<Rgba>,
}

impl HoverFade {
    /// `node` is the row, `id` keys its fade (unique in the window), `tint` the ground it takes on hover (laid over
    /// the row at [`HOVER_STRENGTH`]).
    pub fn new(id: impl Into<SharedString>, node: Node, tint: Rgba) -> HoverFade {
        HoverFade {
            id: id.into(),
            node,
            paint: Paint::Tint(tint),
            ground: None,
        }
    }

    /// A row on its own opaque ground `rest` that takes `hover` whole under the pointer (a sidebar entry). At
    /// rest it is `rest`, as the row drew it; under the pointer `hover`, as an instant `.hover` drew it.
    pub fn ground(id: impl Into<SharedString>, node: Node, rest: Rgba, hover: Rgba) -> HoverFade {
        HoverFade {
            id: id.into(),
            node,
            paint: Paint::Ground { rest, hover },
            ground: None,
        }
    }

    /// A row whose words go from `rest` to `hover` under the pointer (a settings rail's page): the two ends of
    /// an instant `.hover(|s| s.text_color(hover))`, faded.
    pub fn ink(id: impl Into<SharedString>, node: Node, rest: Rgba, hover: Rgba) -> HoverFade {
        HoverFade {
            id: id.into(),
            node,
            paint: Paint::Ink { rest, hover },
            ground: None,
        }
    }

    /// The row wears `ground` (a live list's wash) and the hover tint lies over it (a [`HoverFade::new`] row).
    pub fn over(mut self, ground: Option<Rgba>) -> HoverFade {
        self.ground = ground;
        self
    }
}

/// `top` laid over `under` (both straight alpha).
pub(crate) fn composite(top: Rgba, under: Rgba) -> Rgba {
    let a = top.a + under.a * (1.0 - top.a);
    if a <= 0.0 {
        return Rgba { a: 0.0, ..top };
    }
    let mix = |t: f32, u: f32| (t * top.a + u * under.a * (1.0 - top.a)) / a;
    Rgba {
        r: mix(top.r, under.r),
        g: mix(top.g, under.g),
        b: mix(top.b, under.b),
        a,
    }
}

impl gpui::RenderOnce for HoverFade {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = window.use_keyed_state(
            ElementId::Name(format!("{}-hovered", self.id).into()),
            cx,
            |_, _| false,
        );
        let on = *hovered.read(cx);
        let amount = hover_amount(&self.id, on, window, cx);
        let node = self.node.on_hover(move |now, _, cx| {
            hovered.update(cx, |state, cx| {
                if *state != *now {
                    *state = *now;
                    cx.notify();
                }
            })
        });
        match self.paint {
            Paint::Tint(mut tint) => {
                tint.a *= amount * HOVER_STRENGTH;
                if let Some(ground) = self.ground {
                    tint = composite(tint, ground);
                }
                node.bg(tint)
            }
            Paint::Ground { rest, hover } => node.bg(blend(rest, hover, amount)),
            Paint::Ink { rest, hover } => node.text_color(blend(rest, hover, amount)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blend_has_its_two_ends_and_its_middle() {
        let a = Rgba {
            r: 0.0,
            g: 0.2,
            b: 1.0,
            a: 1.0,
        };
        let b = Rgba {
            r: 1.0,
            g: 0.4,
            b: 0.0,
            a: 0.5,
        };
        assert_eq!(blend(a, b, 0.0), a);
        assert_eq!(blend(a, b, 1.0), b);
        assert_eq!(blend(a, b, 2.0), b, "clamped");
        assert_eq!(blend(a, b, -1.0), a, "clamped");
        let m = blend(a, b, 0.5);
        assert!((m.r - 0.5).abs() < 1e-6 && (m.g - 0.3).abs() < 1e-6 && (m.a - 0.75).abs() < 1e-6);
    }
}
