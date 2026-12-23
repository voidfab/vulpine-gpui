//! Dashboard cards after six reference panels, taken as a direction (finely tuned selective shaders,
//! micro-animations) rather than copied. Each card is a typed body (words and numbers in, no vulpine type) drawn
//! in a phosphor terminal frame, in any [`PaintMode`], with:
//!
//! - **selective treatments** ([`crate::chart::fx`]): one element per card carries light (the hero number's glow and
//!   raster, the lit LED cells, the spike's afterglow, the burst's core bloom, the dither inside one area), the rest
//!   stays matte and every text core stays crisp;
//! - **micro-animations** on a [`MotionQueue`]: named curves ([`ease`]), 120 to 400 ms each, started only by a change of
//!   data (or a replay, or a hover), never looping. A card at rest asks GPUI for no frame; with reduced motion on,
//!   every change lands at once.
//!
//! [`DashCard`] is the view: a body, the body it replaced (what a counter rolls from), the motion and the look. The cards:
//! [`terminal`] (a metrics pair: a hero figure over spike bars and a stepped memory area; LED rows per route),
//! [`budget`] (a tick ring for a budget's share and a beeswarm per leg), [`tracks`] (one run's lanes under a
//! playhead), [`traffic`] (a week of hours as a dot grid), [`fleet`] (an arc score over capacity rows and hosts) and
//! [`fanout`] (one request's calls as a burst). [`gallery`] shows all of them on fixtures.

use gpui::{
    div, px, AnyElement, Context, IntoElement, ParentElement, Render, Rgba, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use vulpine_gpui_motion::Easing;

pub use crate::chart::fx::GlowPath;
use vulpine_gpui_components::motion_trace::TimeSource;
use vulpine_gpui_looks::paint::PaintMode;

pub mod address;
pub mod budget;
pub mod chrome;
pub mod compact;
pub mod fanout;
pub mod fixtures;
pub mod fleet;
pub mod gallery;
pub mod hours;
pub mod latency;
pub mod map;
pub mod peers;
pub mod terminal;
pub mod tracks;
pub mod traffic;

/// A color from `0xRRGGBB`, exact (never through a token file's active palette: the cards keep their own ink).
pub const fn hex(v: u32) -> Rgba {
    Rgba {
        r: ((v >> 16) & 0xff) as f32 / 255.0,
        g: ((v >> 8) & 0xff) as f32 / 255.0,
        b: (v & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

/// The cards' colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardColors {
    /// Behind the cards.
    pub ground: Rgba,
    pub card: Rgba,
    /// The corner brackets and the edge ruler.
    pub frame: Rgba,
    /// Hairlines inside a card.
    pub rule: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    /// An unlit cell, a groove, a track.
    pub dim: Rgba,
    /// The phosphor: lit cells, bars, the ring's used share.
    pub lit: Rgba,
    /// A second series (memory, a within-budget dot).
    pub cool: Rgba,
    /// Over a budget, a spike, a slow call (the fox accent).
    pub warn: Rgba,
    pub alert: Rgba,
    /// A limit line.
    pub amber: Rgba,
    /// Two more lane colors.
    pub violet: Rgba,
    pub pink: Rgba,
    pub white: Rgba,
    /// How each selective treatment's light is drawn, painted or by the GPU.
    pub light: Lights,
    /// The card's own edge (a host's card border; `None`: the phosphor frame draws brackets only).
    pub edge: Option<Rgba>,
    /// The card's corner radius (0: square, the terminal frame).
    pub radius: f32,
    /// A score's ramp, bad to good (the fleet arc): the red, amber, green, or a token file's error, warn, ok.
    pub ramp: [Rgba; 3],
}

/// Per element, whether its light is the painted halo or the GPU light layer ([`vulpine_gpui_components::light`]:
/// closed-form blurs of the lit marks drawn under them in GPUI's pass, a trail while they move).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lights {
    /// The hero figure's halo, raster and roll trail.
    pub hero: GlowPath,
    /// The lit LED cells' glow.
    pub cells: GlowPath,
    /// The fan-out core's bloom.
    pub core: GlowPath,
    /// The spike's glow and its overshoot's afterglow.
    pub spike: GlowPath,
    /// The fleet arc's halo (painted: none, for its cost).
    pub arc: GlowPath,
}

impl Lights {
    /// The treatments, every one painted.
    pub const PAINTED: Lights = Lights {
        hero: GlowPath::Painted,
        cells: GlowPath::Painted,
        core: GlowPath::Painted,
        spike: GlowPath::Painted,
        arc: GlowPath::Painted,
    };
    /// Every treatment on the GPU.
    pub const GPU: Lights = Lights {
        hero: GlowPath::Gpu,
        cells: GlowPath::Gpu,
        core: GlowPath::Gpu,
        spike: GlowPath::Gpu,
        arc: GlowPath::Gpu,
    };
    /// What each element keeps (element by element).
    pub const KEPT: Lights = Lights::GPU;
}

impl CardColors {
    /// Green phosphor on near-black, fox orange for what needs a look.
    pub const PHOSPHOR: CardColors = CardColors {
        ground: hex(0x090b0a),
        card: hex(0x0e110f),
        frame: hex(0x4a524a),
        rule: hex(0x1f2520),
        text: hex(0xe4eade),
        muted: hex(0x7d877a),
        dim: hex(0x1b201c),
        lit: hex(0xc4ee4c),
        cool: hex(0x4fdcc0),
        warn: hex(0xff7a3d),
        alert: hex(0xff5a4e),
        amber: hex(0xffb020),
        violet: hex(0x7b61ff),
        pink: hex(0xff4f9e),
        white: hex(0xf4f6f2),
        light: Lights::KEPT,
        edge: None,
        radius: 0.0,
        ramp: [hex(0xf0473c), hex(0xf2c335), hex(0x52d68a)],
    };

    /// Amber phosphor: the same roles, a warmer tube.
    pub const AMBER: CardColors = CardColors {
        lit: hex(0xffb347),
        cool: hex(0xffd89a),
        warn: hex(0xff5f3d),
        frame: hex(0x55493a),
        dim: hex(0x221c15),
        ..CardColors::PHOSPHOR
    };
}

impl CardColors {
    /// The cards in a host's token file (`vulpine_gpui_components::theme::Theme`, the window's chosen look): every role
    /// is one of the file's tokens (the frame's brackets at a lower alpha), so a card sits in the page it is placed on
    /// instead of carrying its own phosphor palette. The light layer stays the choice per element.
    pub fn of(theme: &vulpine_gpui_components::theme::Theme) -> CardColors {
        use vulpine_gpui_components::theme::hex as token;
        let (c, k) = (&theme.color, &theme.chart);
        let series = |i: usize, or: &str| token(k.series.get(i).map_or(or, String::as_str));
        let warn = token(&k.warn);
        // Slate's second series is amber, also the warning ink. Keep
        // within-budget readings on the first (blue) series in that case.
        let cool = series(1, &k.guide);
        let cool = if cool == warn {
            series(0, &k.line)
        } else {
            cool
        };
        CardColors {
            ground: token(&c.page),
            card: token(&c.card),
            frame: vulpine_gpui_components::look::with_alpha(token(&k.guide), 0.7),
            rule: token(&c.border),
            text: token(&c.text),
            muted: token(&c.muted),
            dim: token(&k.track),
            lit: token(&k.line),
            cool,
            warn,
            alert: token(&c.error),
            amber: series(3, &k.warn),
            violet: series(2, &k.guide),
            pink: series(4, &c.error),
            white: token(&c.text),
            light: Lights::KEPT,
            edge: Some(token(&c.border)),
            radius: theme.space.radius,
            ramp: [token(&c.error), token(&k.warn), token(&c.ok)],
        }
    }

    /// Every color this ink paints with (what a test holds to a token file).
    pub fn colors(&self) -> [Rgba; 18] {
        [
            self.ramp[0],
            self.ramp[1],
            self.ramp[2],
            self.ground,
            self.card,
            self.frame,
            self.rule,
            self.text,
            self.muted,
            self.dim,
            self.lit,
            self.cool,
            self.warn,
            self.alert,
            self.amber,
            self.violet,
            self.pink,
            self.white,
        ]
    }
}

impl Default for CardColors {
    fn default() -> Self {
        CardColors::PHOSPHOR
    }
}

/// The named curves and durations (seconds). Every motion here is one of these.
pub mod ease {
    use vulpine_gpui_motion::{Easing, StepPosition};

    /// Material's emphasized decelerate: quick out, long settle (a ring's sweep, a playhead's scrub).
    pub const SETTLE: Easing = Easing::CubicBezier(0.2, 0.0, 0.0, 1.0);
    /// An exponential-feeling ease out (a counter's roll, a burst's bloom, an arc's needle).
    pub const OUT_EXPO: Easing = Easing::CubicBezier(0.16, 1.0, 0.3, 1.0);
    /// A back-out with a 10 % overshoot (a spike that pops, a callout that lands).
    pub const POP: Easing = Easing::CubicBezier(0.34, 1.56, 0.64, 1.0);
    /// A plain ease out (an afterglow fading, a hover lifting).
    pub const OUT: Easing = Easing::EaseOut;
    /// Linear: a master clock a chart staggers itself (the swarm's dots).
    pub const LINEAR: Easing = Easing::Linear;

    /// LED cells one at a time: `n` steps, each jumping on at its step's start.
    pub const fn cells(n: u32) -> Easing {
        Easing::Steps(n, StepPosition::JumpStart)
    }

    pub const COUNT: f64 = 0.36;
    pub const SWEEP: f64 = 0.40;
    pub const FILL: f64 = 0.32;
    pub const POP_IN: f64 = 0.26;
    pub const GLOW_OUT: f64 = 0.40;
    pub const HOVER: f64 = 0.12;
    /// The stagger between rows that fill one after another.
    pub const ROW_STAGGER: f64 = 0.05;
}

/// One motion a change starts: a key, its delay and length (seconds) and its curve; it runs from 0 to 1, or from 1
/// to 0 when `down`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub key: &'static str,
    pub delay: f64,
    pub duration: f64,
    pub easing: Easing,
    pub down: bool,
}

impl Cue {
    pub const fn new(key: &'static str, duration: f64, easing: Easing) -> Cue {
        Cue {
            key,
            delay: 0.0,
            duration,
            easing,
            down: false,
        }
    }

    pub const fn after(mut self, delay: f64) -> Cue {
        self.delay = delay;
        self
    }

    /// Runs from 1 to 0 (an afterglow that fades).
    pub const fn down(mut self) -> Cue {
        self.down = true;
        self
    }
}

#[derive(Clone, Copy, Debug)]
struct Running {
    cue: Cue,
    start: f64,
}

/// The motions in flight. Pure: time is the caller's (seconds), so a test or a frame strip steps it exactly.
#[derive(Clone, Debug, Default)]
pub struct MotionQueue {
    running: Vec<Running>,
    reduce: bool,
}

/// Every key's eased value at one instant (a key not running reads at rest: 1, or 0 for a `down` cue that ended).
#[derive(Clone, Debug, Default)]
pub struct Phase {
    values: Vec<(&'static str, f32)>,
    /// The instant it was read at (seconds on the card's clock; 0 at rest): what a trail decays by.
    pub now: f64,
}

impl Phase {
    /// The value of `key`: its eased progress while it runs, 1 at rest.
    pub fn get(&self, key: &str) -> f32 {
        self.values
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(1.0, |(_, v)| *v)
    }

    /// The value of a `down` key: its fading value while it runs, 0 at rest.
    pub fn fading(&self, key: &str) -> f32 {
        self.values
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(0.0, |(_, v)| *v)
    }

    /// Everything at rest.
    pub fn rest() -> Phase {
        Phase::default()
    }

    /// Whether `key` is still running (a trail is kept only while its motion runs).
    pub fn running(&self, key: &str) -> bool {
        self.values.iter().any(|(k, _)| *k == key)
    }
}

/// A stable id for one element's trail (FNV-1a of its name): the same element keeps one history across frames.
pub fn key(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

impl MotionQueue {
    pub fn new(reduce_motion: bool) -> Self {
        MotionQueue {
            running: Vec::new(),
            reduce: reduce_motion,
        }
    }

    pub fn reduce_motion(&self) -> bool {
        self.reduce
    }

    /// Reduced motion on lands everything in flight at once.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce = on;
        if on {
            self.running.clear();
        }
    }

    /// Starts `cues` at `now` (a key already running restarts); nothing under reduced motion.
    pub fn play(&mut self, cues: &[Cue], now: f64) {
        if self.reduce {
            return;
        }
        for cue in cues {
            self.running.retain(|r| r.cue.key != cue.key);
            self.running.push(Running {
                cue: *cue,
                start: now,
            });
        }
    }

    /// Drops what has ended by `now`.
    pub fn step(&mut self, now: f64) {
        self.running
            .retain(|r| now < r.start + r.cue.delay + r.cue.duration);
    }

    /// Whether anything still moves at `now` (a frame is wanted).
    pub fn moving(&self, now: f64) -> bool {
        self.running
            .iter()
            .any(|r| now < r.start + r.cue.delay + r.cue.duration)
    }

    /// Every running key's value at `now`.
    pub fn phase(&self, now: f64) -> Phase {
        Phase {
            now,
            values: self
                .running
                .iter()
                .map(|r| {
                    let t =
                        ((now - r.start - r.cue.delay) / r.cue.duration.max(1e-6)).clamp(0.0, 1.0);
                    let v = r.cue.easing.apply(t) as f32;
                    (r.cue.key, if r.cue.down { 1.0 - v } else { v })
                })
                .collect(),
        }
    }
}

/// The user's reduced-motion setting on macOS (`false` where it cannot be read).
pub fn system_reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        vulpine_gpui_motion::system_prefers_reduced_motion().unwrap_or(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// A card's body: its data in words and numbers, what a change of it plays, and how it is drawn.
pub trait DashBody: Clone + PartialEq + 'static {
    /// The card's name (its region's label).
    fn name(&self) -> SharedString;
    /// Its width in px (the height follows the content).
    fn width(&self) -> f32;
    /// What a change from `old` plays (`None`: the card's entrance).
    fn cues(&self, old: Option<&Self>) -> Vec<Cue>;
    /// The body at `phase`; `old` is what it replaced (a counter rolls from it).
    fn draw(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement;
    /// The body at a glance, for a grid that must hold several cards and what follows them on one screen (about
    /// 80 px of body: the one figure and the one chart, no legend). `None`: the card has no compact form and draws in
    /// full.
    fn draw_compact(
        &self,
        _old: Option<&Self>,
        _phase: &Phase,
        _look: PaintMode,
        _ink: &CardColors,
    ) -> Option<AnyElement> {
        None
    }
}

/// A card: a body in its frame, its motion, its look and its ink.
pub struct DashCard<P: DashBody> {
    body: P,
    old: Option<P>,
    motion: MotionQueue,
    look: PaintMode,
    ink: CardColors,
    clock: TimeSource,
    hovered: bool,
    fill: bool,
    compact: bool,
}

impl<P: DashBody> DashCard<P> {
    /// `body` at rest (the first paint is instant: a window opens on still cards; [`DashCard::replay`] plays the entrance).
    pub fn new(body: P, look: PaintMode, ink: CardColors, reduce_motion: bool) -> Self {
        DashCard {
            body,
            old: None,
            motion: MotionQueue::new(reduce_motion),
            look,
            ink,
            clock: TimeSource::Live,
            hovered: false,
            fill: false,
            compact: false,
        }
    }

    /// The card fills the cell its host gives it (its body's width is then the cell's least width, not its fixed one),
    /// with no ground margin of its own: a card placed in a page's grid.
    pub fn set_fill(&mut self, on: bool) {
        self.fill = on;
    }

    pub fn fills(&self) -> bool {
        self.fill
    }

    /// Draw the body's compact form ([`DashBody::draw_compact`]) when it has one.
    pub fn set_compact(&mut self, on: bool) {
        self.compact = on;
    }

    pub fn body(&self) -> &P {
        &self.body
    }

    /// New data: plays what the change cues. The same data plays nothing (a poll that changed nothing costs no frame).
    pub fn set(&mut self, body: P) {
        if body == self.body {
            return;
        }
        let now = self.clock.now();
        let cues = body.cues(Some(&self.body));
        self.old = Some(std::mem::replace(&mut self.body, body));
        self.motion.play(&cues, now);
    }

    /// Plays the entrance again.
    pub fn replay(&mut self) {
        let now = self.clock.now();
        self.old = None;
        let cues = self.body.cues(None);
        self.motion.play(&cues, now);
    }

    pub fn set_look(&mut self, look: PaintMode) {
        self.look = look;
    }

    pub fn set_ink(&mut self, ink: CardColors) {
        self.ink = ink;
    }

    pub fn set_reduce_motion(&mut self, on: bool) {
        self.motion.set_reduce_motion(on);
    }

    pub fn set_clock(&mut self, clock: TimeSource) {
        self.clock = clock;
    }

    /// Whether the card still moves (it asks for frames only while this is true).
    pub fn moving(&self) -> bool {
        self.motion.moving(self.clock.now())
    }

    fn hover(&mut self, on: bool) {
        if self.hovered == on {
            return;
        }
        self.hovered = on;
        let cue = Cue::new("hover", ease::HOVER, ease::OUT);
        let now = self.clock.now();
        self.motion.play(&[if on { cue } else { cue.down() }], now);
    }

    /// How lifted the card is (0..1): eased toward the hover state.
    fn lift(&self, phase: &Phase) -> f32 {
        match (self.hovered, self.motion.reduce_motion()) {
            (true, _) => phase.get("hover"),
            (false, false) => phase.fading("hover"),
            (false, true) => 0.0,
        }
    }
}

impl<P: DashBody> Render for DashCard<P> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.clock.now();
        self.motion.step(now);
        let phase = self.motion.phase(now);
        if self.motion.moving(now) && self.clock == TimeSource::Live {
            window.request_animation_frame();
        }
        let lift = self.lift(&phase);
        let compact = self
            .compact
            .then(|| {
                self.body
                    .draw_compact(self.old.as_ref(), &phase, self.look, &self.ink)
            })
            .flatten();
        let body = compact.unwrap_or_else(|| {
            self.body
                .draw(self.old.as_ref(), &phase, self.look, &self.ink)
        });
        let width = if self.fill {
            None
        } else {
            Some(self.body.width())
        };
        let card = chrome::frame(self.body.name(), width, lift, &self.ink)
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.hover(*on);
                cx.notify();
            }))
            .child(body);
        if self.fill {
            return div().size_full().flex().flex_col().child(card.flex_1());
        }
        div().p(px(10.0)).bg(self.ink.ground).child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_runs_its_curve_then_rests_and_asks_for_nothing() {
        let mut m = MotionQueue::new(false);
        m.play(&[Cue::new("count", 0.4, ease::LINEAR).after(0.1)], 10.0);
        assert!(m.moving(10.0));
        assert_eq!(m.phase(10.05).get("count"), 0.0);
        assert!((m.phase(10.3).get("count") - 0.5).abs() < 1e-4);
        m.step(10.6);
        assert!(!m.moving(10.6));
        assert_eq!(m.phase(10.6).get("count"), 1.0);
    }

    #[test]
    fn a_down_cue_fades_to_zero_and_reduced_motion_plays_nothing() {
        let mut m = MotionQueue::new(false);
        m.play(&[Cue::new("glow", 0.4, ease::LINEAR).down()], 0.0);
        assert_eq!(m.phase(0.0).fading("glow"), 1.0);
        assert!((m.phase(0.2).fading("glow") - 0.5).abs() < 1e-4);
        m.step(0.5);
        assert_eq!(m.phase(0.5).fading("glow"), 0.0);
        let mut still = MotionQueue::new(true);
        still.play(&[Cue::new("count", 0.4, ease::LINEAR)], 0.0);
        assert!(!still.moving(0.0));
        assert_eq!(still.phase(0.0).get("count"), 1.0);
    }

    #[test]
    fn the_pop_curve_overshoots_and_the_cells_curve_steps() {
        let peak = (1..100)
            .map(|i| ease::POP.apply(i as f64 / 100.0))
            .fold(0.0_f64, f64::max);
        assert!(peak > 1.05 && peak < 1.2, "{peak}");
        let steps = ease::cells(4);
        assert_eq!(steps.apply(0.1), 0.25);
        assert_eq!(steps.apply(0.6), 0.75);
        assert_eq!(steps.apply(1.0), 1.0);
    }

    #[test]
    fn every_duration_is_a_micro_animation() {
        for d in [
            ease::COUNT,
            ease::SWEEP,
            ease::FILL,
            ease::POP_IN,
            ease::GLOW_OUT,
            ease::HOVER,
        ] {
            assert!((0.12..=0.40).contains(&d), "{d}");
        }
    }

    /// A card in a token file wears only that file's colors (no stray phosphor ink), dark and light, Fox and Slate.
    #[test]
    fn a_token_ink_paints_only_the_files_colors() {
        use vulpine_gpui_components::theme::{hex as token, TokenSet};
        let rgb = |c: Rgba| [c.r, c.g, c.b].map(|v| (v * 255.0).round() as i32);
        for set in TokenSet::ALL {
            for dark in [true, false] {
                let theme = set.theme(dark);
                let (c, k) = (&theme.color, &theme.chart);
                let mut tokens: Vec<[i32; 3]> = [
                    &c.page,
                    &c.card,
                    &c.border,
                    &c.text,
                    &c.text_soft,
                    &c.muted,
                    &c.hint,
                    &c.error,
                    &c.ok,
                    &c.button,
                    &c.focus,
                    &k.line,
                    &k.guide,
                    &k.track,
                    &k.warn,
                    &k.heat_low,
                    &k.heat_high,
                ]
                .into_iter()
                .map(|s| rgb(token(s)))
                .collect();
                tokens.extend(k.series.iter().map(|s| rgb(token(s))));
                let ink = CardColors::of(&theme);
                assert_ne!(
                    ink.cool, ink.warn,
                    "{set:?} dark={dark}: an on-time step must not look late"
                );
                for (i, color) in ink.colors().into_iter().enumerate() {
                    assert!(
                        tokens.contains(&rgb(color)),
                        "{set:?} dark={dark}: color {i} {color:?} is not a token"
                    );
                }
                assert!(ink.edge.is_some() && ink.radius > 0.0);
            }
        }
    }

    #[test]
    fn hex_is_exact() {
        let c = hex(0xff7a3d);
        assert_eq!(
            (c.r, c.g, c.b, c.a),
            (1.0, 122.0 / 255.0, 61.0 / 255.0, 1.0)
        );
    }
}
