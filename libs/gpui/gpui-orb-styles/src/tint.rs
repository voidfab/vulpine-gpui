//! A mood's palette on the faces that are not orbs. The Glyph's web faces
//! take their colours from the voice's mood (`avatar/mood.ts`: an ink, an ember and a field); a host that hands the
//! face a [`Triad`] ([`crate::FaceInputs::mood`]) gets each face in that palette, in the face's own colour keys and
//! by the face's own rule (the Scanner leans its red lamp toward the ink, the Cast faces wear the three colours as
//! they are). No palette is the face's own steady colours, which are the schema's defaults.
//!
//! Library-shaped: three colours in, colour overrides out. The names of moods and the table that maps a mood word to
//! a palette belong to the host.

/// A palette of three sRGB colours: what a face's lit parts, its glow and its ground wear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Triad {
    pub ink: [u8; 3],
    pub ember: [u8; 3],
    pub field: [u8; 3],
}

/// The Scanner's steady lamp (the page's `SCANNER_RED`) and how far a mood's ink leans it.
const SCANNER_RED: [u8; 3] = [255, 0, 0];
const SCANNER_LEAN: f64 = 0.62;
/// The LED Bar's steady lamp (the page's `LED_RED`) and its lean.
const LED_RED: [u8; 3] = [255, 18, 8];
const LED_LEAN: f64 = 0.6;
/// The ASCII face's eyes and screen (the brand's fox orange and ink) and how far a mood leans them.
const ASCII_ACCENT: [u8; 3] = [255, 122, 61];
const ASCII_FIELD: [u8; 3] = [8, 10, 34];
const ASCII_LEAN: f64 = 0.35;
/// What the SVG faces' ground and light are mixed toward (the page's `mix(.., [10, 9, 8], 0.35)` and the warm white).
const GROUND: [u8; 3] = [10, 9, 8];
const WARM_WHITE: [u8; 3] = [255, 250, 240];

/// `a` mixed toward `b` by `amount`, each channel rounded (the page's `mixRgb`, in doubles as the page's are).
pub fn mix(a: [u8; 3], b: [u8; 3], amount: f64) -> [u8; 3] {
    let t = amount.clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t).round() as u8
    })
}

/// The colours (by the style's own key) the face with this id wears in `palette`; none for an id that is not a face.
pub fn overrides(face_id: &str, palette: &Triad) -> Vec<(&'static str, [u8; 3])> {
    let Triad { ink, ember, field } = *palette;
    match face_id {
        "scanner/scanner" => vec![
            ("accent", mix(SCANNER_RED, ink, SCANNER_LEAN)),
            ("field", field),
        ],
        "scanner/led" => vec![("accent", mix(LED_RED, ink, LED_LEAN)), ("field", field)],
        "phonogram/line" => vec![
            ("ink", ink),
            ("light", mix(ink, WARM_WHITE, 0.45)),
            ("label", mix(ember, ink, 0.18)),
            ("field", mix(field, GROUND, 0.35)),
        ],
        "phonogram/bloom" => vec![
            ("ink", ink),
            ("light", mix(ink, WARM_WHITE, 0.5)),
            ("ember", mix(ember, ink, 0.25)),
            ("field", mix(field, GROUND, 0.35)),
        ],
        // The ASCII fox keeps its blue coat (vulpi is blue); a mood leans its eyes and its screen.
        "cast/ascii" => vec![
            ("accent", mix(ASCII_ACCENT, ember, ASCII_LEAN)),
            ("field", mix(ASCII_FIELD, field, ASCII_LEAN)),
        ],
        id if id.starts_with("cast/") => vec![("ink", ink), ("ember", ember), ("field", field)],
        _ => Vec::new(),
    }
}

/// Retain the palette's tonal order. A black field stays black, and
/// highlights keep their white cores. The driver eases state changes.
pub(crate) fn recolor(
    style: &crate::OrbStyle,
    state: crate::OrbState,
    [ink, deep]: [[u8; 3]; 2],
    out: &mut std::collections::BTreeMap<String, [f32; 3]>,
) {
    for c in style.colors {
        let Some(rgb) = style.color_target(state, c.key).and_then(crate::hex_rgb) else {
            continue;
        };
        let [r, g, b] = rgb;
        let luma = 0.213 * r + 0.715 * g + 0.072 * b;
        let dye = mix(deep, ink, f64::from(luma.sqrt()));
        let gain = 0.38 * (4. * luma * (1. - luma)).max(0.).sqrt();
        out.insert(
            c.key.into(),
            std::array::from_fn(|i| rgb[i] + gain * (f32::from(dye[i]) / 255. - rgb[i])),
        );
    }
}

#[cfg(test)]
#[path = "tint_tests.rs"]
mod tests;
