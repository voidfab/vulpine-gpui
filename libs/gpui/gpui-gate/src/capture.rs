//! The capture kit: one recorder for every crate's stills and films, so no test writes its own. Behind
//! vulpine-gpui-gate's `capture` feature (the PNG codec only); filming a GPUI view needs the native gate's `gate` too
//! (test support: never in a shipped build), filming a scene `scene` (the engine's Metal half and the looks' off-screen
//! render; no kit feature).
//!
//! - [`Timeline`]: a scripted run at a fixed frame rate, in named segments, each with a level track (a voice's level
//!   per frame, or rest). A segment runs a fixed count of frames, or [`Timeline::until`] a condition the drive answers
//!   (a view settling to rest), up to a cap.
//! - [`Reel`]: plays a timeline and writes one PNG a frame, `frame-00000.png` on, into its folder, with `reel.json`
//!   (the frame rate, the size, the segments and the frame cost) beside them. [`Reel::record_view`] films any GPUI view
//!   through [`Headless::capture`] (no window on screen, no Screen Recording grant); [`Reel::record_scene`] films any
//!   surface3d scene through `surface3d::offscreen::render` (feature `scene`). [`Reel::play`] takes any other
//!   source of frames.
//! - [`Options`]: 2x (device pixels, what the gate draws) or 1x (half, a box filter for views; scenes draw at 1x
//!   themselves); a canvas each frame is centred on; a label overlay (the segment's label in the 5 x 7 dot font).
//! - Stills: [`stack`], [`side_by_side`] (a labeled "today | new" pair), [`stamp`], [`over_ground`] and
//!   [`save_png`].
//! - One capture at a time in a process ([`hold_captures`]): what a capture pins is process-wide (a kit's fades'
//!   clock, a gate's "land every motion at once"), so a [`Reel`] holds the capture lock from [`Reel::create`] until it
//!   is finished or dropped, and a test that pins that state outside a reel (stills, the set-up before a reel) holds
//!   it itself; the kit's gate app (`gate::Headless::new`, which turns "land at once" on) waits for it too. Capture
//!   tests then run side by side in one binary, beside other gate tests, without stepping each other's clock.
//!
//! A reel's folder of numbered PNGs is what an encoder (ffmpeg, say) turns into an H.264 MP4, a GIF or WebP preview
//! or a contact sheet.
//! Nothing here knows a vulpine type: a view, a scene and a level are all it is given.

use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread::ThreadId;
use std::time::Instant;

#[cfg(all(feature = "gate", target_os = "macos"))]
use gpui::AnyWindowHandle;
use image::Rgba;
use vulpine_gpui_looks::dotfont;
// A capture's type, for a test that holds shots without naming the `image` crate.
pub use image::RgbaImage;
use serde::Serialize;

#[cfg(all(feature = "gate", target_os = "macos"))]
use crate::gate::Headless;

/// What every capture call returns on failure: one line a test prints (the gate's shape).
pub type GateResult<T> = Result<T, String>;

// ------------------------------------------------------------------------------------------------ the capture lock

/// Who holds the capture lock, and how many times (a thread holding it may take it again: a reel inside a held test).
struct Holder {
    thread: Option<ThreadId>,
    depth: usize,
}

static HOLDER: Mutex<Holder> = Mutex::new(Holder {
    thread: None,
    depth: 0,
});
static FREED: Condvar = Condvar::new();

/// The capture lock, held: dropped, it frees the lock for the next capture. Dropped on the thread that took it (it is
/// not `Send`).
#[must_use = "the capture lock is freed when this is dropped"]
pub struct CaptureHold {
    _thread_bound: PhantomData<*const ()>,
}

/// Takes the process's capture lock, waiting while another thread holds it; the thread that holds it may take it
/// again. Hold it across everything a capture pins (a kit's fades' clock, a gate's "land at once") and films; a
/// [`Reel`] takes it itself.
pub fn hold_captures() -> CaptureHold {
    let me = std::thread::current().id();
    let mut holder = HOLDER.lock().unwrap_or_else(PoisonError::into_inner);
    while holder.thread.is_some_and(|t| t != me) {
        holder = FREED.wait(holder).unwrap_or_else(PoisonError::into_inner);
    }
    holder.thread = Some(me);
    holder.depth += 1;
    CaptureHold {
        _thread_bound: PhantomData,
    }
}

impl Drop for CaptureHold {
    fn drop(&mut self) {
        let mut holder = HOLDER.lock().unwrap_or_else(PoisonError::into_inner);
        holder.depth = holder.depth.saturating_sub(1);
        if holder.depth == 0 {
            holder.thread = None;
            FREED.notify_all();
        }
    }
}

#[cfg(all(feature = "scene", target_os = "macos"))]
#[path = "capture_scene.rs"]
mod scene;
#[cfg(all(feature = "scene", target_os = "macos"))]
pub use scene::scene_still;

/// The manifest's schema (`reel.json`).
pub const REEL_SCHEMA: &str = "vulpine.showcase-reel.v1";
/// The terminal ground most showcase stills sit on (the reel, the Halo's dock).
pub const GROUND: [u8; 4] = [0x0b, 0x0d, 0x12, 255];
/// The dot font's ink for labels (the stills).
pub const INK: [u8; 4] = [214, 222, 236, 255];
/// The scale the gate's headless window draws at.
pub const VIEW_SCALE: u32 = 2;

// ------------------------------------------------------------------------------------------------ the timeline

/// A level track: what a segment feeds its subject each frame (a voice's level, 0 to 1, or none: silence).
pub enum Track {
    /// No level (silence, rest).
    Rest,
    /// The same level every frame.
    Hold(f32),
    /// A level per frame of the segment (its local frame number from 0).
    Curve(Box<dyn Fn(usize) -> Option<f32>>),
}

impl Track {
    /// A level per frame of the segment.
    pub fn curve(level: impl Fn(usize) -> Option<f32> + 'static) -> Track {
        Track::Curve(Box::new(level))
    }

    /// The level at the segment's frame `local`.
    pub fn level(&self, local: usize) -> Option<f32> {
        match self {
            Track::Rest => None,
            Track::Hold(level) => Some(*level),
            Track::Curve(level) => level(local),
        }
    }
}

/// How long a segment runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    /// Exactly this many frames.
    Frames(usize),
    /// Until the drive answers [`Flow::Done`], at most this many frames.
    Until(usize),
}

/// One named stretch of a timeline.
pub struct Stretch {
    pub name: String,
    /// The overlay's words (none: the name).
    pub label: Option<String>,
    pub length: Length,
    pub track: Track,
}

/// A scripted run at a fixed frame rate: its segments in order.
pub struct Timeline {
    fps: u32,
    segments: Vec<Stretch>,
}

impl Timeline {
    /// An empty timeline at `fps` frames a second (at least 1).
    pub fn new(fps: u32) -> Timeline {
        Timeline {
            fps: fps.max(1),
            segments: Vec::new(),
        }
    }

    pub fn fps(&self) -> u32 {
        self.fps
    }

    /// The fixed step, seconds.
    #[allow(clippy::cast_precision_loss)]
    pub fn dt(&self) -> f32 {
        1. / self.fps as f32
    }

    /// A segment of `frames` frames.
    #[must_use]
    pub fn frames(self, name: &str, frames: usize, track: Track) -> Timeline {
        self.then(name, Length::Frames(frames), track)
    }

    /// A segment of `seconds` (rounded to whole frames).
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub fn seconds(self, name: &str, seconds: f32, track: Track) -> Timeline {
        let frames = (seconds.max(0.) * self.fps as f32).round() as usize;
        self.frames(name, frames, track)
    }

    /// A segment that runs until the drive answers [`Flow::Done`], at most `max` frames.
    #[must_use]
    pub fn until(self, name: &str, max: usize, track: Track) -> Timeline {
        self.then(name, Length::Until(max), track)
    }

    /// Gives the last segment the overlay's words.
    #[must_use]
    pub fn labeled(mut self, label: &str) -> Timeline {
        if let Some(last) = self.segments.last_mut() {
            last.label = Some(label.to_string());
        }
        self
    }

    fn then(mut self, name: &str, length: Length, track: Track) -> Timeline {
        self.segments.push(Stretch {
            name: name.to_string(),
            label: None,
            length,
            track,
        });
        self
    }

    pub fn segments(&self) -> &[Stretch] {
        &self.segments
    }

    /// The most frames the timeline can write (an `until` segment counted at its cap).
    pub fn planned(&self) -> usize {
        self.segments
            .iter()
            .map(|s| match s.length {
                Length::Frames(n) | Length::Until(n) => n,
            })
            .sum()
    }
}

/// One frame of a timeline, as the drive sees it.
#[derive(Clone, Debug)]
pub struct Step<'a> {
    /// The frame's number in the reel (the PNG it becomes).
    pub index: usize,
    /// Its number in its segment, from 0.
    pub local: usize,
    pub segment: &'a str,
    pub level: Option<f32>,
    /// The fixed step, seconds.
    pub dt: f32,
    /// Seconds since the segment began (`local * dt`).
    pub t: f32,
    /// Seconds since the reel began, for a scene's clock (`index * dt`).
    pub clock: f64,
}

/// The drive's answer for a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Draw this frame.
    Go,
    /// The segment is over: nothing is drawn for this step and the next segment begins.
    Done,
}

// ------------------------------------------------------------------------------------------------ the reel

/// The written frame's scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Scale {
    /// Points: half a view's capture.
    X1,
    /// Device pixels, as the gate draws.
    X2,
}

impl Scale {
    pub fn factor(self) -> u32 {
        match self {
            Scale::X1 => 1,
            Scale::X2 => 2,
        }
    }
}

/// How a reel writes its frames.
#[derive(Clone, Debug)]
pub struct Options {
    pub scale: Scale,
    /// Centre each frame on a canvas of this many written pixels, over [`Options::ground`] (none: the shot's size).
    pub canvas: Option<(u32, u32)>,
    pub ground: [u8; 4],
    /// Stamp each frame with its segment's label (or name) at the top left.
    pub labels: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            scale: Scale::X2,
            canvas: None,
            ground: GROUND,
            labels: false,
        }
    }
}

/// A frame from a source and the scale it was drawn at.
pub struct Shot {
    pub image: RgbaImage,
    pub scale: u32,
}

/// What a segment wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Written {
    pub name: String,
    pub label: Option<String>,
    pub first: usize,
    pub frames: usize,
}

#[derive(Serialize)]
struct Manifest<'a> {
    schema: &'a str,
    fps: u32,
    frames: usize,
    width: u32,
    height: u32,
    scale: u32,
    pattern: &'a str,
    segments: &'a [Written],
    /// The source's cost a frame (drive, draw and capture, not the PNG write), ms: p50, p95, max.
    frame_ms: [f64; 3],
}

/// A folder of numbered frames and its manifest. It holds the capture lock ([`hold_captures`]) from its creation
/// until it is finished or dropped.
pub struct Reel {
    dir: PathBuf,
    options: Options,
    fps: Option<u32>,
    frames: usize,
    size: Option<(u32, u32)>,
    written: Vec<Written>,
    frame_ms: Vec<f64>,
    _hold: CaptureHold,
}

impl Reel {
    /// A reel writing into `dir`, emptied first (a reel's folder holds one take), once it holds the capture lock
    /// (waiting while another thread's capture runs).
    pub fn create(dir: impl Into<PathBuf>, options: Options) -> GateResult<Reel> {
        let hold = hold_captures();
        let dir = dir.into();
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Reel {
            dir,
            options,
            fps: None,
            frames: 0,
            size: None,
            written: Vec::new(),
            frame_ms: Vec::new(),
            _hold: hold,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    /// Frames written so far.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// What each segment played so far wrote, in order.
    pub fn segments(&self) -> &[Written] {
        &self.written
    }

    /// The frames the segment named `name` wrote (the last such segment).
    pub fn written(&self, name: &str) -> Option<usize> {
        self.written
            .iter()
            .rev()
            .find(|w| w.name == name)
            .map(|w| w.frames)
    }

    /// The path of frame `index`.
    pub fn frame_path(&self, index: usize) -> PathBuf {
        self.dir.join(format!("frame-{index:05}.png"))
    }

    /// Writes `shot` as the next frame: brought to the reel's scale, centred on its canvas, labeled.
    pub fn put(&mut self, shot: &Shot, label: Option<&str>) -> GateResult<()> {
        let frame = self.compose(shot, label)?;
        match self.size {
            None => self.size = Some(frame.dimensions()),
            Some(size) if size != frame.dimensions() => {
                return Err(format!(
                    "frame {}: {:?} after {size:?} (give the reel a canvas)",
                    self.frames,
                    frame.dimensions()
                ));
            }
            Some(_) => {}
        }
        let path = self.frame_path(self.frames);
        std::fs::write(&path, encode_png(&frame)?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        self.frames += 1;
        Ok(())
    }

    fn compose(&self, shot: &Shot, label: Option<&str>) -> GateResult<RgbaImage> {
        let target = self.options.scale.factor();
        let mut image = if shot.scale == target {
            shot.image.clone()
        } else if shot.scale > target && shot.scale.is_multiple_of(target) {
            downscale(&shot.image, shot.scale / target)
        } else {
            return Err(format!("a {}x shot on a {target}x reel", shot.scale));
        };
        if let Some(canvas) = self.options.canvas {
            image = on_canvas(&image, canvas, self.options.ground);
        }
        if let Some(text) = label.filter(|_| self.options.labels) {
            plate(&mut image, text, target);
        }
        Ok(image)
    }

    /// Plays `timeline`: for each step `frame` answers the shot to write, or none to end the segment there.
    pub fn play(
        &mut self,
        timeline: &Timeline,
        mut frame: impl FnMut(&Step<'_>) -> GateResult<Option<Shot>>,
    ) -> GateResult<()> {
        if let Some(fps) = self.fps.filter(|&f| f != timeline.fps()) {
            return Err(format!(
                "a {} fps timeline on a {fps} fps reel",
                timeline.fps()
            ));
        }
        self.fps = Some(timeline.fps());
        let dt = timeline.dt();
        for segment in timeline.segments() {
            let first = self.frames;
            let cap = match segment.length {
                Length::Frames(n) | Length::Until(n) => n,
            };
            let label = segment.label.as_deref().unwrap_or(&segment.name);
            for local in 0..cap {
                #[allow(clippy::cast_precision_loss)]
                let step = Step {
                    index: self.frames,
                    local,
                    segment: &segment.name,
                    level: segment.track.level(local),
                    dt,
                    t: local as f32 * dt,
                    clock: self.frames as f64 * f64::from(dt),
                };
                let started = Instant::now();
                let Some(shot) = frame(&step)? else {
                    if segment.length == Length::Frames(cap) {
                        return Err(format!(
                            "{}: ended at frame {local} of {cap} (a fixed segment; use until)",
                            segment.name
                        ));
                    }
                    break;
                };
                self.frame_ms.push(started.elapsed().as_secs_f64() * 1e3);
                self.put(&shot, Some(label))?;
            }
            self.written.push(Written {
                name: segment.name.clone(),
                label: segment.label.clone(),
                first,
                frames: self.frames - first,
            });
        }
        Ok(())
    }

    /// Films a GPUI view in a [`Headless`] window (feature `gate`): each step `drive` moves the view (its level, its clock), then the
    /// window is drawn and captured. A drive that draws itself is fine: the capture is of the last frame.
    #[cfg(all(feature = "gate", target_os = "macos"))]
    pub fn record_view(
        &mut self,
        gate: &mut Headless,
        window: AnyWindowHandle,
        timeline: &Timeline,
        mut drive: impl FnMut(&mut Headless, &Step<'_>) -> Flow,
    ) -> GateResult<()> {
        self.play(timeline, |step| {
            if drive(gate, step) == Flow::Done {
                return Ok(None);
            }
            gate.draw(window)?;
            Ok(Some(Shot {
                image: gate.capture(window)?,
                scale: VIEW_SCALE,
            }))
        })
    }

    /// Writes `reel.json` and answers its path.
    pub fn finish(self) -> GateResult<PathBuf> {
        let (width, height) = self.size.unwrap_or((0, 0));
        let mut ms = self.frame_ms.clone();
        let manifest = Manifest {
            schema: REEL_SCHEMA,
            fps: self.fps.unwrap_or(60),
            frames: self.frames,
            width,
            height,
            scale: self.options.scale.factor(),
            pattern: "frame-%05d.png",
            segments: &self.written,
            frame_ms: [
                percentile(&mut ms, 0.5),
                percentile(&mut ms, 0.95),
                percentile(&mut ms, 1.),
            ],
        };
        let mut text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        text.push('\n');
        let path = self.dir.join("reel.json");
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }
}

/// The value at `p` (0 to 1) of `samples`, nearest rank (0 when empty).
pub fn percentile(samples: &mut [f64], p: f64) -> f64 {
    samples.sort_by(f64::total_cmp);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let i = ((samples.len() as f64 - 1.) * p.clamp(0., 1.)).round() as usize;
    samples.get(i).copied().unwrap_or(0.)
}

// ------------------------------------------------------------------------------------------------ stills

/// `shot` centred on a `canvas` of `ground`, cut where it overflows (the reel canvas).
pub fn on_canvas(shot: &RgbaImage, canvas: (u32, u32), ground: [u8; 4]) -> RgbaImage {
    let (w, h) = canvas;
    let mut out = RgbaImage::from_pixel(w, h, Rgba(ground));
    let (x0, y0) = (
        w.saturating_sub(shot.width()) / 2,
        h.saturating_sub(shot.height()) / 2,
    );
    for (x, y, p) in shot.enumerate_pixels() {
        if x0 + x < w && y0 + y < h {
            out.put_pixel(x0 + x, y0 + y, *p);
        }
    }
    out
}

/// `image` shrunk by `factor` (a box filter: each written pixel the mean of a `factor` x `factor` block).
pub fn downscale(image: &RgbaImage, factor: u32) -> RgbaImage {
    let factor = factor.max(1);
    let (w, h) = (
        (image.width() / factor).max(1),
        (image.height() / factor).max(1),
    );
    RgbaImage::from_fn(w, h, |x, y| {
        let mut sum = [0_u32; 4];
        let mut n = 0;
        for dy in 0..factor {
            for dx in 0..factor {
                let (sx, sy) = (x * factor + dx, y * factor + dy);
                if sx < image.width() && sy < image.height() {
                    let p = image.get_pixel(sx, sy).0;
                    for (s, c) in sum.iter_mut().zip(p) {
                        *s += u32::from(c);
                    }
                    n += 1;
                }
            }
        }
        #[allow(clippy::cast_possible_truncation)]
        Rgba(sum.map(|s| ((s + n / 2) / n.max(1)) as u8))
    })
}

/// Premultiplied RGBA bytes over an opaque `ground` (a scene's offscreen picture on its page; the stills).
#[allow(clippy::cast_possible_truncation)]
pub fn over_ground(rgba: &[u8], ground: [u8; 4]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = u32::from(p[3]);
            let c = |i: usize| {
                (u32::from(p[i]) + (255 - a) * u32::from(ground[i]) / 255).min(255) as u8
            };
            [c(0), c(1), c(2), 255]
        })
        .collect()
}

/// `cells` in a row (`across`) or a column, `gap` pixels of `ground` between them and around the shorter ones (the
/// strips, the sheet).
pub fn stack(cells: &[RgbaImage], across: bool, gap: u32, ground: [u8; 4]) -> RgbaImage {
    #[allow(clippy::cast_possible_truncation)]
    let gaps = gap * (cells.len() as u32).saturating_sub(1);
    let (w, h) = if across {
        (
            cells.iter().map(RgbaImage::width).sum::<u32>() + gaps,
            cells.iter().map(RgbaImage::height).max().unwrap_or(0),
        )
    } else {
        (
            cells.iter().map(RgbaImage::width).max().unwrap_or(0),
            cells.iter().map(RgbaImage::height).sum::<u32>() + gaps,
        )
    };
    let mut sheet = RgbaImage::from_pixel(w.max(1), h.max(1), Rgba(ground));
    let mut at = 0;
    for cell in cells {
        let (x, y) = if across { (at, 0) } else { (0, at) };
        for (cx, cy, p) in cell.enumerate_pixels() {
            sheet.put_pixel(x + cx, y + cy, *p);
        }
        at += gap + if across { cell.width() } else { cell.height() };
    }
    sheet
}

/// Where and how big a still's labels are.
#[derive(Clone, Copy, Debug)]
pub struct LabelStyle {
    /// Pixels from the panel's top left corner.
    pub inset: u32,
    /// A dot's pitch in pixels (each dot is `dot - 1` square, a pixel apart).
    pub dot: u32,
    pub ink: [u8; 4],
}

impl Default for LabelStyle {
    /// 18 px in, 3 px dots, the light ink.
    fn default() -> Self {
        LabelStyle {
            inset: 18,
            dot: 3,
            ink: INK,
        }
    }
}

/// Panels in a row on `ground`, `gap` apart, each stamped with its label at its top left ("TODAY", "NEW"): the
/// before/after still. Panels of unequal height sit at the top.
pub fn side_by_side(
    panels: &[(&str, &RgbaImage)],
    gap: u32,
    ground: [u8; 4],
    style: LabelStyle,
) -> RgbaImage {
    let cells: Vec<RgbaImage> = panels.iter().map(|(_, p)| (*p).clone()).collect();
    let mut out = stack(&cells, true, gap, ground);
    let mut x0 = 0;
    for (label, panel) in panels {
        stamp(
            &mut out,
            x0 + style.inset,
            style.inset,
            label,
            style.dot,
            style.ink,
        );
        x0 += panel.width() + gap;
    }
    out
}

/// `text` in the 5 x 7 dot font (upper case; a letter it lacks is blank) with its top left at (`x`, `y`), dots
/// `dot` pixels apart and `dot - 1` square, cut at the image's edge.
pub fn stamp(image: &mut RgbaImage, x: u32, y: u32, text: &str, dot: u32, ink: [u8; 4]) {
    let dot = dot.max(2);
    for (i, ch) in text.chars().flat_map(char::to_uppercase).enumerate() {
        for (row, bits) in dotfont::glyph(ch).iter().enumerate() {
            for col in 0..dotfont::COLS {
                if bits >> (dotfont::COLS - 1 - col) & 1 == 0 {
                    continue;
                }
                #[allow(clippy::cast_possible_truncation)]
                let (gx, gy) = (
                    x + (i * (dotfont::COLS + 1) + col) as u32 * dot,
                    y + row as u32 * dot,
                );
                for py in gy..gy + dot - 1 {
                    for px in gx..gx + dot - 1 {
                        if px < image.width() && py < image.height() {
                            image.put_pixel(px, py, Rgba(ink));
                        }
                    }
                }
            }
        }
    }
}

/// The width in pixels of `text` stamped with `dot`.
#[allow(clippy::cast_possible_truncation)]
pub fn stamp_width(text: &str, dot: u32) -> u32 {
    let n = text.chars().flat_map(char::to_uppercase).count() as u32;
    (n * (dotfont::COLS as u32 + 1)).saturating_sub(1) * dot.max(2)
}

/// A reel frame's label: a dark plate at the top left and the words on it, sized for the frame's scale.
fn plate(image: &mut RgbaImage, text: &str, scale: u32) {
    let dot = 2 * scale;
    let pad = 4 * scale;
    let at = 8 * scale;
    #[allow(clippy::cast_possible_truncation)]
    let (w, h) = (
        stamp_width(text, dot) + 2 * pad,
        dotfont::ROWS as u32 * dot + 2 * pad,
    );
    for y in at..(at + h).min(image.height()) {
        for x in at..(at + w).min(image.width()) {
            let p = image.get_pixel_mut(x, y);
            for c in &mut p.0[..3] {
                *c /= 4;
            }
            p.0[3] = 255;
        }
    }
    stamp(image, at + pad, at + pad, text, dot, INK);
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod tests;

/// PNG bytes at the smallest lossless setting the encoder has (the gate's `encode_png`, byte for byte).
pub fn encode_png(image: &RgbaImage) -> GateResult<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Best, FilterType::Adaptive)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("png encode: {e}"))?;
    Ok(bytes)
}

/// The pixels of a PNG file's bytes.
pub fn decode_png(bytes: &[u8]) -> GateResult<RgbaImage> {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map(|i| i.to_rgba8())
        .map_err(|e| format!("png decode: {e}"))
}

/// Writes `image` as `dir/name` (the folder made).
pub fn save_png(dir: &Path, name: &str, image: &RgbaImage) -> GateResult<PathBuf> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(name);
    std::fs::write(&path, encode_png(image)?).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}
