//! The lens moves in sample coordinates. Fractional endpoints clip the original
//! polyline, so zoom never invents, decimates or shifts a peak.
use super::{Chart, Figure, Overlay, PaintMode, Sparkline};
use crate::chart::share;
use vulpine_gpui_components::look::with_alpha;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lens {
    pub span: (f32, f32),
    pub cursor: Option<f32>,
}

#[derive(Clone, Copy)]
pub(super) struct Glide {
    from: Lens,
    to: Lens,
    zoom_at: f64,
    cursor_at: f64,
}

impl Glide {
    pub fn fits(self, count: usize) -> bool {
        self.from.span.1 < count as f32 && self.to.span.1 < count as f32
    }

    pub fn landed(to: Lens) -> Self {
        Self {
            from: to,
            to,
            zoom_at: 0.,
            cursor_at: 0.,
        }
    }

    pub fn update(&mut self, to: Lens, now: f64, reduce: bool) -> (Lens, bool) {
        if reduce {
            *self = Self::landed(to);
        }
        // Pointer traffic must not keep restarting a wheel zoom.
        let ease = |start: f64, duration: f64| {
            let t = ((now - start) / duration).clamp(0., 1.) as f32;
            t * t * (3. - 2. * t)
        };
        let zoom = ease(self.zoom_at, 0.31);
        let cursor = ease(self.cursor_at, 0.085);
        let mix = |a: f32, b: f32| if zoom == 1. { b } else { a + zoom * (b - a) };
        let mut pose = Lens {
            span: (
                mix(self.from.span.0, self.to.span.0),
                mix(self.from.span.1, self.to.span.1),
            ),
            cursor: match (self.from.cursor, self.to.cursor) {
                (Some(a), Some(b)) if cursor < 1. => Some(a + cursor * (b - a)),
                _ => self.to.cursor,
            },
        };
        if self.to.span != to.span {
            self.from.span = pose.span;
            self.zoom_at = now;
        }
        if self.to.cursor != to.cursor {
            if to.cursor.is_none() || pose.cursor.is_none() {
                pose.cursor = to.cursor;
            }
            self.from.cursor = pose.cursor;
            self.cursor_at = now;
        }
        self.to = to;
        (pose, pose != to)
    }
}

impl Lens {
    fn point(self, spark: &Sparkline, at: f32, w: f32, h: f32) -> (f32, f32) {
        let last = spark.values.len().saturating_sub(1);
        let i = (at as usize).min(last);
        let k = at - i as f32;
        let a = spark.values[i];
        let b = spark.values[(i + 1).min(last)];
        let v = if k == 0. { a } else { a + (b - a) * k };
        (share(at, self.span) * w, h * (1. - share(v, spark.range)))
    }

    pub fn focus(self, spark: &Sparkline, w: f32, h: f32) -> Option<(f32, f32)> {
        let i = self.cursor?;
        (!spark.values.is_empty() && (self.span.0..=self.span.1).contains(&i))
            .then(|| self.point(spark, i, w, h))
    }
}

pub(super) struct Instrument {
    pub overlay: Overlay,
    pub lens: Option<Lens>,
}

impl Chart for Instrument {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let s = &self.overlay.spark;
        let Some(lens) = self.lens.filter(|_| s.values.len() > 1) else {
            return self.overlay.shapes(look, w, h);
        };
        let (lo, hi) = lens.span;
        let mut points = vec![lens.point(s, lo, w, h)];
        for i in (lo.floor() as usize + 1)..(hi.ceil() as usize) {
            points.push(lens.point(s, i as f32, w, h));
        }
        points.push(lens.point(s, hi, w, h));
        let mut area = vec![(0., h)];
        area.extend_from_slice(&points);
        area.push((w, h));
        let mut out = vec![Figure::Area {
            points: area,
            color: s.area,
        }];
        if let Some((v, color)) = s.guide {
            let y = h * (1. - share(v, s.range));
            out.push(Figure::Line {
                points: vec![(0., y), (w, y)],
                width: 1.,
                color,
                dashed: true,
            });
        }
        for (width, alpha) in [(10., 0.06), (5., 0.14), (1.8, 1.)] {
            out.push(Figure::Line {
                points: points.clone(),
                width,
                color: with_alpha(s.line, alpha * s.line.a),
                dashed: false,
            });
        }
        if let Some((x, y)) = lens.focus(s, w, h) {
            let ink = self.overlay.ink.crosshair;
            out.push(Figure::Line {
                points: vec![(x, 0.), (x, h)],
                width: 1.,
                color: with_alpha(ink, 0.75),
                dashed: false,
            });
            if let (Some(at), Some((i, _))) = (lens.cursor, self.overlay.hover) {
                let lag = (at - i as f32).clamp(-7., 7.);
                for d in 1..=7 {
                    let t = d as f32 / 8.;
                    let j = (at + lag * t).clamp(lo, hi);
                    let (x, y) = lens.point(s, j, w, h);
                    if lag.abs() > 0.05 {
                        out.push(Figure::Dot {
                            x,
                            y,
                            r: 3. * (1. - t),
                            color: with_alpha(ink, 0.55 * (1. - t)),
                        });
                    }
                }
            }
            for (r, a) in [(18., 0.07), (11., 0.18), (6., 0.9), (3.5, 1.)] {
                out.push(Figure::Dot {
                    x,
                    y,
                    r,
                    color: with_alpha(if r == 6. { s.line } else { ink }, a),
                });
            }
        }
        if let Some((a, b)) = self.overlay.brush {
            out.push(Figure::Rect {
                x: a,
                y: 0.,
                w: b - a,
                h,
                color: self.overlay.ink.brush,
                radius: 0.,
            });
        }
        out
    }
}

#[test]
fn spark_instrument() {
    let a = Lens {
        span: (0., 100.),
        cursor: Some(25.),
    };
    let b = Lens {
        span: (15., 55.),
        cursor: Some(25.),
    };
    let mut g = Glide::landed(a);
    assert_eq!(g.update(b, 1., false), (a, true));
    let mid = g.update(b, 1.15, false).0;
    assert!(mid.span.0 > 0. && mid.span.0 < 15.);
    assert!((share(25., mid.span) - 0.25).abs() < 0.0001);
    assert_eq!(g.update(a, 1.15, false), (mid, true));
    assert_eq!(g.update(a, 2., false), (a, false));
    assert_eq!(g.update(b, 2., true), (b, false));
    for i in 0..=10 {
        let target = Lens {
            cursor: Some(25. + i as f32),
            ..a
        };
        let (pose, _) = g.update(target, 3. + 0.033 * i as f64, false);
        if i == 10 {
            assert_eq!(pose.span, a.span);
        }
    }
}
