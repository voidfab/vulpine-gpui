use std::f32::consts::TAU;

use gpui::{rgb, Rgba};
use vulpine_gpui_components::look::{with_alpha, ASCII_ADVANCE, ASCII_LINE};

use super::super::fit;
use super::{mix, unit, Figure, Plate, Rect};

impl Plate {
    pub(super) fn paint(&self, ink: Rgba, labels: bool, out: &mut Vec<Figure>) {
        let r = self.tile.rect.inset(2.);
        if r.w < 2. || r.h < 2. || self.tile.alpha <= 0. {
            return;
        }
        let item = &self.tile.item;
        let alpha = self.tile.alpha * item.color.a;
        let light = self.light;
        let tint = mix(item.color, ink, 0.29 + 0.32 * light);
        let depth = mix(rgb(0x040913), item.color, 0.18 + 0.32 * unit(item.level));
        let radius = (r.w.min(r.h) * 0.18).min(11.);
        let panel = |r: Rect, radius, color| Figure::Rect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius,
            color,
        };
        out.push(panel(
            r,
            radius,
            with_alpha(tint, alpha * (0.56 + 0.42 * light)),
        ));
        out.push(panel(
            r.inset(0.8),
            (radius - 0.8).max(0.),
            with_alpha(depth, alpha),
        ));
        if r.w < 32. || r.h < 18. {
            return;
        }
        out.push(Figure::Rect {
            x: r.x + radius,
            y: r.y,
            w: r.w - 2. * radius,
            h: 0.5,
            radius: 0.,
            color: with_alpha(ink, alpha * (0.28 + 0.4 * light)),
        });

        let pad = (r.w.min(r.h) * 0.09).clamp(6., 20.);
        let name_size = (r.w * 0.075).clamp(11., 16.);
        let columns = ((r.w - 2. * pad) / (name_size * ASCII_ADVANCE)) as usize;
        let mut top = r.y + pad;
        if labels && columns >= 3 && r.h >= pad + name_size * ASCII_LINE + 3. {
            out.push(Figure::Text {
                x: r.x + pad,
                y: top,
                text: fit(&item.label, columns),
                size: name_size,
                color: with_alpha(ink, ink.a * self.tile.alpha),
            });
            top += name_size * ASCII_LINE + 3.;
            // Never truncate the unit or display a synthetic intermediate measurement.
            let count = item.detail.chars().count().max(1) as f32;
            let size = ((r.w - 2. * pad) / (count * ASCII_ADVANCE))
                .min(r.h * 0.16)
                .min(36.);
            if !item.detail.is_empty() && size >= 10. && top + size * ASCII_LINE + 3. <= r.y + r.h {
                out.push(Figure::Text {
                    x: r.x + pad,
                    y: top,
                    text: item.detail.clone(),
                    size,
                    color: with_alpha(mix(tint, ink, 0.75), ink.a * self.tile.alpha * self.detail),
                });
                top += size * ASCII_LINE;
            }
        }
        let bottom = r.y + r.h - 6.;
        let height = (bottom - top - 4.).min(r.h * 0.61);
        if height >= 12. && r.w >= 48. {
            self.contours(
                Rect {
                    x: r.x + 6.,
                    y: bottom - height,
                    w: r.w - 12.,
                    h: height,
                },
                tint,
                alpha,
                out,
            );
        }
    }

    fn contours(&self, field: Rect, tint: Rgba, alpha: f32, out: &mut Vec<Figure>) {
        // A fixed phase per key, independent of rank, slot and process hash seed.
        let seed = self
            .tile
            .item
            .key
            .bytes()
            .fold(0_u32, |s, b| s.wrapping_mul(31).wrapping_add(u32::from(b)));
        let phase = (seed % 257) as f32 * TAU / 257.;
        let rows = (field.h / 6.).clamp(3., 21.) as usize;
        let steps = (field.w / 6.).clamp(16., 72.) as usize;
        for row in 0..rows {
            let v = row as f32 / (rows - 1) as f32;
            let points = (0..=steps)
                .map(|i| {
                    let u = i as f32 / steps as f32;
                    let angle = u * TAU + phase + self.light * 0.68;
                    let wave =
                        (angle + v * 2.4).sin() * 0.21 + (angle * 1.8 - v * 1.7).sin() * 0.10;
                    let y = 0.35 + 0.61 * v + (1. - v) * wave;
                    (field.x + u * field.w, field.y + y * field.h)
                })
                .collect::<Vec<_>>();
            let stroke = |points, width, k| Figure::Line {
                points,
                width,
                dashed: false,
                color: with_alpha(tint, alpha * k),
            };
            if row == 0 {
                out.push(stroke(points.clone(), 6., 0.10 + 0.14 * self.light));
                out.push(stroke(points, 1.5, 0.88));
            } else {
                out.push(stroke(
                    points,
                    0.9,
                    (0.58 + 0.29 * self.light) * (1. - v * 0.86),
                ));
            }
        }
    }
}
