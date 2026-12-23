//! Compile once, then trim just the wet contour. Images are supplied by
//! the host; the pen never resolves paths, URLs or executable instructions.

use std::sync::Arc;

use gpui::{
    fill, font, point, px, size, App, Bounds, ContentMask, Corners, FontWeight, PathBuilder,
    Pixels, RenderImage, Rgba, SharedString, TextAlign, TextRun, Window,
};
use vulpine_gpui_motion::{
    morph::{Shape, CENTRE},
    write::{path_length, trim, Cmd, Point},
};

use crate::path_motion::cmds_path;

type Pair = [f32; 2];
type Origin = gpui::Point<Pixels>;

/// All coordinates are points in the canvas, relative to its top left.
pub enum InkShape {
    Line(Pair, Pair),
    Curve([Pair; 4]),
    Arrow(Pair, Pair),
    Rect {
        at: Pair,
        size: Pair,
        radius: f32,
    },
    Circle {
        center: Pair,
        radius: f32,
    },
    Ellipse {
        center: Pair,
        size: Pair,
    },
    Poly {
        points: Vec<Pair>,
        closed: bool,
    },
    Dot {
        center: Pair,
        radius: f32,
    },
    Text {
        at: Pair,
        text: String,
        size: f32,
    },
    Highlight {
        at: Pair,
        size: Pair,
    },
    Card {
        at: Pair,
        size: Pair,
    },
    Photo {
        at: Pair,
        size: Pair,
        image: Arc<RenderImage>,
    },
    /// Ready vector geometry. No model loading or scene evaluation.
    Figure(Vec<Cmd>),
}

pub struct BrushStroke {
    mark: InkShape,
    ink: Rgba,
    width: f32,
    interior: Option<Rgba>,
    anchor: Pair,
    weight: FontWeight,
}

impl BrushStroke {
    pub fn new(mark: InkShape, ink: Rgba, width: f32) -> Self {
        Self {
            mark,
            ink,
            width,
            interior: None,
            anchor: [0., 0.],
            weight: FontWeight::NORMAL,
        }
    }

    pub fn filled(mut self, color: Rgba) -> Self {
        self.interior = Some(color);
        self
    }

    /// Fractions of the measured text box: [0,0] top left, [1,1] bottom right.
    pub fn lettering(mut self, anchor: Pair, weight: FontWeight) -> Self {
        self.anchor = anchor;
        self.weight = weight;
        self
    }
}

enum Form {
    Path(Vec<Cmd>),
    Label {
        at: Pair,
        text: SharedString,
        em: f32,
        anchor: Pair,
        weight: FontWeight,
    },
    Image {
        at: Pair,
        extent: Pair,
        image: Arc<RenderImage>,
    },
}

pub(super) struct Prepared {
    form: Form,
    ink: Rgba,
    width: f32,
    interior: Option<Rgba>,
    length: f32,
}

fn xy([x, y]: Pair) -> Point {
    Point::new(x, y)
}

fn valid([x, y]: Pair) -> bool {
    x.abs() <= 16_384. && y.abs() <= 16_384.
}

fn dimensions(extent: Pair) -> Result<(), &'static str> {
    if valid(extent) && extent.into_iter().all(|v| v > 0.) {
        Ok(())
    } else {
        Err("invalid pen dimensions")
    }
}

fn contour(shape: Shape, [x, y]: Pair) -> Vec<Cmd> {
    let translate = |p: Point| Point::new(p.x + x, p.y + y);
    let mut commands = Vec::with_capacity(shape.cubics().len() + 2);
    if let Some(first) = shape.cubics().first() {
        commands.push(Cmd::Move(translate(first.p0)));
        commands.extend(shape.cubics().iter().map(|c| Cmd::Cubic {
            c1: translate(c.c0),
            c2: translate(c.c1),
            to: translate(c.p1),
        }));
        commands.push(Cmd::Close);
    }
    commands
}

fn oval([x, y]: Pair, extent: Pair) -> Result<Vec<Cmd>, &'static str> {
    dimensions(extent)?;
    Ok(contour(
        Shape::ellipse(extent[0], extent[1]),
        [x - CENTRE.x, y - CENTRE.y],
    ))
}

fn panel(at: Pair, extent: Pair, radius: f32) -> Result<Vec<Cmd>, &'static str> {
    dimensions(extent)?;
    if !valid(at) || !(0. ..=16_384.).contains(&radius) {
        return Err("invalid pen rectangle");
    }
    let [w, h] = extent;
    let vertices = [[0., 0.], [w, 0.], [w, h], [0., h]].map(xy);
    Ok(contour(Shape::rounded_polygon(&vertices, radius), at))
}

fn arrow([x, y]: Pair, [u, v]: Pair, width: f32) -> Vec<Cmd> {
    let (dx, dy) = (u - x, v - y);
    let len = dx.hypot(dy);
    let k = (4. * width + 3.).min(len * 0.4) / len.max(0.001);
    let wing = |s: f32| Point::new(u - k * (dx + dy * s), v - k * (dy - dx * s));
    let tip = Point::new(u, v);
    vec![
        Cmd::Move(Point::new(x, y)),
        Cmd::Line(tip),
        Cmd::Move(wing(0.48)),
        Cmd::Line(tip),
        Cmd::Line(wing(-0.48)),
    ]
}

fn check_path(commands: &[Cmd], remaining: &mut usize) -> Result<f32, &'static str> {
    if !matches!(commands.first(), Some(Cmd::Move(_))) {
        return Err("missing pen origin");
    }
    let mut check = |p: Point| {
        if *remaining == 0 || !valid([p.x, p.y]) {
            return Err("pen path out of bounds");
        }
        *remaining -= 1;
        Ok(())
    };
    for &cmd in commands {
        match cmd {
            Cmd::Move(p) | Cmd::Line(p) => check(p)?,
            Cmd::Quad { c, to } => {
                check(c)?;
                check(to)?;
            }
            Cmd::Cubic { c1, c2, to } => {
                check(c1)?;
                check(c2)?;
                check(to)?;
            }
            Cmd::Close => {}
        }
    }
    let length = path_length(commands);
    if !(0.001..=131_072.).contains(&length) {
        return Err("invalid pen length");
    }
    Ok(length)
}

impl Prepared {
    pub(super) fn new(stroke: BrushStroke, remaining: &mut usize) -> Result<Self, &'static str> {
        let BrushStroke {
            mark,
            ink,
            width,
            mut interior,
            anchor,
            weight,
        } = stroke;
        let channel = |v| (0. ..=1.).contains(&v);
        let color = |c: Rgba| [c.r, c.g, c.b, c.a].into_iter().all(channel);
        if !color(ink) || !interior.is_none_or(color) || !(0.01..=128.).contains(&width) {
            return Err("invalid pen ink");
        }
        let commands = match mark {
            InkShape::Line(a, b) => vec![Cmd::Move(xy(a)), Cmd::Line(xy(b))],
            InkShape::Curve([a, b, c, d]) => vec![
                Cmd::Move(xy(a)),
                Cmd::Cubic {
                    c1: xy(b),
                    c2: xy(c),
                    to: xy(d),
                },
            ],
            InkShape::Arrow(a, b) => arrow(a, b, width),
            InkShape::Rect { at, size, radius } => panel(at, size, radius)?,
            InkShape::Card { at, size } => panel(at, size, 12.)?,
            InkShape::Highlight { at, size } => {
                interior.get_or_insert(Rgba {
                    a: ink.a * 0.16,
                    ..ink
                });
                panel(at, size, 4.)?
            }
            InkShape::Circle { center, radius } => oval(center, [2. * radius; 2])?,
            InkShape::Dot { center, radius } => {
                interior.get_or_insert(ink);
                oval(center, [2. * radius; 2])?
            }
            InkShape::Ellipse { center, size } => oval(center, size)?,
            InkShape::Figure(cmds) => cmds,
            InkShape::Poly { points, closed } => {
                if points.len() < if closed { 3 } else { 2 } || points.len() > *remaining {
                    return Err("invalid pen polygon");
                }
                let mut path = vec![Cmd::Move(xy(points[0]))];
                path.extend(points[1..].iter().map(|&p| Cmd::Line(xy(p))));
                if closed {
                    path.push(Cmd::Close);
                }
                path
            }
            InkShape::Text { at, text, size: em } => {
                if !valid(at)
                    || !anchor.into_iter().all(channel)
                    || !(1. ..=1000.).contains(&weight.0)
                    || !(4. ..=256.).contains(&em)
                    || text.trim().is_empty()
                    || text.len() > 1024
                    || text.contains(char::is_control)
                {
                    return Err("invalid pen label");
                }
                let chars = text.chars().count();
                *remaining = remaining
                    .checked_sub(chars)
                    .ok_or("pen lettering too long")?;
                return Ok(Self {
                    form: Form::Label {
                        at,
                        text: text.into(),
                        em,
                        anchor,
                        weight,
                    },
                    ink,
                    width,
                    interior,
                    length: em * 0.6 * chars as f32,
                });
            }
            InkShape::Photo {
                at,
                size: extent,
                image,
            } => {
                dimensions(extent)?;
                if !valid(at) {
                    return Err("invalid photo origin");
                }
                return Ok(Self {
                    form: Form::Image { at, extent, image },
                    ink,
                    width,
                    interior,
                    length: extent[0],
                });
            }
        };
        let length = check_path(&commands, remaining)?;
        Ok(Self {
            form: Form::Path(commands),
            ink,
            width,
            interior,
            length,
        })
    }

    pub(super) fn seconds(&self) -> f64 {
        (f64::from(self.length) / 300.).clamp(0.12, 1.2)
    }

    pub(super) fn paint(
        &self,
        origin: Origin,
        scale: f32,
        progress: f32,
        playing: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if progress <= 0. {
            return;
        }
        let unit = |v| px(v * scale);
        let place = |p: Point| origin + point(unit(p.x), unit(p.y));
        match &self.form {
            Form::Path(commands) => {
                if let Some(color) = self.interior
                    && progress > 0.8
                    && let Some(path) = cmds_path(commands, place, PathBuilder::fill())
                {
                    window.paint_path(
                        path,
                        Rgba {
                            a: color.a * ((progress - 0.8) * 5.).min(1.),
                            ..color
                        },
                    );
                }
                let partial;
                let visible = if progress < 1. {
                    partial = trim(commands, self.length * progress);
                    &partial
                } else {
                    commands
                };
                // Fill-only marks borrow the fill for a temporary outline.
                // It gives way to the interior as the contour closes.
                let mut edge = self.ink;
                if edge.a == 0.
                    && let Some(color) = self.interior
                {
                    edge = Rgba {
                        a: color.a * ((1. - progress) * 5.).min(1.),
                        ..color
                    };
                }
                if edge.a > 0.
                    && let Some(path) =
                        cmds_path(visible, place, PathBuilder::stroke(unit(self.width)))
                {
                    window.paint_path(path, edge);
                }
                if playing
                    && progress < 1.
                    && let Some(Cmd::Line(p) | Cmd::Quad { to: p, .. } | Cmd::Cubic { to: p, .. }) =
                        visible.last()
                {
                    let gain = (8. * progress.min(1. - progress)).min(1.);
                    for (radius, alpha) in [(5., 0.06), (3., 0.15), (1., 1.)] {
                        let r = unit((self.width * 0.6 + 1.) * radius);
                        let b = Bounds::new(place(*p) - point(r, r), size(r + r, r + r));
                        let ink = Rgba {
                            a: edge.a * alpha * gain,
                            ..edge
                        };
                        window.paint_quad(fill(b, ink).corner_radii(r));
                    }
                }
            }
            Form::Label {
                at,
                text,
                em,
                anchor,
                weight,
            } => {
                let mut face = font(crate::theme::SANS);
                face.weight = *weight;
                let run = TextRun {
                    len: text.len(),
                    font: face,
                    color: self.ink.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window
                    .text_system()
                    .shape_line(text.clone(), unit(*em), &[run], None);
                let h = unit((*em * 1.32).round());
                let start = place(xy(*at)) - point(line.width * anchor[0], h * anchor[1]);
                let bounds = Bounds::new(start, size(line.width * progress, h));
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let _ = line.paint(start, h, TextAlign::Left, None, window, cx);
                });
            }
            Form::Image { at, extent, image } => {
                let bounds = Bounds::new(place(xy(*at)), size(unit(extent[0]), unit(extent[1])));
                let mask = Bounds::new(
                    bounds.origin,
                    size(bounds.size.width * progress, bounds.size.height),
                );
                window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                    let _ = window.paint_image(
                        bounds,
                        bounds,
                        Corners::default(),
                        image.clone(),
                        0,
                        false,
                    );
                });
            }
        }
    }
}
