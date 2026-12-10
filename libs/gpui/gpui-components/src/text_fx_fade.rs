//! [`FadeEnd`]: a one-line element that fades a clipped line end instead of an ellipsis, for a conversation's title, a
//! list row and a card. The words are drawn whole and clipped by the box; a gradient from clear to the ground's own
//! color lies over the last `fade_px` of the box, and only when the line is wider than its box. A static mask: nothing
//! at rest asks for a frame. Technique after pistachio's fading text (MIT/Apache-2.0), re-derived: the mask is the
//! ground's color, so it needs no blend mode and works over any flat card.

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, linear_color_stop, linear_gradient, px, App, ElementId, FontWeight, Hsla,
    IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window,
};

/// The fade's place on a line: from `start` px from the box's left edge, `width` px wide, ending at the box's edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub start: f32,
    pub width: f32,
}

/// How a clipped line ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FadeEnd {
    /// How many px of the line's end fade out.
    pub fade_px: f32,
}

impl Default for FadeEnd {
    fn default() -> Self {
        FadeEnd { fade_px: 24.0 }
    }
}

impl FadeEnd {
    pub fn new(fade_px: f32) -> FadeEnd {
        FadeEnd {
            fade_px: fade_px.max(0.0),
        }
    }

    /// Where the fade lies for a line `line_px` wide in a box `box_px` wide; `None` when the line fits (or either
    /// width is not a usable number): then nothing is painted.
    pub fn plan(&self, line_px: f32, box_px: f32) -> Option<Fade> {
        if !(line_px.is_finite() && box_px.is_finite()) || box_px <= 0.0 || line_px <= box_px {
            return None;
        }
        let width = self.fade_px.min(box_px);
        (width > 0.0).then_some(Fade {
            start: box_px - width,
            width,
        })
    }

    /// The mask's two ends: clear at the line, the ground itself at the box's edge. The clear end keeps the ground's
    /// hue so the blend has no dark fringe.
    pub fn stops(ground: Hsla) -> (Hsla, Hsla) {
        (Hsla { a: 0.0, ..ground }, ground)
    }

    /// The element: `text` on one line in a box of the caller's width, over `ground`. `id` names this line among
    /// the caller's (its row's id, not its words): the clipped state lives under it, and survives a change of text.
    ///
    /// The mask is the ground's own flat color, so it is right only where the line sits on that one color: pass the
    /// row's real ground (a chosen or expanded row is a lighter one than a plain row), or the mask shows as a patch.
    /// Give the builder the line's `size` (and `weight`, `family`) so the line is measured as it is drawn.
    pub fn line(
        self,
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        ground: impl Into<Hsla>,
    ) -> FadeEndLine {
        FadeEndLine {
            id: id.into(),
            text: text.into(),
            ground: ground.into(),
            fade: self,
            size: None,
            weight: FontWeight::NORMAL,
            family: None,
        }
    }
}

/// A one-line label that fades its end when clipped (built by [`FadeEnd::line`]). It fills its parent's width.
#[derive(IntoElement)]
pub struct FadeEndLine {
    id: ElementId,
    text: SharedString,
    ground: Hsla,
    fade: FadeEnd,
    size: Option<Pixels>,
    weight: FontWeight,
    family: Option<SharedString>,
}

impl FadeEndLine {
    /// The font size the line is drawn at (measured at this size; the window's default when not given).
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = Some(size);
        self
    }

    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    pub fn family(mut self, family: impl Into<SharedString>) -> Self {
        self.family = Some(family.into());
        self
    }
}

impl RenderOnce for FadeEndLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let FadeEndLine {
            id,
            text,
            ground,
            fade,
            size,
            weight,
            family,
        } = self;
        // the fade as last measured, set while prepainting and read here, so the mask is an ordinary child element
        // (a quad painted from a canvas did not reach the screen); keyed by the caller's id, not the words
        let clipped = window.use_keyed_state(id, cx, |_, _| None::<Fade>);
        let on = *clipped.read(cx);
        let measured = text.clone();
        let mut line = div()
            .relative()
            .w_full()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(text);
        if let Some(size) = size {
            line = line.text_size(size);
        }
        line.font_weight(weight)
            .when_some(family.clone(), |el, f| el.font_family(f))
            .when_some(on, |el, plan| {
                let (clear, solid) = FadeEnd::stops(ground);
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(plan.start))
                        .h_full()
                        .w(px(plan.width))
                        .bg(linear_gradient(
                            90.0,
                            linear_color_stop(clear, 0.0),
                            linear_color_stop(solid, 1.0),
                        )),
                )
            })
            .child(
                // the measure: the line as drawn against its box; asks for one more render when that changes
                canvas(
                    move |bounds, window, cx| {
                        let style = window.text_style();
                        let font_size =
                            size.unwrap_or_else(|| style.font_size.to_pixels(window.rem_size()));
                        let mut run = style.to_run(measured.len());
                        run.font.weight = weight;
                        if let Some(family) = family {
                            run.font.family = family;
                        }
                        let shaped =
                            window
                                .text_system()
                                .shape_line(measured, font_size, &[run], None);
                        let now = fade.plan(f32::from(shaped.width), f32::from(bounds.size.width));
                        if now != on {
                            clipped.update(cx, |state, cx| {
                                *state = now;
                                cx.notify();
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
    }
}

#[cfg(test)]
#[path = "text_fx_fade_tests.rs"]
mod tests;
