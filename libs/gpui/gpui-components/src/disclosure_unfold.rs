//! One spring turns the hinge, reveals the rule, and resizes the containing card.
//! Only plain words can survive into an exit, never a focusable subtree.

use gpui::{canvas, point, PathBuilder};
use vulpine_gpui_motion::unfold::{Ends, Unfold};

use super::*;
use crate::presence;

const ROW: f32 = 28.;

struct Fold {
    motion: Unfold,
    rows: Vec<(SharedString, SharedString)>,
}

impl Fold {
    fn new() -> Self {
        let ends = Ends {
            anchor: [0.; 4],
            anchor_radius: 0.,
            // A reference travel for the spring's subpixel settling tolerance.
            full: [0., 0., 0., 128.],
            full_radius: 0.,
        };
        Self {
            motion: Unfold::new(ends, false),
            rows: Vec::new(),
        }
    }
}

/// A disclosure for a short list of read-only label/value pairs. Use [`super::disclosure`]
/// for interactive content. `rows` runs only while expanded; closing reuses the last
/// words until the hinge shuts. The button's accessible value changes immediately.
pub fn unfold_rows<I, K, V>(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
    rows: impl FnOnce() -> I,
) -> Node
where
    I: IntoIterator<Item = (K, V)>,
    K: Into<SharedString>,
    V: Into<SharedString>,
{
    let id = id.into();
    let title = title.into();
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-fold").into()), cx, |_, _| {
        Fold::new()
    });
    let now = presence::clock_secs();
    let reduced = presence::lands_at_once(cx);
    let open = state.read(cx).motion.opening();
    let frame = state.update(cx, |fold, _| {
        fold.motion.set_reduce_motion(reduced, now);
        let moving = fold.motion.step(now);
        if moving {
            presence::ask_frame(window);
        }
        if open {
            fold.rows.clear();
            fold.rows
                .extend(rows().into_iter().map(|(k, v)| (k.into(), v.into())));
        } else if !moving {
            fold.rows.clear();
        }
        fold.motion.frame(now)
    });
    let p = frame.progress as f32;
    let control = state.clone();
    let head = toggle(&id, &title, says(open, None), move |_, cx| {
        control.update(cx, |fold, cx| {
            fold.motion.toggle(presence::clock_secs());
            cx.notify();
        });
    })
    .child(hinge(p))
    .child(
        div()
            .text_color(presence::blend(ink(Tone::Soft), ink(Tone::Strong), p))
            .child(title.clone()),
    );
    let mut group = labeled(ElementId::Name(id), Role::Group, Name::from(title))
        .flex()
        .flex_col()
        .child(head);
    let lines = &state.read(cx).rows;
    if p > 0. && !lines.is_empty() {
        let height = (theme::space::S + ROW * lines.len() as f32) * p;
        let body = div()
            .flex_none()
            .h(px(height))
            .overflow_hidden()
            .pt(px(theme::space::S * p))
            .pl(px(theme::space::L))
            .text_size(px(theme::SIZE_SMALL))
            .text_color(ink(Tone::Soft))
            .child(
                div()
                    .absolute()
                    .left(px(4.5))
                    .top(px(5.))
                    .bottom(px(4.))
                    .w(px(1.))
                    .bg(ink(Tone::Accent))
                    .opacity(p * 0.54),
            )
            .children(lines.iter().enumerate().map(|(i, (key, value))| {
                let amount = ((height - theme::space::S - ROW * i as f32) / ROW).clamp(0., 1.);
                let row = div()
                    .flex()
                    .h(px(ROW))
                    .items_center()
                    .justify_between()
                    .gap(px(theme::space::S))
                    .opacity(amount * frame.content as f32)
                    .child(div().truncate().child(key.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_color(ink(Tone::Strong))
                            .child(value.clone()),
                    );
                if open {
                    labeled(("detail", i), Role::Group, format!("{key}: {value}"))
                        .child(row)
                        .into_any_element()
                } else {
                    row.into_any_element()
                }
            }));
        group = group.child(body);
    }
    group
}

fn hinge(p: f32) -> impl IntoElement {
    let color = presence::blend(ink(Tone::Soft), ink(Tone::Accent), p);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let (sin, cos) = (p * std::f32::consts::FRAC_PI_2).sin_cos();
            let at = |x: f32, y: f32| {
                bounds.center() + point(px(x * cos - y * sin), px(x * sin + y * cos))
            };
            let mut path = PathBuilder::stroke(px(1.6));
            path.move_to(at(-1.75, -3.5));
            path.line_to(at(1.75, 0.));
            path.line_to(at(-1.75, 3.5));
            if let Ok(chevron) = path.build() {
                window.paint_path(chevron, color);
            }
        },
    )
    .size(px(10.))
    .flex_none()
}
