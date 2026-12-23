//! The device's dot-matrix line (moved out of `frame.rs`, so the frame's window move fits beside it).

use gpui::{div, px, Div, ParentElement, Styled};

use super::c;

/// The dot line's pitch (points between dot centers).
pub(super) const DOT_PITCH: f32 = 2.0;

/// A dot-matrix line of `cols` characters: the lit dots spell `words` (each word its own color), the rest unlit
/// (`off`). Decoration: what it says is the caller's to name elsewhere.
pub(super) fn dot_line(words: &[(String, u32)], cols: usize, off: u32, reduce: bool) -> Div {
    let dot = DOT_PITCH * 0.72;
    let mut chars: Vec<(char, u32)> = Vec::new();
    for (i, (word, color)) in words.iter().enumerate() {
        if i > 0 {
            chars.push((' ', *color));
        }
        chars.extend(word.chars().map(|ch| (ch, *color)));
    }
    let cell = 6.0 * DOT_PITCH;
    let mut el = div()
        .relative()
        .w(px(cols as f32 * cell))
        .h(px(7.0 * DOT_PITCH));
    for col in 0..cols {
        let (ch, color) = chars.get(col).copied().unwrap_or((' ', off));
        for (r, bits) in vulpine_gpui_looks::dotfont::glyph(ch).iter().enumerate() {
            for x in 0..5 {
                let on = bits >> (4 - x) & 1 == 1;
                el = el.child(
                    div()
                        .absolute()
                        .left(px(col as f32 * cell + x as f32 * DOT_PITCH))
                        .top(px(r as f32 * DOT_PITCH))
                        .w(px(dot))
                        .h(px(dot))
                        .rounded_full()
                        .bg(if on { c(color, 1.0) } else { c(off, 0.55) }),
                );
            }
        }
    }
    if !reduce {
        #[cfg(target_os = "macos")]
        {
            use vulpine_gpui_looks::metal::{Alloy, Ground, MetalLook};
            let look = MetalLook::preset(Alloy::Chromatic, Ground::Dark);
            el = el.child(crate::metal::inlay(look, 4.).absolute().inset(px(-3.)));
        }
    }
    div().absolute().left(px(10.)).top(px(7.)).child(el)
}
