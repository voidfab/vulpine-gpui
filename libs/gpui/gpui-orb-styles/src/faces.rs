//! The faces that are not orbs : the Glyph's LED, SVG and Cast faces as styles on
//! the same contract as the orbs, so the one face ([`crate::OrbFace`]), the one renderer and the one mic-off shutter
//! draw them.
//!
//! A face is an [`OrbStyle`] like any other (a WGSL fragment, a schema, a preset per state) that is not in the orb
//! registry ([`crate::STYLES`]): an orb picker, a voice verb and a remembered orb style never meet one. A host that
//! draws faces asks for one by its id here, `family/variant` in the Glyph's own words (`scanner/scanner`, the LED
//! face's Scanner). What sets a face apart from an orb is its stage: an orb is clipped to the frame's inscribed circle
//! (the prelude's `fs`), a face to its own [`Stage`], and the mic-off shutter fills that same clip
//! ([`crate::ShutterLayout::for_style`]).

use crate::OrbStyle;

// The browser module (the site's orbs, `web`) draws orbs only: it carries no face, so their shader text stays out of
// it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod ascii;
// The ASCII face's design, public so its example writes the shader's table from it.
#[cfg(not(target_arch = "wasm32"))]
pub mod ascii_grid;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod bar;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod bloom;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod cast;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod line;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod scanner;

/// The clip a face is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// The frame's inscribed circle, an orb's stage.
    Round,
    /// The whole frame with its corners rounded: the corner's radius as a share of the frame's side (CSS's
    /// `border-radius` per cent over 100).
    RoundedSquare(f32),
}

impl Stage {
    /// The corner's radius as a share of the side: half the side for the round stage.
    pub fn corner_share(self) -> f32 {
        match self {
            Stage::Round => 0.5,
            Stage::RoundedSquare(share) => share.clamp(0.0, 0.5),
        }
    }
}

/// A face, the stage it is drawn in and how it sleeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub style: &'static OrbStyle,
    pub stage: Stage,
    /// Whether the mic off is the hex shutter over the face (the orbs' sleep) or the face's own drawing (it declares
    /// `face::MUTE` and draws itself asleep, as its page face does).
    pub sleep: Sleep,
}

/// How a face shows the mic off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sleep {
    /// Behind the hex shutter, filling the face's stage.
    Shutter,
    /// Its own drawing.
    Own,
}

/// The LED faces' housing, the Glyph's `.scanner-face`: a 24 % corner.
pub const LED_CORNER: f32 = 0.24;

/// The Bar's bezel, the Glyph's `.scanner-led`: a 7 % corner.
pub const BAR_CORNER: f32 = 0.07;

/// Every face, in the Glyph's order: the LED face's Scanner and Bar, the SVG face's Line and Bloom, then the Cast
/// face's Seal, Sigil, Corona, Hyphae and ASCII. Line is a turntable that reaches its frame's corners (the tonearm's
/// pivot), so its stage is the whole square; Bloom and the Cast faces are round but ASCII, a terminal's screen.
#[cfg(not(target_arch = "wasm32"))]
pub static FACES: &[Face] = &[
    Face {
        style: &scanner::STYLE,
        stage: Stage::RoundedSquare(LED_CORNER),
        sleep: Sleep::Shutter,
    },
    Face {
        style: &bar::STYLE,
        stage: Stage::RoundedSquare(BAR_CORNER),
        sleep: Sleep::Shutter,
    },
    Face {
        style: &line::STYLE,
        stage: Stage::RoundedSquare(0.0),
        sleep: Sleep::Own,
    },
    Face {
        style: &bloom::STYLE,
        stage: Stage::Round,
        sleep: Sleep::Own,
    },
    Face {
        style: &cast::SEAL,
        stage: Stage::Round,
        sleep: Sleep::Shutter,
    },
    Face {
        style: &cast::SIGIL,
        stage: Stage::Round,
        sleep: Sleep::Shutter,
    },
    Face {
        style: &cast::CORONA,
        stage: Stage::Round,
        sleep: Sleep::Shutter,
    },
    Face {
        style: &cast::HYPHAE,
        stage: Stage::Round,
        sleep: Sleep::Shutter,
    },
    Face {
        style: &ascii::ASCII,
        stage: Stage::RoundedSquare(ascii::SCREEN_CORNER),
        sleep: Sleep::Shutter,
    },
];

/// The browser module holds no face.
#[cfg(target_arch = "wasm32")]
pub static FACES: &[Face] = &[];

/// The face with this id (`scanner/scanner`).
pub fn find(id: &str) -> Option<&'static Face> {
    FACES.iter().find(|f| f.style.id == id)
}

/// The face `style` is, when it is one (by identity: a face's style is never an orb's).
pub fn of(style: &OrbStyle) -> Option<&'static Face> {
    FACES.iter().find(|f| std::ptr::eq(f.style, style))
}

/// The stage `style` is drawn in: its own for a face, the round one for every orb.
pub fn stage(style: &OrbStyle) -> Stage {
    of(style).map_or(Stage::Round, |f| f.stage)
}

/// Every face's id, in order.
pub fn ids() -> impl Iterator<Item = &'static str> {
    FACES.iter().map(|f| f.style.id)
}

/// The fragment entry point a face is drawn through (the orbs' is the prelude's `fs`).
pub const FACE_ENTRY: &str = "fs_face";

/// The entry point a face's shader ends with: the prelude's `fs` without the circle (the face's own stage clips it,
/// antialiased over a pixel) and without the orbs' drawn-small contrast (a face reads `u.small` itself, for a coarser
/// layout).
pub(crate) fn entry_wgsl(stage: Stage) -> String {
    let clip = match stage {
        Stage::Round => "    let d = (length(uv) - 1.0) * half;\n".to_string(),
        Stage::RoundedSquare(_) => format!(
            "    let corner = {:.6} * 2.0;\n    let q = abs(uv) - vec2f(1.0 - corner);\n    let d = (length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - corner) * half;\n",
            stage.corner_share()
        ),
    };
    format!(
        "\n// The face's entry point (generated): the fragment clipped to the face's own stage.\n@fragment\nfn {FACE_ENTRY}(v: OrbVOut) -> @location(0) vec4f {{\n    let fc = vec2f(v.pos.x, u.res.y - v.pos.y);\n    let uv = orb_uv(fc);\n    let half = 0.5 * min(u.res.x, u.res.y);\n{clip}    return orb(fc) * clamp(0.5 - d, 0.0, 1.0);\n}}\n"
    )
}

#[cfg(test)]
#[path = "faces_tests.rs"]
mod tests;

/// The ASCII face's eyes-first wake held on GPU pictures.
#[cfg(all(test, feature = "wgpu"))]
#[path = "faces/ascii_gpu_tests.rs"]
mod ascii_gpu_tests;
