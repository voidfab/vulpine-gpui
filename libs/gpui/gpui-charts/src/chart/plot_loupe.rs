//! In a table the usual tooltip can hide the entire signal. Dock a precision
//! view just outside the cell and re-query the pyramid at the new resolution.
use super::Overlay;
use gpui::{
    anchored, canvas, deferred, div, point, px, Anchor, Bounds, IntoElement, ParentElement, Pixels,
    Rgba, Styled,
};
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_components::theme;
use vulpine_gpui_looks::paint::PaintMode;

const WIDTH: f32 = 222.;

fn detail((lo, hi): (f64, f64), x: f64) -> (f64, f64) {
    let span = (hi - lo) * 0.25;
    let left = (x - span * 0.5).clamp(lo, hi - span);
    (left, left + span)
}

fn trace(out: &mut Vec<Figure>, points: Vec<(f32, f32)>, color: Rgba, h: f32) {
    let Some(&(left, _)) = points.first() else {
        return;
    };
    if points.len() == 1 {
        out.push(Figure::Dot {
            x: left,
            y: points[0].1,
            r: 1.75,
            color,
        });
        return;
    }
    let right = points[points.len() - 1].0;
    let mut area = Vec::with_capacity(points.len() + 2);
    area.push((left, h));
    area.extend_from_slice(&points);
    area.push((right, h));
    out.push(Figure::Area {
        points: area,
        color: with_alpha(color, 0.09 * color.a),
    });
    for (width, gain) in [(7., 0.07), (3.5, 0.17), (1.5, 1.)] {
        out.push(Figure::Line {
            points: points.clone(),
            width,
            color: with_alpha(color, gain * color.a),
            dashed: false,
        });
    }
}

pub(super) fn readout(
    overlay: &Overlay,
    cell: Bounds<Pixels>,
    text: String,
    sample: (f64, f32),
) -> impl IntoElement + use<> {
    let ink = overlay.ink;
    let accent = overlay.lines.first().map_or(ink.crosshair, |l| l.color);
    let span = detail(overlay.shown, sample.0);
    let mut plot = overlay.strokes(span, WIDTH - 20.);
    for guide in &mut plot.guides {
        if let crate::plot::Guide::X(x, _) = guide {
            *x -= (span.0 - overlay.shown.0) as f32;
        }
    }
    plot.guides.retain(|guide| match guide {
        crate::plot::Guide::X(x, _) => (plot.x.0..=plot.x.1).contains(x),
        crate::plot::Guide::Y(_, _) => true,
    });
    let graph = canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let (x, y) = plot.to_px(((sample.0 - span.0) as f32, sample.1), w, h);
            let mut out = Vec::new();
            for i in 1..8 {
                let at = w * i as f32 / 8.;
                out.push(Figure::Line {
                    points: vec![(at, 0.), (at, h)],
                    width: 0.75,
                    color: with_alpha(ink.crosshair, 0.095),
                    dashed: false,
                });
            }
            for series in std::mem::take(&mut plot.series) {
                let points = series.points.iter().map(|p| plot.to_px(*p, w, h)).collect();
                trace(&mut out, points, series.color, h);
            }
            out.extend(plot.run_shapes(PaintMode::Flat, w, h));
            out.push(Figure::Line {
                points: vec![(x, 0.), (x, h)],
                width: 1.,
                color: with_alpha(ink.crosshair, 0.68),
                dashed: false,
            });
            for (r, color) in [
                (8., with_alpha(accent, 0.17)),
                (4.5, ink.tooltip_ground),
                (3.5, accent),
                (1.75, ink.crosshair),
            ] {
                out.push(Figure::Dot { x, y, r, color });
            }
            let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            look::paint(&out, origin, window, cx);
        },
    )
    .w_full()
    .h(px(44.));
    let panel = div()
        .flex()
        .flex_col()
        .w(px(WIDTH))
        .rounded(px(9.))
        .border_1()
        .border_color(with_alpha(accent, 0.65))
        .shadow_sm()
        .bg(ink.tooltip_ground)
        .p(px(9.))
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(ink.tooltip_text)
                .font_family(theme::MONO)
                .text_size(px(12.))
                .child(div().w(px(3.)).h(px(12.)).rounded(px(1.5)).bg(accent))
                .child(text),
        )
        .child(graph);
    // The attachment flips below the row near the top of the window.
    deferred(
        anchored()
            .anchor(Anchor::BottomLeft)
            .attach(cell, Anchor::TopLeft)
            .offset(point((cell.size.width - px(WIDTH)) * 0.5, px(-8.)))
            .child(panel),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loupe_keeps_the_selected_reading_at_either_edge() {
        assert_eq!(detail((20., 100.), 20.), (20., 40.));
        assert_eq!(detail((20., 100.), 60.), (50., 70.));
        assert_eq!(detail((20., 100.), 100.), (80., 100.));
        assert_eq!(detail((20., 20.), 20.), (20., 20.));
    }
}
