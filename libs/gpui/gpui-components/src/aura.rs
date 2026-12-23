//! The listening glow in GPUI's own frame: the painter for [`vulpine_gpui_looks::aura`] on the in-frame GPU painter
//! every kit window links (a commit on the voidfab/gpui-fast fork), and [`AuraView`], a view that drives it from a
//! voice's loudness with `vulpine_gpui_motion::voice_env` (after audio-borealis, 0BSD; the paint after Libraries.dev
//! voice-glow, MIT; both notices beside `vulpine-gpui-looks` and `vulpine-gpui-motion`).
//!
//! ```ignore
//! let glow = cx.new(|_| AuraView::new(Dress::default()));   // behind a box, absolutely over its whole bounds
//! glow.update(cx, |g, cx| g.hear(0.08, cx));                 // a mic reading (an RMS)
//! glow.update(cx, |g, cx| g.speak(Some(0.05), cx));          // a played reading; None when the reply stops
//! glow.update(cx, |g, cx| g.set_thinking(true, cx));         // the beam sweeps while something is worked on
//! ```
//!
//! - **One quad, one pass.** A paint covers the strip of its box the glow can reach ([`Aura::reach`]) at the box's
//!   foot, at its place in the draw order: clipped by its ancestors (the rounded clip groups' corners kept) and
//!   covered by whatever is painted after it. Nothing reads the frame back; the window needs no renderer patch.
//! - **0 frames at rest.** [`AuraView`] asks for a frame only while its envelope, its sweep or its palette moves;
//!   silence comes to exact rest (`voice_env`'s snap), and then it paints nothing and asks for nothing
//!   ([`AuraView::frames_asked`] counts the asks).
//! - **Reduce Motion** (its own switch, or `App::reduce_motion`): the lobes do not flow, the hue holds, the beam stands
//!   still at the centre; the glow still follows the level, which is the information.
//! - **Listen, think, speak.** The mic's readings while listening, the played reply's while speaking (its palette mixed
//!   in over 0.4 s in OKLab), the gathered beam while thinking: one glow, three legs.
//! - **Pulse** ([`AuraView::with_pulse`]): the played reply's spectrum through `vulpine_gpui_motion::onsets`, so each
//!   syllable onset swells the lobes of its band group and lifts the glow a little ([`pulse_voice`]), decaying on the
//!   view's clock between readings. Never under Reduce Motion; spent pulses are exact rest. A pulse moves the glow's
//!   light by less than WCAG 2.3.1's flash (`tests/aura_gate.rs` holds it).
//! - **Noise floor** ([`AuraView::with_noise_floor`]): the mic's readings over voice-ring's adaptive floor
//!   (`voice_env::NoiseFloor`), so a fan or a hum is no voice and asks for no frame.
//!
//! One painter per window, registered at the first paint (its pipeline compiled from [`vulpine_gpui_looks::aura::MSL`]
//! then, once per window and color format). [`snapshot`] counts the process's paints and errors. `tests/aura_gate.rs`
//! holds the pixels against the CPU twin and the rest.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

#[path = "aura_turn.rs"]
mod turn;
pub use turn::{CaptionInk, TurnLine};

use gpui::{
    canvas, div, fill, point, px, size, Bounds, Context, IntoElement, ParentElement, Pixels,
    Render, Rgba, Styled, Window,
};
use vulpine_gpui_looks::aura::dots::{self, Dot, Halftone};
use vulpine_gpui_looks::aura::{Aura, BeamPose, Dress, Sweep, Voice};
use vulpine_gpui_motion::onsets::{Onsets, Pulses};
use vulpine_gpui_motion::voice_env::{
    group_bands, AuraFrame, Config, Driver, Levels, NoiseFloor, BAND_COUNT, LOBES,
};

// The soft glow's Metal pass on the in-frame painter is macOS's (aura_painter.rs); the view, its voice and the dot
// screen build on every target, so a phone draws the listening dots as GPUI quads.
#[cfg(target_os = "macos")]
#[path = "aura_painter.rs"]
mod painter;
#[cfg(target_os = "macos")]
pub use painter::{paint, Shot};

/// Off macOS there is no in-frame painter: the soft glow draws nothing (a host draws the dots,
/// [`AuraView::with_dots`]).
#[cfg(not(target_os = "macos"))]
pub fn paint(_window: &mut Window, _host: Bounds<Pixels>, _aura: Aura) {}

/// The process's glows, from any thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Snapshot {
    /// Glow paints drawn (each box, each frame it shows).
    pub paints: u64,
    /// Painters registered (one per window that drew a glow).
    pub painters: u64,
    /// Callback errors (logged; the box draws without its glow that frame).
    pub errors: u64,
}

pub(crate) static PAINTS: AtomicU64 = AtomicU64::new(0);
pub(crate) static PAINTERS: AtomicU64 = AtomicU64::new(0);
pub(crate) static ERRORS: AtomicU64 = AtomicU64::new(0);

pub fn snapshot() -> Snapshot {
    Snapshot {
        paints: PAINTS.load(Relaxed),
        painters: PAINTERS.load(Relaxed),
        errors: ERRORS.load(Relaxed),
    }
}

/// A voice frame as the look reads it.
pub fn voice_of(frame: &AuraFrame) -> Voice {
    Voice {
        level: frame.level,
        rise: frame.glow,
        hue: frame.hue,
        lobe_x: frame.lobe_x,
        lobe_amplitude: frame.lobe_amplitude,
    }
}

/// How much a full pulse swells its lobes' height (a share of their height). Held under WCAG 2.3.1's flash with a
/// margin over every palette the conversation window shows (`tests/aura_gate.rs`, `FLASH_BOUND`).
pub const PULSE_LOBE: f32 = 0.38;
/// How much of the rise left to full a full pulse adds.
pub const PULSE_RISE: f32 = 0.05;

/// A voice frame with the onset pulses on it: each lobe swells with its band's group (the lows' centre lobe with the
/// low pulse, the low mids and mids with the mid pulse, the highs with the high one) and the rise lifts with the
/// strongest. A silent frame stays silent: a pulse never lights a glow that is not already rising.
pub fn pulse_voice(mut voice: Voice, pulses: Pulses) -> Voice {
    if voice.rise <= 0.0 || pulses.is_rest() {
        return voice;
    }
    let [low, mid, high] = pulses.to_array();
    for (amplitude, lobe) in voice.lobe_amplitude.iter_mut().zip(LOBES) {
        let pulse = match lobe.band {
            0 => low,
            1 | 2 => mid,
            _ => high,
        };
        *amplitude *= 1.0 + PULSE_LOBE * pulse.clamp(0.0, 1.0);
    }
    voice.rise += (1.0 - voice.rise).max(0.0) * PULSE_RISE * pulses.max().clamp(0.0, 1.0);
    voice
}

/// `n` noise floors each at 0 (one silent reading), not at the first reading: the mic's bands come only while it hears
/// more than a quiet room, so a window's first reading is a voice, not the room.
fn zeroed_floors(n: usize) -> Vec<NoiseFloor> {
    let mut floor = NoiseFloor::default();
    floor.read(0.0, 0.0);
    vec![floor; n]
}

/// How often a second the dots' sparks are dealt again while the glow moves.
pub const SPARK_RATE: f64 = 15.0;

/// Paints `aura` through `screen` over `host` (the box it rises in): each [`Dot`] a filled circle (or a square cell on
/// a square screen), one GPUI quad, so it draws in any window with no GPU painter (headless included). A dark glow
/// paints nothing; the `seed` deals the sparks (none without one). The dots go through `buf`, which a host painting
/// every frame keeps.
pub fn paint_dots(
    window: &mut Window,
    host: Bounds<Pixels>,
    aura: &Aura,
    screen: &Halftone,
    seed: Option<u32>,
    buf: &mut Vec<Dot>,
) {
    dots::dots_into(aura, screen, seed, buf);
    if buf.is_empty() {
        return;
    }
    PAINTS.fetch_add(1, Relaxed);
    for d in buf.iter() {
        let r = px(d.radius);
        let at = point(
            host.origin.x + px(d.center[0]) - r,
            host.origin.y + px(d.center[1]) - r,
        );
        let [red, green, blue, alpha] = d.color;
        let color = Rgba {
            r: red,
            g: green,
            b: blue,
            a: alpha,
        };
        let corner = if d.square { px(0.0) } else { r };
        let cell = Bounds::new(at, size(r * 2.0, r * 2.0));
        window.paint_quad(fill(cell, color).corner_radii(corner));
    }
}

/// The view's clock: the wall clock, or one a host (a test, a capture) moves by hand.
#[derive(Clone, Copy, Debug)]
enum Clock {
    Live(Instant),
    Manual(f64),
}

/// The listening glow over a box: absolutely over the box's whole bounds (it paints only the foot it reaches), drawn
/// before the box's content so the content sits over it.
pub struct AuraView {
    driver: Driver,
    sweep: Sweep,
    style: Dress,
    /// The newest mic reading (an RMS), held until the next.
    heard: f32,
    /// The newest played reading while a reply plays.
    spoken: Option<f32>,
    /// How far the speaking palette is mixed in, 0..1.
    mix: f32,
    /// When the newest mic and played readings came (the view's clock).
    heard_at: f64,
    spoken_at: f64,
    reduced: bool,
    clock: Clock,
    last: Option<f64>,
    frames_asked: u64,
    /// The mic's adaptive noise floor, when on.
    floor: Option<NoiseFloor>,
    /// The onset detector for the played reply's spectrum, when on, and whether the pulse shows.
    onsets: Option<Onsets>,
    pulse: bool,
    /// When the newest spectrum came (the view's clock); `None` before one and after the reply.
    spectrum_at: Option<f64>,
    /// Reduce Motion as the newest draw read it (the pulse holds still under it).
    still: bool,
    /// The spectra's band centres (Hz), when the lobes follow the real spectrum.
    centres: Option<Vec<f32>>,
    /// The played reply's newest five lobe bands and when they came.
    spoken_bands: Option<([f32; BAND_COUNT], f64)>,
    /// The mic's newest five lobe bands (over each bin's floor) and when they came.
    heard_bands: Option<([f32; BAND_COUNT], f64)>,
    /// The mic's noise floor per bin, and the floored bins (one buffer, reused).
    bin_floors: Vec<NoiseFloor>,
    floored: Vec<f32>,
    /// The mic's onset detector (the pulse while listening) and when its newest spectrum came.
    heard_onsets: Option<Onsets>,
    heard_spectrum_at: Option<f64>,
    /// The dot screen the glow is drawn through, or none (the soft glow).
    screen: Option<Halftone>,
    /// The dots' buffer, kept across frames (the paint closure borrows it).
    dot_buf: Rc<RefCell<Vec<Dot>>>,
}

impl AuraView {
    /// The speaking palette's ease, seconds (time constant).
    pub const MIX: f32 = 0.4;
    /// A step longer than this (a stall, a hidden window) is read as this.
    pub const MAX_STEP: f32 = 0.1;
    /// A reading older than this, seconds, is silence: readings come about 30 a second while a voice or a reply
    /// runs, so a lost `level off` or `speak off` never holds the glow (or its frames) for ever.
    pub const STALE: f64 = 0.5;

    /// A glow in `style`; its `second` palette is the speaking one.
    pub fn new(style: Dress) -> AuraView {
        AuraView {
            driver: Driver::default(),
            sweep: Sweep::new(false),
            style,
            heard: 0.0,
            spoken: None,
            mix: 0.0,
            heard_at: 0.0,
            spoken_at: 0.0,
            reduced: false,
            clock: Clock::Live(Instant::now()),
            last: None,
            frames_asked: 0,
            floor: None,
            onsets: None,
            pulse: false,
            spectrum_at: None,
            still: false,
            centres: None,
            spoken_bands: None,
            heard_bands: None,
            bin_floors: Vec::new(),
            floored: Vec::new(),
            heard_onsets: None,
            heard_spectrum_at: None,
            screen: None,
            dot_buf: Rc::default(),
        }
    }

    /// The glow drawn through `screen`, dots whose size and light follow the glow's own ([`dots`]), in place of the
    /// soft glow. The same voice, sweep, rest and Reduce Motion drive both.
    pub fn with_dots(mut self, screen: Halftone) -> AuraView {
        self.screen = Some(screen);
        self
    }

    /// The dot screen on (`Some`) or off (the soft glow), from the next frame on.
    pub fn set_dots(&mut self, screen: Option<Halftone>, cx: &mut Context<Self>) {
        if screen != self.screen {
            self.screen = screen;
            cx.notify();
        }
    }

    /// The dot screen the glow is drawn through, if any.
    pub fn dots(&self) -> Option<Halftone> {
        self.screen
    }

    /// The spectra ([`AuraView::speak_spectrum`], [`AuraView::hear_spectrum`]) come as bins centred at `centres_hz`
    /// (low to high): the lobes follow them, the mic's run over a noise floor per bin, and the mic gets an onset
    /// detector of its own (it pulses while [`AuraView::pulse`] is on).
    pub fn with_band_centres(mut self, centres_hz: &[f32]) -> AuraView {
        self.centres = Some(centres_hz.to_vec());
        self.bin_floors = zeroed_floors(centres_hz.len());
        self.floored = Vec::with_capacity(centres_hz.len());
        self.heard_onsets = Some(Onsets::with_centres(centres_hz));
        self
    }

    /// The lobes' five bands as the envelope follows them now (a readout; 0..1, low to high).
    pub fn lobe_bands(&self) -> [f32; BAND_COUNT] {
        self.driver.state().bands
    }

    /// One reading of the mic's spectrum (each bin 0..1, at the centres [`AuraView::with_band_centres`] named), or
    /// `None` when the mic stops. With the noise floor ([`AuraView::with_noise_floor`]) each bin runs over its own
    /// floor (from 0: the first syllable a window hears is not taken for the room; a steady sound in a band is taken
    /// out within seconds, as the loudness's floor takes out a fan that starts mid-listen); the bins move the lobes
    /// and, with the pulse, fire the mic's own onsets. Without centres it does nothing.
    pub fn hear_spectrum(&mut self, bins: Option<&[f32]>, cx: &mut Context<Self>) {
        let now = self.now();
        let (Some(centres), Some(onsets)) = (self.centres.as_ref(), self.heard_onsets.as_mut())
        else {
            return;
        };
        let Some(bins) = bins else {
            onsets.reset();
            self.heard_spectrum_at = None;
            self.heard_bands = None;
            return;
        };
        let dt = self
            .heard_spectrum_at
            .map_or(1.0 / 30.0, |at| (now - at).max(0.0) as f32);
        if self.bin_floors.len() != bins.len() {
            self.bin_floors = zeroed_floors(bins.len());
        }
        let floored = self.floor.is_some();
        self.floored.clear();
        self.floored.extend(
            bins.iter()
                .zip(self.bin_floors.iter_mut())
                .map(|(v, floor)| if floored { floor.read(*v, dt) } else { *v }),
        );
        self.heard_bands = Some((group_bands(&self.floored, centres), now));
        onsets.push(&self.floored, dt);
        self.heard_spectrum_at = Some(now);
        if self.pulse && onsets.fired().iter().any(|f| *f) {
            cx.notify();
        }
    }

    /// The mic's readings over voice-ring's adaptive noise floor (a steady fan or hum reads as silence).
    pub fn with_noise_floor(mut self) -> AuraView {
        self.floor = Some(NoiseFloor::default());
        self
    }

    /// The played reply's spectrum ([`AuraView::speak_spectrum`]) through `onsets`, the pulse shown.
    pub fn with_pulse(mut self, onsets: Onsets) -> AuraView {
        self.onsets = Some(onsets);
        self.pulse = true;
        self
    }

    /// Whether the pulse shows (a view made without a detector never pulses).
    pub fn pulse(&self) -> bool {
        self.pulse && self.onsets.is_some()
    }

    /// The pulse shown, or not (off, its pulses are dropped at once).
    pub fn set_pulse(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.pulse {
            self.pulse = on;
            if let Some(onsets) = self.onsets.as_mut() {
                onsets.reset();
            }
            if let Some(onsets) = self.heard_onsets.as_mut() {
                onsets.reset();
            }
            self.spectrum_at = None;
            self.heard_spectrum_at = None;
            cx.notify();
        }
    }

    /// One reading of the played reply's spectrum (each bin 0..1, as the detector was made for), or `None` when the
    /// reply stops. A syllable onset fires a pulse, which decays on the view's clock.
    pub fn speak_spectrum(&mut self, bins: Option<&[f32]>, cx: &mut Context<Self>) {
        let now = self.now();
        // The reply's five lobe bands, when the lobes follow the spectrum
        if let Some(centres) = self.centres.as_ref() {
            self.spoken_bands = bins.map(|bins| (group_bands(bins, centres), now));
        }
        let Some(onsets) = self.onsets.as_mut() else {
            return;
        };
        let Some(bins) = bins else {
            onsets.reset();
            self.spectrum_at = None;
            return;
        };
        let dt = self
            .spectrum_at
            .map_or(1.0 / 30.0, |at| (now - at).max(0.0) as f32);
        onsets.push(bins, dt);
        self.spectrum_at = Some(now);
        if self.pulse && onsets.fired().iter().any(|f| *f) {
            cx.notify();
        }
    }

    /// The pulses now (a readout; what the next draw puts on the lobes).
    pub fn pulses(&self) -> Pulses {
        self.pulses_now(self.now())
    }

    /// The pulses at `now`: none while the pulse is off, under Reduce Motion or before a spectrum. The reply's and the
    /// mic's, the stronger of each group.
    fn pulses_now(&self, now: f64) -> Pulses {
        if !self.pulse || self.still {
            return Pulses::REST;
        }
        let after = |onsets: &Option<Onsets>, at: Option<f64>| match (onsets, at) {
            (Some(onsets), Some(at)) => onsets.after((now - at).max(0.0) as f32).to_array(),
            _ => [0.0; 3],
        };
        let spoken = after(&self.onsets, self.spectrum_at);
        // the mic's own syllables while it listens; while a reply plays, what the mic hears is mostly the reply
        let heard = if self.spoken_now(now).is_some() {
            [0.0; 3]
        } else {
            after(&self.heard_onsets, self.heard_spectrum_at)
        };
        Pulses::from_array(std::array::from_fn(|g| spoken[g].max(heard[g])))
    }

    /// The five lobe bands at `now`: the reply's while it plays, else the mic's, each only while fresh
    /// ([`AuraView::STALE`]); `None` (the loudness's own wobble) without them.
    fn bands_now(&self, now: f64) -> Option<[f32; BAND_COUNT]> {
        let fresh = |b: Option<([f32; BAND_COUNT], f64)>| {
            b.filter(|(_, at)| now - at <= AuraView::STALE)
                .map(|(b, _)| b)
        };
        if self.spoken_now(now).is_some() {
            fresh(self.spoken_bands)
        } else {
            fresh(self.heard_bands)
        }
    }

    /// Reduce Motion on (or off) for this glow alone.
    pub fn with_reduced_motion(mut self, reduced: bool) -> AuraView {
        self.reduced = reduced;
        self
    }

    /// A clock a host moves by hand ([`AuraView::advance`]), from 0.
    pub fn with_manual_clock(mut self) -> AuraView {
        self.clock = Clock::Manual(0.0);
        self
    }

    /// The manual clock moved on by `dt` seconds (a live clock ignores it).
    pub fn advance(&mut self, dt: f64, cx: &mut Context<Self>) {
        if let Clock::Manual(t) = &mut self.clock {
            *t += dt;
            cx.notify();
        }
    }

    fn now(&self) -> f64 {
        match self.clock {
            Clock::Live(start) => start.elapsed().as_secs_f64(),
            Clock::Manual(t) => t,
        }
    }

    /// One mic reading, an RMS (about 0.03 to 0.2 for a voice); 0 for the mic turned off.
    pub fn hear(&mut self, loudness: f32, cx: &mut Context<Self>) {
        let loudness = loudness.max(0.0);
        let now = self.now();
        // Over the adaptive floor, which moves on the readings' own clock
        let since = (now - self.heard_at).max(0.0) as f32;
        let loudness = match self.floor.as_mut() {
            Some(floor) => floor.read(loudness, since),
            None => loudness,
        };
        let was = self.heard_now(now);
        self.heard = loudness;
        self.heard_at = now;
        if self.heard_now(now) != was {
            cx.notify();
        }
    }

    /// One played reading while a reply plays (an RMS), or `None` when it stops.
    pub fn speak(&mut self, loudness: Option<f32>, cx: &mut Context<Self>) {
        let loudness = loudness.map(|l| l.max(0.0));
        let now = self.now();
        let was = self.spoken_now(now);
        self.spoken = loudness;
        self.spoken_at = now;
        if self.spoken_now(now) != was {
            cx.notify();
        }
    }

    /// The mic's reading at `now`: 0 once it is older than [`AuraView::STALE`].
    fn heard_now(&self, now: f64) -> f32 {
        if now - self.heard_at > AuraView::STALE {
            0.0
        } else {
            self.heard
        }
    }

    /// The played reading at `now`: none once it is older than [`AuraView::STALE`].
    fn spoken_now(&self, now: f64) -> Option<f32> {
        self.spoken
            .filter(|_| now - self.spoken_at <= AuraView::STALE)
    }

    /// Whether the beam is asked to sweep.
    pub fn thinking(&self) -> bool {
        self.sweep.is_on()
    }

    /// The beam sweeps while something is worked on (on), and lets go (off).
    pub fn set_thinking(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.sweep.is_on() {
            self.sweep.set_on(on);
            cx.notify();
        }
    }

    pub fn set_style(&mut self, style: Dress, cx: &mut Context<Self>) {
        if style != self.style {
            self.style = style;
            cx.notify();
        }
    }

    /// Frames asked for since the view was made (the rest proof's counter).
    pub fn frames_asked(&self) -> u64 {
        self.frames_asked
    }

    /// Nothing heard, nothing moving: the view paints nothing and asks for nothing.
    pub fn at_rest(&self) -> bool {
        let now = self.now();
        self.driver.at_rest()
            && self.sweep.at_rest()
            && self.input(now) <= 0.0
            && self.mix_settled(now)
            && self.pulses_now(now).is_rest()
    }

    /// Something moves: the envelope, the sweep (never under Reduce Motion, where the beam stands still) or the
    /// palette; a still beam with no voice is drawn once and asks for nothing.
    pub fn needs_frame(&self) -> bool {
        let now = self.now();
        !self.driver.at_rest()
            || self.sweep.moving()
            || self.input(now) > 0.0
            || !self.mix_settled(now)
            || !self.pulses_now(now).is_rest()
    }

    /// What drives the envelope at `now`: the played reading while a reply plays, else the mic's, each silence once
    /// stale, and silence under the envelope's gate (room noise is not a voice and asks for no frame).
    fn input(&self, now: f64) -> f32 {
        let loudness = self.spoken_now(now).unwrap_or_else(|| self.heard_now(now));
        if self.driver.config.audible(loudness) {
            loudness
        } else {
            0.0
        }
    }

    fn mix_target(&self, now: f64) -> f32 {
        if self.spoken_now(now).is_some() {
            1.0
        } else {
            0.0
        }
    }

    fn mix_settled(&self, now: f64) -> bool {
        self.mix == self.mix_target(now)
    }

    /// One step of the envelope, the sweep and the palette; the look's inputs.
    fn step(&mut self, now: f64, dt: f32, reduced: bool) -> (Voice, BeamPose, Dress) {
        let defaults = Config::default();
        self.driver.config.flow = if reduced { 0.0 } else { defaults.flow };
        self.driver.config.hue_range = if reduced { 0.0 } else { defaults.hue_range };
        let loudness = self.input(now);
        // The real spectrum's bands while a voice is heard (silence stays silence)
        let bands = if loudness > 0.0 {
            self.bands_now(now)
        } else {
            None
        };
        let frame = self.driver.step(dt, Levels { loudness, bands });
        self.sweep.set_reduced(reduced);
        let motion = self.sweep.step(dt);
        let target = self.mix_target(now);
        if reduced {
            self.mix = target;
        } else {
            self.mix += (target - self.mix) * (1.0 - (-dt / AuraView::MIX).exp());
            if (self.mix - target).abs() < 1e-3 {
                self.mix = target;
            }
        }
        let style = Dress {
            mix: self.mix,
            ..self.style
        };
        (
            pulse_voice(voice_of(&frame), self.pulses_now(now)),
            motion,
            style,
        )
    }
}

impl Render for AuraView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        self.still = reduced;
        let now = self.now();
        let dt = self.last.map_or(1.0 / 60.0, |at| {
            (now - at).clamp(0.0, f64::from(AuraView::MAX_STEP))
        }) as f32;
        let (voice, motion, style) = self.step(now, dt, reduced);
        let moving = self.needs_frame();
        self.last = if moving { Some(now) } else { None };
        if moving {
            self.frames_asked += 1;
            window.request_animation_frame();
        }
        let lit = voice.rise > 0.0 || !motion.at_rest();
        // The dots' sparks flicker on the view's clock while it moves, and hold still under Reduce Motion
        let screen = self.screen;
        let seed = (!reduced).then_some((now * SPARK_RATE) as u32);
        let buf = self.dot_buf.clone();
        div().size_full().children(lit.then(|| {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let host = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
                    let aura = Aura::new(&voice, &motion, &style, host);
                    match screen {
                        Some(screen) => {
                            paint_dots(window, bounds, &aura, &screen, seed, &mut buf.borrow_mut())
                        }
                        None => paint(window, bounds, aura),
                    }
                },
            )
            .size_full()
        }))
    }
}
