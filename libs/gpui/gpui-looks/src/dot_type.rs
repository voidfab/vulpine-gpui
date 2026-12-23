//! dot_type: text set in the 5 x 7 dot font ([`crate::dotfont`]) as a grid of dot cells, and the schedule it ignites
//! on. Each dot's place comes from a [`cellfx`] order (a wave down the grid, with a share of cellfx's Feistel shuffle so
//! the front breaks up dot by dot); a dot catches through cellfx's band with a flash of heat; a counter's change rolls
//! (the dots both texts share stay lit, the old text's other dots drop out first, the new text's ignite); and a tired
//! display may drop one row for a moment ([`Flicker`]). Every schedule ends at a closed-form time
//! ([`DotType::settles_at`]), so a host asks for no frame after it: a resting text costs 0 frames.
//!
//! Pure numbers on the library's own font and orders: no window, no color, nothing of vulpine's. A host lays the
//! text out once ([`DotText`]), keeps a [`DotType`] per place it shows one, and paints each cell from
//! [`DotType::dot`] (its level and heat) at any size it likes. Dots are for display sizes; body text stays type.

use vulpine_gpui_motion::cellfx::{self, Grid, Spread};

use crate::dotfont::{self, COLS, ROWS};

/// Dark columns between two glyphs.
pub const GAP: u16 = 1;
/// Dark rows between two lines.
pub const LEADING: u16 = 2;
/// A glyph's advance, dots.
pub const ADVANCE: u16 = COLS as u16 + GAP;
/// How long a text takes to ignite unless the host says otherwise, seconds.
pub const IGNITE_SECS: f64 = 0.9;
/// How long a counter's roll takes unless the host says otherwise, seconds.
pub const ROLL_SECS: f64 = 0.45;
/// The share of a dot's place the shuffle sets (the rest is the wave): enough to break the front up dot by dot,
/// little enough that the wave still reads.
pub const JITTER: f32 = 0.3;
/// The band a dot takes to catch, a share of the order.
pub const BAND: f32 = 0.12;
/// How long a flicker holds its row, seconds.
pub const FLICKER_SECS: f64 = 0.24;

/// Two marks the numbers need that the dot font leaves out, in its art (`#` a dot, rows top first). They live here,
/// not in [`crate::dotfont`], so the readouts that spell only the font's own marks (and their blessed pictures) do not
/// change.
const EXTRA: [(char, &str); 2] = [
    (',', "..... ..... ..... ..... .##.. ..#.. .#..."),
    ('°', ".##.. #..#. #..#. .##.. ..... ..... ....."),
];

/// The rows of `c`'s glyph: the dot font's, or one of [`EXTRA`]'s; blank when neither has it.
pub fn glyph(c: char) -> [u8; ROWS] {
    let Some((_, art)) = EXTRA.iter().find(|(k, _)| *k == c) else {
        return dotfont::glyph(c);
    };
    let mut rows = [0u8; ROWS];
    for (r, line) in art.split_whitespace().take(ROWS).enumerate() {
        rows[r] = line
            .bytes()
            .fold(0u8, |bits, b| bits << 1 | u8::from(b == b'#'));
    }
    rows
}

/// The order a text ignites in: from the left, its front a sine of one period down the grid, a third deep.
pub const WAVE: Spread = Spread::Wave {
    freq: 1.0,
    amp: 0.3,
    band: BAND,
};

/// Text laid out in dots: lines of glyphs [`ADVANCE`] dots apart, lines [`LEADING`] rows apart, all left-aligned.
/// Lower case reads as upper; a mark the font lacks is a blank cell ([`glyph`]).
#[derive(Clone, Debug, PartialEq)]
pub struct DotText {
    lines: Vec<String>,
    cols: u16,
    rows: u16,
    on: Vec<bool>,
}

impl DotText {
    /// `text` on one line.
    pub fn new(text: &str) -> DotText {
        DotText::from_lines(vec![text.to_string()])
    }

    /// `text` broken at spaces into lines of at most `max_chars` (a word longer than that is split).
    pub fn wrapped(text: &str, max_chars: usize) -> DotText {
        DotText::from_lines(wrap(text, max_chars))
    }

    fn from_lines(lines: Vec<String>) -> DotText {
        let widest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let cols = (widest as u16).saturating_mul(ADVANCE).saturating_sub(GAP);
        let n = lines.len() as u16;
        let rows = if n == 0 {
            0
        } else {
            n * ROWS as u16 + (n - 1) * LEADING
        };
        let mut on = vec![false; usize::from(cols) * usize::from(rows)];
        for (li, line) in lines.iter().enumerate() {
            let top = li as u16 * (ROWS as u16 + LEADING);
            for (ci, c) in line.chars().enumerate() {
                let left = ci as u16 * ADVANCE;
                for (r, bits) in glyph(c).iter().enumerate() {
                    for col in 0..COLS {
                        if bits >> (COLS - 1 - col) & 1 == 1 {
                            let (x, y) = (left + col as u16, top + r as u16);
                            on[usize::from(y) * usize::from(cols) + usize::from(x)] = true;
                        }
                    }
                }
            }
        }
        DotText {
            lines,
            cols,
            rows,
            on,
        }
    }

    /// The lines it was set in.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// Its cells as a grid of square dots.
    pub fn grid(&self) -> Grid {
        Grid::square(self.cols, self.rows)
    }

    /// Whether cell (`x`, `y`) is a dot of the text (false outside the grid).
    pub fn is_on(&self, x: u16, y: u16) -> bool {
        x < self.cols
            && y < self.rows
            && self.on[usize::from(y) * usize::from(self.cols) + usize::from(x)]
    }

    /// How many dots the text lights.
    pub fn lit(&self) -> usize {
        self.on.iter().filter(|o| **o).count()
    }
}

/// `text` broken at spaces into lines of at most `max_chars` characters (at least one); a longer word is split.
pub fn wrap(text: &str, max_chars: usize) -> Vec<String> {
    let max = max_chars.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        while word.len() > max {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            lines.push(word.drain(..max).collect());
        }
        let len = line.chars().count();
        if len > 0 && len + 1 + word.len() > max {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.extend(word);
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// A dot's state at a moment: how lit (0 dark, 1 lit) and how hot (a flash as it catches, 0 at rest).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DotLight {
    pub level: f32,
    pub heat: f32,
}

/// A text shown in dots and the schedule it is on: an ignite from dark, or a roll from the text before.
#[derive(Clone, Debug, PartialEq)]
pub struct DotType {
    to: DotText,
    from: Option<DotText>,
    cols: u16,
    rows: u16,
    places: Vec<f32>,
    start: f64,
    secs: f64,
    seed: u32,
}

impl DotType {
    /// `text`, dark until `at`, lit in [`WAVE`]'s order over `secs`; `seed` picks the shuffle.
    pub fn ignite(text: &DotText, at: f64, secs: f64, seed: u32) -> DotType {
        let mut d = DotType {
            to: text.clone(),
            from: None,
            cols: text.cols,
            rows: text.rows,
            places: Vec::new(),
            start: at,
            secs: secs.max(0.0),
            seed,
        };
        d.place();
        d
    }

    /// `text`, lit already: no schedule, no frame.
    pub fn lit(text: &DotText) -> DotType {
        DotType::ignite(text, f64::NEG_INFINITY, 0.0, 0)
    }

    /// Rolls to `next` from `at` over `secs`: the dots both texts light stay lit, the shown text's other dots drop out
    /// (in the first part of the roll) and `next`'s ignite in the wave's order. A roll that starts mid-schedule starts
    /// from the text as if it were fully lit.
    pub fn roll(&mut self, next: &DotText, at: f64, secs: f64) {
        let from = std::mem::replace(&mut self.to, next.clone());
        self.cols = from.cols.max(next.cols);
        self.rows = from.rows.max(next.rows);
        self.from = Some(from);
        self.start = at;
        self.secs = secs.max(0.0);
        self.seed = self.seed.wrapping_add(1);
        self.place();
    }

    /// Each cell's place in the order: the wave's, with [`JITTER`] of the shuffle's.
    fn place(&mut self) {
        let grid = Grid::square(self.cols, self.rows);
        let shuffle = Spread::Shuffle {
            seed: self.seed,
            band: 0.0,
        };
        let cols = usize::from(self.cols.max(1));
        self.places = (0..grid.cells())
            .map(|i| {
                let (x, y) = ((i % cols) as u16, (i / cols) as u16);
                let wave = cellfx::place(&WAVE, grid, x, y);
                let jit = cellfx::place(&shuffle, grid, x, y);
                (1.0 - JITTER) * wave + JITTER * jit
            })
            .collect();
    }

    /// The text it shows (or is rolling to).
    pub fn text(&self) -> &DotText {
        &self.to
    }

    /// The grid it paints: the larger of the two texts' during a roll.
    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// When the schedule ends: every later moment shows the text at rest.
    pub fn settles_at(&self) -> f64 {
        self.start + self.secs
    }

    /// Whether a frame at `now` differs from a later one.
    pub fn needs_frame(&self, now: f64) -> bool {
        now < self.settles_at()
    }

    /// The schedule's progress at `now`, 0 to 1.
    pub fn progress(&self, now: f64) -> f32 {
        if now >= self.settles_at() {
            1.0
        } else if now <= self.start || self.secs <= 0.0 {
            0.0
        } else {
            ((now - self.start) / self.secs) as f32
        }
    }

    /// Cell (`x`, `y`) at `now`: lit and hot as it catches, dark outside the text.
    pub fn dot(&self, x: u16, y: u16, now: f64) -> DotLight {
        let to = self.to.is_on(x, y);
        let from = self.from.as_ref().is_some_and(|f| f.is_on(x, y));
        if !to && !from {
            return DotLight::default();
        }
        let t = self.progress(now);
        if t >= 1.0 {
            return DotLight {
                level: if to { 1.0 } else { 0.0 },
                heat: 0.0,
            };
        }
        if to && from {
            return DotLight {
                level: 1.0,
                heat: 0.0,
            };
        }
        let place = self.places[usize::from(y) * usize::from(self.cols) + usize::from(x)];
        if to {
            let a = cellfx::alpha(place, t, BAND);
            DotLight {
                level: a,
                heat: 4.0 * a * (1.0 - a),
            }
        } else {
            // the old text's own dots go out in the first part of the roll, ahead of the new ones
            let a = cellfx::alpha(place, (t * 1.6).min(1.0), BAND);
            DotLight {
                level: 1.0 - a,
                heat: 0.0,
            }
        }
    }

    /// Every cell of the grid at `now`, row after row, into `out` (cleared first).
    pub fn dots(&self, now: f64, out: &mut Vec<DotLight>) {
        out.clear();
        for y in 0..self.rows {
            for x in 0..self.cols {
                out.push(self.dot(x, y, now));
            }
        }
    }
}

/// A tired display's flicker: one row of a text drops out for a moment, stutters back, and holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flicker {
    pub row: u16,
    pub start: f64,
}

impl Flicker {
    /// Whether beat `tick` brings a flicker to a text of `rows` rows, and on which row: about one beat in `every`
    /// (none when `every` is 0), picked by the hash of `seed` and the tick, so it is rare and never regular.
    pub fn on_beat(seed: u32, tick: u64, every: u32, rows: u16, at: f64) -> Option<Flicker> {
        if every == 0 || rows == 0 {
            return None;
        }
        let h = cellfx::mix(
            seed ^ cellfx::mix(tick as u32 ^ ((tick >> 32) as u32).wrapping_mul(0x9e37_79b9)),
        );
        h.is_multiple_of(every).then(|| Flicker {
            row: (cellfx::mix(h) % u32::from(rows)) as u16,
            start: at,
        })
    }

    /// Row `y`'s brightness at `now`: 1, except the flicker's own row while it lasts: out, a stutter back, out, then
    /// rising to 1 by [`FLICKER_SECS`].
    pub fn gain(&self, y: u16, now: f64) -> f32 {
        if y != self.row || now < self.start {
            return 1.0;
        }
        let s = ((now - self.start) / FLICKER_SECS) as f32;
        if s >= 1.0 {
            1.0
        } else if s < 0.25 {
            0.05
        } else if s < 0.4 {
            0.7
        } else if s < 0.7 {
            0.1
        } else {
            0.55 + 0.45 * (s - 0.7) / 0.3
        }
    }

    /// Whether a frame at `now` differs from a later one.
    pub fn needs_frame(&self, now: f64) -> bool {
        now < self.start + FLICKER_SECS
    }
}

#[cfg(test)]
#[path = "dot_type_tests.rs"]
mod tests;
