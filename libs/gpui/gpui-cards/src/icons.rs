//! The line icons' document (as the web panels draw them): paths in a 24 x 24 box drawn as a small
//! SVG document ([`icon_svg`]) through GPUI's image element (resvg, rasterized at twice the size and cached by
//! content). Which paths a sky or a block kind is drawn with is the card.v1 host's.

/// The paths as one SVG document `size` px square, stroked in `ink` (0xRRGGBB) at `width` (in the 24 px box), round
/// caps and joins as Vigil's icons. Inert: paths only, no script, no link, no text.
pub fn icon_svg(paths: &[String], ink: u32, width: f32, size: f32) -> String {
    let body: String = paths.iter().map(|d| format!("<path d=\"{d}\"/>")).collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"{size}\" height=\"{size}\" \
         fill=\"none\" stroke=\"#{:06x}\" stroke-width=\"{width}\" stroke-linecap=\"round\" \
         stroke-linejoin=\"round\">{body}</svg>",
        ink & 0x00ff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_document_is_inert() {
        let svg = icon_svg(
            &["M7 12h10".to_string(), "M12 7v10".to_string()],
            0xffffff,
            1.5,
            20.0,
        );
        for needle in ["<script", "href", "<text", "<foreignObject", "<image"] {
            assert!(!svg.contains(needle), "{needle}");
        }
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains("stroke=\"#ffffff\""));
    }
}
