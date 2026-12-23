//! A playhead over retained text. The underlying element still owns layout,
//! hit tests, links, selection, and the one accessible reading.

use std::ops::Range;

use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, px, size, AnyElement, Bounds,
    ContentMask, IntoElement, ParentElement, Rgba, Styled, TextLayout,
};

use super::{blend, paint, theme};

/// One moving word in a shaped paragraph. No timer or invalidation:
/// pass the current word range and fraction from the audio clock.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionInk {
    bytes: Range<usize>,
    progress: f32,
    base: f32,
    ground: Rgba,
    lit: Rgba,
}

impl CaptionInk {
    /// Keep future text readable on both light and dark grounds.
    pub fn new(
        bytes: Range<usize>,
        progress: f32,
        foreground: Rgba,
        ground: Rgba,
        lit: Rgba,
    ) -> Self {
        Self {
            bytes,
            progress: progress.clamp(0., 1.),
            base: 0.42,
            ground,
            lit,
        }
        .protect(foreground)
    }

    /// A paragraph shares one opacity. Account for secondary inks (e.g.
    /// hyperlinks) only when present, without reshaping or recoloring runs.
    pub fn protect(mut self, ink: Rgba) -> Self {
        // Leave a little headroom for quantization in the compositor.
        while self.base < 1.
            && theme::contrast(blend(self.ground, ink, self.base), self.ground) < 4.65
        {
            self.base = (self.base + 0.04).min(1.);
        }
        self
    }

    /// Repaint the prefix, including the partial word, from exactly the
    /// glyphs already laid out. Do not shape a substring (kerning would
    /// shift the moving edge) or add another interactive text node.
    pub fn draw(&self, text: AnyElement, layout: TextLayout) -> AnyElement {
        let Self {
            bytes,
            progress,
            base,
            ground,
            lit,
        } = self.clone();
        div()
            .relative()
            .child(div().opacity(base).child(text))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, cx| {
                        let bounds = layout.bounds();
                        let Some((a, b)) = layout
                            .position_for_index(bytes.start)
                            .zip(layout.position_for_index(bytes.end))
                        else {
                            let _ = layout.paint_foreground(window, cx);
                            return;
                        };
                        let height = layout.line_height();
                        if height <= px(0.) || bounds.size.width <= px(0.) {
                            return;
                        }
                        // Unroll a soft-wrapped token onto one continuous track,
                        // then fold the lit distance back into this exact layout.
                        let width = f32::from(bounds.size.width);
                        let row = ((f32::from(b.y - a.y) / f32::from(height)).round()).max(0.);
                        let x = f32::from(a.x - bounds.left())
                            + progress * (row * width + f32::from(b.x - a.x));
                        let advance = (x / width).floor().clamp(0., row);
                        let top = a.y + height * advance;
                        let edge = bounds.left() + px((x - advance * width).clamp(0., width));
                        let mut light = |mask: Bounds<_>| {
                            if !mask.is_empty() {
                                window.with_content_mask(
                                    Some(ContentMask { bounds: mask }),
                                    |window| {
                                        let _ = layout.paint_foreground(window, cx);
                                    },
                                );
                            }
                        };
                        // One fixed mask for earlier lines, one moving mask for
                        // the current line. Nothing below this line is repainted.
                        let read =
                            Bounds::new(bounds.origin, size(bounds.size.width, top - bounds.top()));
                        light(read);
                        let (left, right) = if a.y == b.y && b.x < a.x {
                            (edge, bounds.right())
                        } else {
                            (bounds.left(), edge)
                        };
                        light(Bounds::new(point(left, top), size(right - left, height)));
                        // Let earlier lines recede over three line heights.
                        // One gradient, independent of paragraph length.
                        if !read.is_empty() {
                            let start =
                                (1. - 3. * f32::from(height) / f32::from(read.size.height)).max(0.);
                            let wash = |a| Rgba { a, ..ground };
                            window.paint_quad(fill(
                                read,
                                linear_gradient(
                                    180.,
                                    linear_color_stop(wash((1. - base) * 0.65), start),
                                    linear_color_stop(wash(0.), 1.),
                                ),
                            ));
                        }
                        paint::Trace::Word { bytes, progress }.paint(&layout, 0.8, lit, window);
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn director_caption_links_remain_readable_before_the_sweep() {
        for dark in [true, false] {
            for set in theme::TokenSet::ALL {
                let theme = set.theme(dark);
                let page = theme::hex(&theme.color.page);
                let text = theme::hex(&theme.conversation.assistant_text);
                let link = theme::hex(&theme.conversation.job_running);
                let ink = CaptionInk::new(0..4, 0.5, text, page, link).protect(link);
                let ratio = theme::contrast(blend(page, link, ink.base), page);
                assert!(ratio >= 4.5, "{set:?} dark={dark}: {ratio:.2}");
            }
        }
    }

    #[test]
    fn director_caption_dimming_stops_before_losing_body_contrast() {
        for dark in [true, false] {
            for set in theme::TokenSet::ALL {
                let colors = set.theme(dark).color;
                let page = theme::hex(&colors.page);
                let text = theme::hex(&colors.text);
                let ink = CaptionInk::new(0..4, 0.5, text, page, text);
                assert!(theme::contrast(blend(page, text, ink.base), page) >= 4.5);
                assert!((0.42..1.).contains(&ink.base));
            }
        }
    }
}
