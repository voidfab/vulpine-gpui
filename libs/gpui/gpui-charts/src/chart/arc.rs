//! An arc gauge (the "Fleet health 93" card): a 220 degree arc over the top, open at the bottom, its filled part swept
//! through color stops (red to amber to green) and its rest a dark track, a knob at the value. Numbers and colors in;
//! the caller draws the number and its words in the arc's mouth.

use gpui::Rgba;
use vulpine_gpui_looks::light::{Bloom, Emitter, Light};

use super::fx::GlowPath;
use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// Where the arc starts, in degrees clockwise from 3 o'clock (a little under the left horizon), and how far it
/// sweeps over the top to a little under the right horizon.
pub const START: f32 = 160.0;
pub const SWEEP: f32 = 220.0;

/// A share (0..1) on an arc swept through color stops.
#[derive(Clone, Debug, PartialEq)]
pub struct ArcGauge {
    pub value: f32,
    /// The colors along the sweep, evenly spaced from its start to its end (one stop: a single color).
    pub stops: Vec<Rgba>,
    pub track: Rgba,
    /// The knob's face at the value.
    pub knob: Rgba,
    /// The arc's stroke, in px.
    pub width: f32,
    /// The lit run's halo strength (0: none) and how it is drawn. Painted, a halo costs a widened copy of every stroke
    /// (we measured 12.5 to 16.2 ms and dropped it); on the GPU it is two arc bands' blur, one quad.
    pub glow: f32,
    pub fx: GlowPath,
}

/// The arc's GPU halo at full strength: a close lobe and a soft spill in the run's own ramp.
pub const ARC_BLOOM: Bloom = Bloom {
    tight: 2.0,
    tight_gain: 0.22,
    wide: 7.0,
    wide_gain: 0.2,
};

impl ArcGauge {
    /// `value` (clamped to 0..1) swept through `stops` over a `track`, a 14 px arc with a pale knob.
    pub fn new(value: f32, stops: Vec<Rgba>, track: Rgba) -> Self {
        ArcGauge {
            value,
            stops,
            track,
            knob: Rgba {
                r: 0.85,
                g: 0.9,
                b: 0.88,
                a: 1.0,
            },
            width: 14.0,
            glow: 0.0,
            fx: GlowPath::Painted,
        }
    }

    /// A halo on the lit run at `strength` (0..1), drawn as `fx` says.
    pub fn glow(mut self, strength: f32, fx: GlowPath) -> Self {
        self.glow = strength;
        self.fx = fx;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn knob(mut self, knob: Rgba) -> Self {
        self.knob = knob;
        self
    }

    /// The value, clamped to 0..1 (0 when not a number).
    pub fn share(&self) -> f32 {
        if self.value.is_finite() {
            self.value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The angle of a share, in degrees clockwise from 3 o'clock.
    pub fn angle(share: f32) -> f32 {
        START + SWEEP * share.clamp(0.0, 1.0)
    }

    /// The color at `t` (0..1) along the sweep, linear between the stops.
    pub fn color_at(&self, t: f32) -> Rgba {
        match self.stops.as_slice() {
            [] => self.track,
            [only] => *only,
            stops => {
                let f = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
                if let Some(last) = stops.last().filter(|_| f >= (stops.len() - 1) as f32) {
                    // the sweep's end is its last stop exactly (no rounding through the mix)
                    return *last;
                }
                let i = (f.floor() as usize).min(stops.len() - 2);
                let k = f - i as f32;
                let (a, b) = (stops[i], stops[i + 1]);
                Rgba {
                    r: a.r + (b.r - a.r) * k,
                    g: a.g + (b.g - a.g) * k,
                    b: a.b + (b.b - a.b) * k,
                    a: a.a + (b.a - a.a) * k,
                }
            }
        }
    }

    /// The arc's centre and radius (to the middle of the stroke) in a `w` x `h` box: the arc's ends sit near the
    /// box's bottom, so the centre is low and the mouth holds the caller's number.
    pub fn ring(&self, w: f32, h: f32) -> (f32, f32, f32) {
        // the arc spans 1 + sin(20 deg) radii tall and 2 radii wide, plus the stroke
        let drop = (START - 180.0).to_radians().sin().abs();
        let r = ((w - self.width) / 2.0)
            .min((h - self.width) / (1.0 + drop))
            .max(1.0);
        (w / 2.0, self.width / 2.0 + r, r)
    }

    /// The point at `degrees` on the arc.
    pub fn point(&self, degrees: f32, w: f32, h: f32) -> (f32, f32) {
        let (cx, cy, r) = self.ring(w, h);
        let a = degrees.to_radians();
        (cx + r * a.cos(), cy + r * a.sin())
    }

    /// The arc from share `from` to `to` in steps of about 3 degrees, each step with its share.
    fn steps(&self, from: f32, to: f32) -> Vec<f32> {
        let n = ((to - from).abs() * SWEEP / 3.0).ceil().max(1.0) as usize;
        (0..=n)
            .map(|i| from + (to - from) * i as f32 / n as f32)
            .collect()
    }

    /// The cells of `cell` px in the arc's band, each with its share along the sweep. On a grid with a line through the
    /// arc's centre and the band's outer edge on a grid line ([`look::ring_band`]), so the arc's left and right are
    /// mirror images at every box size (the grid used to start at the box's top-left corner).
    fn band_cells(&self, cell: f32, w: f32, h: f32) -> Vec<(look::BandCell, f32)> {
        let (cx, cy, r) = self.ring(w, h);
        look::ring_band(
            cell,
            (cx, cy),
            r + self.width / 2.0,
            self.width,
            SWEEP / 2.0,
            w,
            h,
        )
        .into_iter()
        .map(|c| (c, (c.along(SWEEP) / SWEEP).clamp(0.0, 1.0)))
        .collect()
    }
}

impl Chart for ArcGauge {
    fn light(&self, look: PaintMode, w: f32, h: f32) -> Option<Light> {
        if look != PaintMode::Flat || !self.fx.is_gpu() || w <= 0.0 || h <= 0.0 {
            return None;
        }
        self.run_light(w, h)
    }

    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let share = self.share();
        match look {
            PaintMode::Flat | PaintMode::Crt => {
                let pts = |from, to| -> Vec<(f32, f32)> {
                    self.steps(from, to)
                        .into_iter()
                        .map(|s| self.point(ArcGauge::angle(s), w, h))
                        .collect()
                };
                let mut track = vec![Figure::Line {
                    points: pts(share, 1.0),
                    width: self.width,
                    color: self.track,
                    dashed: false,
                }];
                // Both ends round, each in the colour of the stroke it closes. An empty arc's start used to be square,
                // and a full one's far end showed the track's dark cap.
                let cap = |at: f32, color| {
                    let (x, y) = self.point(ArcGauge::angle(at), w, h);
                    Figure::Dot {
                        x,
                        y,
                        r: self.width / 2.0,
                        color,
                    }
                };
                if share <= 0.0 {
                    track.push(cap(0.0, self.track));
                }
                if share < 1.0 {
                    track.push(cap(1.0, self.track));
                }
                let mut lit = Vec::new();
                if share > 0.0 {
                    lit.push(cap(0.0, self.color_at(0.0)));
                    if share >= 1.0 {
                        lit.push(cap(1.0, self.color_at(1.0)));
                    }
                    // The run is strokes only, each joined to the one before inside its own path (three points: the
                    // previous step, its start, its end; the stroker's join fills the seam) and no round-joint quads
                    // between them. GPUI orders each primitive after what it overlaps, so a joint quad between two
                    // strokes split the run into ~70 path batches, each a rasterization pass and a restart of the
                    // frame's main pass (the 12.5 ms raster at p50). Strokes alone are one batch.
                    let s = self.steps(0.0, share);
                    for (k, pair) in s.windows(2).enumerate() {
                        let mut points = Vec::with_capacity(3);
                        if k > 0 {
                            points.push(self.point(ArcGauge::angle(s[k - 1]), w, h));
                        }
                        points.push(self.point(ArcGauge::angle(pair[0]), w, h));
                        points.push(self.point(ArcGauge::angle(pair[1]), w, h));
                        lit.push(Figure::Line {
                            points,
                            width: self.width,
                            color: self.color_at(pair[1]),
                            dashed: false,
                        });
                    }
                }
                // the knob: a pale bar across the stroke at the value
                let a = ArcGauge::angle(share).to_radians();
                let (kx, ky) = self.point(ArcGauge::angle(share), w, h);
                let (dx, dy) = (a.cos() * (self.width * 0.75), a.sin() * (self.width * 0.75));
                lit.push(Figure::Line {
                    points: vec![(kx - dx, ky - dy), (kx + dx, ky + dy)],
                    width: (self.width * 0.45).max(3.0),
                    color: self.knob,
                    dashed: false,
                });
                if look == PaintMode::Crt {
                    let mut out = track;
                    out.extend(look::crt(lit, w, h));
                    return out;
                }
                if self.glow > 0.0 && !self.fx.is_gpu() {
                    // The painted halo: a widened, faint copy of every lit stroke under the run (the dear one).
                    let halo = crate::chart::fx::glow(&lit, 3.0, 0.22 * self.glow.min(1.0), w, h);
                    track.extend(halo);
                }
                track.extend(lit);
                track
            }
            PaintMode::Dither | PaintMode::Pixel => {
                let cell = if look == PaintMode::Pixel {
                    look::PIXEL
                } else {
                    look::DITHER_CELL
                };
                let (cx, cy, r) = self.ring(w, h);
                let reach = look::ring_reach(cell, (cx, cy), r + self.width / 2.0, w);
                self.band_cells(cell, w, h)
                    .into_iter()
                    .filter_map(|(c, t)| {
                        let color = if share > 0.0 && t <= share + 1e-5 {
                            self.color_at(t)
                        } else if look == PaintMode::Pixel {
                            self.track
                        } else if look::dither_lit(0.22, c.mirrored_col(), c.row_index(reach)) {
                            // The unlit grain read by the mirrored column, the same on both sides.
                            with_alpha(self.color_at(t), 0.35)
                        } else {
                            return None;
                        };
                        let gap = if look == PaintMode::Pixel { 1.0 } else { 0.6 };
                        Some(Figure::Rect {
                            x: c.x,
                            y: c.y,
                            w: cell - gap,
                            h: cell - gap,
                            color,
                            radius: 0.0,
                        })
                    })
                    .collect()
            }
            PaintMode::DotMatrix => {
                let (_, _, r) = self.ring(w, h);
                let count = ((r * SWEEP.to_radians()) / look::DOT_PITCH)
                    .floor()
                    .max(2.0) as usize;
                (0..count)
                    .map(|i| {
                        let t = i as f32 / (count - 1) as f32;
                        let (x, y) = self.point(ArcGauge::angle(t), w, h);
                        Figure::Dot {
                            x,
                            y,
                            r: look::DOT_RADIUS * 1.4,
                            color: if t <= share && share > 0.0 {
                                self.color_at(t)
                            } else {
                                with_alpha(self.color_at(t), 0.08)
                            },
                        }
                    })
                    .collect()
            }
            PaintMode::Ascii => {
                let (cols, rows, _, line_h) = look::ascii_grid(w, h, look::ASCII_SIZE);
                if cols < 3 || rows == 0 {
                    return Vec::new();
                }
                let inner = cols - 2;
                let lit = (share * inner as f32).round() as usize;
                let bar = format!("({}{})", "▰".repeat(lit), "▱".repeat(inner - lit));
                let mut out = look::ascii_text(vec![bar], look::ASCII_SIZE, self.color_at(share));
                // The meter centred across the box.
                let x0 = look::Cells::middle(look::AsciiTune::DEFAULT.cell, w, h).x0;
                for shape in &mut out {
                    if let Figure::Text { x, y, .. } = shape {
                        (*x, *y) = (x0, ((rows - 1) / 2) as f32 * line_h);
                    }
                }
                out
            }
        }
    }
}

impl ArcGauge {
    /// The lit run's GPU light: an arc band per stretch between two stops (blur is linear, so the pieces sum to the
    /// whole run's), each running between its ends' colors, and the knob as a bar.
    fn run_light(&self, w: f32, h: f32) -> Option<Light> {
        let share = self.share();
        if share <= 0.0 || self.glow <= 0.0 {
            return None;
        }
        let (cx, cy, r) = self.ring(w, h);
        let pieces = self.stops.len().saturating_sub(1).max(1);
        let mut emitters = Vec::new();
        for k in 0..pieces {
            let (a, b) = (k as f32 / pieces as f32, (k + 1) as f32 / pieces as f32);
            if a >= share {
                break;
            }
            let b = b.min(share);
            emitters.push(Emitter::arc(
                [cx, cy],
                r,
                self.width,
                ArcGauge::angle(a).to_radians(),
                ArcGauge::angle(b).to_radians(),
                [self.color_at(a), self.color_at(b)],
            ));
        }
        let a = ArcGauge::angle(share).to_radians();
        let (kx, ky) = self.point(ArcGauge::angle(share), w, h);
        let (dx, dy) = (a.cos() * (self.width * 0.75), a.sin() * (self.width * 0.75));
        emitters.push(Emitter::segment(
            [kx - dx, ky - dy],
            [kx + dx, ky + dy],
            (self.width * 0.45).max(3.0),
            self.knob,
        ));
        Some(Light::new(emitters, ARC_BLOOM.times(self.glow.min(1.0))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn arc(v: f32) -> ArcGauge {
        ArcGauge::new(
            v,
            vec![rgb(0xef4444), rgb(0xeab308), rgb(0x34d399)],
            rgb(0x2a2d33),
        )
    }

    #[test]
    fn the_arc_runs_over_the_top_from_lower_left_to_lower_right() {
        let g = arc(0.5);
        let (w, h) = (200.0, 120.0);
        let (sx, sy) = g.point(ArcGauge::angle(0.0), w, h);
        let (mx, my) = g.point(ArcGauge::angle(0.5), w, h);
        let (ex, ey) = g.point(ArcGauge::angle(1.0), w, h);
        let (_, cy, _) = g.ring(w, h);
        assert!(
            sx < 100.0 && sy > cy,
            "start ({sx}, {sy}) under the centre's height"
        );
        assert!(
            (mx - 100.0).abs() < 1e-3 && my < cy,
            "the middle is straight up ({mx}, {my})"
        );
        assert!(
            ex > 100.0 && ey > cy && (ey - sy).abs() < 1e-3,
            "end ({ex}, {ey}) mirrors the start"
        );
        // the whole arc and its stroke fit the box
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let (x, y) = g.point(ArcGauge::angle(t), w, h);
            assert!(
                x >= g.width / 2.0 - 1e-3 && x <= w - g.width / 2.0 + 1e-3,
                "x {x}"
            );
            assert!(
                y >= g.width / 2.0 - 1e-3 && y <= h - g.width / 2.0 + 1e-3,
                "y {y}"
            );
        }
    }

    #[test]
    fn the_color_sweeps_through_the_stops() {
        let g = arc(1.0);
        assert_eq!(g.color_at(0.0), rgb(0xef4444));
        assert_eq!(g.color_at(0.5), rgb(0xeab308));
        assert_eq!(g.color_at(1.0), rgb(0x34d399));
        let q = g.color_at(0.25);
        assert!(q.r < 0.94 && q.r > 0.9 && q.g > 0.27 && q.g < 0.71, "{q:?}");
        assert_eq!(
            ArcGauge::new(0.3, vec![], rgb(0x111111)).color_at(0.4),
            rgb(0x111111)
        );
    }

    #[test]
    fn flat_draws_the_track_past_the_value_and_a_knob_at_it() {
        let shapes = arc(0.93).shapes(PaintMode::Flat, 200.0, 120.0);
        let Figure::Line { color, points, .. } = &shapes[0] else {
            panic!("the track first")
        };
        assert_eq!(*color, rgb(0x2a2d33));
        assert!(points.len() >= 2);
        let Some(Figure::Line {
            points: knob,
            width,
            ..
        }) = shapes.last()
        else {
            panic!("a knob last")
        };
        assert_eq!(knob.len(), 2);
        assert!(*width >= 3.0);
        // nothing lit for an empty gauge but the knob at the start
        let empty = arc(0.0).shapes(PaintMode::Flat, 200.0, 120.0);
        // The track, its two round ends (the start used to be square) and the knob.
        assert_eq!(empty.len(), 4, "track, its two rounded ends, the knob");
        assert_eq!(arc(f32::NAN).share(), 0.0);
    }

    #[test]
    fn both_ends_of_the_arc_are_round_in_the_colour_beside_them() {
        // Flat and CRT round the arc's two ends, each in the colour of the stroke it closes. An empty arc's start was
        // cut square (only the lit run's start was rounded) while its far end was round, and a full arc's far end
        // showed the track's dark cap past the lit run.
        let (red, green, dark) = (rgb(0xef4444), rgb(0x34d399), rgb(0x2a2d33));
        let (w, h) = (200.0, 120.0);
        for (v, first, last) in [(0.0, dark, dark), (0.5, red, dark), (1.0, red, green)] {
            let g = ArcGauge::new(v, vec![red, green], dark);
            for look in [PaintMode::Flat, PaintMode::Crt] {
                let shapes = g.shapes(look, w, h);
                let caps = |share: f32| -> Vec<Rgba> {
                    let (x, y) = g.point(ArcGauge::angle(share), w, h);
                    shapes
                        .iter()
                        .filter_map(|s| match s {
                            Figure::Dot {
                                x: dx,
                                y: dy,
                                r,
                                color,
                            } if (dx - x).abs() < 1e-3
                                && (dy - y).abs() < 1e-3
                                && (*r - g.width / 2.0).abs() < 1e-3 =>
                            {
                                Some(*color)
                            }
                            _ => None,
                        })
                        .collect()
                };
                assert_eq!(caps(0.0), vec![first], "{look:?} at {v}: the start's cap");
                assert_eq!(caps(1.0), vec![last], "{look:?} at {v}: the far end's cap");
            }
        }
    }

    #[test]
    fn the_lit_runs_strokes_are_painted_one_after_another() {
        // A path after an overlapping quad starts a new path batch (a rasterization pass and a main-pass restart each);
        // the run's strokes must be consecutive so the renderer draws them as one batch.
        for look in [PaintMode::Flat, PaintMode::Crt] {
            let shapes = arc(0.93).width(16.0).shapes(look, 250.0, 150.0);
            let wide: Vec<usize> = shapes
                .iter()
                .enumerate()
                // past the track (its line and its rounded end come first)
                .skip(2)
                .filter(|(_, s)| {
                    matches!(s, Figure::Line { width, points, .. } if (*width - 16.0).abs() < 1e-3 && points.len() >= 2)
                })
                .map(|(i, _)| i)
                .collect();
            assert!(wide.len() > 60, "{look:?}: {}", wide.len());
            let lines_between = shapes[wide[0]..=wide[wide.len() - 1]]
                .iter()
                .all(|s| matches!(s, Figure::Line { .. }));
            assert!(lines_between, "{look:?}: a quad between the run's strokes");
            // and no joint quads after them: GPUI orders a quad after the strokes it overlaps, between later ones
            let joints = shapes
                .iter()
                .filter(|s| matches!(s, Figure::Dot { r, .. } if (*r - 8.0).abs() < 1e-3))
                .count();
            assert!(
                joints <= 2,
                "{look:?}: {joints} round joints (the run's start and the track's end only)"
            );
        }
    }

    #[test]
    fn the_runs_gpu_halo_is_a_band_per_stretch_and_the_knob() {
        let g = arc(0.93).width(16.0).glow(1.0, GlowPath::Gpu);
        let plain = arc(0.93).width(16.0).shapes(PaintMode::Flat, 250.0, 150.0);
        assert_eq!(
            g.shapes(PaintMode::Flat, 250.0, 150.0),
            plain,
            "no painted halo on the GPU"
        );
        if cfg!(target_os = "macos") {
            let light = g.light(PaintMode::Flat, 250.0, 150.0).expect("a light");
            assert_eq!(light.emitters.len(), 3, "two stretches and the knob");
            let half = arc(0.4)
                .glow(1.0, GlowPath::Gpu)
                .light(PaintMode::Flat, 250.0, 150.0)
                .expect("a light");
            assert_eq!(
                half.emitters.len(),
                2,
                "under the middle stop: one stretch and the knob"
            );
        }
        assert!(arc(0.0)
            .glow(1.0, GlowPath::Gpu)
            .light(PaintMode::Flat, 250.0, 150.0)
            .is_none());
        assert!(
            arc(0.5).light(PaintMode::Flat, 250.0, 150.0).is_none(),
            "no glow asked"
        );
        // Painted, the halo is a widened copy of every stroke (the dearer way).
        let painted = arc(0.93).width(16.0).glow(1.0, GlowPath::Painted).shapes(
            PaintMode::Flat,
            250.0,
            150.0,
        );
        assert!(
            painted.len() > plain.len() + 100,
            "{} vs {}",
            painted.len(),
            plain.len()
        );
    }

    #[test]
    fn every_look_draws_something_inside_the_box() {
        for look in PaintMode::ALL {
            let shapes = arc(0.62).shapes(look, 160.0, 100.0);
            assert!(!shapes.is_empty(), "{look:?}");
        }
        let lit = arc(0.5)
            .shapes(PaintMode::DotMatrix, 200.0, 120.0)
            .iter()
            .filter(|s| matches!(s, Figure::Dot { color, .. } if color.a > 0.5))
            .count();
        let all = arc(0.5).shapes(PaintMode::DotMatrix, 200.0, 120.0).len();
        assert!(
            (lit as f32 / all as f32 - 0.5).abs() < 0.08,
            "{lit} of {all}"
        );
    }
}
