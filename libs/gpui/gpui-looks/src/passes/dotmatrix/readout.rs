//! A one-bit dot-matrix readout for a menu bar: a state word in the 5 x 7 dot font and a 24-bar level sparkline, as
//! a [`super::Board`] (what to compare: redraw only when it changes) and as an alpha bitmap (a template image: the
//! menu bar tints it for light, dark and highlighted bars). Square dots at whole device pixels, a dark pixel between
//! dots, so it reads as a dot matrix and never blurs.

use super::board::{self, Board};
use super::font;

/// The sparkline's bars.
pub const BARS: usize = 24;
/// Dark columns between the word and the sparkline.
const GAP: u16 = 2;
/// The most letters shown, and the columns they take (the word is left-aligned in them, so the readout keeps its
/// width as the word changes).
pub const LETTERS: usize = 6;
const WORD_COLS: u16 = (LETTERS * (font::COLS + 1) - 1) as u16;

/// How a readout's dots land in its bitmap, device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DotPitch {
    /// From one dot to the next.
    pub pitch: u32,
    /// A square dot's side (the rest of the pitch is dark).
    pub dot: u32,
    /// Device pixels per point (2 on a Retina menu bar).
    pub scale: u32,
}

impl DotPitch {
    /// A Retina menu bar's: a 2 px dot on a 3 px pitch (seven rows stand 10 pt tall).
    pub const RETINA: DotPitch = DotPitch {
        pitch: 3,
        dot: 2,
        scale: 2,
    };
}

/// The readout: its board and its bitmap.
#[derive(Clone, Debug, PartialEq)]
pub struct Readout {
    pub board: Board,
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    /// One byte a pixel, row after row: 255 a dot, 0 the rest.
    pub alpha: Vec<u8>,
}

impl Readout {
    /// The bitmap's size in points (what an image is sized to, so it draws at `scale` pixels a point).
    pub fn points(&self) -> (f32, f32) {
        (
            self.width as f32 / self.scale as f32,
            self.height as f32 / self.scale as f32,
        )
    }
}

/// The readout's board: `word` (at most [`LETTERS`] shown, in a fixed width) then the last [`BARS`] `levels` (0..=1) as one-bit
/// bars seven dots tall, each bar's height rounded to whole dots (so a small wobble redraws nothing).
pub fn board(word: &str, levels: &[f32]) -> Board {
    let word: String = word.chars().take(LETTERS).collect();
    let text = board::text(&word);
    let mut bars = [0.0f32; BARS];
    let shown = &levels[levels.len().saturating_sub(BARS)..];
    bars[BARS - shown.len()..].copy_from_slice(shown);
    let rows = font::ROWS as u16;
    let steps: Vec<f32> = bars
        .iter()
        .map(|v| (v.clamp(0.0, 1.0) * f32::from(rows)).round() / f32::from(rows))
        .collect();
    let spark = board::sparkline(&steps, rows);
    let mut out = Board::new(WORD_COLS + GAP + spark.cols(), rows);
    out.blit(&text, 0, 0);
    out.blit(&spark, i32::from(WORD_COLS + GAP), 0);
    out
}

/// The readout for `word` and `levels` drawn at `px`.
pub fn readout(word: &str, levels: &[f32], px: DotPitch) -> Readout {
    let board = board(word, levels);
    let pitch = px.pitch.max(1);
    let dot = px.dot.clamp(1, pitch);
    let width = u32::from(board.cols()) * pitch;
    let height = u32::from(board.rows()) * pitch;
    let mut alpha = vec![0u8; (width * height) as usize];
    for r in 0..u32::from(board.rows()) {
        for c in 0..u32::from(board.cols()) {
            if board.get(c as i32, r as i32) < 0.5 {
                continue;
            }
            for y in r * pitch..r * pitch + dot {
                for x in c * pitch..c * pitch + dot {
                    alpha[(y * width + x) as usize] = 255;
                }
            }
        }
    }
    Readout {
        board,
        width,
        height,
        scale: px.scale.max(1),
        alpha,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_then_the_bars_in_whole_pixel_dots() {
        let levels: Vec<f32> = (0..30).map(|i| i as f32 / 29.0).collect();
        let r = readout("listen", &levels, DotPitch::RETINA);
        let word_cols = 6 * 6 - 1;
        assert_eq!(r.board.cols() as usize, word_cols + 2 + BARS);
        assert_eq!((r.width, r.height), (r.board.cols() as u32 * 3, 21));
        assert_eq!(r.points(), (r.width as f32 / 2.0, 10.5));
        assert!(
            r.alpha.iter().all(|a| *a == 0 || *a == 255),
            "one bit a pixel"
        );
        // the last bar is full: its column's dots and their dark gutters
        let c = r.board.cols() as u32 - 1;
        let at = |x: u32, y: u32| r.alpha[(y * r.width + x) as usize];
        assert_eq!(
            (at(c * 3, 0), at(c * 3 + 1, 1), at(c * 3 + 2, 0)),
            (255, 255, 0)
        );
        assert_eq!(at(c * 3, 2), 0, "the row gutter");
    }

    #[test]
    fn a_small_wobble_draws_the_same_readout_and_a_new_word_does_not() {
        let calm = vec![0.40f32; BARS];
        let wobble: Vec<f32> = calm.iter().map(|v| v + 0.03).collect();
        assert_eq!(board("idle", &calm), board("idle", &wobble));
        assert_ne!(board("idle", &calm), board("think", &calm));
        assert_eq!(
            board("speaking", &calm),
            board("speaki", &calm),
            "six letters at most"
        );
        assert_eq!(
            board("idle", &calm).cols(),
            board("listen", &calm).cols(),
            "one width for every word"
        );
    }
}
