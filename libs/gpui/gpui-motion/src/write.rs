//! Write-on: a vector path drawn on as a partial stroke, its fill following, as pure functions.
//!
//! Ported from tellur's `effect/write.rs` (tellur-core, MIT, (c) 2026 comni.pl; `LICENSE-tellur` beside this crate):
//! the write lengths, the two pacing policies and their slots, the slot scaling onto the stroke span, the trim of a
//! path to a length (its flattener at 16 quadratic and 24 cubic steps), the fill that follows the stroke (`fill_lead`,
//! `fill_delay`, `fill_duration`) and the completed temporary stroke held at 0.35 opacity. tellur's `Phase` is a
//! plain `f32` here, and its vector tree is a flat list of [`VectorPath`]s; nothing here draws (vulpine-gpui-components'
//! `path_motion` paints a frame's [`StrokeFrame`]s with GPUI paths).
//!
//! - [`Pacing::PerPath`] (the default) gives every path an equal slot, staggered by `lag_ratio`, so text keeps a steady
//!   rhythm whatever each glyph's length; [`Pacing::ByLength`] moves the pen at one speed, a path's share of the time
//!   its share of the length.
//! - The last outline completes at `stroke_end` of the progress; the rest of it is left for the fills to land.
//! - [`Writing`] holds the paths and their lengths, measured once; [`Writing::frame`] answers a frame's spans.
//!   At progress 1 a frame is the paths as they are (fills whole, no temporary stroke) and [`Write::wants_frame`] is
//!   false: a write at rest asks for nothing.

use crate::easing::smoothstep;

/// A point in the paths' own units (the morph's [`Point`]).
pub use crate::morph::Point;

/// One path command (absolute).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Move(Point),
    Line(Point),
    Quad { c: Point, to: Point },
    Cubic { c1: Point, c2: Point, to: Point },
    Close,
}

/// A path to write: its commands, whether it is filled, whether it is stroked.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorPath {
    pub cmds: Vec<Cmd>,
    pub fill: bool,
    pub stroke: bool,
}

impl VectorPath {
    pub fn filled(cmds: Vec<Cmd>) -> VectorPath {
        VectorPath {
            cmds,
            fill: true,
            stroke: false,
        }
    }

    pub fn stroked(cmds: Vec<Cmd>) -> VectorPath {
        VectorPath {
            cmds,
            fill: false,
            stroke: true,
        }
    }

    /// Whether the pen draws it (a stroke, or a fill's temporary stroke).
    fn writable(&self) -> bool {
        self.fill || self.stroke
    }

    /// A stroke the write adds for a fill, not the path's own.
    fn temporary_stroke(&self) -> bool {
        self.fill && !self.stroke
    }
}

/// How write time is shared among the paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pacing {
    /// One pen speed: a path's share of the time is its share of the length.
    ByLength,
    /// An equal slot for every path, neighbours overlapping by `lag_ratio`.
    PerPath,
}

const DEFAULT_STROKE_END: f32 = 0.72;
const DEFAULT_FILL_DELAY: f32 = 0.0;
const DEFAULT_FILL_LEAD: f32 = 0.07;
const DEFAULT_FILL_DURATION: f32 = 0.24;
const DEFAULT_LAG_RATIO: f32 = 0.5;
/// A completed temporary stroke's opacity while its fill lands.
pub const COMPLETED_STROKE_OPACITY: f32 = 0.35;
const QUAD_STEPS: usize = 16;
const CUBIC_STEPS: usize = 24;

/// One write's settings and where it is (`progress`, 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Write {
    pub progress: f32,
    pub pacing: Pacing,
    /// How far into a path's slot the next one starts (1: one after another, 0: all at once); [`Pacing::PerPath`].
    pub lag_ratio: f32,
    /// The progress by which every outline is drawn.
    pub stroke_end: f32,
    pub fill_delay: f32,
    /// How long before its outline closes a path's fill begins.
    pub fill_lead: f32,
    pub fill_duration: f32,
    pub completed_stroke_opacity: f32,
}

impl Write {
    /// tellur's defaults: equal slots, half overlapped, outlines done by 0.72, fills landing over 0.24.
    pub fn new(progress: f32) -> Write {
        Write {
            progress,
            pacing: Pacing::PerPath,
            lag_ratio: DEFAULT_LAG_RATIO,
            stroke_end: DEFAULT_STROKE_END,
            fill_delay: DEFAULT_FILL_DELAY,
            fill_lead: DEFAULT_FILL_LEAD,
            fill_duration: DEFAULT_FILL_DURATION,
            completed_stroke_opacity: COMPLETED_STROKE_OPACITY,
        }
    }

    /// A write `elapsed` seconds into one `duration` seconds long; Reduce Motion lands it at once.
    pub fn at(elapsed: f32, duration: f32, reduce_motion: bool) -> Write {
        let progress = if reduce_motion || duration <= 0.0 {
            1.0
        } else {
            (elapsed / duration).clamp(0.0, 1.0)
        };
        Write::new(progress)
    }

    pub fn per_path(mut self) -> Write {
        self.pacing = Pacing::PerPath;
        self
    }

    pub fn by_length(mut self) -> Write {
        self.pacing = Pacing::ByLength;
        self
    }

    pub fn lag_ratio(mut self, lag_ratio: f32) -> Write {
        self.lag_ratio = lag_ratio;
        self
    }

    pub fn stroke_end(mut self, stroke_end: f32) -> Write {
        self.stroke_end = stroke_end;
        self
    }

    pub fn fill_delay(mut self, fill_delay: f32) -> Write {
        self.fill_delay = fill_delay;
        self
    }

    pub fn fill_lead(mut self, fill_lead: f32) -> Write {
        self.fill_lead = fill_lead;
        self
    }

    pub fn fill_duration(mut self, fill_duration: f32) -> Write {
        self.fill_duration = fill_duration;
        self
    }

    /// Whether the host asks for another frame: while the write has not landed.
    pub fn wants_frame(&self) -> bool {
        self.progress < 1.0
    }
}

/// One path in a frame: the stroke drawn so far and its opacity, and the fill's opacity (0 for none).
#[derive(Clone, Debug, PartialEq)]
pub struct StrokeFrame {
    /// The path's index in the [`Writing`].
    pub path: usize,
    /// The partial stroke (empty: none this frame).
    pub stroke: Vec<Cmd>,
    pub stroke_opacity: f32,
    pub fill: f32,
}

/// The paths of a write and their pen lengths, measured once.
#[derive(Clone, Debug, PartialEq)]
pub struct Writing {
    paths: Vec<VectorPath>,
    lengths: Vec<f32>,
}

impl Writing {
    pub fn new(paths: Vec<VectorPath>) -> Writing {
        let lengths = write_lengths(&paths);
        Writing { paths, lengths }
    }

    pub fn paths(&self) -> &[VectorPath] {
        &self.paths
    }

    pub fn lengths(&self) -> &[f32] {
        &self.lengths
    }

    /// One span a path at `write`'s progress, in the paths' order.
    pub fn frame(&self, write: &Write) -> Vec<StrokeFrame> {
        let progress = write.progress;
        if progress >= 1.0 {
            return self
                .paths
                .iter()
                .enumerate()
                .map(|(path, p)| StrokeFrame {
                    path,
                    stroke: if p.stroke { p.cmds.clone() } else { Vec::new() },
                    stroke_opacity: 1.0,
                    fill: if p.fill { 1.0 } else { 0.0 },
                })
                .collect();
        }
        let total: f32 = self.lengths.iter().sum();
        if progress <= 0.0 || total <= 0.0 {
            return Vec::new();
        }
        // The last outline completes exactly at stroke_end; the tail of progress is the fills'.
        let stroke_end = write.stroke_end.clamp(0.000_1, 1.0);
        let (mut slots, span) = write_slots(&self.lengths, write.pacing, write.lag_ratio);
        scale_slots(&mut slots, stroke_end as f64 / span);
        self.paths
            .iter()
            .zip(&slots)
            .enumerate()
            .map(|(path, (p, slot))| {
                let fill = if p.fill {
                    fill_alpha(
                        progress,
                        (slot.start + slot.duration) as f32,
                        write.fill_lead,
                        write.fill_delay,
                        write.fill_duration,
                    )
                } else {
                    0.0
                };
                let mut stroke = Vec::new();
                let mut stroke_opacity = 1.0;
                if p.writable() && slot.length > 0.0 {
                    let take = slot.length * slot_progress(progress as f64, *slot);
                    if take > 0.0 {
                        let cmds = trim(&p.cmds, take);
                        if cmds.len() >= 2 {
                            if p.temporary_stroke() && take >= slot.length {
                                stroke_opacity = write.completed_stroke_opacity.clamp(0.0, 1.0);
                            }
                            if stroke_opacity > 0.0 {
                                stroke = cmds;
                            }
                        }
                    }
                }
                StrokeFrame {
                    path,
                    stroke,
                    stroke_opacity,
                    fill,
                }
            })
            .collect()
    }
}

/// Each path's pen length, or 0 for one the pen does not draw (tellur's `collect_write_lengths`).
pub fn write_lengths(paths: &[VectorPath]) -> Vec<f32> {
    paths
        .iter()
        .map(|p| {
            if p.writable() {
                path_length(&p.cmds)
            } else {
                0.0
            }
        })
        .collect()
}

/// A path's slot on the write clock, and its pen length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub start: f64,
    pub duration: f64,
    pub length: f32,
}

/// The paths' slots on an abstract clock under `pacing`, and the clock's span (tellur's `write_slots`): by length,
/// one after another, each as long as its path; per path, an equal slot each, the next starting `lag_ratio` into it,
/// a path with nothing to draw completing at once where the pen is.
pub fn write_slots(lengths: &[f32], pacing: Pacing, lag_ratio: f32) -> (Vec<Slot>, f64) {
    match pacing {
        Pacing::ByLength => {
            let mut walked = 0.0_f64;
            let slots = lengths
                .iter()
                .map(|&length| {
                    let duration = length.max(0.0) as f64;
                    let slot = Slot {
                        start: walked,
                        duration,
                        length,
                    };
                    walked += duration;
                    slot
                })
                .collect();
            (slots, walked)
        }
        Pacing::PerPath => {
            let lag = lag_ratio.max(0.0) as f64;
            let mut start = 0.0_f64;
            let mut span = 0.0_f64;
            let slots = lengths
                .iter()
                .map(|&length| {
                    if length <= 0.0 {
                        Slot {
                            start,
                            duration: 0.0,
                            length: 0.0,
                        }
                    } else {
                        let slot = Slot {
                            start,
                            duration: 1.0,
                            length,
                        };
                        span = span.max(start + 1.0);
                        start += lag;
                        slot
                    }
                })
                .collect();
            (slots, span)
        }
    }
}

/// Every slot scaled by `scale` (onto the progress span).
pub fn scale_slots(slots: &mut [Slot], scale: f64) {
    for slot in slots {
        slot.start *= scale;
        slot.duration *= scale;
    }
}

/// The share of `slot` the cursor has covered, held to 0..1.
fn slot_progress(cursor: f64, slot: Slot) -> f32 {
    if slot.duration <= 0.0 {
        if cursor >= slot.start {
            1.0
        } else {
            0.0
        }
    } else {
        (((cursor - slot.start) / slot.duration) as f32).clamp(0.0, 1.0)
    }
}

/// A fill's opacity at `progress` for a path whose outline completes at `completion` (tellur's `fill_alpha`).
pub fn fill_alpha(progress: f32, completion: f32, lead: f32, delay: f32, duration: f32) -> f32 {
    let lead = lead.max(0.0).min(completion.max(0.0));
    let start = (completion - lead + delay.max(0.0)).clamp(0.0, 1.0);
    let available = (1.0 - start).max(0.000_1);
    let duration = duration.max(0.000_1).min(available);
    smoothstep(0.0, 1.0, ((progress - start) / duration).clamp(0.0, 1.0))
}

/// The length of a path (subpaths and their closes included).
pub fn path_length(cmds: &[Cmd]) -> f32 {
    let (mut current, mut start, mut total) = (None, None, 0.0);
    for &cmd in cmds {
        match cmd {
            Cmd::Move(p) => {
                current = Some(p);
                start = Some(p);
            }
            Cmd::Line(to) => {
                if let Some(from) = current {
                    total += distance(from, to);
                }
                current = Some(to);
            }
            Cmd::Quad { c, to } => {
                if let Some(from) = current {
                    total += sample_length(QUAD_STEPS, |t| quad_point(from, c, to, t));
                }
                current = Some(to);
            }
            Cmd::Cubic { c1, c2, to } => {
                if let Some(from) = current {
                    total += sample_length(CUBIC_STEPS, |t| cubic_point(from, c1, c2, to, t));
                }
                current = Some(to);
            }
            Cmd::Close => {
                if let (Some(from), Some(to)) = (current, start) {
                    total += distance(from, to);
                    current = Some(to);
                }
            }
        }
    }
    total
}

/// The first `length` of a path (tellur's `trim_path`): whole segments while they fit, then the part of the next.
pub fn trim(cmds: &[Cmd], length: f32) -> Vec<Cmd> {
    let mut out = Vec::new();
    let (mut current, mut start) = (None, None);
    let mut remaining = length.max(0.0);
    for &cmd in cmds {
        match cmd {
            Cmd::Move(p) => {
                if remaining <= 0.0 {
                    break;
                }
                out.push(cmd);
                current = Some(p);
                start = Some(p);
            }
            Cmd::Line(to) => {
                let Some(from) = current else { continue };
                let len = distance(from, to);
                let t = segment_t(remaining, len);
                if !consume(
                    &mut remaining,
                    len,
                    cmd,
                    Cmd::Line(lerp(from, to, t)),
                    &mut out,
                ) {
                    break;
                }
                current = Some(to);
            }
            Cmd::Quad { c, to } => {
                let Some(from) = current else { continue };
                let len = sample_length(QUAD_STEPS, |t| quad_point(from, c, to, t));
                let t = t_at_length(QUAD_STEPS, remaining, |t| quad_point(from, c, to, t));
                let (pc, pto) = quad_prefix(from, c, to, t);
                if !consume(
                    &mut remaining,
                    len,
                    cmd,
                    Cmd::Quad { c: pc, to: pto },
                    &mut out,
                ) {
                    break;
                }
                current = Some(to);
            }
            Cmd::Cubic { c1, c2, to } => {
                let Some(from) = current else { continue };
                let len = sample_length(CUBIC_STEPS, |t| cubic_point(from, c1, c2, to, t));
                let t = t_at_length(CUBIC_STEPS, remaining, |t| cubic_point(from, c1, c2, to, t));
                let (p1, p2, pto) = cubic_prefix(from, c1, c2, to, t);
                let partial = Cmd::Cubic {
                    c1: p1,
                    c2: p2,
                    to: pto,
                };
                if !consume(&mut remaining, len, cmd, partial, &mut out) {
                    break;
                }
                current = Some(to);
            }
            Cmd::Close => {
                let (Some(from), Some(to)) = (current, start) else {
                    continue;
                };
                let len = distance(from, to);
                let t = segment_t(remaining, len);
                if !consume(
                    &mut remaining,
                    len,
                    Cmd::Close,
                    Cmd::Line(lerp(from, to, t)),
                    &mut out,
                ) {
                    break;
                }
                current = Some(to);
            }
        }
    }
    out
}

fn consume(remaining: &mut f32, len: f32, full: Cmd, partial: Cmd, out: &mut Vec<Cmd>) -> bool {
    if len <= 0.0 {
        out.push(full);
        return true;
    }
    if *remaining >= len {
        out.push(full);
        *remaining -= len;
        return true;
    }
    if *remaining > 0.0 {
        out.push(partial);
    }
    false
}

fn segment_t(partial: f32, total: f32) -> f32 {
    if total <= 0.0 {
        1.0
    } else {
        (partial / total).clamp(0.0, 1.0)
    }
}

fn distance(a: Point, b: Point) -> f32 {
    (b.x - a.x).hypot(b.y - a.y)
}

fn lerp(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn quad_point(p0: Point, c: Point, p1: Point, t: f32) -> Point {
    lerp(lerp(p0, c, t), lerp(c, p1, t), t)
}

fn cubic_point(p0: Point, c1: Point, c2: Point, p1: Point, t: f32) -> Point {
    let (a, b, c) = (lerp(p0, c1, t), lerp(c1, c2, t), lerp(c2, p1, t));
    lerp(lerp(a, b, t), lerp(b, c, t), t)
}

fn quad_prefix(p0: Point, c: Point, p1: Point, t: f32) -> (Point, Point) {
    let p01 = lerp(p0, c, t);
    (p01, lerp(p01, lerp(c, p1, t), t))
}

fn cubic_prefix(p0: Point, c1: Point, c2: Point, p1: Point, t: f32) -> (Point, Point, Point) {
    let (p01, p12, p23) = (lerp(p0, c1, t), lerp(c1, c2, t), lerp(c2, p1, t));
    let (p012, p123) = (lerp(p01, p12, t), lerp(p12, p23, t));
    (p01, p012, lerp(p012, p123, t))
}

fn sample_length(steps: usize, point_at: impl Fn(f32) -> Point) -> f32 {
    let mut prev = point_at(0.0);
    let mut total = 0.0;
    for i in 1..=steps {
        let p = point_at(i as f32 / steps as f32);
        total += distance(prev, p);
        prev = p;
    }
    total
}

fn t_at_length(steps: usize, target: f32, point_at: impl Fn(f32) -> Point) -> f32 {
    let (mut prev_t, mut walked) = (0.0, 0.0);
    let mut prev = point_at(0.0);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let p = point_at(t);
        let len = distance(prev, p);
        if walked + len >= target {
            return prev_t + (t - prev_t) * segment_t(target - walked, len);
        }
        walked += len;
        prev = p;
        prev_t = t;
    }
    1.0
}

/// An SVG path's `d` as absolute commands: M, L, H, V, Q, C and Z, upper case absolute and lower case relative, a
/// command's numbers repeated as SVG allows (the arcs, smooth curves and shorthand quadratics are refused by name).
pub fn parse_svg(d: &str) -> Result<Vec<Cmd>, String> {
    let mut out = Vec::new();
    let mut tokens = Tokens::new(d);
    let (mut pen, mut start) = (Point::default(), Point::default());
    let mut command: Option<char> = None;
    while let Some(next) = tokens.peek_command() {
        let c = match next {
            Some(c) => {
                tokens.bump();
                c
            }
            None => match command {
                // A close takes no numbers: a number after it would never be read.
                Some('Z' | 'z') | None => return Err("numbers with no command to take them".into()),
                Some(c) => c,
            },
        };
        let relative = c.is_ascii_lowercase();
        let at = |p: Point, pen: Point| {
            if relative {
                Point::new(pen.x + p.x, pen.y + p.y)
            } else {
                p
            }
        };
        match c.to_ascii_uppercase() {
            'M' => {
                let p = at(tokens.point()?, pen);
                out.push(Cmd::Move(p));
                (pen, start) = (p, p);
                // Numbers after a move are lines.
                command = Some(if relative { 'l' } else { 'L' });
                continue;
            }
            'L' => {
                pen = at(tokens.point()?, pen);
                out.push(Cmd::Line(pen));
            }
            'H' => {
                let x = tokens.number()?;
                pen = Point::new(if relative { pen.x + x } else { x }, pen.y);
                out.push(Cmd::Line(pen));
            }
            'V' => {
                let y = tokens.number()?;
                pen = Point::new(pen.x, if relative { pen.y + y } else { y });
                out.push(Cmd::Line(pen));
            }
            'Q' => {
                let c1 = at(tokens.point()?, pen);
                let to = at(tokens.point()?, pen);
                out.push(Cmd::Quad { c: c1, to });
                pen = to;
            }
            'C' => {
                let c1 = at(tokens.point()?, pen);
                let c2 = at(tokens.point()?, pen);
                let to = at(tokens.point()?, pen);
                out.push(Cmd::Cubic { c1, c2, to });
                pen = to;
            }
            'Z' => {
                out.push(Cmd::Close);
                pen = start;
            }
            other => return Err(format!("the {other} command is not read")),
        }
        command = Some(c);
    }
    Ok(out)
}

struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    fn new(d: &'a str) -> Tokens<'a> {
        Tokens { rest: d }
    }

    fn skip(&mut self) {
        self.rest = self
            .rest
            .trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    }

    /// `Some(Some(c))` a command next, `Some(None)` a number next, `None` the end.
    fn peek_command(&mut self) -> Option<Option<char>> {
        self.skip();
        let c = self.rest.chars().next()?;
        Some(c.is_ascii_alphabetic().then_some(c))
    }

    fn bump(&mut self) {
        let mut chars = self.rest.chars();
        chars.next();
        self.rest = chars.as_str();
    }

    fn number(&mut self) -> Result<f32, String> {
        self.skip();
        let bytes = self.rest.as_bytes();
        let mut end = 0;
        let mut seen_dot = false;
        let mut seen_exp = false;
        while end < bytes.len() {
            let b = bytes[end];
            let ok = match b {
                b'0'..=b'9' => true,
                b'-' | b'+' => end == 0 || matches!(bytes[end - 1], b'e' | b'E'),
                b'.' if !seen_dot && !seen_exp => {
                    seen_dot = true;
                    true
                }
                b'e' | b'E' if !seen_exp && end > 0 => {
                    seen_exp = true;
                    true
                }
                _ => false,
            };
            if !ok {
                break;
            }
            end += 1;
        }
        let (text, rest) = self.rest.split_at(end);
        self.rest = rest;
        text.parse::<f32>().map_err(|_| {
            let near: String = self.rest.chars().take(12).collect();
            format!("a number was expected at {near:?}")
        })
    }

    fn point(&mut self) -> Result<Point, String> {
        Ok(Point::new(self.number()?, self.number()?))
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
