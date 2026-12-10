//! wave_edge: a shape whose edge ripples like water. The water is `vulpine_gpui_motion::ripple`'s ring; this paints it:
//! the shape's outline sampled every 1.5 px, each sample pushed out along its normal by the ring's height there (`tanh`
//! into a depth, troughs at 0.4 so they do not crowd what is inside, Catmull-Rom between the nodes so crests stay
//! round), and the exact shape again once the ring rests. [`paint_switch_off`] draws a closing chip's CRT switch-off
//! (`vulpine_gpui_motion::ripple::switch_off`): the chip tinted toward its ink as it thins to a line, the line's glow,
//! the dot and the one ripple it lets go of.
//!
//! [`WaveEdge`] is the view: a circle (the orb Halo's rim) or a chip, fed a level a frame ([`WaveEdge::set_level`]),
//! closed with [`WaveEdge::close`]. It asks for a frame only while the water moves or the switch-off plays, and for
//! none once settled; under Reduce Motion (its own switch or `App::reduce_motion`) the rim holds still and the chip
//! fades out in place.
//!
//! Ported from earwig (the overlay pill's `Edge`, its outline walk, `paint_wave`, `paint_crt` and `paint_halo`; MIT,
//! Copyright (c) 2026 Alex Decious; the notice is `libs/gpui/gpui-components/LICENSE-earwig`). Reshaped here: any node
//! count spread evenly by arc length (earwig spreads its nodes per side), the circle beside the rounded box, and
//! colours as plain `Rgba` in, no theme type. Drawing only: it publishes no accessibility node (a label inside it is
//! the caller's).

use std::f32::consts::TAU;
use std::time::Instant;

use gpui::{
    canvas, div, fill, point, px, size, Bounds, BoxShadow, Context, Corners, Edges, Hsla,
    IntoElement, ParentElement, PathBuilder, Pixels, Point, Render, Rgba, SharedString, Styled,
    Window,
};
use vulpine_gpui_motion::ripple::{switch_off, Ring, Voice};

/// Pixels between outline samples: under a third of a node, so crests stay round.
pub const SAMPLE_SPACING: f32 = 1.5;
/// Cap on a frame's step, so a stall resumes calmly.
const MAX_STEP: f32 = 0.05;

/// The shape whose edge ripples, inside its bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Perimeter {
    /// The largest circle centred in the bounds.
    Circle,
    /// The bounds with corners of this radius (px), less if the box is too small for it.
    Rounded(f32),
    /// The bounds with fully round ends.
    Pill,
}

impl Perimeter {
    /// The bounds the shape fills and its corner radius.
    fn frame(self, bounds: Bounds<Pixels>) -> (Bounds<Pixels>, f32) {
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        match self {
            Perimeter::Circle => {
                let d = w.min(h).max(0.);
                (
                    Bounds::centered_at(bounds.center(), size(px(d), px(d))),
                    d / 2.,
                )
            }
            Perimeter::Rounded(r) => (bounds, r.max(0.).min(w / 2.).min(h / 2.)),
            Perimeter::Pill => (bounds, (w.min(h) / 2.).max(0.)),
        }
    }
}

/// How far a full wave moves the edge (px), and how much of that a trough dips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Depth {
    pub depth: f32,
    pub trough: f32,
}

impl Depth {
    /// earwig's pill: 16 px out, troughs at 0.4.
    pub const EARWIG: Depth = Depth {
        depth: 16.,
        trough: 0.4,
    };
}

impl Default for Depth {
    fn default() -> Self {
        Depth::EARWIG
    }
}

/// How far each ring node pushes the outline out, in px. [`Edge::rest`] (and any edge of a resting ring) is none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edge {
    offsets: Vec<f32>,
    /// The furthest any node stands out or in, or is swinging to.
    reach: f32,
    /// Deepest dip inside the resting outline.
    inward: f32,
}

impl Edge {
    pub fn rest() -> Edge {
        Edge::default()
    }

    /// The edge `ring` pushes out, `tanh` into `depth`.
    pub fn of(ring: &Ring, depth: Depth) -> Edge {
        if ring.rests() {
            return Edge::rest();
        }
        let offsets: Vec<f32> = ring
            .surface()
            .into_iter()
            .map(|h| {
                let o = depth.depth * h.tanh();
                if o < 0. {
                    o * depth.trough
                } else {
                    o
                }
            })
            .collect();
        let inward = offsets.iter().fold(0_f32, |low, &o| low.min(o));
        Edge {
            offsets,
            reach: depth.depth * ring.amplitude().tanh(),
            inward: -inward,
        }
    }

    /// Scaled down, as the switch-off's picture collapses.
    pub fn scaled(&self, share: f32) -> Edge {
        Edge {
            offsets: self.offsets.iter().map(|o| o * share).collect(),
            reach: self.reach * share,
            inward: self.inward * share,
        }
    }

    /// Displacement at a fractional `node`, Catmull-Rom between the nodes either side.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub fn offset(&self, node: f32) -> f32 {
        let n = self.offsets.len();
        if n == 0 || !node.is_finite() {
            return 0.;
        }
        let node = node.rem_euclid(n as f32);
        let below = node.floor();
        let at = |k: usize| self.offsets[(below as usize + k + n - 1) % n];
        catmull_rom([at(0), at(1), at(2), at(3)], node - below)
    }

    pub fn reach(&self) -> f32 {
        self.reach
    }

    pub fn inward(&self) -> f32 {
        self.inward
    }

    /// The exact shape: nothing pushed.
    pub fn at_rest(&self) -> bool {
        self.reach == 0. && self.offsets.iter().all(|&o| o == 0.)
    }
}

/// Catmull-Rom between the middle two of four evenly spaced values.
fn catmull_rom([before, from, to, after]: [f32; 4], t: f32) -> f32 {
    let (t2, t3) = (t * t, t * t * t);
    0.5 * (2. * from
        + (to - before) * t
        + (2. * before - 5. * from + 4. * to - after) * t2
        + (3. * (from - to) + after - before) * t3)
}

/// One outline sample: where it is, its outward normal and its place on a ring of `nodes` (0..nodes).
pub type Sample = (Point<f32>, Point<f32>, f32);

/// Even samples of `shape` in `bounds`, clockwise from the top (the circle's top, the box's top-left corner's end),
/// each with its outward normal and its place on a ring of `nodes`, spread evenly by arc length.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn outline(
    bounds: Bounds<Pixels>,
    shape: Perimeter,
    nodes: usize,
    spacing: f32,
) -> Vec<Sample> {
    let spacing = if spacing.is_finite() && spacing > 0.1 {
        spacing
    } else {
        SAMPLE_SPACING
    };
    let (frame, r) = shape.frame(bounds);
    let (left, top) = (f32::from(frame.left()), f32::from(frame.top()));
    let (w, h) = (f32::from(frame.size.width), f32::from(frame.size.height));
    let (straight_x, straight_y) = ((w - 2. * r).max(0.), (h - 2. * r).max(0.));
    let arc = TAU / 4. * r;
    let length = 2. * (straight_x + straight_y) + 4. * arc;
    if length <= 0. {
        return Vec::new();
    }
    let count = ((length / spacing).ceil() as usize).max(4);
    let ring = nodes.max(1) as f32;
    // Each side: where its straight run starts, its length, and its outward normal's angle; then the corner after it.
    let sides = [
        (point(left + r, top), straight_x, -TAU / 4.),
        (point(left + w, top + r), straight_y, 0.),
        (point(left + w - r, top + h), straight_x, TAU / 4.),
        (point(left, top + h - r), straight_y, TAU / 2.),
    ];
    (0..count)
        .map(|i| {
            let s_total = length * i as f32 / count as f32;
            let node = ring * s_total / length;
            let mut s = s_total;
            for (start, run, angle) in sides {
                let normal = point(angle.cos(), angle.sin());
                let along = point(-normal.y, normal.x);
                if s < run {
                    return (
                        point(start.x + along.x * s, start.y + along.y * s),
                        normal,
                        node,
                    );
                }
                s -= run;
                if s < arc {
                    let corner = point(start.x + along.x * run, start.y + along.y * run);
                    let centre = point(corner.x - normal.x * r, corner.y - normal.y * r);
                    let turned = angle + s / r.max(f32::EPSILON);
                    let normal = point(turned.cos(), turned.sin());
                    return (
                        point(centre.x + normal.x * r, centre.y + normal.y * r),
                        normal,
                        node,
                    );
                }
                s -= arc;
            }
            let (start, _, angle) = sides[0];
            (start, point(angle.cos(), angle.sin()), node)
        })
        .collect()
}

/// The outline of `shape` pushed out by `edge` (a ring of `edge`'s node count), as a closed polygon.
pub fn wave_outline(bounds: Bounds<Pixels>, shape: Perimeter, edge: &Edge) -> Vec<Point<Pixels>> {
    outline(bounds, shape, edge.offsets.len(), SAMPLE_SPACING)
        .into_iter()
        .map(|(at, normal, node)| {
            let o = edge.offset(node);
            point(px(at.x + normal.x * o), px(at.y + normal.y * o))
        })
        .collect()
}

/// The outline a rim of `width` px is stroked along: [`wave_outline`] pulled in by half the width, so a stroke centred
/// on it covers what the resting shape's border (drawn inside the bounds) covers and the rim does not jump out by half
/// its width as the water starts or settles.
pub fn rim_outline(
    bounds: Bounds<Pixels>,
    shape: Perimeter,
    edge: &Edge,
    width: f32,
) -> Vec<Point<Pixels>> {
    let inset = if width.is_finite() {
        width.max(0.) / 2.
    } else {
        0.
    };
    outline(bounds, shape, edge.offsets.len(), SAMPLE_SPACING)
        .into_iter()
        .map(|(at, normal, node)| {
            let o = edge.offset(node) - inset;
            point(px(at.x + normal.x * o), px(at.y + normal.y * o))
        })
        .collect()
}

/// The colours: the body's fill, its rim (width px and colour) if any, the ink a switch-off tints toward and the
/// glow around its line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeColors {
    pub fill: Rgba,
    pub rim: Option<(f32, Rgba)>,
    pub ink: Rgba,
    pub glow: Rgba,
}

impl Default for EdgeColors {
    /// earwig's dark pill: Tokyo Night charcoal, its foreground as the ink, its blue as the glow.
    fn default() -> Self {
        EdgeColors {
            fill: gpui::rgb(0x001a_1b26),
            rim: None,
            ink: gpui::rgb(0x00c0_caf5),
            glow: gpui::rgb(0x007a_a2f7),
        }
    }
}

/// Lerp in sRGB, so hues do not swing.
fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
}

fn faded(c: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: c.a * alpha,
        ..c
    }
}

/// `shape` in `bounds` with its edge pushed out by `edge`: the exact shape at rest, the rippled outline otherwise.
pub fn paint(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    shape: Perimeter,
    edge: &Edge,
    paint: &EdgeColors,
) {
    if edge.at_rest() {
        let (frame, r) = shape.frame(bounds);
        let mut body = fill(frame, paint.fill).corner_radii(Corners::all(px(r)));
        if let Some((width, colour)) = paint.rim {
            body = body
                .border_widths(Edges::all(px(width.max(0.))))
                .border_color(colour);
        }
        window.paint_quad(body);
        return;
    }
    let outline = wave_outline(bounds, shape, edge);
    let mut body = PathBuilder::fill();
    body.add_polygon(&outline, true);
    if let Ok(path) = body.build() {
        window.paint_path(path, paint.fill);
    }
    if let Some((width, colour)) = paint.rim {
        let mut line = PathBuilder::stroke(px(width.max(0.)));
        line.add_polygon(&rim_outline(bounds, shape, edge, width), true);
        if let Ok(path) = line.build() {
            window.paint_path(path, colour);
        }
    }
}

/// The ripple's ring and the glow's strength (earwig's dark pill).
const RIPPLE_STROKE: f32 = 1.5;
const INK_SHARE: f32 = 0.62;
const GLOW: f32 = 0.22;
const GLOW_BLUR: f32 = 5.;
const GLOW_SPREAD: f32 = 1.;

/// A chip (a pill in `bounds`) mid switch-off: squeezed to `frame`'s size about its centre, its ripples scaled down
/// with its picture, tinted toward the ink, the glow around the line, then the ring the closing dot lets go of.
pub fn paint_switch_off(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    frame: &switch_off::Collapse,
    edge: &Edge,
    paint: &EdgeColors,
) {
    let centre = bounds.center();
    let chip = Bounds::centered_at(
        centre,
        size(px(frame.width.max(0.)), px(frame.height.max(0.))),
    );
    if frame.width > 0. && frame.alpha > 0. {
        let tint = |c: Rgba| {
            faded(
                mix(
                    c,
                    Rgba {
                        a: c.a,
                        ..paint.ink
                    },
                    frame.tint * INK_SHARE,
                ),
                frame.alpha,
            )
        };
        let off = EdgeColors {
            fill: tint(paint.fill),
            rim: paint.rim.map(|(w, c)| (w, tint(c))),
            ..*paint
        };
        let glow = frame.glow * frame.alpha * GLOW;
        if glow > 0. {
            let half = frame.width.min(frame.height) / 2.;
            let tuck = px((half - 0.25).clamp(0., 1.));
            let inner = chip.dilate(-tuck);
            let r = f32::from(inner.size.width.min(inner.size.height)) / 2.;
            window.paint_drop_shadows(
                inner,
                Corners::all(px(r.max(0.))),
                &[BoxShadow {
                    color: Hsla::from(faded(paint.glow, glow)),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(GLOW_BLUR),
                    spread_radius: tuck + px(GLOW_SPREAD),
                    inset: false,
                }],
            );
        }
        let edge = edge.scaled(frame.picture);
        self::paint(window, chip, Perimeter::Pill, &edge, &off);
    }
    if let Some(ripple) = frame.ripple {
        let ring = Bounds::centered_at(centre, size(px(ripple.diameter), px(ripple.diameter)));
        let mut line = PathBuilder::stroke(px(RIPPLE_STROKE));
        line.add_polygon(&wave_outline(ring, Perimeter::Circle, &Edge::rest()), true);
        if let Ok(path) = line.build() {
            let colour = mix(paint.fill, paint.ink, INK_SHARE);
            window.paint_path(path, faded(Rgba { a: 1., ..colour }, ripple.opacity));
        }
    }
}

/// Where a [`WaveEdge`]'s time comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stepping {
    /// The wall clock, read at each render (the last read kept).
    Live(Option<Instant>),
    /// Only [`WaveEdge::advance`] moves it (tests, stills).
    Manual,
}

/// A rippling shape fed a level a frame, closed with a CRT switch-off; asks for frames only while something moves.
pub struct WaveEdge {
    shape: Perimeter,
    depth: Depth,
    paint: EdgeColors,
    voice: Voice,
    level: Option<f32>,
    clock: Stepping,
    /// Seconds since [`WaveEdge::close`].
    closing: Option<f32>,
    reduced: bool,
    label: Option<(SharedString, Rgba)>,
    frames_asked: usize,
}

impl WaveEdge {
    /// A shape whose rim is a ring of `nodes` (about 5 px each reads as earwig's water), `seed` picking its variety.
    pub fn new(shape: Perimeter, nodes: usize, seed: u64) -> WaveEdge {
        WaveEdge {
            shape,
            depth: Depth::EARWIG,
            paint: EdgeColors::default(),
            voice: Voice::new(nodes, seed),
            level: None,
            clock: Stepping::Live(None),
            closing: None,
            reduced: false,
            label: None,
            frames_asked: 0,
        }
    }

    pub fn with_depth(mut self, depth: Depth) -> Self {
        self.depth = depth;
        self
    }

    pub fn with_paint(mut self, paint: EdgeColors) -> Self {
        self.paint = paint;
        self
    }

    /// A one-line label centred inside, faded with the switch-off.
    pub fn with_label(mut self, label: impl Into<SharedString>, colour: Rgba) -> Self {
        self.label = Some((label.into(), colour));
        self
    }

    /// Reduce Motion on, whatever the app says.
    pub fn with_reduced_motion(mut self, on: bool) -> Self {
        self.reduced = on;
        self.voice.set_reduce_motion(on);
        self
    }

    /// Time moves only through [`WaveEdge::advance`].
    pub fn with_manual_clock(mut self) -> Self {
        self.clock = Stepping::Manual;
        self
    }

    /// The voice's level now (0..1), `None` once nothing is heard.
    pub fn set_level(&mut self, level: Option<f32>, cx: &mut Context<Self>) {
        self.level = level;
        cx.notify();
    }

    /// Starts the switch-off.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.closing.is_none() {
            self.closing = Some(0.);
            cx.notify();
        }
    }

    /// Back open, rippling again.
    pub fn reopen(&mut self, cx: &mut Context<Self>) {
        self.closing = None;
        cx.notify();
    }

    /// `dt` seconds on (a manual clock's only time).
    pub fn advance(&mut self, dt: f32, cx: &mut Context<Self>) {
        self.tick(dt);
        cx.notify();
    }

    fn tick(&mut self, dt: f32) {
        let dt = if dt.is_finite() {
            dt.clamp(0., MAX_STEP)
        } else {
            0.
        };
        self.voice.advance(dt, self.level);
        if let Some(t) = &mut self.closing {
            *t += dt;
        }
    }

    pub fn ring(&self) -> &Ring {
        self.voice.ring()
    }

    /// Whether the switch-off has played out (nothing is drawn).
    pub fn closed(&self) -> bool {
        self.closing
            .is_some_and(|t| !switch_off::needs_frame(t, self.voice.ring().reduce_motion()))
    }

    /// Anything moving: the water, the level's fall or the switch-off.
    pub fn needs_frame(&self) -> bool {
        match self.closing {
            Some(t) => switch_off::needs_frame(t, self.voice.ring().reduce_motion()),
            None => self.voice.needs_frame(),
        }
    }

    /// The animation frames this view has asked for (the gate's count).
    pub fn frames_asked(&self) -> usize {
        self.frames_asked
    }
}

impl Render for WaveEdge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        if reduced != self.voice.ring().reduce_motion() {
            self.voice.set_reduce_motion(reduced);
        }
        if let Stepping::Live(last) = &mut self.clock {
            let now = Instant::now();
            let dt = last.map_or(0., |l| now.duration_since(l).as_secs_f32());
            *last = Some(now);
            self.tick(dt);
        }
        if self.needs_frame() {
            self.frames_asked += 1;
            window.request_animation_frame();
        } else if let Stepping::Live(last) = &mut self.clock {
            // At rest: the next change starts from its own frame, not from the time spent resting.
            *last = None;
        }
        let shape = self.shape;
        let paint_with = self.paint;
        let edge = Edge::of(self.voice.ring(), self.depth);
        let closing = self.closing;
        let content = closing.map_or(Some(1.), |t| {
            if reduced {
                switch_off::Collapse::reduced(t, 1., 1.).map(|f| f.content)
            } else {
                switch_off::at(t, 1., 1.).map(|f| f.content)
            }
        });
        let label = self.label.clone();
        div()
            .relative()
            .size_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| match closing {
                        None => paint(window, bounds, shape, &edge, &paint_with),
                        Some(t) => {
                            let (w, h) =
                                (f32::from(bounds.size.width), f32::from(bounds.size.height));
                            let frame = if reduced {
                                switch_off::Collapse::reduced(t, w, h)
                            } else {
                                switch_off::at(t, w, h)
                            };
                            if let Some(frame) = frame {
                                paint_switch_off(window, bounds, &frame, &edge, &paint_with);
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(
                label
                    .zip(content)
                    .filter(|(_, c)| *c > 0.)
                    .map(|((text, colour), c)| {
                        div()
                            .absolute()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(faded(colour, c))
                            .child(text)
                    }),
            )
    }
}

#[cfg(test)]
#[path = "wave_edge_tests.rs"]
mod tests;
