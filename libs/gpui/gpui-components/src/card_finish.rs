//! Light on the bevel and a variable-depth foot. Neither moves the region or its children.

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, outline, point, px, rgba, size, App,
    BorderStyle, Bounds, BoxShadow, ContentMask, ElementId, Entity, InteractiveElement,
    MouseButton, ParentElement, Pixels, Rgba, StatefulInteractiveElement, Styled, Window,
};
use vulpine_gpui_motion::{Spring, SpringConfig};

use super::{Card, Node};
use crate::presence;

/// Opt in per card. Use lift only where there is an action; no click handler or tab stop is added.
#[derive(Default, Clone, Copy, Debug)]
pub struct CardBevel {
    /// Light caught in the inside of the frame, in the host's accent.
    pub rim: Option<Rgba>,
    /// Vary the plate's depth on hover and left-button contact.
    pub lift: bool,
}

#[derive(Default)]
struct Contact {
    over: bool,
    down: bool,
    spring: Option<Spring>,
}

impl Contact {
    fn depth(&mut self, now: f64, still: bool) -> (f32, bool) {
        let target = if !self.over {
            0.
        } else if self.down {
            -1.
        } else {
            1.
        };
        let spring = self
            .spring
            .get_or_insert_with(|| Spring::new(0., 0., 0., response(0.), now));
        if still {
            *spring = Spring::new(target, target, 0., response(target), now);
        } else if spring.target() != target {
            spring.retarget_with(target, response(target), now);
        }
        if spring.is_settled(now) {
            (target as f32, false)
        } else {
            (spring.position(now) as f32, true)
        }
    }
}

fn response(target: f64) -> SpringConfig {
    // A fast, damped contact and a small rebound when the load comes off.
    let (period, damping) = if target < 0. {
        (0.115, 1.)
    } else {
        (0.28, 0.69)
    };
    SpringConfig::from_response(period, damping).with_rest(0.002, 0.04)
}

#[test]
fn spark_lift_retargets_at_the_visible_depth_and_reduced_motion_stops_it() {
    let mut c = Contact {
        over: true,
        ..Contact::default()
    };
    assert_eq!(c.depth(1., false), (0., true));
    let midway = c.depth(1.05, false);
    assert!((0.1..0.9).contains(&midway.0));
    c.down = true;
    assert_eq!(c.depth(1.05, false), midway);
    let sinking = c.depth(1.1, false);
    assert!(sinking.0 < 0.);
    c.down = false;
    assert_eq!(c.depth(1.1, false), sinking);
    assert_eq!(c.depth(1.11, true), (1., false));
    assert_eq!(c.depth(1.12, false), (1., false));
}

fn contact(state: &Entity<Contact>, cx: &mut App, over: bool, down: bool) {
    let old = state.read(cx);
    if (old.over, old.down) != (over, down) {
        state.update(cx, |c, cx| {
            c.over = over;
            c.down = down;
            cx.notify();
        });
    }
}

impl Card {
    /// Finish the card in place. Keep its ID stable across draws, including when actions change.
    pub fn finish(self, finish: CardBevel, window: &mut Window, cx: &mut App) -> Node {
        if !finish.lift && finish.rim.is_none() {
            return self.into_node();
        }
        let id = ElementId::Name(format!("{:?}-contact", self.id).into());
        let corner = self.tone.corner();
        let ground = self.tone.ground();
        let state = window.use_keyed_state(id, cx, |_, _| Contact::default());
        let hovered = state.read(cx).over;
        let hover = state.clone();
        let exit = state.clone();
        let mut node = self
            .into_node()
            .on_hover(move |over, _, cx| contact(&hover, cx, *over, *over && hover.read(cx).down))
            .on_mouse_exit(move |_, _, cx| contact(&exit, cx, false, false));
        if finish.lift {
            let down = state.clone();
            let up = state.clone();
            let outside = state.clone();
            node = node
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    contact(&down, cx, true, true)
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    contact(&up, cx, true, false)
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    contact(&outside, cx, false, false)
                });
            let still = presence::lands_at_once(cx);
            let (depth, moving) = state.update(cx, |c, _| c.depth(presence::clock_secs(), still));
            if moving {
                presence::ask_frame(window);
            }
            node = plate(node, ground, depth);
        }
        if let Some(ink) = finish.rim {
            // No clock for the reflection. Only movement *inside* this card invalidates the view.
            node = node.on_mouse_move(move |_, _, cx| {
                state.update(cx, |c, cx| {
                    c.over = true;
                    cx.notify();
                });
            });
            if hovered {
                node = node.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| glint(window, bounds, corner, ink),
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
            }
        }
        node
    }
}

fn alpha(color: Rgba, strength: f32) -> Rgba {
    Rgba {
        a: color.a * strength,
        ..color
    }
}

fn plate(mut node: Node, ground: Option<Rgba>, depth: f32) -> Node {
    let lift = depth.max(0.);
    let pressure = (-depth).max(0.);
    let height = (1. + depth).max(0.);
    let white = rgba(0xffffffff);
    let black = rgba(0x000000ff);
    if let Some(base) = ground {
        let top = base
            .blend(alpha(white, 0.025 + 0.064 * lift))
            .blend(alpha(black, 0.38 * pressure));
        let foot = base.blend(alpha(white, 0.012 * lift + 0.055 * pressure));
        node = node.bg(linear_gradient(
            174.,
            linear_color_stop(top, 0.),
            linear_color_stop(foot, 1.),
        ));
    }
    // A hard reflected edge under the face, then the wider shadow on the desk.
    let shadow =
        |y, blur, color: Rgba| BoxShadow::new(px(0.), px(y), color.into()).blur_radius(px(blur));
    node.shadow(vec![
        shadow(
            height * (3. + 2. * lift),
            3. + 13. * lift,
            alpha(black, 0.35 * height),
        ),
        shadow(height * (1. + 1.4 * lift), 0., alpha(white, 0.055 * height)),
        shadow(-height * 0.5, 0., alpha(white, 0.09 * height)),
        shadow(pressure * 3., 5., alpha(black, 0.55 * pressure)).inset(),
    ])
}

fn pixel(window: &Window) -> Pixels {
    #[cfg(all(feature = "hairline", any(target_os = "macos", target_os = "ios")))]
    return vulpine_gpui_surface::hairline::for_window(window);
    #[cfg(not(all(feature = "hairline", any(target_os = "macos", target_os = "ios"))))]
    px(1. / window.scale_factor())
}

fn glint(window: &mut Window, bounds: Bounds<Pixels>, corner: f32, ink: Rgba) {
    let mouse = window.mouse_position();
    if !bounds.contains(&mouse) {
        return;
    }
    let line = pixel(window);
    let r = px(corner - 1.);
    if bounds.size.width <= r * 2. || bounds.size.height <= r * 2. {
        return;
    }
    let p = mouse - bounds.origin;
    let (w, h) = (bounds.size.width, bounds.size.height);
    let peak = ink.blend(rgba(0xffffffb0));
    for (vertical, far, distance, along, span, across) in [
        (false, false, p.y, p.x, w, h),
        (false, true, h - p.y, p.x, w, h),
        (true, false, p.x, p.y, h, w),
        (true, true, w - p.x, p.y, h, w),
    ] {
        let strength = (1. - f32::from(distance) / 60.).clamp(0., 1.);
        if strength < 0.1 {
            continue;
        }
        let center = along.clamp(r, span - r);
        // Two half-gradients per layer, all confined to the inside of the bevel.
        for (width, reach, color, power) in [
            (px(7.), 85., ink, 0.055),
            (px(4.), 92., ink, 0.11),
            (px(2.), 97., ink, 0.32),
            (px(1.), 106., ink, 0.95),
            (line, 34., peak, 1.),
        ] {
            let thickness = width.min(r);
            let y = if far { across - thickness } else { px(0.) };
            for sign in [-1., 1.] {
                let len = px(reach).min(if sign < 0. {
                    center - r
                } else {
                    span - r - center
                });
                if len < line {
                    continue;
                }
                let x = if sign < 0. { center - len } else { center };
                let (offset, extent, angle) = if vertical {
                    (point(y, x), size(thickness, len), 180.)
                } else {
                    (point(x, y), size(len, thickness), 90.)
                };
                let start = alpha(color, power * strength);
                let end = alpha(start, 1. - f32::from(len) / reach);
                let (a, b) = if sign < 0. {
                    (end, start)
                } else {
                    (start, end)
                };
                let ramp =
                    linear_gradient(angle, linear_color_stop(a, 0.), linear_color_stop(b, 1.));
                window.paint_quad(fill(Bounds::new(bounds.origin + offset, extent), ramp));
            }
        }
    }
    // Bridge the two straight runs with a round highlight as the light turns a corner.
    for x in [px(0.), w - r] {
        for y in [px(0.), h - r] {
            let mask = Bounds::new(bounds.origin + point(x, y), size(r, r));
            let d = mouse - mask.center();
            let power = 1. - f32::from(d.x).hypot(f32::from(d.y)) / 54.;
            if power > 0. {
                window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                    for (width, color, a) in
                        [(px(3.), ink, 0.22), (px(1.), ink, 1.), (line, peak, 1.)]
                    {
                        window.paint_quad(
                            outline(bounds, alpha(color, power * a), BorderStyle::Solid)
                                .border_widths(width)
                                .corner_radii(r),
                        );
                    }
                });
            }
        }
    }
}
