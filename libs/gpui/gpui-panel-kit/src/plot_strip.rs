//! Secondary instruments for the narrow space below a dial.
use super::*;

fn bands(values: &[f64]) -> Vec<f32> {
    let sum: f64 = values.iter().map(|v| v.max(0.)).sum();
    values
        .iter()
        .map(|v| {
            if sum > 0. {
                unit((v.max(0.) / sum) as f32)
            } else {
                0.
            }
        })
        .collect()
}

impl ReadingBoard<'_> {
    /// Continuous weights, not rounded to whole counts.
    pub fn split<const N: usize>(
        &mut self,
        id: &str,
        values: &[f64; N],
        colors: &[Rgba; N],
    ) -> impl IntoElement + use<N> {
        self.meter(id, bands(values), colors.to_vec(), false)
            .w_full()
            .h(px(10.))
    }

    /// Discrete rail. The caller supplies the color at each step, including
    /// any threshold transitions; an unknown level extinguishes it immediately.
    pub fn rail(
        &mut self,
        id: &str,
        level: Option<f32>,
        colors: Vec<Rgba>,
    ) -> impl IntoElement + use<> {
        let key = self.instance(id);
        let motion = travel(
            &key,
            &[level.map_or(0., unit)],
            level.and(self.now),
            self.w,
            self.app,
        );
        let t = self.t;
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let n = colors.len() as f32;
                let pitch = f32::from(b.size.width) / n.max(1.);
                let width = (pitch - 2.).max(pitch * 0.65);
                let lit = (motion.levels[0] * n).round() as usize;
                for (i, &ink) in colors.iter().enumerate() {
                    let x = i as f32 * pitch;
                    let face = rect(b.origin, x, 0., width, 8.);
                    let color = if i >= lit {
                        t.line
                    } else if i + 1 == lit {
                        mix(ink, t.strong, 0.54)
                    } else {
                        ink
                    };
                    w.paint_quad(
                        fill(face, glass(color, mix(color, t.sunken, 0.46))).corner_radii(px(1.5)),
                    );
                    if i + 1 == lit {
                        spark(
                            w,
                            at(b.origin, x + width / 2., 4.),
                            2.2,
                            ink,
                            t.strong,
                            (motion.phase * std::f32::consts::PI).sin(),
                        );
                    }
                }
            },
        )
        .size_full()
    }

    /// Two reads on one scale. The light travels along the interval, never
    /// beyond it, and a lone reading does not imply a second measurement.
    pub fn interval(
        &mut self,
        id: &str,
        start: Option<f32>,
        end: Option<f32>,
    ) -> impl IntoElement + use<> {
        let key = self.instance(id);
        let pose = travel(
            &key,
            &[start.map_or(-1., unit), end.map_or(-1., unit)],
            self.now,
            self.w,
            self.app,
        );
        let t = self.t;
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let width = f32::from(b.size.width);
                if width < 12. {
                    return;
                }
                let o = b.origin;
                w.paint_quad(fill(rect(o, 0., 8.5, width, 1.), t.line));
                let x = |v| 5. + (width - 10.) * unit(v);
                let a = start.map(x);
                let z = end.map(x);
                if let (Some(a), Some(z)) = (a, z) {
                    let bar = rect(o, a.min(z), 6., (z - a).abs(), 6.);
                    w.paint_quad(fill(bar, glass(t.accent, t.info)).corner_radii(px(3.)));
                    let u = pose.phase;
                    spark(
                        w,
                        at(o, a + (z - a) * u, 9.),
                        3.,
                        t.info,
                        t.strong,
                        (u * std::f32::consts::PI).sin(),
                    );
                }
                if let Some(z) = z {
                    w.paint_quad(fill(rect(o, z - 1., 2., 2., 14.), t.soft).corner_radii(px(1.)));
                }
                if let Some(a) = a {
                    let p = at(o, a, 9.);
                    dot(w, p, 5., t.accent);
                    dot(w, p, 2., t.strong);
                }
            },
        )
        .w_full()
        .h(px(18.))
    }
}

#[test]
fn fractional_bands_do_not_light_a_missing_category() {
    assert_eq!(bands(&[0.25, 0., 0.75]), [0.25, 0., 0.75]);
    assert_eq!(bands(&[0., -1., f64::NAN]), [0.; 3]);
}
