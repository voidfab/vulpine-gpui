//! The hotspot glow: metal-fx's wandering halo (src/engine/glow/glow.ts, MetalGlow.swift) without its random wander:
//! sixteen points round the rim, each's luminance read from the material, and a glow resting on the brightest. It
//! dwells at least 1.5 s where it lands; when another point outshines it by more than 0.05 it fades out (450 ms) and in
//! again there (300 ms). Its tint is the material's colour under it. Pure: the caller's clock drives it (a frozen clock
//! freezes it), so it asks for nothing at rest.

use super::dent::Field;

/// The glow's two lobes' gains (a tight core and a wide halo).
pub const GAINS: [f32; 2] = [0.55, 0.3];

/// The glow's two lobes' σ for a box `size` px (metal-fx's halo blurs, scaled by the box's height over 40).
pub fn sigmas(size: [f32; 2]) -> [f32; 2] {
    let k = (size[1] / 40.0).clamp(0.3, 3.0);
    [(2.1 * k).max(0.8), (6.0 * k).max(2.0)]
}

/// metal-fx's glow settings (the web's `GLOW` config).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlowConfig {
    pub peak_op: f32,
    pub base_op: f32,
    /// How far inside the edge the points sit, px.
    pub inset: f32,
    pub lum_lo: f32,
    pub lum_hi: f32,
    pub min_dwell_ms: f64,
    pub reloc_fade_ms: f64,
    pub reloc_fade_out_ms: f64,
    /// The opacity's lerp per 15 Hz tick.
    pub fade_rate: f32,
    /// The points round the rim.
    pub points: usize,
}

impl Default for GlowConfig {
    fn default() -> GlowConfig {
        GlowConfig {
            peak_op: 0.85,
            base_op: 0.34,
            inset: 1.5,
            lum_lo: 0.08,
            lum_hi: 0.32,
            min_dwell_ms: 1500.0,
            reloc_fade_ms: 300.0,
            reloc_fade_out_ms: 450.0,
            fade_rate: 0.00875,
            points: 16,
        }
    }
}

/// One frame's glow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    /// px in the box (the dent applied).
    pub point: [f32; 2],
    pub opacity: f32,
    /// Straight RGB.
    pub tint: [f32; 3],
}

impl Glow {
    /// The light it adds at `p` (px in a box `size` px), premultiplied with alpha 0: the shader's glow term.
    pub fn at(&self, p: [f32; 2], size: [f32; 2]) -> [f32; 3] {
        let s = sigmas(size);
        let d2 = (p[0] - self.point[0]).powi(2) + (p[1] - self.point[1]).powi(2);
        let g = GAINS[0] * (-d2 / (2.0 * s[0] * s[0])).exp()
            + GAINS[1] * (-d2 / (2.0 * s[1] * s[1])).exp();
        let k = g * self.opacity.clamp(0.0, 1.0);
        [self.tint[0] * k, self.tint[1] * k, self.tint[2] * k]
    }
}

/// The length of a rounded box's outline `size` px with corners of `r`.
pub fn perimeter(size: [f32; 2], r: f32) -> f32 {
    let r = r.clamp(0.0, 0.5 * size[0].min(size[1]).max(0.0));
    2.0 * (size[0] - 2.0 * r).max(0.0)
        + 2.0 * (size[1] - 2.0 * r).max(0.0)
        + std::f32::consts::TAU * r
}

/// The point `s` px along a rounded box's outline, clockwise from the top edge's left end (y down).
pub fn along(size: [f32; 2], r: f32, s: f32) -> [f32; 2] {
    let (w, h) = (size[0].max(0.0), size[1].max(0.0));
    let r = r.clamp(0.0, 0.5 * w.min(h));
    let (ew, eh) = ((w - 2.0 * r).max(0.0), (h - 2.0 * r).max(0.0));
    let quarter = std::f32::consts::FRAC_PI_2 * r;
    let total = perimeter(size, r);
    let mut s = if total > 0.0 {
        s.rem_euclid(total)
    } else {
        0.0
    };
    // (length, start point or arc centre, start angle) for each of the eight pieces.
    let corner = |c: [f32; 2], a0: f32, s: f32| {
        let a = a0 + if r > 0.0 { s / r } else { 0.0 };
        [c[0] + r * a.cos(), c[1] + r * a.sin()]
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    if s < ew {
        return [r + s, 0.0];
    }
    s -= ew;
    if s < quarter {
        return corner([w - r, r], -FRAC_PI_2, s);
    }
    s -= quarter;
    if s < eh {
        return [w, r + s];
    }
    s -= eh;
    if s < quarter {
        return corner([w - r, h - r], 0.0, s);
    }
    s -= quarter;
    if s < ew {
        return [w - r - s, h];
    }
    s -= ew;
    if s < quarter {
        return corner([r, h - r], FRAC_PI_2, s);
    }
    s -= quarter;
    if s < eh {
        return [0.0, h - r - s];
    }
    s -= eh;
    corner([r, r], PI, s.min(quarter))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tween {
    from: f32,
    to: f32,
    duration: f64,
    start: f64,
    value: f32,
}

impl Tween {
    fn new(from: f32, to: f32, duration: f64, start: f64) -> Tween {
        Tween {
            from,
            to,
            duration,
            start,
            value: from,
        }
    }

    fn done(&self) -> bool {
        self.value == self.to
    }

    fn tick(&mut self, clock: f64) -> f32 {
        let t = ((clock - self.start) / self.duration.max(1.0)).clamp(0.0, 1.0) as f32;
        let e = t * t * (3.0 - 2.0 * t);
        self.value = if t >= 1.0 {
            self.to
        } else {
            self.from + (self.to - self.from) * e
        };
        self.value
    }
}

/// One element's glow tracker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hotspot {
    cfg: GlowConfig,
    size: [f32; 2],
    radius: f32,
    points: Vec<[f32; 2]>,
    readings: Vec<(f32, [f32; 4])>,
    current: usize,
    next: usize,
    opacity: f32,
    appeared_at: Option<f64>,
    reloc: Option<Tween>,
    last_hunt: Option<f64>,
    last_ms: Option<f64>,
    parked: Option<Glow>,
    tint: [f32; 3],
}

impl Hotspot {
    pub fn new(cfg: GlowConfig) -> Hotspot {
        Hotspot {
            cfg,
            ..Hotspot::default()
        }
    }

    /// The rim's points for a box `size` px with corners of `radius` (rebuilt only when either changes).
    pub fn configure(&mut self, size: [f32; 2], radius: f32) {
        if size == self.size && radius == self.radius && !self.points.is_empty() {
            return;
        }
        self.size = size;
        self.radius = radius;
        let inset = self.cfg.inset;
        let inner = [
            (size[0] - 2.0 * inset).max(0.0),
            (size[1] - 2.0 * inset).max(0.0),
        ];
        let r = (radius - inset).max(0.0);
        let n = self.cfg.points.max(1);
        let total = perimeter(inner, r);
        self.points = (0..n)
            .map(|i| {
                let p = along(inner, r, total * i as f32 / n as f32);
                [p[0] + inset, p[1] + inset]
            })
            .collect();
        self.readings.resize(n, (0., [0.; 4]));
        self.last_hunt = None;
        self.parked = None;
        self.current = self.current.min(n - 1);
    }

    /// The points round the rim, px in the box.
    pub fn points(&self) -> &[[f32; 2]] {
        &self.points
    }

    /// Which point the glow rests on.
    pub fn current(&self) -> usize {
        self.current
    }

    /// Advances the glow to `now_ms` on the element's clock: `sample` reads the material's premultiplied colour at a
    /// point of the box; `dent` moves the glow with the rim. A stopped clock holds the same
    /// material; start a fresh tracker when replacing it.
    pub fn tick(
        &mut self,
        now_ms: f64,
        sample: &dyn Fn([f32; 2]) -> [f32; 4],
        dent: Option<Field>,
    ) -> Option<Glow> {
        if self.points.is_empty() {
            return None;
        }
        let displaced = |mut glow: Glow| {
            if let Some(f) = dent {
                glow.point = f.deform(glow.point);
            }
            glow
        };
        if self.last_ms == Some(now_ms)
            && let Some(glow) = self.parked
        {
            return Some(displaced(glow));
        }
        let cfg = self.cfg;
        let dt_ms = self
            .last_ms
            .map_or(1000.0 / 15.0, |then| (now_ms - then).clamp(0.0, 200.0));
        self.last_ms = Some(now_ms);
        let rate = |per_tick: f32| 1.0 - (1.0 - per_tick).powf((dt_ms / (1000.0 / 15.0)) as f32);

        let hunting = self
            .last_hunt
            .is_none_or(|then| now_ms - then >= 66.0 || now_ms < then);
        if hunting {
            self.last_hunt = Some(now_ms);
            for (reading, p) in self.readings.iter_mut().zip(&self.points) {
                let c = sample(*p);
                *reading = (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2], c);
            }
        }
        let (mut max_lum, mut max_idx) = (-1.0f32, self.current);
        for (i, (l, _)) in self.readings.iter().enumerate() {
            if *l > max_lum {
                max_lum = *l;
                max_idx = i;
            }
        }
        let target = |lum: f32| {
            cfg.base_op + (cfg.peak_op - cfg.base_op) * smooth(cfg.lum_lo, cfg.lum_hi, lum)
        };
        let cur_lum = self.readings[self.current].0;
        let dwelling = self
            .appeared_at
            .is_some_and(|at| now_ms - at < cfg.min_dwell_ms);
        let rival = !dwelling && max_lum - cur_lum > 0.05;

        if let Some(t) = self.reloc
            && t.done()
            && t.to == 0.0
        {
            self.current = self.next;
            self.opacity = target(self.readings[self.current].0);
            self.fade_in(now_ms);
        }
        if self.reloc.is_none_or(|t| t.done()) {
            if self.appeared_at.is_none() {
                self.current = max_idx;
                self.opacity = target(max_lum);
                self.fade_in(now_ms);
            } else if rival {
                self.next = max_idx;
                self.reloc = Some(Tween::new(1.0, 0.0, cfg.reloc_fade_out_ms, now_ms));
            }
        }
        self.opacity +=
            (target(self.readings[self.current].0) - self.opacity) * rate(cfg.fade_rate);
        self.opacity = self.opacity.clamp(0.0, 1.0);
        let mul = match self.reloc.as_mut() {
            Some(t) => t.tick(now_ms),
            None => 1.0,
        };

        let point = self.points[self.current];
        let c = if hunting {
            self.readings[self.current].1
        } else {
            sample(point)
        };
        if c[3] > 1e-3 {
            let straight = [c[0] / c[3], c[1] / c[3], c[2] / c[3]].map(|v| v.clamp(0.0, 1.0));
            let k = if self.tint == [0.0; 3] {
                1.0
            } else {
                rate(0.35)
            };
            for (held, now) in self.tint.iter_mut().zip(straight) {
                *held += (now - *held) * k;
            }
        }
        let glow = Glow {
            point,
            opacity: self.opacity * mul,
            tint: self.tint,
        };
        self.parked = Some(glow);
        Some(displaced(glow))
    }

    /// Whether a relocation is under way (the glow then still moves at a frozen pointer).
    pub fn moving(&self) -> bool {
        self.reloc.is_some_and(|t| !t.done())
    }

    fn fade_in(&mut self, now_ms: f64) {
        self.appeared_at = Some(now_ms);
        self.reloc = Some(Tween::new(0.0, 1.0, self.cfg.reloc_fade_ms, now_ms));
    }
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
