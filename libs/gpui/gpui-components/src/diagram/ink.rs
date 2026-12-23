//! Paint limu's actual paths (including terminal markers) through gpui-fast.
//! No SVG, external images, font loading or second window backend.
use super::DiagramLook;
use crate::theme;
use gpui::{font, point, px, App, PathBuilder, Pixels, Rgba, TextAlign, TextRun, Window};
use limu_scene::{
    style::Ink, Align, Canvas, Item, Kind, Path, Pen, Point, Polyline, Run, Scene, TextPaint,
};

pub(super) fn paint(
    scene: &Scene,
    look: DiagramLook,
    selected: Option<usize>,
    origin: gpui::Point<Pixels>,
    scale: f64,
    window: &mut Window,
    cx: &mut App,
) {
    let target = selected.and_then(|i| scene.items.get(i));
    let mut desk = Desk {
        origin,
        scale,
        look,
        target,
        window,
        cx,
        tone: look.foreground,
        active: false,
        wire: false,
        node: false,
    };
    limu_scene::draw(scene, &Default::default(), &mut desk);
}

struct Desk<'a> {
    origin: gpui::Point<Pixels>,
    scale: f64,
    look: DiagramLook,
    target: Option<&'a Item>,
    window: &'a mut Window,
    cx: &'a mut App,
    tone: Rgba,
    active: bool,
    wire: bool,
    node: bool,
}

fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a, ..c }
}

impl Desk<'_> {
    fn at(&self, p: Point) -> gpui::Point<Pixels> {
        self.origin + point(px((p.x * self.scale) as f32), px((p.y * self.scale) as f32))
    }

    fn trace(&mut self, lines: &[Polyline], color: Rgba, width: Option<f32>) {
        let mut path = match width {
            Some(w) => PathBuilder::stroke(px(w)),
            None => PathBuilder::fill(),
        };
        for line in lines {
            if let Some((first, rest)) = line.points.split_first() {
                path.move_to(self.at(*first));
                for p in rest {
                    path.line_to(self.at(*p));
                }
                if line.closed {
                    path.close();
                }
            }
        }
        if let Ok(shape) = path.build() {
            self.window.paint_path(shape, color);
        }
    }
}

impl Canvas for Desk<'_> {
    fn begin_item(&mut self, item: &Item) {
        self.node = matches!(item.kind, Kind::Node);
        self.wire = item.edge().is_some();
        self.active = self.target.is_some_and(|target| {
            if std::ptr::eq(target, item) {
                return true;
            }
            // Test only the endpoints, never a crossing in the middle of a
            // route. Allow room for a terminal arrow between path and node.
            let b = target.bounds;
            item.edge().is_some_and(|edge| {
                [edge.route.first(), edge.route.last()]
                    .into_iter()
                    .flatten()
                    .any(|p| {
                        (b.x - 10. ..=b.x + b.w + 10.).contains(&p.x)
                            && (b.y - 10. ..=b.y + b.h + 10.).contains(&p.y)
                    })
            })
        });
        self.tone = if self.active {
            self.look.accent
        } else if self.wire || item.role.as_str().ends_with(".tool") {
            self.look.signal
        } else {
            self.look.foreground
        };
    }

    // Layout rejects rotated labels before an element can be built.
    fn begin_rotate(&mut self, _: f64, _: Point) {}
    fn end_rotate(&mut self) {}

    fn path(&mut self, path: &Path, fill: Option<&Ink>, pen: Option<&Pen<'_>>) {
        let lines = path.flatten(0.25);
        let c = self.tone;
        let strong = self.look.contrast;
        if fill.is_some() {
            if self.wire {
                self.trace(&lines, c, None);
            } else {
                self.trace(&lines, self.look.paper, None);
                if self.node && !strong {
                    self.trace(
                        &lines,
                        alpha(c, if self.active { 0.16 } else { 0.055 }),
                        None,
                    );
                }
            }
        }
        if let Some(pen) = pen {
            let dashed;
            let line = if pen.dash.is_empty() {
                &lines
            } else {
                dashed = limu_scene::dash(&lines, pen.dash, 0.);
                &dashed
            };
            let weight = (pen.width * self.scale) as f32;
            if self.active && !strong {
                for (w, a) in [(12., 0.06), (6., 0.17)] {
                    self.trace(line, alpha(c, a), Some(w));
                }
            }
            let (width, opacity) = if self.active || strong {
                (2.25, 1.)
            } else if self.wire {
                (1.6, 0.93)
            } else {
                (1., 0.52)
            };
            self.trace(line, alpha(c, opacity), Some(weight.max(width)));
        }
    }

    fn text(&mut self, run: &Run<'_>) {
        if !matches!(run.paint, TextPaint::Fill(_)) {
            return;
        }
        let text: String = run.spans.iter().map(|s| s.text.as_str()).collect();
        if text.is_empty() {
            return;
        }
        let style = TextRun {
            len: text.len(),
            font: font(theme::SANS),
            color: self.look.foreground.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = px((run.size * self.scale) as f32);
        let shaped = self
            .window
            .text_system()
            .shape_line(text.into(), size, &[style], None);
        let x = match run.anchor {
            Align::Start => px(0.),
            Align::Middle => shaped.width * 0.5,
            Align::End => shaped.width,
        };
        let origin = self.at(run.at) - point(x, shaped.ascent);
        let _ = shaped.paint(
            origin,
            shaped.ascent + shaped.descent,
            TextAlign::Left,
            None,
            self.window,
            self.cx,
        );
    }
}
