//! ascii-koi (Apache-2.0, Copyright 2026 Jerry Xiao). Split the original
//! mutable paint step into a pure two-row raster and palette-free glyphs.

use super::{angle_delta, Fish, Point, Swimmer, LONG, PI, TAU};

/// Semantic indices only. The host picks ink for the palette it is wearing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PondPigment {
    Pearl = 1,
    Vermilion,
    Tangerine,
    Fin,
    Eye,
    Ink,
    Pad,
    Petal,
    Pollen,
}

impl PondPigment {
    pub fn glyph(top: u8, bottom: u8) -> Option<(char, Self)> {
        let mark = match if top == 0 { bottom } else { top } {
            1 => Self::Pearl,
            2 => Self::Vermilion,
            3 => Self::Tangerine,
            4 => Self::Fin,
            5 => Self::Eye,
            6 => Self::Ink,
            7 => Self::Pad,
            8 => Self::Petal,
            9 => Self::Pollen,
            _ => return None,
        };
        let glyph = if mark == Self::Eye {
            '•'
        } else if top != 0 && bottom != 0 {
            '#'
        } else {
            '*'
        };
        Some((glyph, mark))
    }
}

struct Raster<'a> {
    buf: &'a mut [u8],
    width: usize,
    height: usize,
}

impl Raster<'_> {
    fn paint(
        &mut self,
        lo: Point,
        hi: Point,
        mark: impl Into<Option<PondPigment>>,
        inside: impl Fn(Point) -> bool,
    ) {
        let ink = mark.into().map_or(0, |m| m as u8);
        let x0 = lo.0.floor() as usize;
        let x1 = (hi.0.ceil() as usize).min(self.width - 1);
        for y in lo.1.floor() as usize..=(hi.1.ceil() as usize).min(self.height - 1) {
            for x in x0..=x1 {
                if inside(Point(x as f64, y as f64)) {
                    self.buf[y * self.width + x] = ink;
                }
            }
        }
    }

    fn disk(&mut self, p: Point, r: f64, mark: impl Into<Option<PondPigment>>) {
        self.paint(
            Point(p.0 - r, p.1 - r),
            Point(p.0 + r, p.1 + r),
            mark,
            |q| p.distance(q) <= r,
        );
    }

    fn triangle(&mut self, a: Point, b: Point, c: Point, mark: PondPigment) {
        let min = Point(a.0.min(b.0).min(c.0), a.1.min(b.1).min(c.1));
        let max = Point(a.0.max(b.0).max(c.0), a.1.max(b.1).max(c.1));
        self.paint(min, max, mark, |p| {
            let cross = |q: Point, r: Point| (p.0 - q.0) * (r.1 - q.1) - (p.1 - q.1) * (r.0 - q.0);
            let d = [cross(a, b), cross(b, c), cross(c, a)];
            d.iter().all(|&v| v >= 0.) || d.iter().all(|&v| v <= 0.)
        });
    }

    fn fish(&mut self, f: &Fish, spots: &[(usize, PondPigment, f64, f64)], over: bool) {
        let size = f.size;
        let spine = &f.spine[..f.joints];
        let radius = |i: usize| {
            let t = i as f64 / (f.joints - 1) as f64;
            (1. + 3.7 * (t * PI).sin() + if t < 0.16 { 0.8 } else { 0. }) * size
        };
        // Preserve a strip of water between the long-finned silhouettes
        // at a crossing. Clear only the lower fish before painting the upper.
        if over && f.joints == LONG {
            for (i, &p) in spine.iter().enumerate() {
                self.disk(p, radius(i) + 1.8, None);
            }
        }
        for (i, &p) in spine.iter().enumerate().rev() {
            self.disk(p, radius(i), PondPigment::Pearl);
        }
        for &(i, ink, ratio, offset) in spots {
            let a = spine[i - 1].towards(spine[i]);
            self.disk(
                spine[i].offset(a, 0., offset * radius(i)),
                ratio * radius(i),
                ink,
            );
        }
        let (tip, axis) = f.tail();
        let tail = spine[f.joints - 1];
        self.disk(
            tail.offset(axis, 0.8 * size, 0.),
            1.15 * size,
            PondPigment::Pearl,
        );
        let base = tail.offset(axis, 1.6 * size, 0.);
        self.triangle(
            base.offset(axis, 0., 1.3),
            base.offset(axis, 0., -1.3),
            tip,
            PondPigment::Pearl,
        );
        let mut prev = tip;
        for (i, &p) in f.ribbon.iter().enumerate() {
            let t = (i + 1) as f64 / f.ribbon.len() as f64;
            let r = (0.85 + t) * size;
            if t <= 0.7 {
                self.disk(p, r.max(0.35), PondPigment::Fin);
            } else {
                let gap = (0.6 + 1.6 * (t - 0.7) / 0.3) * size;
                for side in [-gap, gap] {
                    self.disk(
                        p.offset(prev.towards(p), 0., side),
                        if f.joints == LONG {
                            (0.72 * r).max(0.65)
                        } else {
                            (0.55 * r).max(0.35)
                        },
                        PondPigment::Fin,
                    );
                }
            }
            prev = p;
        }
        let flap = 1. + 0.35 * (f.s * 5. + 1.).sin();
        for sign in [-1., 1.] {
            let angle = spine[2].towards(spine[3]);
            let root = spine[3].offset(angle, 0., sign * radius(3) * 0.7);
            let fin = spine[3].offset(angle, 6. * size, sign * (radius(3) + 4.5 * flap * size));
            self.triangle(root.offset(angle, -2., 0.), root, fin, PondPigment::Fin);
            let eye = spine[0].offset(spine[1].towards(spine[0]), 0., sign * size * 1.7);
            self.disk(Point(eye.0.round(), eye.1.round()), 0., PondPigment::Eye);
        }
    }

    fn garden(&mut self, phase: f64) {
        let scale = if self.width < 64 { 0.5 } else { 1. };
        for (i, (x, y, r, notch, half)) in [
            (0.86, 0.2, 10., 2.4, 0.4),
            (0.88, 0.82, 11., -2.3, 0.45),
            (0.12, 0.84, 8., -0.8, 0.35),
        ]
        .into_iter()
        .enumerate()
        {
            let p = Point(
                x * self.width as f64,
                y * self.height as f64 + 0.35 * (phase * 1.4 + i as f64).sin(),
            );
            let r = r * scale;
            self.paint(
                Point(p.0 - r, p.1 - r),
                Point(p.0 + r, p.1 + r),
                PondPigment::Pad,
                |q| p.distance(q) <= r && angle_delta(p.towards(q) - notch).abs() >= half,
            );
            if i == 0 {
                for k in 0..5 {
                    self.disk(
                        p.offset(f64::from(k) * TAU / 5. - 1.2, 2.4 * scale, 0.),
                        1.4 * scale,
                        PondPigment::Petal,
                    );
                }
                self.disk(p, 1.3 * scale, PondPigment::Pollen);
            }
        }
    }
}

impl Swimmer {
    /// Two pixels per cell vertically. A resized or short buffer cannot
    /// receive a stale pose. An unchanged pose is byte-identical on repaint.
    pub fn raster(&self, pixels: &mut [u8], cols: usize, rows: usize) -> bool {
        let Some([kohaku, sanke]) = &self.fish else {
            return false;
        };
        if self.dims != [cols, rows] || pixels.len() != 2 * cols * rows {
            return false;
        }
        pixels.fill(0);
        let mut raster = Raster {
            buf: pixels,
            width: cols,
            height: rows * 2,
        };
        use PondPigment::{Ink, Tangerine, Vermilion as Red};
        raster.fish(
            kohaku,
            &[
                (3, Red, 0.95, -0.2),
                (6, Tangerine, 0.8, 0.3),
                (9, Red, 0.7, -0.3),
            ],
            false,
        );
        raster.fish(
            sanke,
            &[
                (3, Red, 0.9, -0.15),
                (6, Red, 0.7, 0.35),
                (5, Ink, 0.42, -0.55),
                (8, Ink, 0.36, 0.45),
            ],
            true,
        );
        raster.garden(kohaku.s);
        true
    }
}
