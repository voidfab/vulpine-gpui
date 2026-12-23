use super::*;
use gpui::{linear_color_stop, linear_gradient};

pub(super) struct Lens {
    pub center: Point<Pixels>,
    pub radius: f32,
    pub tones: Tones,
}

impl Lens {
    // Thin rays all meet at the origin and burn the center white. A
    // continuous fan instead puts the light at the rim, behind the marks.
    fn fan(&self, w: &mut Window, a: f32, z: f32, ink: Rgba, gain: f32) {
        if z <= a {
            return;
        }
        let mut path = PathBuilder::fill();
        path.move_to(self.center);
        for p in arc(self.center, self.radius, a, z) {
            path.line_to(p);
        }
        path.close();
        if let Ok(path) = path.build() {
            w.paint_path(
                path,
                linear_gradient(
                    (a + z).to_degrees() * 0.5 + 90.,
                    linear_color_stop(alpha(ink, gain * 0.05), 0.),
                    linear_color_stop(alpha(ink, gain), 1.),
                ),
            );
        }
    }

    pub fn glass(&self, w: &mut Window, scope: &RadarScope, palette: &[Rgba; 6]) {
        let Self {
            center: c,
            radius: r,
            tones: t,
        } = *self;
        let n = scope.sectors.len().max(1);
        let span = TAU / n as f32;
        dot(w, c, r + 8., t.line);
        dot(w, c, r + 7., t.sunken);
        for (i, (_, heard)) in scope.sectors.iter().enumerate() {
            let a = TOP + i as f32 * span;
            let z = a + span;
            let color = palette[i % palette.len()];
            let gap = 0.032f32.min(span * 0.1);
            if *heard {
                self.fan(w, a, z, color, 0.19);
            }
            if n > 1 {
                beam(w, [c, polar(c, a, r)], 1., t.edge);
            }
            for (radius, width, opacity) in
                [(r + 3., 7., 0.17), (r + 4., 2.6, 0.92), (r + 6., 0.7, 0.7)]
            {
                beam(
                    w,
                    arc(c, radius, a + gap, z - gap),
                    width,
                    alpha(color, if *heard { opacity } else { opacity * 0.16 }),
                );
            }
        }
        // Etched rings use the same inverse scale as the actual contacts.
        for i in 0..=10 {
            let radius = r * reach(i as f64 / 10.);
            beam(w, arc(c, radius, 0., TAU), 0.65, alpha(t.soft, 0.16));
        }
        for score in scope.thresholds {
            let radius = r * reach(score);
            beam(w, arc(c, radius, 0., TAU), 1., alpha(t.info, 0.55));
            for i in 0..24 {
                dot(
                    w,
                    polar(c, i as f32 * TAU / 24., radius),
                    1.,
                    alpha(t.strong, 0.61),
                );
            }
        }
        for i in 0..120 {
            let a = TOP + TAU * i as f32 / 120.;
            let (notch, width, opacity) = if i % 10 == 0 {
                (9., 1.8, 0.86)
            } else if i % 5 == 0 {
                (6., 1., 0.65)
            } else {
                (3., 1., 0.33)
            };
            beam(
                w,
                [polar(c, a, r - notch), polar(c, a, r)],
                width,
                alpha(t.soft, opacity),
            );
        }
    }

    pub fn sweep(&self, w: &mut Window, head: f32, palette: &[Rgba; 6], sectors: usize) {
        let Self {
            center: c,
            radius: r,
            tones: t,
        } = *self;
        let end = TOP + TAU;
        let sector_ink = |angle: f32| {
            let index = ((angle - TOP) / TAU * sectors as f32) as usize;
            palette[index.min(sectors - 1) % palette.len()]
        };
        // The fan drains past north. Its trailing samples never re-enter
        // the first sector, even when the clock skips a frame.
        for i in 0..20 {
            let a = head - i as f32 * 0.055;
            let gain = (1. - i as f32 / 20.).powi(3);
            self.fan(
                w,
                (a - 0.055).max(TOP),
                a.min(end),
                sector_ink(a),
                gain * 0.68,
            );
            if (TOP..end).contains(&a) {
                dot(w, polar(c, a, r + 4.), 1.65, alpha(t.strong, gain));
            }
        }
        if head < end {
            let color = sector_ink(head);
            let p = polar(c, head, r);
            let gain = ((end - head) * 4.).min(1.);
            for (width, ink) in [
                (6., alpha(color, gain * 0.21)),
                (1.3, alpha(t.strong, gain)),
            ] {
                beam(w, [c, p], width, ink);
            }
            spark(w, p, 2.6, color, t.strong, gain);
        }
    }
}
