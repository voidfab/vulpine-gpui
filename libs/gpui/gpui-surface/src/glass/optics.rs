//! Opt-in optics for hosts that can redraw their backdrop at a second scale.
//! No screen capture or readback: the panel clips that draw before frosting it.
use super::{frosted, Frost};
use gpui::{div, hsla, px, BoxShadow, Div, Hsla, ParentElement, Styled};

/// A point emitter in scene coordinates, with a finite reflection radius.
#[derive(Clone, Copy)]
pub struct ReflectedLight {
    pub center: [f32; 2],
    pub radius: f32,
    pub tint: Hsla,
}

/// The panel in scene points. Its center is the optical axis.
#[derive(Clone, Copy)]
pub struct GlassLens {
    pub origin: [f32; 2],
    pub size: [f32; 2],
    pub zoom: f32,
}

impl GlassLens {
    /// Position of the scene origin inside the lens, before display scaling.
    pub fn offset(self) -> [f32; 2] {
        std::array::from_fn(|i| self.size[i] * 0.5 * (1. - self.zoom) - self.origin[i] * self.zoom)
    }

    /// A clipped enlarged backdrop, one blur pass, inset bevel and local
    /// reflections. The caller supplies the scaled scene without its content.
    pub fn pane(
        self,
        frost: Frost,
        scale: f32,
        scene: Div,
        lights: impl IntoIterator<Item = ReflectedLight>,
    ) -> Div {
        let [x, y] = self.offset();
        let depth = |y, blur, a| {
            BoxShadow::new(px(0.), px(y * scale), hsla(0., 0., 0., a)).blur_radius(px(blur * scale))
        };
        let mut pane = div()
            .relative()
            .overflow_hidden()
            .shadow(vec![depth(12., 26., 0.32), depth(2., 4., 0.25)])
            .child(scene.absolute().left(px(x * scale)).top(px(y * scale)))
            .child(frosted(frost).absolute().inset_0().rounded(px(28. * scale)))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(28. * scale))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(2. * scale), hsla(0., 0., 1., 0.48))
                            .blur_radius(px(4. * scale))
                            .inset(),
                        depth(-5., 12., 0.32).inset(),
                    ]),
            );
        for light in lights {
            let [w, h] = self.size;
            let a = light.center[0] - self.origin[0];
            let b = light.center[1] - self.origin[1];
            let reach = light.radius * 1.7;
            if reach <= 0. {
                continue;
            }
            for (horizontal, along, dist, side, len) in [
                (true, a, b, 0., w),
                (true, a, h - b, h, w),
                (false, b, a, 0., h),
                (false, b, w - a, w, h),
            ] {
                let distance = dist.hypot(along - along.clamp(0., len));
                if distance >= reach {
                    continue;
                }
                let gain = (1. - distance / reach).powi(2);
                for (radius, thick, opacity) in [
                    (0.86, 18., 0.09),
                    (0.62, 8., 0.15),
                    (0.45, 3., 0.46),
                    (0.22, 1.5, 0.96),
                ] {
                    let span = radius * reach;
                    let (x, y, width, height) = if horizontal {
                        (along - span, side - thick, 2. * span, 2. * thick)
                    } else {
                        (side - thick, along - span, 2. * thick, 2. * span)
                    };
                    pane = pane.child(
                        div()
                            .absolute()
                            .left(px(x * scale))
                            .top(px(y * scale))
                            .w(px(width * scale))
                            .h(px(height * scale))
                            .rounded_full()
                            .bg(Hsla {
                                a: opacity * gain * light.tint.a,
                                ..light.tint
                            }),
                    );
                }
            }
        }
        pane
    }
}
