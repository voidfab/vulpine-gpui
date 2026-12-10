//! The motion trace for GPUI windows, the native half of the visual gate's motion checks. A port of scrawl's capsule
//! trace (kitlangton/scrawl, src/ui/motion.rs, MIT, Copyright 2026 Kit Langton).
//!
//! - `VULPINE_MOTION_TRACE=<file>` turns the trace on: a header line (the schema, the scene, 60 fps, the time scale),
//!   then one JSON frame per line. Off (the variable unset) every call is one `OnceLock` read and nothing more.
//! - `VULPINE_MOTION_TIME_SCALE=<0.02..4>` runs the animation clock slower or faster (0.25: a 4x slow-motion pass); a
//!   window reads its animation time from [`now`], so every age it draws is scaled together.
//! - Frames are quantized to a fixed 60 fps of animation time: a draw lands in the slot `floor(t / frame)` (the frame
//!   is 1000 / 60 x the scale ms of animation time); several draws in one slot are one frame (the last draw wins), and a
//!   slot with no draw writes nothing (the screen held the last frame; the detector reads the next one as adjacent).
//! - A window marks where each tracked element is drawn with [`probe`] (a canvas over the element's whole box that
//!   records its bounds at prepaint) or [`element`], and starts each draw with [`frame`] so an element that stops being
//!   drawn leaves the frame.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use serde::Serialize;

/// The trace's schema.
pub const SCHEMA: &str = "vulpine.motion-trace.v1";
/// The trace's rate in frames per second of animation time.
pub const FPS: f64 = 60.0;
/// The variable naming the trace file (unset: no trace).
pub const TRACE_ENV: &str = "VULPINE_MOTION_TRACE";
/// The variable setting the animation clock's time scale.
pub const TIME_SCALE_ENV: &str = "VULPINE_MOTION_TIME_SCALE";
/// The time scale's range (scrawl's motion.rs clamps the same).
pub const TIME_SCALE_RANGE: (f64, f64) = (0.02, 4.0);

/// A time scale held to [`TIME_SCALE_RANGE`]; anything not a number is 1.
pub fn clamp_time_scale(scale: f64) -> f64 {
    if !scale.is_finite() {
        return 1.0;
    }
    scale.clamp(TIME_SCALE_RANGE.0, TIME_SCALE_RANGE.1)
}

/// The ms of animation time one trace frame spans at `scale`.
pub fn frame_ms(scale: f64) -> f64 {
    1000.0 / FPS * clamp_time_scale(scale)
}

// ---------------------------------------------------------------------------------------------------------------
// The clock

/// Animation time: real time since `anchor` times `scale`, plus `base`. A new scale re-anchors, so ages already
/// running continue from where they are.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    anchor: Instant,
    /// Animation seconds at `anchor`.
    base: f64,
    scale: f64,
}

impl Clock {
    pub fn new(at: Instant, scale: f64) -> Self {
        Clock {
            anchor: at,
            base: 0.0,
            scale: clamp_time_scale(scale),
        }
    }

    /// Animation seconds at `at`.
    pub fn at(&self, at: Instant) -> f64 {
        self.base + at.saturating_duration_since(self.anchor).as_secs_f64() * self.scale
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Changes the scale at `at` without a jump in animation time.
    pub fn set_scale(&mut self, at: Instant, scale: f64) {
        let scale = clamp_time_scale(scale);
        if (scale - self.scale).abs() < 1e-9 {
            return;
        }
        self.base = self.at(at);
        self.anchor = at;
        self.scale = scale;
    }
}

fn clock() -> &'static Mutex<Clock> {
    static CLOCK: OnceLock<Mutex<Clock>> = OnceLock::new();
    CLOCK.get_or_init(|| {
        let scale = std::env::var(TIME_SCALE_ENV)
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .unwrap_or(1.0);
        Mutex::new(Clock::new(Instant::now(), scale))
    })
}

/// The window's animation time in seconds (scaled by `VULPINE_MOTION_TIME_SCALE`): every age a window draws reads it.
pub fn now() -> f64 {
    clock().lock().map(|c| c.at(Instant::now())).unwrap_or(0.0)
}

/// Where a view's time comes from: the window's animation clock, or a fixed instant (one type for the dash's cards and
/// the contour, which each had their own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimeSource {
    /// The window's animation clock ([`now`]).
    Live,
    /// A fixed instant in seconds: a still, a frame strip, a golden frame, a test.
    Fixed(f64),
}

impl TimeSource {
    /// The time it reads now, seconds.
    pub fn now(self) -> f64 {
        match self {
            TimeSource::Live => now(),
            TimeSource::Fixed(t) => t,
        }
    }
}

/// The animation clock's time scale.
pub fn time_scale() -> f64 {
    clock().lock().map(|c| c.scale()).unwrap_or(1.0)
}

/// Runs the animation clock at `scale` from now on (held to [`TIME_SCALE_RANGE`]).
pub fn set_time_scale(scale: f64) {
    if let Ok(mut c) = clock().lock() {
        c.set_scale(Instant::now(), scale);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The writer

/// One traced element in one frame: its box in window px (or relative to `parent`'s box), its drawn opacity, the
/// transform and filter it is drawn with (free text; a change of it excuses a move from the layout-shift rule).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Traced {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(rename = "o")]
    pub opacity: f32,
    #[serde(rename = "tf")]
    pub transform: String,
    #[serde(rename = "f")]
    pub filter: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The window animates it (a spring or a tween is moving it): a move is motion, not a layout shift.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub anim: bool,
}

impl Traced {
    /// An element at `x, y, w, h` drawn at `opacity`, no transform, no filter, no parent.
    pub fn new(id: impl Into<String>, rect: [f32; 4], opacity: f32) -> Self {
        Traced {
            id: id.into(),
            x: rect[0],
            y: rect[1],
            w: rect[2],
            h: rect[3],
            opacity,
            transform: String::new(),
            filter: String::new(),
            parent: None,
            anim: false,
        }
    }

    /// The numbers rounded as the web trace rounds them (px to 0.01, opacity to 0.001).
    fn rounded(mut self) -> Self {
        let r = |v: f32, k: f32| (v * k).round() / k;
        self.x = r(self.x, 100.0);
        self.y = r(self.y, 100.0);
        self.w = r(self.w, 100.0);
        self.h = r(self.h, 100.0);
        self.opacity = r(self.opacity.clamp(0.0, 1.0), 1000.0);
        self
    }
}

#[derive(Serialize)]
struct Header<'a> {
    schema: &'a str,
    source: &'a str,
    scene: &'a str,
    fps: f64,
    #[serde(rename = "timeScale")]
    time_scale: f64,
}

#[derive(Serialize)]
struct Frame<'a> {
    t: f64,
    frame: u64,
    els: &'a [Traced],
}

/// A motion trace being written: the header at once, then each 60 fps slot of animation time that saw a draw as one
/// line, written when a later slot begins (or at [`MotionTrace::finish`]).
pub struct MotionTrace<W: Write> {
    out: W,
    scale: f64,
    slot: Option<u64>,
    els: Vec<Traced>,
}

impl<W: Write> MotionTrace<W> {
    /// Starts a trace of `scene` at `time_scale` (held to [`TIME_SCALE_RANGE`]) and writes its header.
    pub fn new(mut out: W, scene: &str, time_scale: f64) -> io::Result<Self> {
        let scale = clamp_time_scale(time_scale);
        let header = Header {
            schema: SCHEMA,
            source: "native",
            scene,
            fps: FPS,
            time_scale: scale,
        };
        serde_json::to_writer(&mut out, &header)?;
        out.write_all(b"\n")?;
        out.flush()?;
        Ok(MotionTrace {
            out,
            scale,
            slot: None,
            els: Vec::new(),
        })
    }

    /// The slot a draw at `t_ms` of animation time (since the trace began) lands in.
    pub fn slot_at(&self, t_ms: f64) -> u64 {
        (t_ms.max(0.0) / frame_ms(self.scale) + 1e-9).floor() as u64
    }

    /// Moves to the slot of `t_ms`, writing the slot before when this is a later one.
    fn reach(&mut self, t_ms: f64) -> io::Result<bool> {
        let slot = self.slot_at(t_ms);
        match self.slot {
            Some(s) if s == slot => Ok(false),
            Some(s) if slot < s => Ok(false),
            _ => {
                self.write_slot()?;
                self.slot = Some(slot);
                Ok(true)
            }
        }
    }

    /// A draw begins at `t_ms`: a later slot writes the one before; the same slot starts over (the last draw wins).
    pub fn frame(&mut self, t_ms: f64) -> io::Result<()> {
        if !self.reach(t_ms)? {
            self.els.clear();
        }
        Ok(())
    }

    /// An element drawn at `t_ms`: kept in that slot's frame (a second draw of the same id in the slot replaces it).
    pub fn element(&mut self, t_ms: f64, el: Traced) -> io::Result<()> {
        self.reach(t_ms)?;
        let el = el.rounded();
        match self.els.iter_mut().find(|e| e.id == el.id) {
            Some(e) => *e = el,
            None => self.els.push(el),
        }
        Ok(())
    }

    fn write_slot(&mut self) -> io::Result<()> {
        let Some(slot) = self.slot else { return Ok(()) };
        let t = ((slot as f64) * frame_ms(self.scale) * 1000.0).round() / 1000.0;
        let frame = Frame {
            t,
            frame: slot,
            els: &self.els,
        };
        serde_json::to_writer(&mut self.out, &frame)?;
        self.out.write_all(b"\n")?;
        self.out.flush()?;
        self.els.clear();
        Ok(())
    }

    /// Writes the last slot and hands the writer back.
    pub fn finish(mut self) -> io::Result<W> {
        self.write_slot()?;
        self.slot = None;
        self.out.flush()?;
        Ok(self.out)
    }
}

impl MotionTrace<BufWriter<File>> {
    /// A trace written to `path` (its folder made), or the error.
    pub fn create(path: &Path, scene: &str, time_scale: f64) -> io::Result<Self> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        MotionTrace::new(BufWriter::new(File::create(path)?), scene, time_scale)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The process's trace (VULPINE_MOTION_TRACE)

struct Active {
    trace: MotionTrace<BufWriter<File>>,
    /// Animation seconds when the trace opened: its t = 0.
    start: f64,
}

fn target() -> Option<&'static PathBuf> {
    static TARGET: OnceLock<Option<PathBuf>> = OnceLock::new();
    TARGET
        .get_or_init(|| {
            std::env::var_os(TRACE_ENV)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .as_ref()
}

fn active() -> &'static Mutex<Option<Active>> {
    static ACTIVE: OnceLock<Mutex<Option<Active>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(None))
}

/// Whether this process writes a motion trace (`VULPINE_MOTION_TRACE` set). One `OnceLock` read when it does not.
pub fn tracing() -> bool {
    target().is_some()
}

/// Runs `f` on the open trace (opened at the first call, named `scene`) with its animation ms; nothing when off. A
/// write that fails ends the trace with one line on stderr.
fn with_trace(f: impl FnOnce(&mut MotionTrace<BufWriter<File>>, f64) -> io::Result<()>) {
    let Some(path) = target() else { return };
    let Ok(mut slot) = active().lock() else {
        return;
    };
    let now = now();
    if slot.is_none() {
        let scene = std::env::var("VULPINE_MOTION_SCENE").unwrap_or_else(|_| "window".to_owned());
        match MotionTrace::create(path, &scene, time_scale()) {
            Ok(trace) => *slot = Some(Active { trace, start: now }),
            Err(error) => {
                eprintln!("motion trace: cannot write {}: {error}", path.display());
                return;
            }
        }
    }
    let Some(open) = slot.as_mut() else { return };
    let t_ms = (now - open.start) * 1000.0;
    if let Err(error) = f(&mut open.trace, t_ms) {
        eprintln!("motion trace: {}: {error}; the trace stops", path.display());
        *slot = None;
    }
}

/// A window's draw begins (call it first in `render`): an element not traced in this draw is not in its frame.
pub fn frame() {
    with_trace(|trace, t| trace.frame(t));
}

/// An element as drawn now (box in window px, drawn opacity). Nothing when the trace is off.
pub fn element(el: Traced) {
    with_trace(|trace, t| trace.element(t, el));
}

/// Writes the last frame and closes the trace (a window calls it as it quits; a later call opens a new one).
pub fn close() {
    if !tracing() {
        return;
    }
    let open = active().lock().ok().and_then(|mut slot| slot.take());
    if let Some(Err(error)) = open.map(|open| open.trace.finish()) {
        eprintln!("motion trace: {error}");
    }
}

/// A canvas over its parent's whole box (the parent must be `relative()`; add it last) that traces the parent as
/// `id` at `opacity` each time it is laid out. With the trace off it lays out and paints nothing.
pub fn probe(id: impl Into<String>, opacity: f32) -> impl gpui::IntoElement {
    use gpui::Styled;
    let id = id.into();
    gpui::canvas(
        move |bounds, _window, _cx| {
            if tracing() {
                element(Traced::new(
                    id,
                    [
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                    ],
                    opacity,
                ));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn slots_are_sixty_a_second_of_animation_time() {
        let trace = MotionTrace::new(Vec::new(), "s", 1.0).unwrap();
        assert_eq!(trace.slot_at(0.0), 0);
        assert_eq!(trace.slot_at(16.6), 0);
        assert_eq!(trace.slot_at(1000.0 / 60.0), 1);
        assert_eq!(trace.slot_at(1000.0), 60);
        let slow = MotionTrace::new(Vec::new(), "s", 0.25).unwrap();
        assert_eq!(slow.slot_at(1000.0), 240);
    }

    #[test]
    fn a_draw_that_skips_slots_writes_only_the_slots_drawn() {
        let mut trace = MotionTrace::new(Vec::new(), "s", 1.0).unwrap();
        trace.element(0.0, Traced::new("a", [0.0; 4], 1.0)).unwrap();
        trace
            .element(100.0, Traced::new("a", [5.0, 0.0, 1.0, 1.0], 1.0))
            .unwrap();
        let text = String::from_utf8(trace.finish().unwrap()).unwrap();
        let frames: Vec<&str> = text.lines().skip(1).collect();
        assert_eq!(frames.len(), 2);
        assert!(
            frames[1].starts_with("{\"t\":100.0,\"frame\":6,"),
            "{}",
            frames[1]
        );
    }

    #[test]
    fn the_clock_scales_and_rescales_without_a_jump() {
        let t0 = Instant::now();
        let mut clock = Clock::new(t0, 0.25);
        assert!((clock.at(t0 + Duration::from_secs(4)) - 1.0).abs() < 1e-9);
        clock.set_scale(t0 + Duration::from_secs(4), 1.0);
        assert!((clock.at(t0 + Duration::from_secs(4)) - 1.0).abs() < 1e-9);
        assert!((clock.at(t0 + Duration::from_secs(5)) - 2.0).abs() < 1e-9);
        assert_eq!(Clock::new(t0, 100.0).scale(), 4.0);
        assert_eq!(clamp_time_scale(f64::NAN), 1.0);
        assert_eq!(clamp_time_scale(0.001), 0.02);
    }
}
