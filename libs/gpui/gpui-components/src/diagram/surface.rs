use super::{ink, DiagramView};
use crate::{a11y::labeled, focus_ring::Ringed};
use gpui::{
    canvas, div, point, px, Context, InteractiveElement, IntoElement, ParentElement, Render, Rgba,
    Role, StatefulInteractiveElement, Styled, Window,
};

impl DiagramView {
    /// Walk the stops in scene order, following the current selection even
    /// after a click. After the last stop restore the whole diagram.
    pub fn explore_next(&mut self, cx: &mut Context<Self>) {
        let next = self
            .nodes()
            .map(|(i, _)| i)
            .find(|&i| self.selected.is_none_or(|old| i > old));
        if let Some(i) = next {
            self.choose(i, cx);
        } else if self.selected.take().is_some() {
            cx.notify();
        }
    }

    fn detail(&self, index: usize) -> Option<&str> {
        self.details
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, s)| s.as_str())
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(pick) = &self.pick {
            pick(self.scene.items[index].role.as_str(), index);
        }
        self.selected = (self.selected != Some(index)).then_some(index);
        cx.notify();
    }
}

impl Render for DiagramView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = self.scale(self.width);
        let [content, h] = self.display_size(self.width);
        let left = (self.width - content) / 2.;
        let width = px(self.width);
        let height = px(h);
        let scene = self.scene.clone();
        let look = self.look;
        let selected = self.selected;
        let mut board = labeled(
            "diagram",
            Role::Group,
            scene
                .title
                .clone()
                .unwrap_or_else(|| format!("{} diagram", scene.diagram)),
        )
        .relative()
        .flex_none()
        .w(width)
        .h(height)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), w, app| {
                    let origin = bounds.origin + point(px(left), px(0.));
                    ink::paint(&scene, look, selected, origin, scale, w, app);
                },
            )
            .absolute()
            .inset_0(),
        );
        for (index, name) in self.nodes() {
            let item = &self.scene.items[index];
            let mut rect = item.bounds;
            if let Some(label) = &item.label {
                let b = label.bounds();
                let right = (rect.x + rect.w).max(b.x + b.w);
                let bottom = (rect.y + rect.h).max(b.y + b.h);
                rect.x = rect.x.min(b.x);
                rect.y = rect.y.min(b.y);
                rect.w = right - rect.x;
                rect.h = bottom - rect.y;
            }
            // The ring is inset. Leave the selected contour and its halo
            // inside it, including the outer corners of a slanted input.
            // Stay within half of the layout's 16-unit margin.
            let gap = px((8. * scale).min(7.) as f32);
            let mut button = labeled(("diagram-item", index), Role::Button, name)
                .absolute()
                .left(px(left + (rect.x * scale) as f32) - gap)
                .top(px((rect.y * scale) as f32) - gap)
                .w(px((rect.w * scale) as f32) + gap * 2.)
                .h(px((rect.h * scale) as f32) + gap * 2.)
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(Rgba {
                        a: 0.09,
                        ..look.signal
                    })
                })
                .ringed(Some(look.signal))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.choose(index, cx);
                }));
            if self.selected == Some(index) {
                button = button.value("selected");
            }
            if let Some(description) = self.detail(index) {
                button = button.description(description.to_owned());
            }
            board = board.child(button);
        }
        let mut column = div().flex().flex_col().w(width).child(board);
        if !self.details.is_empty() {
            // Reserve the same strip before selection: inspecting a node in a
            // tail-following conversation must not drive it under the pointer.
            let detail = selected.and_then(|i| self.detail(i));
            let prompt = "Select a node to trace its connections.";
            let line = detail.unwrap_or(prompt);
            // A single edge can wrap on a narrow card. Measure the real font
            // and width, including the unselected prompt, not just newlines.
            let font_size = px(13.);
            let style = window.text_style();
            let rows = self
                .details
                .iter()
                .map(|(_, text)| text.as_str())
                .chain([prompt])
                .map(|text| {
                    window
                        .text_system()
                        .shape_text(
                            text.to_owned().into(),
                            font_size,
                            &[style.to_run(text.len())],
                            Some(width),
                            None,
                        )
                        .map(|lines| lines.iter().map(|s| 1 + s.wrap_boundaries.len()).sum())
                        .unwrap_or_else(|_| text.lines().count())
                })
                .max()
                .unwrap_or(1);
            let mut strip = labeled("diagram-detail", Role::Status, "Connections")
                .value(line.replace('\n', " · "))
                .border_t_1()
                .border_color(if detail.is_some() {
                    look.accent
                } else {
                    look.signal
                })
                .pt(px(7.))
                .min_h(px(8. + 18. * rows as f32))
                .flex()
                .flex_col()
                .text_size(font_size)
                .line_height(px(18.))
                .text_color(look.foreground);
            for text in line.lines() {
                strip = strip.child(div().child(text.to_owned()));
            }
            column = column.child(strip);
        }
        column
    }
}
