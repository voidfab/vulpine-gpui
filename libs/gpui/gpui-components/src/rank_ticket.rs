//! A temporary lane for one keyed row during a sort. The origin stays
//! pinned until the moving ticket has reached its new row.

use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, px, size, Bounds, Div,
    ParentElement, Rgba, SharedString, Styled,
};

use crate::{
    look::with_alpha,
    theme::{ink, Tone},
};

/// All vertical coordinates are in row pitches. Lane and count refer to
/// the visible slice, never to indices in an unbounded backing store.
#[derive(Clone, Copy)]
pub struct RankTicket {
    pub lane: usize,
    pub count: usize,
    pub origin: f32,
    pub slot: f32,
    pub fold: f32,
    pub color: Rgba,
}

impl RankTicket {
    pub fn center(self, width: f32, margin: f32) -> f32 {
        let pitch = width / self.count.max(1) as f32;
        margin + ((self.lane as f32 + 0.5) * pitch - margin) * self.fold
    }

    /// A compact nameplate with a tether to its former slot. Attach to the
    /// list, not to a fading row, so crossing rows cannot hide the names.
    pub fn view(
        self,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        width: f32,
        k: f32,
    ) -> Div {
        let x = self.center(width, 41.);
        let y = 19. + 42. * self.slot;
        let h = (self.origin - self.slot) * 42. * k;
        let color = self.color;
        let f = self.fold;
        let w = 68_f32.min(width / self.count.max(1) as f32 - 4.).max(1.);
        let tether = canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                let a = b.center();
                let pin = a + point(px(0.), px(h));
                let top = pin.y.min(a.y);
                if h.abs() < 1. {
                    return;
                }
                for (thickness, alpha) in [(20., 0.09), (8., 0.22), (2., 1.)] {
                    let thickness = px(thickness * k);
                    let rect = Bounds::new(
                        point(a.x - thickness * 0.5, top),
                        size(thickness, px(h.abs())),
                    );
                    let ramp = linear_gradient(
                        if h < 0. { 0. } else { 180. },
                        linear_color_stop(with_alpha(color, alpha * f), 0.),
                        linear_color_stop(with_alpha(color, 0.2 * alpha * f), 1.),
                    );
                    window.paint_quad(fill(rect, ramp).corner_radii(thickness * 0.5));
                }
                // A notch for each full row crossed, excluding the origin.
                let pitch = 42. * k;
                if pitch > 0. {
                    for i in 1..=((h.abs() / pitch).ceil() as usize).min(64) {
                        let delta = i as f32 * pitch;
                        if delta >= h.abs() - 12. * k {
                            break;
                        }
                        let y = pin.y - px(delta * h.signum());
                        let tick =
                            Bounds::new(point(a.x - px(5. * k), y), size(px(10. * k), px(k)));
                        window.paint_quad(fill(tick, with_alpha(color, 0.9 * f)));
                    }
                }
                for (r, a) in [(6., 0.18), (3., 0.85)] {
                    let r = px(r * k);
                    let dot = Bounds::new(pin - point(r, r), size(r * 2., r * 2.));
                    window.paint_quad(fill(dot, with_alpha(color, a * f)).corner_radii(r));
                }
            },
        )
        .absolute()
        .inset_0();
        div()
            .absolute()
            .left(px((x - w * 0.5) * k))
            .top(px((y - 18.) * k))
            .w(px(w * k))
            .h(px(36. * k))
            .child(tether)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .rounded(px(6. * k))
                    .border_1()
                    .border_color(with_alpha(color, f * 0.9))
                    .bg(crate::theme::rgb(crate::theme::SLATE_950))
                    .text_size(px(13. * k))
                    .line_height(px(15. * k))
                    .text_color(ink(Tone::Strong))
                    .child(label.into())
                    .child(
                        div()
                            .text_size(px(11. * k))
                            .line_height(px(13. * k))
                            .text_color(color)
                            .child(value.into()),
                    ),
            )
    }
}
