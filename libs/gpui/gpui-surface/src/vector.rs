//! A Limits-bounded player for Lottie, dotLottie and animated SVG, after dXn.VectorAnimation.
//!
//! The scene model and its importers are dXn.VectorAnimation's (MIT OR Apache-2.0, vendored under
//! `libs/gpui/vendor/dxn-vector-animation`): a file is read into one [`Scene`] within [`Limits`] (32 MiB,
//! 100,000 nodes, a million keyframes, 64 levels of nesting, four million path points, an hour of timeline by default)
//! and a hostile asset is refused with [`Error::Limit`] before anything draws. [`Scene::frame_at`] gives a flat display
//! list; [`draws`] maps its fills and strokes, with their matrices applied, into this module's own [`Draw`] list in the
//! drawn box's pixels, which the GPUI half ([`VectorView`], macOS and iOS) paints through GPUI's `PathBuilder`.
//!
//! - **Playback** ([`VectorPlayer`]): still (the first frame) until [`VectorPlayer::play`]; a [`LoopMode`] over the
//!   whole timeline or over one named marker's span ([`VectorPlayer::marker`]: `"idle"`, `"thinking"`, `"speaking"`,
//!   the avatar director's hook). Time is the player's own: the host advances it ([`VectorPlayer::advance`]).
//! - **0 frames at rest.** [`VectorPlayer::needs_frame`] is true only while something moves: playing, not under Reduce
//!   Motion, and (played once) not yet at its end. A still, a finished once and Reduce Motion ask for nothing; Reduce
//!   Motion shows the span's first frame.
//! - **What GPUI paint leaves out** (a documented degrade, counted by [`Degrades`]): masks and mattes (the content draws
//!   unmasked), blend modes (normal), layer effects (shadows, blurs, colour changes), clips, pattern fills, images and
//!   text spans (`FrameTextSpan` needs a font path GPUI's text system does not take as an outline). A gradient draws as
//!   the mean of its stops. Opacity of nested layers multiplies through.
//!
//! Library-shaped: no vulpine type; the asset, the marker names and the clock are the host's.

use std::sync::Arc;

use dxn_vector_animation::{
    Animated, Easing, FillRule, FramePaint, Geometry, Group, Item, LineCap, LineJoin, Matrix, Node,
    Paint, PathEl, Point as ScenePoint,
};
// The sampled display list (dxn's `Frame`) is named only through dxn_vector_animation, so the engine's
// `surface3d::Frame` is the one `Frame` a reader of the library imports.
use dxn_vector_animation::Frame;
pub use dxn_vector_animation::{Error, Limits, LoopMode, Marker, Scene};

/// The limits for a small mark (a badge, a loader, an avatar's face): 512 KiB, 2,000 nodes, 50,000 keyframes, 32
/// levels of nesting, 50,000 path points, a minute of timeline. A host's own asset in a mark's place is held to these.
pub fn mark_limits() -> Limits {
    Limits {
        max_bytes: 512 * 1024,
        max_nodes: 2_000,
        max_keyframes: 50_000,
        max_depth: 32,
        max_path_points: 50_000,
        max_duration: 60.0,
    }
}

/// A dash pattern shorter than this (pixels per period) draws solid: the tessellator would walk it point by point.
pub const MIN_DASH_PERIOD: f32 = 0.5;
/// A stroke whose length holds more dash periods than this draws solid, for the same reason.
pub const MAX_DASH_PERIODS: f32 = 10_000.0;

#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "vector"))]
#[path = "vector_view.rs"]
mod view;
#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "vector"))]
pub use view::{paint_draws, vector_still, VectorView};

/// A scene and how it plays: still until played, over the whole timeline or one marker's span.
#[derive(Clone, Debug)]
pub struct VectorPlayer {
    scene: Arc<Scene>,
    limits: Limits,
    warnings: Arc<[String]>,
    mode: Option<LoopMode>,
    marker: Option<String>,
    reduced: bool,
    elapsed: f64,
}

impl VectorPlayer {
    /// A player of `scene`, still on its first frame. A scene built in code is checked against [`Limits`] by
    /// [`Self::limits`]; a file read by [`Self::from_lottie`] or [`Self::from_svg`] already was.
    pub fn new(scene: Arc<Scene>) -> Self {
        VectorPlayer {
            scene,
            limits: Limits::default(),
            warnings: Arc::from(Vec::new()),
            mode: None,
            marker: None,
            reduced: false,
            elapsed: 0.0,
        }
    }

    /// Reads a Lottie JSON document or a dotLottie archive within `limits`.
    pub fn from_lottie(data: &[u8], limits: Limits) -> Result<Self, Error> {
        let import = dxn_vector_animation_lottie::read_with(data, &limits)?;
        Self::imported(import, limits)
    }

    /// Reads a Lottie document already parsed (a recoloured copy, [`crate::lottie::palette`]) within `limits`.
    pub fn from_lottie_value(doc: &serde_json::Value, limits: Limits) -> Result<Self, Error> {
        let import = dxn_vector_animation_lottie::read_value(doc, &limits)?;
        Self::imported(import, limits)
    }

    /// Reads an animated SVG (CSS animations as Figma Motion writes them, SMIL) within `limits`.
    pub fn from_svg(data: &[u8], limits: Limits) -> Result<Self, Error> {
        let import = dxn_vector_animation_svg::read_with(data, &limits)?;
        Self::imported(import, limits)
    }

    fn imported(import: dxn_vector_animation::Import, limits: Limits) -> Result<Self, Error> {
        check_drawn_points(&import.scene, &limits)?;
        let mut player = Self::new(Arc::new(import.scene));
        player.limits = limits;
        player.warnings = Arc::from(import.warnings);
        Ok(player)
    }

    /// The player held to `limits`: the scene is counted again and refused with [`Error::Limit`] when it is over
    /// (the points an animated star or polygon draws at its largest included, which the scene's own count leaves out).
    pub fn limits(mut self, limits: Limits) -> Result<Self, Error> {
        self.scene.check(&limits)?;
        check_drawn_points(&self.scene, &limits)?;
        self.limits = limits;
        Ok(self)
    }

    /// Plays from the start of its span, repeating as `mode` says.
    #[must_use]
    pub fn play(mut self, mode: LoopMode) -> Self {
        self.mode = Some(mode);
        self.elapsed = 0.0;
        self
    }

    /// Plays the span of the marker `name` (the whole timeline while the scene has no such marker).
    #[must_use]
    pub fn marker(mut self, name: impl Into<String>) -> Self {
        self.marker = Some(name.into());
        self.elapsed = 0.0;
        self
    }

    /// Holds the span's first frame and asks for no frame (Reduce Motion), however it was played.
    #[must_use]
    pub fn reduce_motion(mut self, on: bool) -> Self {
        self.reduced = on;
        self
    }

    /// Plays `marker` (`None`: the whole timeline) as `mode` says (`None`: still), from the start of its span. True when
    /// that changed what plays; the same marker and mode again keep their place.
    pub fn set_play(&mut self, marker: Option<&str>, mode: Option<LoopMode>) -> bool {
        if self.marker.as_deref() == marker && self.mode == mode {
            return false;
        }
        self.marker = marker.map(str::to_string);
        self.mode = mode;
        self.elapsed = 0.0;
        true
    }

    /// Sets Reduce Motion on or off. True when it changed.
    pub fn set_reduce_motion(&mut self, on: bool) -> bool {
        let changed = self.reduced != on;
        self.reduced = on;
        changed
    }

    /// `dt` seconds on. A still player does not count time.
    pub fn advance(&mut self, dt: f64) {
        if self.mode.is_some() && dt.is_finite() && dt > 0.0 {
            self.elapsed += dt;
        }
    }

    /// The scene.
    pub fn scene(&self) -> &Arc<Scene> {
        &self.scene
    }

    /// The limits it was read and checked within.
    pub fn held_to(&self) -> Limits {
        self.limits
    }

    /// What the file holds that the scene leaves out or approximates, one message each.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The markers the scene names.
    pub fn markers(&self) -> &[Marker] {
        &self.scene.timeline.markers
    }

    /// Whether the scene has a marker named `name`.
    pub fn has_marker(&self, name: &str) -> bool {
        self.markers().iter().any(|m| m.name == name)
    }

    /// The marker playing, if any.
    pub fn playing_marker(&self) -> Option<&str> {
        self.marker.as_deref()
    }

    /// How it repeats (`None`: still).
    pub fn mode(&self) -> Option<LoopMode> {
        self.mode
    }

    /// Seconds since it started playing its span.
    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }

    /// The span it plays, as (start, length) in seconds: the marker's, or the whole timeline.
    pub fn span(&self) -> (f64, f64) {
        let whole = (0.0, self.scene.timeline.duration.max(0.0));
        match &self.marker {
            Some(name) => self
                .markers()
                .iter()
                .find(|m| &m.name == name)
                .map_or(whole, |m| (m.start.max(0.0), m.duration.max(0.0))),
            None => whole,
        }
    }

    fn effective_mode(&self) -> Option<LoopMode> {
        let mode = self.mode?;
        let own = self
            .marker
            .as_ref()
            .and_then(|name| self.markers().iter().find(|m| &m.name == name))
            .and_then(|m| m.loop_mode);
        Some(own.filter(|_| mode == LoopMode::Loop).unwrap_or(mode))
    }

    /// The scene time shown `elapsed` seconds into the span as it plays (the player's own place untouched).
    pub fn time_after(&self, elapsed: f64) -> f64 {
        let (start, len) = self.span();
        match self.effective_mode() {
            Some(mode) if !self.reduced => span_time(start, len, elapsed, mode),
            _ => start,
        }
    }

    /// The frames per second the asset was made at (60 when it does not say), bounded to 1 to 120.
    pub fn frame_rate(&self) -> f64 {
        self.scene
            .timeline
            .frame_rate
            .filter(|f| f.is_finite() && *f > 0.0)
            .unwrap_or(60.0)
            .clamp(1.0, 120.0)
    }

    /// Seconds until the asset's next frame (at its own rate) shows something new, while it plays.
    pub fn until_next_frame(&self) -> f64 {
        let step = 1.0 / self.frame_rate();
        let t = self.elapsed.max(0.0);
        (((t / step).floor() + 1.0) * step - t).max(step / 8.0)
    }

    /// The scene time shown now, on the asset's own frame grid (the time of the frame index it is in), held still too
    /// when `reduced`: between two of its frames every draw shows the same picture.
    pub fn frame_time(&self, reduced: bool) -> f64 {
        let (start, len) = self.span();
        match self.effective_mode() {
            Some(mode) if !(self.reduced || reduced) => {
                let fps = self.frame_rate();
                span_time(start, len, (self.elapsed * fps).floor() / fps, mode)
            }
            _ => start,
        }
    }

    /// The scene time shown now.
    pub fn time(&self) -> f64 {
        self.time_reduced(false)
    }

    /// The scene time shown now, held still too when `reduced` (the system's Reduce Motion).
    pub fn time_reduced(&self, reduced: bool) -> f64 {
        let (start, len) = self.span();
        match self.effective_mode() {
            Some(mode) if !(self.reduced || reduced) => span_time(start, len, self.elapsed, mode),
            _ => start,
        }
    }

    /// Whether the next frame draws anything new: playing, not under Reduce Motion, and not a finished once.
    pub fn needs_frame(&self) -> bool {
        self.needs_frame_reduced(false)
    }

    /// [`Self::needs_frame`] with the system's Reduce Motion as well.
    pub fn needs_frame_reduced(&self, reduced: bool) -> bool {
        let (_, len) = self.span();
        match self.effective_mode() {
            None => false,
            Some(_) if self.reduced || reduced || len <= 0.0 => false,
            Some(LoopMode::Once) => self.elapsed < len,
            Some(_) => true,
        }
    }

    /// The scene at the time shown now, as a display list.
    pub fn frame(&self) -> Frame {
        self.scene.frame_at(self.time())
    }

    /// What it draws now into a box `width` by `height` pixels (the scene fitted, centred, its aspect kept).
    pub fn draws(&self, width: f32, height: f32) -> Vec<Draw> {
        draws(&self.scene, self.time(), width, height)
    }
}

/// The time `elapsed` seconds into the span (`start`, `len`), repeating as `mode` says.
fn span_time(start: f64, len: f64, elapsed: f64, mode: LoopMode) -> f64 {
    if len <= 0.0 || !elapsed.is_finite() || elapsed <= 0.0 {
        return start;
    }
    match mode {
        LoopMode::Once => start + elapsed.min(len),
        LoopMode::Loop => start + elapsed % len,
        LoopMode::PingPong => {
            let within = elapsed % (2.0 * len);
            if within <= len {
                start + within
            } else {
                start + 2.0 * len - within
            }
        }
    }
}

/// One step of a path, in the drawn box's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    /// Starts a subpath.
    Move([f32; 2]),
    /// A straight line.
    Line([f32; 2]),
    /// A quadratic curve: control point, end.
    Quad([f32; 2], [f32; 2]),
    /// A cubic curve: two control points, end.
    Cubic([f32; 2], [f32; 2], [f32; 2]),
    /// Back to the subpath's start.
    Close,
}

/// A stroke's ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// Square, at the end.
    Butt,
    /// Round.
    Round,
    /// Square, half the width past the end.
    Square,
}

/// A stroke's corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// Pointed, up to the miter limit.
    Miter,
    /// Round.
    Round,
    /// Cut off.
    Bevel,
}

/// How a [`Draw`] paints its path.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawStyle {
    /// Filled; `even_odd` picks the even-odd rule over non-zero.
    Fill {
        /// The even-odd rule.
        even_odd: bool,
    },
    /// Stroked `width` pixels wide.
    Stroke {
        /// Line width.
        width: f32,
        /// Line ends.
        cap: Cap,
        /// Corners.
        join: Join,
        /// Where miters turn into bevels.
        miter_limit: f32,
        /// Dash and gap lengths in turn, in pixels (empty: solid).
        dash: Vec<f32>,
    },
}

/// One drawing operation in the drawn box's pixels: a path, how it is painted and its straight-alpha sRGB colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    /// The path.
    pub path: Vec<Seg>,
    /// Fill or stroke.
    pub style: DrawStyle,
    /// Red, green, blue and alpha, 0 to 1, opacity included.
    pub rgba: [f32; 4],
}

/// What [`draws`] left out of one frame because GPUI paint does not draw it (a documented degrade).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Degrades {
    /// Layers with a mask or matte (drawn unmasked).
    pub masks: usize,
    /// Layers with a blend mode other than normal (drawn normal).
    pub blends: usize,
    /// Layers with effects (drawn without them).
    pub effects: usize,
    /// Layers with a clip (drawn unclipped).
    pub clips: usize,
    /// Gradient paints (drawn as the mean of their stops).
    pub gradients: usize,
    /// Pattern paints, images and text spans (not drawn).
    pub skipped: usize,
    /// Dash patterns too fine to tessellate (under [`MIN_DASH_PERIOD`] a period, or over [`MAX_DASH_PERIODS`] along
    /// the stroke): drawn solid.
    pub dashes: usize,
    /// Dash patterns with an offset (drawn from the path's start: GPUI's stroke takes no dash offset).
    pub dash_offsets: usize,
    /// Fills and strokes with a point that is not a finite number (not drawn).
    pub non_finite: usize,
}

/// The fills and strokes of `scene` at `time`, fitted into a box `width` by `height` pixels.
pub fn draws(scene: &Scene, time: f64, width: f32, height: f32) -> Vec<Draw> {
    draws_counted(scene, time, width, height).0
}

/// [`draws`], with what it left out.
pub fn draws_counted(scene: &Scene, time: f64, width: f32, height: f32) -> (Vec<Draw>, Degrades) {
    let frame = scene.frame_at(time);
    let fit = Fit::new(
        frame.width,
        frame.height,
        f64::from(width),
        f64::from(height),
    );
    let mut out = Vec::new();
    let mut degrades = Degrades::default();
    let mut opacity = vec![1.0_f64];
    for item in &frame.items {
        let alpha = opacity.last().copied().unwrap_or(1.0);
        match item {
            Item::Fill {
                path,
                transform,
                paint,
                rule,
            } => {
                if let Some(rgba) = paint_rgba(paint, alpha, &mut degrades) {
                    let Some(path) = segs(path.elements(), *transform, &fit, &mut degrades) else {
                        continue;
                    };
                    if !path.is_empty() {
                        out.push(Draw {
                            path,
                            style: DrawStyle::Fill {
                                even_odd: *rule == FillRule::EvenOdd,
                            },
                            rgba,
                        });
                    }
                }
            }
            Item::Stroke {
                path,
                transform,
                paint,
                style,
            } => {
                let Some(rgba) = paint_rgba(paint, alpha, &mut degrades) else {
                    continue;
                };
                // A stroke scales with its matrix: its width by the matrix's mean scale, then the fit.
                let scale = transform.determinant().abs().sqrt() * fit.scale;
                let width = (style.width * scale) as f32;
                if !(width.is_finite() && width > 0.0) {
                    continue;
                }
                let Some(path) = segs(path.elements(), *transform, &fit, &mut degrades) else {
                    continue;
                };
                let dash = match &style.dash {
                    Some((array, offset)) => {
                        degrades.dash_offsets += usize::from(*offset != 0.0);
                        dash_or_solid(array, scale, &path, &mut degrades)
                    }
                    None => Vec::new(),
                };
                if !path.is_empty() {
                    out.push(Draw {
                        path,
                        style: DrawStyle::Stroke {
                            width,
                            cap: match style.cap {
                                LineCap::Butt => Cap::Butt,
                                LineCap::Round => Cap::Round,
                                LineCap::Square => Cap::Square,
                            },
                            join: match style.join {
                                LineJoin::Miter => Join::Miter,
                                LineJoin::Round => Join::Round,
                                LineJoin::Bevel => Join::Bevel,
                            },
                            miter_limit: style.miter_limit as f32,
                            dash,
                        },
                        rgba,
                    });
                }
            }
            Item::Image { .. } | Item::Text { .. } => degrades.skipped += 1,
            Item::PushLayer(layer) => {
                degrades.masks += usize::from(layer.mask.is_some());
                degrades.blends += usize::from(!layer.blend.is_normal());
                degrades.effects += usize::from(!layer.effects.is_empty());
                degrades.clips += usize::from(layer.clip.is_some());
                opacity.push(alpha * layer.opacity.clamp(0.0, 1.0));
            }
            Item::PopLayer => {
                if opacity.len() > 1 {
                    opacity.pop();
                }
            }
        }
    }
    (out, degrades)
}

/// From the frame's space to the box's pixels: the scene fitted, centred, its aspect kept.
struct Fit {
    scale: f64,
    dx: f64,
    dy: f64,
}

impl Fit {
    fn new(scene_w: f64, scene_h: f64, box_w: f64, box_h: f64) -> Fit {
        if !(scene_w > 0.0 && scene_h > 0.0) {
            return Fit {
                scale: 1.0,
                dx: 0.0,
                dy: 0.0,
            };
        }
        let scale = (box_w / scene_w).min(box_h / scene_h).max(0.0);
        Fit {
            scale,
            dx: (box_w - scene_w * scale) / 2.0,
            dy: (box_h - scene_h * scale) / 2.0,
        }
    }

    fn point(&self, m: Matrix, p: ScenePoint) -> [f32; 2] {
        let p = m.apply(p);
        [
            (self.dx + p.x * self.scale) as f32,
            (self.dy + p.y * self.scale) as f32,
        ]
    }
}

/// The path in the box's pixels, or `None` (counted) when a point is not a finite number.
fn segs(elements: &[PathEl], m: Matrix, fit: &Fit, degrades: &mut Degrades) -> Option<Vec<Seg>> {
    let out: Vec<Seg> = elements
        .iter()
        .map(|el| match *el {
            PathEl::MoveTo(p) => Seg::Move(fit.point(m, p)),
            PathEl::LineTo(p) => Seg::Line(fit.point(m, p)),
            PathEl::QuadTo(c, p) => Seg::Quad(fit.point(m, c), fit.point(m, p)),
            PathEl::CubicTo(a, b, p) => {
                Seg::Cubic(fit.point(m, a), fit.point(m, b), fit.point(m, p))
            }
            PathEl::Close => Seg::Close,
        })
        .collect();
    let finite = |p: &[f32; 2]| p[0].is_finite() && p[1].is_finite();
    let ok = out.iter().all(|s| match s {
        Seg::Move(p) | Seg::Line(p) => finite(p),
        Seg::Quad(c, p) => finite(c) && finite(p),
        Seg::Cubic(a, b, p) => finite(a) && finite(b) && finite(p),
        Seg::Close => true,
    });
    if ok {
        Some(out)
    } else {
        degrades.non_finite += 1;
        None
    }
}

/// An upper bound of a path's length in pixels (its control polygon).
fn polygon_length(path: &[Seg]) -> f32 {
    let mut at = [0.0_f32; 2];
    let mut start = at;
    let mut len = 0.0;
    let mut go = |to: [f32; 2], at: &mut [f32; 2]| {
        len += (to[0] - at[0]).hypot(to[1] - at[1]);
        *at = to;
    };
    for seg in path {
        match *seg {
            Seg::Move(p) => {
                at = p;
                start = p;
            }
            Seg::Line(p) => go(p, &mut at),
            Seg::Quad(c, p) => {
                go(c, &mut at);
                go(p, &mut at);
            }
            Seg::Cubic(a, b, p) => {
                go(a, &mut at);
                go(b, &mut at);
                go(p, &mut at);
            }
            Seg::Close => go(start, &mut at),
        }
    }
    len
}

/// The dash pattern in pixels, or none (counted: the stroke draws solid) when it is too fine to tessellate.
fn dash_or_solid(array: &[f64], scale: f64, path: &[Seg], degrades: &mut Degrades) -> Vec<f32> {
    let dash: Vec<f32> = array.iter().map(|d| (d * scale).max(0.0) as f32).collect();
    let period: f32 = dash.iter().sum::<f32>() * if dash.len() % 2 == 1 { 2.0 } else { 1.0 };
    if dash.is_empty() || period == 0.0 {
        return Vec::new();
    }
    let fine = !period.is_finite()
        || period < MIN_DASH_PERIOD
        || polygon_length(path) / period > MAX_DASH_PERIODS;
    if fine {
        degrades.dashes += 1;
        return Vec::new();
    }
    dash
}

/// The largest value an animated number takes: its keyframes, and how far a Bézier easing overshoots between them.
fn largest(value: &Animated<f64>) -> f64 {
    match value {
        Animated::Static(v) => v.abs(),
        Animated::Track(track) => {
            let keys = &track.keyframes;
            let over = |e: &Easing| match *e {
                Easing::CubicBezier { y1, y2, .. } => {
                    0.0_f64.max(y1 - 1.0).max(y2 - 1.0).max(-y1).max(-y2)
                }
                _ => 0.0,
            };
            let mut most = 0.0_f64;
            for (n, key) in keys.iter().enumerate() {
                most = most.max(key.value.abs());
                if let Some(next) = keys.get(n + 1) {
                    let reach = over(&key.easing).max(over(&next.easing));
                    most = most.max(
                        key.value.abs().max(next.value.abs())
                            + (next.value - key.value).abs() * reach,
                    );
                }
            }
            most
        }
    }
}

/// Refuses a scene whose stars and polygons would draw more points than `limits` allow at their largest: the scene's
/// own count reads only a constant number of points, and an animated one (5 to a billion) is outlined in full each frame.
fn check_drawn_points(scene: &Scene, limits: &Limits) -> Result<(), Error> {
    let mut points = 0.0_f64;
    stars_in(&scene.root, 0, &mut points);
    if points.is_finite() && points <= limits.max_path_points as f64 {
        Ok(())
    } else {
        Err(Error::Limit {
            what: "path points a star draws",
            limit: limits.max_path_points as f64,
        })
    }
}

fn stars_in(group: &Group, depth: usize, points: &mut f64) {
    if depth > 256 {
        return;
    }
    let geometry = |g: &Geometry, points: &mut f64| {
        if let Geometry::Star(star) = g {
            *points += largest(&star.points).floor() * 6.0;
        }
    };
    let paint = |p: &Paint, points: &mut f64| {
        if let Paint::Pattern(pattern) = p {
            stars_in(&pattern.content, depth + 1, points);
        }
    };
    if let Some(clip) = &group.clip {
        for shape in &clip.shapes {
            geometry(&shape.geometry, points);
        }
    }
    if let Some(mask) = &group.mask {
        stars_in(&mask.content, depth + 1, points);
    }
    for child in &group.children {
        match child {
            Node::Group(g) => stars_in(g, depth + 1, points),
            Node::Shape(shape) => {
                for p in &shape.paths {
                    geometry(&p.geometry, points);
                }
                if let Some(fill) = &shape.fill {
                    paint(&fill.paint, points);
                }
                if let Some(stroke) = &shape.stroke {
                    paint(&stroke.paint, points);
                }
            }
            Node::Text(text) => {
                for span in &text.spans {
                    if let Some(fill) = &span.fill {
                        paint(&fill.paint, points);
                    }
                    if let Some(stroke) = &span.stroke {
                        paint(&stroke.paint, points);
                    }
                }
            }
            Node::Image(_) => {}
        }
    }
}

fn paint_rgba(paint: &FramePaint, alpha: f64, degrades: &mut Degrades) -> Option<[f32; 4]> {
    let (r, g, b, a) = match paint {
        FramePaint::Solid(c) => (c.r, c.g, c.b, c.a),
        FramePaint::Linear { stops, .. } | FramePaint::Radial { stops, .. } => {
            degrades.gradients += 1;
            if stops.is_empty() {
                return None;
            }
            let n = stops.len() as f64;
            let sum = stops.iter().fold((0.0, 0.0, 0.0, 0.0), |s, stop| {
                let c = stop.color;
                (s.0 + c.r, s.1 + c.g, s.2 + c.b, s.3 + c.a)
            });
            (sum.0 / n, sum.1 / n, sum.2 / n, sum.3 / n)
        }
        FramePaint::Pattern { .. } => {
            degrades.skipped += 1;
            return None;
        }
    };
    let a = (a * alpha).clamp(0.0, 1.0);
    (a > 0.0).then_some([r as f32, g as f32, b as f32, a as f32])
}

/// A 64-bit FNV-1a hash of a draw list (every number's bits), for a frame-hash test.
pub fn draws_hash(draws: &[Draw]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    let point = |eat: &mut dyn FnMut(&[u8]), p: [f32; 2]| {
        eat(&p[0].to_bits().to_le_bytes());
        eat(&p[1].to_bits().to_le_bytes());
    };
    for draw in draws {
        for v in draw.rgba {
            eat(&v.to_bits().to_le_bytes());
        }
        match &draw.style {
            DrawStyle::Fill { even_odd } => eat(&[0, u8::from(*even_odd)]),
            DrawStyle::Stroke {
                width,
                cap,
                join,
                miter_limit,
                dash,
            } => {
                eat(&[1, *cap as u8, *join as u8]);
                eat(&width.to_bits().to_le_bytes());
                eat(&miter_limit.to_bits().to_le_bytes());
                for d in dash {
                    eat(&d.to_bits().to_le_bytes());
                }
            }
        }
        for seg in &draw.path {
            match *seg {
                Seg::Move(p) => {
                    eat(b"M");
                    point(&mut eat, p);
                }
                Seg::Line(p) => {
                    eat(b"L");
                    point(&mut eat, p);
                }
                Seg::Quad(c, p) => {
                    eat(b"Q");
                    point(&mut eat, c);
                    point(&mut eat, p);
                }
                Seg::Cubic(a, b, p) => {
                    eat(b"C");
                    point(&mut eat, a);
                    point(&mut eat, b);
                    point(&mut eat, p);
                }
                Seg::Close => eat(b"Z"),
            }
        }
    }
    h
}

#[cfg(test)]
#[path = "vector_tests.rs"]
mod tests;
