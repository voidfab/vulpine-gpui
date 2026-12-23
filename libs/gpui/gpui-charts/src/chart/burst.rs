//! A fan-out burst. One request at the centre, a ray per call it fanned into: the ray's angle its place in the order,
//! its length its time, its color its family, each ray bent a little (seeded, so a run always draws the same flower)
//! and tipped with a dot. The core carries a bloom: the one bright point.
//!
//! Motion is two numbers: `bloom` (0..1) grows the rays out of the core, the short ones first (they finished first),
//! and `decay` (0..1) lets the fresh light settle: the rays dim to their resting alpha and the core's halo shrinks.

use gpui::Rgba;

use vulpine_gpui_looks::light::{Bloom, Emitter, Light};

use super::cell_grid;
use super::fx::{self, bloom, GlowPath};
use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// One call: where it sits round the core (0..1 of a turn), how long it took (0..1 of the longest), its color, and
/// whether it is called out (drawn brighter and wider: a slow or failed call).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spoke {
    pub angle: f32,
    pub length: f32,
    pub color: Rgba,
    pub loud: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Burst {
    pub rays: Vec<Spoke>,
    pub core: Rgba,
    /// The quiet ring round the core.
    pub ring: Rgba,
    pub bloom: f32,
    pub decay: f32,
    /// The core's bloom painted (seven discs) or on the GPU (the point's blur in closed form under it).
    pub fx: GlowPath,
}

/// A ray's resting alpha once the light has settled (a called-out one keeps more).
pub const REST_ALPHA: f32 = 0.55;

impl Burst {
    pub fn new(rays: Vec<Spoke>, core: Rgba, ring: Rgba) -> Self {
        Burst {
            rays,
            core,
            ring,
            bloom: 1.0,
            decay: 1.0,
            fx: GlowPath::Painted,
        }
    }

    pub fn fx(mut self, fx: GlowPath) -> Self {
        self.fx = fx;
        self
    }

    /// The core's halo strength now (0..1): it grows with the bloom and shrinks 55 % as the light settles.
    pub fn strength(&self) -> f32 {
        Self::unit(self.bloom) * (1.0 - 0.55 * Self::unit(self.decay))
    }

    /// The bright point's radius in a `w` x `h` box.
    pub fn point(&self, w: f32, h: f32) -> f32 {
        let (_, _, core, _) = self.frame(w, h);
        (core * 0.28).max(2.5)
    }

    pub fn bloom(mut self, bloom: f32) -> Self {
        self.bloom = bloom;
        self
    }

    pub fn decay(mut self, decay: f32) -> Self {
        self.decay = decay;
        self
    }

    fn unit(v: f32) -> f32 {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// The centre, the core's radius and the longest ray's reach in a `w` x `h` box.
    pub fn frame(&self, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let r = w.min(h) / 2.0;
        (w / 2.0, h / 2.0, (r * 0.16).max(4.0), r - 3.0)
    }

    /// How far ray `ray` has grown at this bloom (0..1): short rays lead, every ray eased out (quadratic).
    pub fn grown(&self, ray: &Spoke) -> f32 {
        let b = Self::unit(self.bloom);
        let start = 0.4 * Self::unit(ray.length);
        let t = ((b - start) / 0.6).clamp(0.0, 1.0);
        1.0 - (1.0 - t) * (1.0 - t)
    }

    /// Ray `i`'s path from the core's edge to its tip, `grown` of the way, in 9 points.
    pub fn path(&self, i: usize, grown: f32, w: f32, h: f32) -> Vec<(f32, f32)> {
        let Some(ray) = self.rays.get(i) else {
            return Vec::new();
        };
        let (cx, cy, core, reach) = self.frame(w, h);
        let a = Self::unit(ray.angle) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let len = (reach - core) * (0.12 + 0.88 * Self::unit(ray.length));
        // A seeded bend, up to a fifth of the length either way, so neighbours do not overlap as one stroke.
        let phase = Self::unit(ray.angle);
        let bend = (phase.min(1.0 - phase) * 36.0).sin() * 0.2 * len * a.cos();
        let (s, c) = a.sin_cos();
        (0..=8)
            .map(|k| {
                let t = k as f32 / 8.0 * grown;
                let along = core + len * t;
                let off = bend * (std::f32::consts::PI * t).sin() * t;
                (
                    (cx + along * c - off * s).clamp(0.0, w),
                    (cy + along * s + off * c).clamp(0.0, h),
                )
            })
            .collect()
    }
}

impl Chart for Burst {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let decay = Self::unit(self.decay);
        if look == PaintMode::Ascii {
            let cells = cell_grid::radial_text(w, h);
            let (cols, rows) = (cells.cols, cells.rows);
            if cols < 3 || rows < 3 {
                return Vec::new();
            }
            let mut grid = vec![vec![' '; cols]; rows];
            let cell = |(x, y): (f32, f32)| {
                (
                    cell_grid::bin(cells, x),
                    (((y - cells.y0) / cells.cell.1) as usize).min(rows - 1),
                )
            };
            for (i, ray) in self.rays.iter().enumerate() {
                let path = self.path(i, self.grown(ray), w, h);
                for p in &path[1..path.len().saturating_sub(1)] {
                    let (c, r) = cell(*p);
                    if grid[r][c] == ' ' {
                        grid[r][c] = '·';
                    }
                }
                if let Some(tip) = path.last() {
                    let (c, r) = cell(*tip);
                    grid[r][c] = if ray.loud { '*' } else { '+' };
                }
            }
            let (c, r) = cell((w / 2.0, h / 2.0));
            grid[r][c] = '@';
            let lines = grid
                .into_iter()
                .map(|row| row.into_iter().collect())
                .collect();
            return cells.place(look::ascii_text(
                lines,
                cells.cell.0 / look::ASCII_ADVANCE,
                self.core,
            ));
        }
        let (cx, cy, core, _) = self.frame(w, h);
        let (mut quiet, mut loud, mut tips) = (Vec::new(), Vec::new(), Vec::new());
        for (i, ray) in self.rays.iter().enumerate() {
            let grown = self.grown(ray);
            if grown <= 0.0 {
                continue;
            }
            let rest = if ray.loud { 0.9 } else { REST_ALPHA };
            let alpha = 1.0 + (rest - 1.0) * decay;
            let points = self.path(i, grown, w, h);
            let tip = *points.last().unwrap_or(&(cx, cy));
            let line = Figure::Line {
                points,
                width: if ray.loud { 1.4 } else { 0.9 },
                color: with_alpha(ray.color, ray.color.a * alpha),
                dashed: false,
            };
            if ray.loud {
                loud.push(line);
            } else {
                quiet.push(line);
            }
            tips.push(Figure::Dot {
                x: tip.0,
                y: tip.1,
                r: if ray.loud { 1.8 } else { 1.3 },
                color: with_alpha(ray.color, ray.color.a * alpha.max(0.7)),
            });
        }
        let mut out = fx::relook(quiet, look, w, h);
        out.extend(fx::relook(loud, look, w, h));
        out.extend(fx::relook(tips, look, w, h));
        // The core: a dark disc, its quiet ring, then the bloom (only here) and the bright point.
        out.push(Figure::Dot {
            x: cx,
            y: cy,
            r: core,
            color: Rgba {
                r: 0.04,
                g: 0.04,
                b: 0.045,
                a: 0.92,
            },
        });
        let ring: Vec<(f32, f32)> = (0..=48)
            .map(|k| {
                let a = k as f32 / 48.0 * std::f32::consts::TAU;
                (cx + core * a.cos(), cy + core * a.sin())
            })
            .collect();
        out.extend(fx::relook(
            vec![Figure::Line {
                points: ring,
                width: 1.0,
                color: self.ring,
                dashed: false,
            }],
            look,
            w,
            h,
        ));
        let strength = self.strength();
        let point = self.point(w, h);
        let lit = if matches!(look, PaintMode::Flat | PaintMode::Crt) && !self.fx.is_gpu() {
            bloom(cx, cy, point, self.core, strength)
        } else {
            vec![Figure::Dot {
                x: cx,
                y: cy,
                r: point,
                color: self.core,
            }]
        };
        out.extend(fx::relook(lit, look, w, h));
        out
    }

    /// The light goes over the core's dark disc and ring, under the bright point (the last shape).
    fn light_after(&self, look: PaintMode, w: f32, h: f32) -> usize {
        self.shapes(look, w, h).len().saturating_sub(1)
    }

    fn light(&self, look: PaintMode, w: f32, h: f32) -> Option<Light> {
        if !matches!(look, PaintMode::Flat | PaintMode::Crt)
            || !self.fx.is_gpu()
            || w <= 0.0
            || h <= 0.0
        {
            return None;
        }
        let (cx, cy, _, _) = self.frame(w, h);
        let point = self.point(w, h);
        // The painted bloom reaches 3.4 point radii: a hot lobe about the point's size and a spill three times it.
        let kernel = Bloom {
            tight: point * 0.9,
            tight_gain: 1.0,
            wide: point * 3.0,
            wide_gain: 0.8,
        }
        .times(self.strength());
        let light = Light::new(vec![Emitter::disc(cx, cy, point, self.core)], kernel);
        (!light.is_dark()).then_some(light)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn burst() -> Burst {
        let rays = (0..60)
            .map(|i| Spoke {
                angle: i as f32 / 60.0,
                length: ((i * 37) % 60) as f32 / 59.0,
                color: if i % 7 == 0 {
                    rgb(0xffd23f)
                } else {
                    rgb(0xcfd3d8)
                },
                loud: i % 7 == 0,
            })
            .collect();
        Burst::new(rays, rgb(0xffd23f), rgb(0x3a3d42))
    }

    #[test]
    fn short_rays_grow_first_and_every_ray_finishes() {
        let b = burst().bloom(0.3);
        let short = Spoke {
            angle: 0.0,
            length: 0.0,
            color: rgb(0),
            loud: false,
        };
        let long = Spoke {
            length: 1.0,
            ..short
        };
        assert!(b.grown(&short) > 0.0);
        assert_eq!(b.grown(&long), 0.0);
        let done = burst();
        assert_eq!(done.grown(&long), 1.0);
        // A ray starts at the core's edge and reaches out.
        let p = done.path(0, 1.0, 200.0, 200.0);
        assert_eq!(p.len(), 9);
        assert!(p[0].1 < 100.0 && p[8].1 < p[0].1);
    }

    #[test]
    fn on_the_gpu_the_core_is_a_bare_point_over_its_blur() {
        let painted = burst().bloom(1.0).decay(0.0);
        let gpu = painted.clone().fx(GlowPath::Gpu);
        let (p, g) = (
            painted.shapes(PaintMode::Flat, 260.0, 220.0).len(),
            gpu.shapes(PaintMode::Flat, 260.0, 220.0).len(),
        );
        assert_eq!(p, g + 7, "the seven bloom discs go");
        if cfg!(target_os = "macos") {
            let light = gpu.light(PaintMode::Flat, 260.0, 220.0).expect("a light");
            assert_eq!(light.emitters.len(), 1);
            let settled = gpu
                .clone()
                .decay(1.0)
                .light(PaintMode::Flat, 260.0, 220.0)
                .expect("a light");
            assert!(
                settled.bloom.wide_gain < light.bloom.wide_gain,
                "the halo shrinks as it settles"
            );
        }
        assert!(
            gpu.clone()
                .bloom(0.0)
                .light(PaintMode::Flat, 260.0, 220.0)
                .is_none(),
            "dark before the bloom"
        );
        assert!(gpu.light(PaintMode::Dither, 260.0, 220.0).is_none());
    }

    #[test]
    fn every_look_paints_inside_the_box_and_only_ascii_writes() {
        for look in PaintMode::ALL {
            let shapes = burst().shapes(look, 260.0, 220.0);
            assert!(!shapes.is_empty(), "{look:?}");
            fx::inside(&shapes, 260.0, 220.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
            assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
        }
    }
}
