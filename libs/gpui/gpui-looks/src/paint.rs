//! The chart painter's modes (moved from the components' `look` module): one chart drawn flat, dithered, as a dot
//! matrix, through a CRT, in pixels or as ASCII. A mode changes how the numbers are painted, never the numbers or the
//! words beside them; the components' chart painters draw each.

/// How a chart is painted. The data and the words never change with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PaintMode {
    /// Lines, areas and rounded marks.
    #[default]
    Flat,
    /// The area under a line as an ordered dither that thins toward the bottom.
    Dither,
    /// A grid of LEDs lit to the value.
    DotMatrix,
    /// Phosphor glow and scanlines.
    Crt,
    /// Stepped 6 px blocks.
    Pixel,
    /// Block glyphs in the mono face.
    Ascii,
}

impl PaintMode {
    /// Every mode, in the order a picker shows them.
    pub const ALL: [PaintMode; 6] = [
        PaintMode::Flat,
        PaintMode::Dither,
        PaintMode::DotMatrix,
        PaintMode::Crt,
        PaintMode::Pixel,
        PaintMode::Ascii,
    ];

    /// The mode's name in words.
    pub fn word(self) -> &'static str {
        match self {
            PaintMode::Flat => "Flat",
            PaintMode::Dither => "Dither",
            PaintMode::DotMatrix => "Dot matrix",
            PaintMode::Crt => "CRT",
            PaintMode::Pixel => "Pixel",
            PaintMode::Ascii => "ASCII",
        }
    }

    /// The mode's key, for a remembered choice and a capture's name.
    pub fn key(self) -> &'static str {
        match self {
            PaintMode::Flat => "flat",
            PaintMode::Dither => "dither",
            PaintMode::DotMatrix => "dot-matrix",
            PaintMode::Crt => "crt",
            PaintMode::Pixel => "pixel",
            PaintMode::Ascii => "ascii",
        }
    }

    /// The mode a key names, if any.
    pub fn from_key(key: &str) -> Option<PaintMode> {
        PaintMode::ALL.into_iter().find(|mode| mode.key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_has_a_word_and_a_key_that_reads_back() {
        for look in PaintMode::ALL {
            assert_eq!(PaintMode::from_key(look.key()), Some(look));
            assert!(!look.word().is_empty());
        }
        assert_eq!(PaintMode::from_key("sepia"), None);
        assert_eq!(PaintMode::default(), PaintMode::Flat);
    }
}
