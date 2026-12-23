//! Fixed-size lighting details inside the meter. No history buffer:
//! the bar and its ballistic peak already encode a syllable's decay.
use gpui::{
    fill, linear_color_stop, linear_gradient, point, px, size, Bounds, Pixels, Rgba, Window,
};

fn light(c: Rgba, gain: f32, white: f32) -> Rgba {
    let channel = |x: f32| (x * gain).min(1.) * (1. - white) + white;
    Rgba {
        r: channel(c.r),
        g: channel(c.g),
        b: channel(c.b),
        ..c
    }
}

pub(super) fn cell(window: &mut Window, rect: Bounds<Pixels>, ink: Rgba, lit: bool, scale: f32) {
    let radius = rect.size.width.min(rect.size.height) * 0.27;
    if !lit {
        window.paint_quad(
            fill(
                rect,
                Rgba {
                    a: ink.a * 0.53,
                    ..ink
                },
            )
            .corner_radii(radius),
        );
        return;
    }
    let face = linear_gradient(
        157.,
        linear_color_stop(light(ink, 1.18, 0.19), 0.),
        linear_color_stop(light(ink, 0.68, 0.), 1.),
    );
    window.paint_quad(fill(rect, face).corner_radii(radius));
    if rect.size.height >= px(5. * scale) && rect.size.width >= px(4. * scale) {
        let edge = Bounds::new(
            rect.origin + point(radius * 0.7, px(0.)),
            size(rect.size.width - radius * 1.4, px(scale)),
        );
        window.paint_quad(fill(edge, light(ink, 1., 0.63)).corner_radii(px(scale * 0.5)));
    }
}

pub(super) fn peak(
    window: &mut Window,
    column: Bounds<Pixels>,
    bar: f32,
    cap: f32,
    ink: Rgba,
    scale: f32,
) {
    let width = column.size.width;
    let h = column.size.height;
    let y = column.bottom() - h * cap;
    let depth = h * (cap - bar).max(0.);
    let alpha = |gain: f32| Rgba {
        a: gain * ink.a,
        ..ink
    };
    if depth > px(0.) {
        let tail = linear_gradient(
            180.,
            linear_color_stop(alpha(0.54), 0.),
            linear_color_stop(alpha(0.), 1.),
        );
        let rect = Bounds::new(
            point(column.left() + width * 0.18, y),
            size(width * 0.64, depth),
        );
        window.paint_quad(fill(rect, tail).corner_radii(width * 0.15));
    }
    // Concentric shoulders let the glow die before the column's boundary.
    // The thin center line stays on the measured cap, even at full scale.
    for (span, height, color) in [
        (1., 12., alpha(0.14)),
        (0.94, 6., alpha(0.36)),
        (0.84, 2.4, light(ink, 1., 0.87)),
    ] {
        let r = px(scale * height * 0.5);
        let top = (y - r).max(column.top());
        let bottom = (y + r).min(column.bottom());
        let rect = Bounds::new(
            point(column.left() + width * ((1. - span) * 0.5), top),
            size(width * span, bottom - top),
        );
        window.paint_quad(fill(rect, color).corner_radii(r.min(width * 0.4)));
    }
}
