//! Feed overlay: marks over a video feed from tracks somebody already knows. A sidecar file beside a clip says, frame by
//! frame, where each thing is; [`FeedOverlay::marks`] turns the feed's clock into what to draw over the picture:
//!
//! - **Boxes**: a thin box round each thing with four square brackets that close onto it as its track starts.
//! - **Trails**: where each thing's middle has been, fading by the same phosphor rule as [`crate::track_plot`].
//! - **Last known**: a track that ends leaves a dashed box where it was last seen, fading out; then it asks for nothing.
//! - **Tags**: [`crate::callout`]'s two columns on elbowed leaders, so no two tags ever overlap. When more things are
//!   seen than the columns hold, the least sure go untagged ([`OverlayMarks::untagged`]).
//! - **Strip**: [`ruler`], a tick ruler sliding under a fixed cursor, and [`odometer`], the rolling digits beside it.
//!
//! Nothing here detects anything: tracks are data. And there is one clock. Hand [`FeedOverlay::marks`] the time of the
//! picture on screen (the shown frame's own `pts`), not the time it is now: the boxes then sit on the frame they were
//! measured on, at any display rate, paused, seeked or looped.
//!
//! # The sidecar: `feed-tracks 1`
//!
//! Lines of text, words apart by spaces; blank lines and lines starting `#` are skipped. A reader refuses a version it
//! does not know, by name, and any line it cannot read, by number.
//!
//! ```text
//! feed-tracks 1
//! clip 640 360 30 300          width and height (px), frames a second, frames in the clip
//! view 0 92.00 126.02          at frame 0 the view's heading (degrees) and height (metres); any number of these
//! track 3 TRIANGLE             a track: its number (unique) and its name, the rest of the line
//! box 42 301.5 88.0 33.1 30.2 0.94
//!                              the track's box at frame 42: left, top, width, height (clip px), score 0..1
//! ```
//!
//! A track's boxes come in frame order and belong to the `track` line above them. It is seen from its first box to its
//! last; between two boxes it is where a straight line between them says. A thing that comes back is a new track.
//!
//! Plain numbers, no toolkit, no colors, a pure function of the time but for the side each tag stood on last (callout's
//! hysteresis). Our own design.

use std::fmt;

use crate::callout::{self, CalloutSpec, PlacedTag, Side, TagBox, TaggedPoint};
use crate::easing::smoothstep;

/// The sidecar version this reads and writes.
pub const VERSION: u32 = 1;
/// The most tracks a sidecar may hold.
pub const MAX_TRACKS: usize = 512;
/// How near a frame a time counts as on it, in frames (a decoder's timestamps are rounded).
const ON_FRAME: f64 = 1e-2;

/// The clip a sidecar belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetClip {
    pub width: f32,
    pub height: f32,
    pub fps: f64,
    pub frames: u32,
}

/// The view's instruments at a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSample {
    pub frame: u32,
    /// Degrees, 0..360.
    pub heading: f32,
    /// Meters.
    pub height: f32,
}

/// One thing's box at a frame: `[left, top, width, height]` in clip px and how sure the source was, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackSample {
    pub frame: u32,
    pub bounds: [f32; 4],
    pub score: f32,
}

/// One thing's track: its boxes in frame order, never empty.
#[derive(Clone, Debug, PartialEq)]
pub struct FeedTrack {
    pub id: u32,
    pub name: String,
    pub samples: Vec<TrackSample>,
}

/// A sidecar read: the clip, the view's instruments and every track.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackSheet {
    pub clip: SheetClip,
    pub views: Vec<ViewSample>,
    pub tracks: Vec<FeedTrack>,
}

/// Why a sidecar was refused, and at which line (from 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackSheetError {
    pub line: usize,
    pub why: String,
}

impl fmt::Display for TrackSheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.why)
    }
}

impl std::error::Error for TrackSheetError {}

/// A thing in view at a time: its box, how sure, and how long it has been seen (seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenTrack {
    pub id: u32,
    /// Its place in [`TrackSheet::tracks`].
    pub index: usize,
    pub bounds: [f32; 4],
    pub score: f32,
    pub age: f64,
    /// Seconds since it was last seen (0 while it is in view); its box is then the last one.
    pub gone: f64,
}

/// `n` finite numbers from `words`, or what was wrong.
fn numbers<const N: usize>(words: &[&str], what: &str) -> Result<[f64; N], String> {
    if words.len() != N {
        return Err(format!("{what} takes {N} numbers, not {}", words.len()));
    }
    let mut out = [0.0; N];
    for (o, w) in out.iter_mut().zip(words) {
        *o = w
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("`{w}` is not a number"))?;
    }
    Ok(out)
}

/// A whole number of frames inside the clip.
fn frame_of(v: f64, clip: &SheetClip) -> Result<u32, String> {
    if v < 0.0 || v.fract() != 0.0 || v >= f64::from(clip.frames) {
        return Err(format!(
            "frame {v} is not one of the clip's {}",
            clip.frames
        ));
    }
    Ok(v as u32)
}

impl TrackSheet {
    /// Reads a sidecar (the format is in the module's notes).
    pub fn parse(text: &str) -> Result<TrackSheet, TrackSheetError> {
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.trim()))
            .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
        let at = |line: usize| move |why: String| TrackSheetError { line, why };
        let (line, head) = lines.next().unwrap_or((1, ""));
        if head != format!("feed-tracks {VERSION}") {
            return Err(at(line)(format!(
                "expected `feed-tracks {VERSION}`, found `{head}`"
            )));
        }
        let (line, clip) = lines.next().unwrap_or((line, ""));
        let words: Vec<&str> = clip.split_whitespace().collect();
        if words.first() != Some(&"clip") {
            return Err(at(line)("expected the `clip` line".into()));
        }
        let [width, height, fps, frames] = numbers(&words[1..], "clip").map_err(at(line))?;
        if width <= 0.0
            || height <= 0.0
            || fps <= 0.0
            || frames < 1.0
            || frames.fract() != 0.0
            || frames > f64::from(u32::MAX)
        {
            return Err(at(line)("the clip's numbers must be above 0".into()));
        }
        let clip = SheetClip {
            width: width as f32,
            height: height as f32,
            fps,
            frames: frames as u32,
        };
        let mut sheet = TrackSheet {
            clip,
            views: Vec::new(),
            tracks: Vec::new(),
        };
        let mut last = line;
        for (line, text) in lines {
            let fail = at(line);
            let words: Vec<&str> = text.split_whitespace().collect();
            match words[0] {
                "view" => {
                    let [n, heading, height] = numbers(&words[1..], "view").map_err(fail)?;
                    let frame = frame_of(n, &clip).map_err(fail)?;
                    if sheet.views.last().is_some_and(|v| v.frame >= frame) {
                        return Err(fail("views come in frame order".into()));
                    }
                    sheet.views.push(ViewSample {
                        frame,
                        heading: (heading as f32).rem_euclid(360.0),
                        height: height as f32,
                    });
                }
                "track" => {
                    if sheet.tracks.last().is_some_and(|t| t.samples.is_empty()) {
                        return Err(fail("the track above has no box".into()));
                    }
                    let id = words
                        .get(1)
                        .and_then(|w| w.parse::<u32>().ok())
                        .ok_or_else(|| fail("a track needs its number".into()))?;
                    if sheet.tracks.iter().any(|t| t.id == id) {
                        return Err(fail(format!("track {id} is there twice")));
                    }
                    if sheet.tracks.len() == MAX_TRACKS {
                        return Err(fail(format!("more than {MAX_TRACKS} tracks")));
                    }
                    sheet.tracks.push(FeedTrack {
                        id,
                        name: words[2..].join(" "),
                        samples: Vec::new(),
                    });
                }
                "box" => {
                    let [n, x, y, w, h, score] = numbers(&words[1..], "box").map_err(fail)?;
                    let frame = frame_of(n, &clip).map_err(fail)?;
                    if w < 0.0 || h < 0.0 || !(0.0..=1.0).contains(&score) {
                        return Err(fail(
                            "a box has no negative side and a score in 0..1".into(),
                        ));
                    }
                    let track = sheet
                        .tracks
                        .last_mut()
                        .ok_or_else(|| fail("a box before any track".into()))?;
                    if track.samples.last().is_some_and(|s| s.frame >= frame) {
                        return Err(fail("a track's boxes come in frame order".into()));
                    }
                    track.samples.push(TrackSample {
                        frame,
                        bounds: [x as f32, y as f32, w as f32, h as f32],
                        score: score as f32,
                    });
                }
                word => return Err(fail(format!("`{word}` is not a line of this format"))),
            }
            last = line;
        }
        if sheet.tracks.last().is_some_and(|t| t.samples.is_empty()) {
            return Err(at(last)("the last track has no box".into()));
        }
        Ok(sheet)
    }

    /// The sidecar's text, read back by [`TrackSheet::parse`] as the same sheet.
    pub fn to_text(&self) -> String {
        use fmt::Write;
        let c = &self.clip;
        let mut out = format!(
            "feed-tracks {VERSION}\nclip {} {} {} {}\n",
            c.width, c.height, c.fps, c.frames
        );
        for v in &self.views {
            let _ = writeln!(out, "view {} {} {}", v.frame, v.heading, v.height);
        }
        for t in &self.tracks {
            let _ = writeln!(out, "track {} {}", t.id, t.name);
            for s in &t.samples {
                let [x, y, w, h] = s.bounds;
                let _ = writeln!(out, "box {} {x} {y} {w} {h} {}", s.frame, s.score);
            }
        }
        out
    }

    /// `at` seconds in frames, on the frame itself when it is as good as there.
    fn frame_at(&self, at: f64) -> f64 {
        let f = at * self.clip.fps;
        let whole = f.round();
        if (f - whole).abs() < ON_FRAME {
            whole
        } else {
            f
        }
    }

    /// Track `index` at `at` seconds: None before its first box, its last box (with `gone` counting) after its last.
    pub fn track_at(&self, index: usize, at: f64) -> Option<SeenTrack> {
        let track = self.tracks.get(index)?;
        let f = self.frame_at(at);
        let first = track.samples.first()?;
        let last = track.samples.last()?;
        if f < f64::from(first.frame) {
            return None;
        }
        let next = track.samples.partition_point(|s| f64::from(s.frame) <= f);
        let a = &track.samples[next - 1];
        let (bounds, score) = match track.samples.get(next) {
            Some(b) if f > f64::from(a.frame) => {
                let u = ((f - f64::from(a.frame)) / f64::from(b.frame - a.frame)) as f32;
                let mix = |p: f32, q: f32| p + (q - p) * u;
                let mut m = [0.0; 4];
                for (i, v) in m.iter_mut().enumerate() {
                    *v = mix(a.bounds[i], b.bounds[i]);
                }
                (m, mix(a.score, b.score))
            }
            _ => (a.bounds, a.score),
        };
        Some(SeenTrack {
            id: track.id,
            index,
            bounds,
            score,
            age: (f - f64::from(first.frame)) / self.clip.fps,
            gone: ((f - f64::from(last.frame)) / self.clip.fps).max(0.0),
        })
    }

    /// Everything in view at `at` seconds into the clip, in the sheet's order.
    pub fn tracks_at(&self, at: f64) -> Vec<SeenTrack> {
        (0..self.tracks.len())
            .filter_map(|i| self.track_at(i, at))
            .filter(|t| t.gone == 0.0)
            .collect()
    }

    /// The view's heading (the short way round between samples) and height at `at` seconds; None with no `view` line.
    pub fn view_at(&self, at: f64) -> Option<(f32, f32)> {
        let f = self.frame_at(at);
        let next = self.views.partition_point(|v| f64::from(v.frame) <= f);
        let Some(a) = next.checked_sub(1).map(|i| self.views[i]) else {
            return self.views.first().map(|v| (v.heading, v.height));
        };
        let Some(b) = self.views.get(next) else {
            return Some((a.heading, a.height));
        };
        let u = ((f - f64::from(a.frame)) / f64::from(b.frame - a.frame)) as f32;
        let turn = (b.heading - a.heading + 180.0).rem_euclid(360.0) - 180.0;
        Some((
            (a.heading + turn * u).rem_euclid(360.0),
            a.height + (b.height - a.height) * u,
        ))
    }
}

/// How a clip's picture sits in a tile: whole, in its own shape, centered, bars above and below or at the sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FeedFit {
    /// Tile units a clip px.
    pub scale: f32,
    /// Where the clip's top-left corner lands.
    pub origin: (f32, f32),
    /// The clip's size, px.
    pub clip: (f32, f32),
}

impl FeedFit {
    /// A `clip` (width, height) inside `tile` (`[x, y, w, h]`).
    pub fn contain(clip: (f32, f32), tile: [f32; 4]) -> FeedFit {
        let scale = (tile[2] / clip.0).min(tile[3] / clip.1).max(0.0);
        FeedFit {
            scale,
            origin: (
                tile[0] + (tile[2] - clip.0 * scale) * 0.5,
                tile[1] + (tile[3] - clip.1 * scale) * 0.5,
            ),
            clip,
        }
    }

    /// The picture's own box in the tile, `[x, y, w, h]`.
    pub fn picture(&self) -> [f32; 4] {
        [
            self.origin.0,
            self.origin.1,
            self.clip.0 * self.scale,
            self.clip.1 * self.scale,
        ]
    }

    /// A clip point in the tile.
    pub fn to_tile(&self, p: (f32, f32)) -> (f32, f32) {
        (
            self.origin.0 + p.0 * self.scale,
            self.origin.1 + p.1 * self.scale,
        )
    }

    /// A tile point in the clip (None on the bars, or in a tile with no room).
    pub fn to_clip(&self, p: (f32, f32)) -> Option<(f32, f32)> {
        if self.scale <= 0.0 {
            return None;
        }
        let c = (
            (p.0 - self.origin.0) / self.scale,
            (p.1 - self.origin.1) / self.scale,
        );
        let slack = 1e-3;
        (c.0 >= -slack && c.1 >= -slack && c.0 <= self.clip.0 + slack && c.1 <= self.clip.1 + slack)
            .then_some(c)
    }

    /// A clip box in the tile.
    pub fn box_to_tile(&self, b: [f32; 4]) -> [f32; 4] {
        let (x, y) = self.to_tile((b[0], b[1]));
        [x, y, b[2] * self.scale, b[3] * self.scale]
    }
}

/// The overlay's timings and sizes, in the tile's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlaySpec {
    /// How long a new track's brackets take to close, seconds, and how far out they start.
    pub appear_secs: f64,
    pub open: f32,
    /// How far closed brackets stand off the box, and the longest a bracket's arm may be.
    pub stand_off: f32,
    pub arm: f32,
    /// How long a lost track's dashed box takes to fade, seconds, and its dash and gap.
    pub gone_secs: f64,
    pub dash: (f32, f32),
    /// How far back a trail goes, seconds, the time between its points, and the share of its light kept per 60 Hz
    /// frame.
    pub trail_secs: f64,
    pub trail_step: f64,
    pub persistence: f32,
    /// A tag's width and height.
    pub tag: (f32, f32),
    /// The tags' room from the area's edge, between each other, and the straight leg of a leader.
    pub tag_margin: f32,
    pub tag_gap: f32,
    pub tag_run: f32,
    /// The room a tag keeps from its own thing when that thing drifts in under the tag column: it steps over (or under) it.
    pub tag_clear: f32,
}

impl Default for OverlaySpec {
    /// Brackets closing over 0.45 s from 14 out, a last-known box fading over 2.4 s, a 1.6 s trail, 84 x 12 tags.
    fn default() -> OverlaySpec {
        OverlaySpec {
            appear_secs: 0.45,
            open: 14.0,
            stand_off: 2.0,
            arm: 6.0,
            gone_secs: 2.4,
            dash: (4.0, 3.0),
            trail_secs: 1.6,
            trail_step: 0.1,
            persistence: 0.965,
            tag: (84.0, 12.0),
            tag_margin: 4.0,
            tag_gap: 3.0,
            tag_run: 10.0,
            tag_clear: 3.0,
        }
    }
}

/// A box round a thing, `[x, y, w, h]` in the tile, and its brackets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxMark {
    pub id: u32,
    pub index: usize,
    pub score: f32,
    pub bounds: [f32; 4],
    /// The thin box's strength: it comes up as the brackets land.
    pub alpha: f32,
    /// The box the brackets stand on, a bracket's arm, and their strength.
    pub brackets: [f32; 4],
    pub arm: f32,
    pub bracket_alpha: f32,
}

impl BoxMark {
    /// The brackets as line segments: two a corner, eight in all.
    pub fn segments(&self) -> [[(f32, f32); 2]; 8] {
        let [x, y, w, h] = self.brackets;
        let a = self.arm;
        let corner = |cx: f32, cy: f32, sx: f32, sy: f32| {
            [[(cx, cy), (cx + sx * a, cy)], [(cx, cy), (cx, cy + sy * a)]]
        };
        let [a0, a1] = corner(x, y, 1.0, 1.0);
        let [b0, b1] = corner(x + w, y, -1.0, 1.0);
        let [c0, c1] = corner(x + w, y + h, -1.0, -1.0);
        let [d0, d1] = corner(x, y + h, 1.0, -1.0);
        [a0, a1, b0, b1, c0, c1, d0, d1]
    }
}

/// A lost thing's last box, as dashes, and how much of it is left.
#[derive(Clone, Debug, PartialEq)]
pub struct GoneMark {
    pub id: u32,
    pub index: usize,
    pub bounds: [f32; 4],
    pub dashes: Vec<[(f32, f32); 2]>,
    pub alpha: f32,
}

/// Where a thing's middle has been, oldest first, each point with its light; the last is where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct TrailMark {
    pub id: u32,
    pub points: Vec<((f32, f32), f32)>,
}

/// A thing's tag and leader; `gone` for one that names a last-known box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TagMark {
    pub id: u32,
    pub index: usize,
    pub score: f32,
    pub placed: PlacedTag,
    pub gone: bool,
    pub alpha: f32,
}

/// Everything to draw over the picture at one time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayMarks {
    /// The clip time these marks belong to, as it was asked for.
    pub at: f64,
    pub boxes: Vec<BoxMark>,
    pub gone: Vec<GoneMark>,
    pub trails: Vec<TrailMark>,
    pub tags: Vec<TagMark>,
    /// Things with a box and no tag: the columns were full.
    pub untagged: usize,
    /// The view's heading and height, when the sidecar has them.
    pub view: Option<(f32, f32)>,
}

/// A sidecar laid over a tile.
#[derive(Clone, Debug)]
pub struct FeedOverlay {
    pub sheet: TrackSheet,
    pub spec: OverlaySpec,
    /// The side each tag stood on last.
    sides: Vec<(u32, Side)>,
}

impl FeedOverlay {
    pub fn new(sheet: TrackSheet, spec: OverlaySpec) -> FeedOverlay {
        FeedOverlay {
            sheet,
            spec,
            sides: Vec::new(),
        }
    }

    /// The marks at `at` seconds into the clip (the shown picture's own time), the picture sitting in the tile by
    /// `fit`, the tags kept inside `area` (`[x, y, w, h]`). `reveal` in 0..1 holds every bracket open and every other
    /// mark back while the whole overlay comes on (1: on).
    pub fn marks(&mut self, at: f64, fit: &FeedFit, area: [f32; 4], reveal: f32) -> OverlayMarks {
        let reveal = reveal.clamp(0.0, 1.0);
        let mut out = OverlayMarks {
            at,
            view: self.sheet.view_at(at),
            ..OverlayMarks::default()
        };
        let mut wants = Vec::new();
        for i in 0..self.sheet.tracks.len() {
            let Some(seen) = self.sheet.track_at(i, at) else {
                continue;
            };
            if seen.gone >= self.spec.gone_secs {
                continue;
            }
            let bounds = fit.box_to_tile(seen.bounds);
            let left = if seen.gone > 0.0 {
                out.gone.push(self.gone_mark(&seen, bounds, reveal));
                1.0 - (seen.gone / self.spec.gone_secs) as f32
            } else {
                out.boxes.push(self.box_mark(&seen, bounds, reveal));
                1.0
            };
            if let Some(trail) = self.trail(&seen, at, fit, left * reveal) {
                out.trails.push(trail);
            }
            wants.push((seen, bounds, left * reveal));
        }
        self.tag(&mut out, wants, area);
        out
    }

    fn box_mark(&self, seen: &SeenTrack, bounds: [f32; 4], reveal: f32) -> BoxMark {
        let s = &self.spec;
        let u = (seen.age / s.appear_secs.max(1e-3)).min(1.0) as f32;
        let u = u.min(reveal);
        let closed = 1.0 - (1.0 - u).powi(3);
        let off = s.stand_off + s.open * (1.0 - closed);
        let [x, y, w, h] = bounds;
        BoxMark {
            id: seen.id,
            index: seen.index,
            score: seen.score,
            bounds,
            alpha: smoothstep(0.55, 1.0, u),
            brackets: [x - off, y - off, w + 2.0 * off, h + 2.0 * off],
            arm: s.arm.min(0.35 * (w.min(h) + 2.0 * off)),
            bracket_alpha: smoothstep(0.0, 0.3, u),
        }
    }

    fn gone_mark(&self, seen: &SeenTrack, bounds: [f32; 4], reveal: f32) -> GoneMark {
        GoneMark {
            id: seen.id,
            index: seen.index,
            bounds,
            dashes: dashed(bounds, self.spec.dash),
            alpha: (1.0 - smoothstep(0.35, 1.0, (seen.gone / self.spec.gone_secs) as f32)) * reveal,
        }
    }

    /// The trail behind `seen`: its middle at whole multiples of the step (so a point stays where it was put) and now.
    fn trail(&self, seen: &SeenTrack, at: f64, fit: &FeedFit, light: f32) -> Option<TrailMark> {
        let s = &self.spec;
        let step = s.trail_step.max(1e-3);
        // a lost thing's trail ends where it was last seen and burns out from there
        let head = at - seen.gone;
        let born = head - (seen.age - seen.gone);
        let from = (at - s.trail_secs).max(born);
        if light <= 0.0 || head <= from {
            return None;
        }
        let kept = s.persistence.clamp(0.0, 0.999);
        let mid = |t: f64| {
            let b = self.sheet.track_at(seen.index, t)?.bounds;
            Some(fit.to_tile((b[0] + b[2] * 0.5, b[1] + b[3] * 0.5)))
        };
        let glow = |t: f64| {
            // the phosphor's fade, brought to nothing by the trail's end
            let age = (at - t).max(0.0);
            kept.powf((age * 60.0) as f32) * (1.0 - age / s.trail_secs).max(0.0) as f32 * light
        };
        let mut points = Vec::new();
        let mut k = (from / step).ceil();
        while k * step < head - 1e-6 {
            if let Some(p) = mid(k * step) {
                points.push((p, glow(k * step)));
            }
            k += 1.0;
        }
        points.push((mid(head)?, glow(head)));
        (points.len() > 1).then_some(TrailMark {
            id: seen.id,
            points,
        })
    }

    /// How far above (or, near the area's top, below) its thing's level a tag stands: nothing while the thing is clear of
    /// the tag columns, the whole step by the time it reaches one, an even ramp between.
    fn step_off(&self, b: &[f32; 4], area: [f32; 4]) -> f32 {
        let s = &self.spec;
        let column = s.tag_margin + s.tag.0;
        // how far the thing is under the nearer column's edge (negative: that far from it)
        let under = (area[0] + column - b[0]).max(b[0] + b[2] - (area[0] + area[2] - column));
        let step = 0.5 * (b[3] + s.tag.1) + s.tag_clear;
        let up = b[1] - s.tag_clear - s.tag.1 >= area[1] + s.tag_margin;
        smoothstep(-2.0 * step, 0.0, under) * if up { -step } else { step }
    }

    /// Places the tags: the surest things first when the columns cannot hold them all, a lost one last.
    fn tag(
        &mut self,
        out: &mut OverlayMarks,
        wants: Vec<(SeenTrack, [f32; 4], f32)>,
        area: [f32; 4],
    ) {
        let s = &self.spec;
        let spec = CalloutSpec {
            margin: s.tag_margin,
            gap: s.tag_gap,
            run: s.tag_run,
            hysteresis: 0.06 * area[2],
            ..CalloutSpec::new(TagBox::new(area[0], area[1], area[2], area[3]))
        };
        let room = area[3] - 2.0 * s.tag_margin;
        let column = ((room + s.tag_gap) / (s.tag.1 + s.tag_gap))
            .floor()
            .max(0.0) as usize;
        let wide = area[2] >= 2.0 * (s.tag.0 + s.tag_margin);
        let slots = if wide { 2 * column } else { 0 };
        let mut wants = wants;
        if wants.len() > slots {
            let mut order: Vec<usize> = (0..wants.len()).collect();
            order.sort_by(|&a, &b| {
                let (a, b) = (&wants[a].0, &wants[b].0);
                (a.gone > 0.0)
                    .cmp(&(b.gone > 0.0))
                    .then(b.score.total_cmp(&a.score))
                    .then(a.id.cmp(&b.id))
            });
            out.untagged = wants.len() - slots;
            order.truncate(slots);
            order.sort_unstable();
            wants = order.into_iter().map(|i| wants[i]).collect();
        }
        let points: Vec<TaggedPoint> = wants
            .iter()
            .map(|(_, b, _)| TaggedPoint {
                at: (
                    b[0] + b[2] * 0.5,
                    b[1] + b[3] * 0.5 + self.step_off(b, area),
                ),
                facing: 1.0,
                size: s.tag,
            })
            .collect();
        let mid = area[0] + area[2] * 0.5;
        let prev: Vec<Side> = wants
            .iter()
            .zip(&points)
            .map(|((t, _, _), p)| {
                self.sides.iter().find(|(id, _)| *id == t.id).map_or(
                    if p.at.0 < mid {
                        Side::Left
                    } else {
                        Side::Right
                    },
                    |s| s.1,
                )
            })
            .collect();
        let placed = callout::layout(&spec, &points, &prev);
        self.sides = wants
            .iter()
            .zip(&placed)
            .map(|(w, p)| (w.0.id, p.side))
            .collect();
        out.tags = wants
            .iter()
            .zip(placed)
            .map(|((t, b, light), placed)| TagMark {
                id: t.id,
                index: t.index,
                score: t.score,
                placed: PlacedTag {
                    // the tag may stand off its thing's level; the leader starts on the thing itself
                    leader: [
                        (b[0] + b[2] * 0.5, b[1] + b[3] * 0.5),
                        placed.leader[1],
                        placed.leader[2],
                    ],
                    ..placed
                },
                gone: t.gone > 0.0,
                alpha: light
                    * smoothstep(0.0, self.spec.appear_secs.max(1e-3) as f32, t.age as f32),
            })
            .collect();
    }

    /// How many tracks still move or fade at `at`: in view, or lost less than [`OverlaySpec::gone_secs`] ago.
    pub fn asking(&self, at: f64) -> usize {
        (0..self.sheet.tracks.len())
            .filter_map(|i| self.sheet.track_at(i, at))
            .filter(|t| t.gone < self.spec.gone_secs)
            .count()
    }

    /// Whether the overlay wants the next picture's marks: only while the feed runs and a track moves or fades. A paused
    /// feed's overlay is still, however many things are in it.
    pub fn needs_frame(&self, at: f64, running: bool) -> bool {
        running && self.asking(at) > 0
    }

    /// The thing in view under `p` (tile units, `reach` round its box): the smallest box, so one thing over another can
    /// be picked.
    pub fn pick(&self, at: f64, fit: &FeedFit, p: (f32, f32), reach: f32) -> Option<u32> {
        self.sheet
            .tracks_at(at)
            .into_iter()
            .map(|t| (t.id, fit.box_to_tile(t.bounds)))
            .filter(|(_, b)| {
                p.0 >= b[0] - reach
                    && p.1 >= b[1] - reach
                    && p.0 <= b[0] + b[2] + reach
                    && p.1 <= b[1] + b[3] + reach
            })
            .min_by(|a, b| (a.1[2] * a.1[3]).total_cmp(&(b.1[2] * b.1[3])))
            .map(|(id, _)| id)
    }

    /// Track `id`'s box in the tile while it is in view.
    pub fn box_of(&self, id: u32, at: f64, fit: &FeedFit) -> Option<[f32; 4]> {
        let index = self.sheet.tracks.iter().position(|t| t.id == id)?;
        let seen = self.sheet.track_at(index, at)?;
        (seen.gone == 0.0).then(|| fit.box_to_tile(seen.bounds))
    }
}

/// A box's outline as dashes of `dash.0` with `dash.1` between, side by side, each side starting with one.
fn dashed(b: [f32; 4], dash: (f32, f32)) -> Vec<[(f32, f32); 2]> {
    let [x, y, w, h] = b;
    let sides = [
        ((x, y), (1.0, 0.0), w),
        ((x + w, y), (0.0, 1.0), h),
        ((x + w, y + h), (-1.0, 0.0), w),
        ((x, y + h), (0.0, -1.0), h),
    ];
    let (on, period) = (dash.0.max(0.5), (dash.0 + dash.1).max(1.0));
    let mut out = Vec::new();
    for (from, dir, len) in sides {
        let mut d = 0.0;
        while d < len {
            let e = (d + on).min(len);
            out.push([
                (from.0 + dir.0 * d, from.1 + dir.1 * d),
                (from.0 + dir.0 * e, from.1 + dir.1 * e),
            ]);
            d += period;
        }
    }
    out
}

/// A tick ruler under a fixed cursor in its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RulerSpec {
    pub width: f32,
    /// Host units one step of the value takes.
    pub per_unit: f32,
    /// The value between ticks, and every how many ticks one is long and numbered.
    pub step: f32,
    pub major: i32,
    /// The value goes round at this (360 for a heading).
    pub wrap: Option<f32>,
    /// Half the width of what stands over the ruler's middle (a boxed reading), host units: a number fades out before
    /// it gets there. 0 when nothing does.
    pub clear: f32,
}

/// One tick: where, how lit (it fades toward the ruler's ends), and its value when it is a long one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RulerTick {
    pub x: f32,
    pub alpha: f32,
    pub value: Option<f32>,
    /// How lit the number is: the tick's own light, and none under what stands over the middle.
    pub value_alpha: f32,
}

/// The most ticks a ruler has.
const TICKS_MAX: i32 = 10_000;

/// The ticks in view with `value` under the cursor, left to right; ten thousand at most.
pub fn ruler(spec: &RulerSpec, value: f32) -> Vec<RulerTick> {
    let half = spec.width * 0.5;
    let reach = half / spec.per_unit.max(1e-3);
    let step = spec.step.max(1e-3);
    let first = ((value - reach) / step).ceil() as i32;
    let last = ((value + reach) / step).floor() as i32;
    let last = last.min(first.saturating_add(TICKS_MAX - 1));
    (first..=last)
        .map(|k| {
            let v = k as f32 * step;
            let x = half + (v - value) * spec.per_unit;
            let round = spec.wrap.map_or(v, |w| v.rem_euclid(w));
            let alpha = 1.0 - smoothstep(0.7, 1.0, (x - half).abs() / half.max(1e-3));
            RulerTick {
                x,
                alpha,
                value_alpha: if spec.clear > 0.0 {
                    alpha * smoothstep(spec.clear, 1.5 * spec.clear, (x - half).abs())
                } else {
                    alpha
                },
                value: (k.rem_euclid(spec.major.max(1)) == 0).then_some(round),
            }
        })
        .collect()
}

/// `value` on `digits` rolling wheels, most significant first: each wheel's place in 0..10. The last wheel turns
/// evenly; each one before it turns only while the wheel after it goes from 9 to 0.
pub fn odometer(value: f32, digits: usize) -> Vec<f32> {
    let value = f64::from(value.max(0.0));
    let mut out = vec![0.0; digits];
    let mut carry = value.fract();
    let mut whole = value.floor();
    for wheel in out.iter_mut().rev() {
        let digit = whole % 10.0;
        *wheel = (digit + carry) as f32 % 10.0;
        // only a wheel on its way past 9 turns the next
        carry = if digit == 9.0 { carry } else { 0.0 };
        whole = (whole / 10.0).floor();
    }
    out
}

/// A wheel's place ([`odometer`]) for reading at a glance: it rests on its digit and turns only over the last `turn` of
/// its step (0..1), easing in and out, so a slow number is not left standing between two halves.
pub fn settled(wheel: f32, turn: f32) -> f32 {
    let digit = wheel.floor();
    digit + smoothstep(1.0 - turn.clamp(1e-3, 1.0), 1.0, wheel - digit)
}

#[cfg(test)]
#[path = "feed_overlay_tests.rs"]
mod tests;
