//! A dot-matrix board on the CPU: a grid of cells, each lit from 0 (dark) to 1 (full), and the builders that turn
//! numbers into one: a sparkline, bars, a quantized heat grid, a scrolling level history, a shuffled gauge, a line of
//! dot-font text and an identity glyph. Pure data: no GPU, no window, no clock. [`Grid`] is where a board's dots land
//! on a screen's device pixels.
//!
//! Any board can be shown through a shape-ordered transition ([`Board::revealed`]): vulpine-gpui-motion's cellfx on the
//! board's square cells, a radial, spiral or diamond reveal (and the rest of its grammar) at a time.

use vulpine_gpui_motion::cellfx;

use super::font;

/// A grid of cells, row 0 at the top, each lit 0..=1.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    cols: u16,
    rows: u16,
    levels: Vec<f32>,
}

impl Board {
    /// A dark board `cols` x `rows`.
    pub fn new(cols: u16, rows: u16) -> Board {
        Board {
            cols,
            rows,
            levels: vec![0.0; usize::from(cols) * usize::from(rows)],
        }
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// The cells, row after row.
    pub fn levels(&self) -> &[f32] {
        &self.levels
    }

    /// The cell at column `c`, row `r` (0 outside the board).
    pub fn get(&self, c: i32, r: i32) -> f32 {
        if c < 0 || r < 0 || c >= i32::from(self.cols) || r >= i32::from(self.rows) {
            return 0.0;
        }
        self.levels[r as usize * usize::from(self.cols) + c as usize]
    }

    /// Lights the cell at column `c`, row `r` to `level` (clamped to 0..=1); a cell outside the board is ignored.
    pub fn set(&mut self, c: i32, r: i32, level: f32) {
        if c < 0 || r < 0 || c >= i32::from(self.cols) || r >= i32::from(self.rows) {
            return;
        }
        self.levels[r as usize * usize::from(self.cols) + c as usize] = level.clamp(0.0, 1.0);
    }

    /// The cells, row after row, to change in place (a [`cellfx::Fx`] applied by hand).
    pub fn levels_mut(&mut self) -> &mut [f32] {
        &mut self.levels
    }

    /// The board's cells as a cellfx grid: square cells (a row weight of 1).
    pub fn cell_grid(&self) -> cellfx::Grid {
        cellfx::Grid::square(self.cols, self.rows)
    }

    /// The board as `fx` shows it `now` seconds from its start: each cell's level made what the effect makes of it
    /// (a reveal: dark to the level in the effect's order). At and after [`cellfx::Fx::settles_at`] it is the effect's
    /// end (for a reveal, this board itself), so a host that stops asking for frames there draws its last frame.
    pub fn revealed(&self, fx: &cellfx::Fx, now: f64) -> Board {
        let mut board = self.clone();
        let grid = board.cell_grid();
        fx.apply(now, &mut board.levels, grid);
        for level in &mut board.levels {
            *level = level.clamp(0.0, 1.0);
        }
        board
    }

    /// A copy of this board scaled up `k` times, each cell a `k` x `k` block (a dot-font line made big).
    pub fn scaled(&self, k: u16) -> Board {
        let k = k.max(1);
        let mut board = Board::new(self.cols.saturating_mul(k), self.rows.saturating_mul(k));
        for y in 0..i32::from(board.rows) {
            for x in 0..i32::from(board.cols) {
                board.set(x, y, self.get(x / i32::from(k), y / i32::from(k)));
            }
        }
        board
    }

    /// Cells lit at half or more.
    pub fn lit(&self) -> usize {
        self.levels.iter().filter(|v| **v >= 0.5).count()
    }

    /// Copies `other` onto this board with its top-left at column `c`, row `r` (cells off the board are dropped).
    pub fn blit(&mut self, other: &Board, c: i32, r: i32) {
        for y in 0..i32::from(other.rows) {
            for x in 0..i32::from(other.cols) {
                self.set(c + x, r + y, other.get(x, y));
            }
        }
    }
}

/// `v` (0..=1) rounded to `steps` levels (0 and 1 included); `steps` under 2 is on or off at a half.
pub fn quantize(v: f32, steps: u32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if steps < 2 {
        return if v >= 0.5 { 1.0 } else { 0.0 };
    }
    let n = (steps - 1) as f32;
    (v * n).round() / n
}

/// A column filled from the bottom to `v` of `rows` dots: whole dots lit, the top one lit by the remainder (a dot
/// at a fraction reads as an LED part-way on).
fn column_from_bottom(board: &mut Board, c: i32, v: f32) {
    let rows = i32::from(board.rows);
    let height = v.clamp(0.0, 1.0) * rows as f32;
    for k in 0..rows {
        let lit = (height - k as f32).clamp(0.0, 1.0);
        board.set(c, rows - 1 - k, lit);
    }
}

/// One bar per value (0..=1), one column wide, filled from the bottom: a level sparkline.
pub fn sparkline(values: &[f32], rows: u16) -> Board {
    let mut board = Board::new(values.len().min(usize::from(u16::MAX)) as u16, rows);
    for (c, v) in values.iter().enumerate() {
        column_from_bottom(&mut board, c as i32, *v);
    }
    board
}

/// A bar chart as dots: each value (0..=1) a bar `width` columns wide, `gap` dark columns between bars.
pub fn bars(values: &[f32], rows: u16, width: u16, gap: u16) -> Board {
    let n = values.len() as u32;
    let cols =
        (n * u32::from(width) + n.saturating_sub(1) * u32::from(gap)).min(u32::from(u16::MAX));
    let mut board = Board::new(cols as u16, rows);
    for (i, v) in values.iter().enumerate() {
        let left = i as i32 * i32::from(width + gap);
        for x in 0..i32::from(width) {
            column_from_bottom(&mut board, left + x, *v);
        }
    }
    board
}

/// A heat grid `cols` x `rows` from `values` (row after row, 0..=1), each cell quantized to `steps` levels.
pub fn heat(values: &[f32], cols: u16, rows: u16, steps: u32) -> Board {
    let mut board = Board::new(cols, rows);
    for (i, v) in values
        .iter()
        .take(usize::from(cols) * usize::from(rows))
        .enumerate()
    {
        let (c, r) = (i % usize::from(cols), i / usize::from(cols));
        board.set(c as i32, r as i32, quantize(*v, steps));
    }
    board
}

/// A level history `cols` wide: the newest `cols` levels (0..=1, oldest first), right-aligned, each a bar mirrored
/// about the middle row (a waveform's envelope), its outer dots lit by the remainder.
pub fn history(levels: &[f32], cols: u16, rows: u16) -> Board {
    let mut board = Board::new(cols, rows);
    let shown = &levels[levels.len().saturating_sub(usize::from(cols))..];
    let start = i32::from(cols) - shown.len() as i32;
    let mid = (f32::from(rows) - 1.0) * 0.5;
    for (i, v) in shown.iter().enumerate() {
        let reach = v.clamp(0.0, 1.0) * f32::from(rows) * 0.5;
        for r in 0..i32::from(rows) {
            let away = (r as f32 - mid).abs();
            // a center dot is always lit by any level; the rest by how far the half-height reaches past them
            let lit = (reach - away + 0.5).clamp(0.0, 1.0);
            board.set(start + i as i32, r, if *v > 0.0 { lit } else { 0.0 });
        }
    }
    board
}

/// xorshift32: a fixed, portable sequence.
fn next(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

/// The order a shuffled gauge of `n` dots lights its dots in, from `seed` (Fisher-Yates over xorshift32).
pub fn gauge_order(n: usize, seed: u32) -> Vec<u32> {
    let mut order: Vec<u32> = (0..n as u32).collect();
    let mut s = seed.max(1);
    for i in (1..n).rev() {
        let j = next(&mut s) as usize % (i + 1);
        order.swap(i, j);
    }
    order
}

/// A shuffled dot gauge `cols` x `rows` showing `fraction` (0..=1): the first `fraction` of the dots in the fixed
/// order [`gauge_order`] lit. A higher reading only adds dots, so the gauge never twinkles as it moves: the fill
/// reads as scattered and alive, yet a dot that is on stays on until the reading falls past it.
pub fn gauge(fraction: f32, cols: u16, rows: u16, seed: u32) -> Board {
    let mut board = Board::new(cols, rows);
    let n = usize::from(cols) * usize::from(rows);
    let lit = (fraction.clamp(0.0, 1.0) * n as f32).round() as usize;
    for cell in gauge_order(n, seed).into_iter().take(lit) {
        let cell = cell as usize;
        board.set(
            (cell % usize::from(cols)) as i32,
            (cell / usize::from(cols)) as i32,
            1.0,
        );
    }
    board
}

/// A line of text in the 5 x 7 dot font ([`font`]), upper-cased, one dark column between letters. A character the
/// font lacks is a blank.
pub fn text(word: &str) -> Board {
    let glyphs: Vec<[u8; font::ROWS]> = word.chars().map(font::glyph).collect();
    let cols = (glyphs.len() * (font::COLS + 1))
        .saturating_sub(1)
        .min(usize::from(u16::MAX));
    let mut board = Board::new(cols as u16, font::ROWS as u16);
    for (i, rows) in glyphs.iter().enumerate() {
        let left = (i * (font::COLS + 1)) as i32;
        for (r, bits) in rows.iter().enumerate() {
            for c in 0..font::COLS {
                if bits >> (font::COLS - 1 - c) & 1 == 1 {
                    board.set(left + c as i32, r as i32, 1.0);
                }
            }
        }
    }
    board
}

/// A marquee: `word` in the dot font `scale` times its size, centred on a `cols` x `rows` board whose other cells glow
/// at `ground` (0 for dark LEDs), so a shape-ordered reveal shows its front on the whole board and not only on the
/// letters. A word wider or taller than the board is clipped at its edges.
pub fn marquee(word: &str, scale: u16, cols: u16, rows: u16, ground: f32) -> Board {
    let mut board = Board::new(cols, rows);
    let ground = ground.clamp(0.0, 1.0);
    board.levels.fill(ground);
    let line = text(word).scaled(scale);
    let left = (i32::from(cols) - i32::from(line.cols())) / 2;
    let top = (i32::from(rows) - i32::from(line.rows())) / 2;
    for y in 0..i32::from(line.rows()) {
        for x in 0..i32::from(line.cols()) {
            let v = line.get(x, y);
            if v > 0.0 {
                board.set(left + x, top + y, v.max(ground));
            }
        }
    }
    board
}

/// The identity glyph's field (17 x 9, the drunken-bishop field).
pub const IDENTITY: (u16, u16) = (17, 9);

/// 64-bit FNV-1a of `bytes` from `basis`.
fn fnv1a(bytes: &[u8], basis: u64) -> u64 {
    bytes.iter().fold(basis, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// A dot-matrix identity glyph for `id` (a session id, any string): a bishop walks the 17 x 9 field from its center,
/// each 2 bits of the id's hash one diagonal step (walls hold it), and each cell is lit by how often the walk
/// crossed it (square-root scaled, so a single crossing still shows). The same id always draws the same glyph;
/// different ids draw visibly different ones. The drunken-bishop walk is the technique reference (re-derived).
pub fn identity(id: &str) -> Board {
    let (cols, rows) = IDENTITY;
    let mut visits = vec![0u32; usize::from(cols) * usize::from(rows)];
    let (mut x, mut y) = (i32::from(cols) / 2, i32::from(rows) / 2);
    let mut basis = 0xcbf2_9ce4_8422_2325u64;
    for _ in 0..2 {
        let h = fnv1a(id.as_bytes(), basis);
        basis = h ^ 0x9e37_79b9_7f4a_7c15;
        for step in 0..32 {
            let bits = (h >> (step * 2)) & 3;
            x = (x + if bits & 1 == 1 { 1 } else { -1 }).clamp(0, i32::from(cols) - 1);
            y = (y + if bits & 2 == 2 { 1 } else { -1 }).clamp(0, i32::from(rows) - 1);
            visits[y as usize * usize::from(cols) + x as usize] += 1;
        }
    }
    let most = visits.iter().copied().max().unwrap_or(1).max(1) as f32;
    let mut board = Board::new(cols, rows);
    for (i, v) in visits.iter().enumerate() {
        if *v > 0 {
            let level = (*v as f32 / most).sqrt().max(0.3);
            board.set(
                (i % usize::from(cols)) as i32,
                (i / usize::from(cols)) as i32,
                level,
            );
        }
    }
    board
}

/// Whether a grid's dots land on whole device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Snap {
    /// The pitch, the dot and the origin rounded to whole device pixels: every dot covers the same pixels, so a
    /// grid never twinkles as it moves or zooms.
    #[default]
    Device,
    /// Placed at the exact (fractional) pixel: each dot's coverage depends on where it falls, and a zoom shimmers.
    Loose,
}

/// Where a board's dots land, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The board's top-left.
    pub origin: [f32; 2],
    /// From one dot's cell to the next.
    pub pitch: f32,
    /// A dot's width (its diameter, or a square's side).
    pub dot: f32,
}

impl Grid {
    /// The grid for a board placed at `at` points with `pitch_pt` and `dot_pt`, on a screen of `scale` device pixels
    /// per point. [`Snap::Device`] rounds each to whole pixels (a pitch of at least 1, a dot between 1 and the pitch).
    pub fn new(at: [f32; 2], pitch_pt: f32, dot_pt: f32, scale: f32, snap: Snap) -> Grid {
        let pitch = pitch_pt * scale;
        let dot = dot_pt * scale;
        match snap {
            Snap::Device => {
                let pitch = pitch.round().max(1.0);
                Grid {
                    origin: [(at[0] * scale).round(), (at[1] * scale).round()],
                    pitch,
                    dot: dot.round().clamp(1.0, pitch),
                }
            }
            Snap::Loose => Grid {
                origin: [at[0] * scale, at[1] * scale],
                pitch: pitch.max(0.25),
                dot: dot.clamp(0.25, pitch.max(0.25)),
            },
        }
    }

    /// The fractional pixel offset of cell `i`'s dot (its left edge, along one axis): one value for every cell of a
    /// snapped grid, a spread of values for a loose one (the cause of a shimmer).
    pub fn phase(&self, i: u32) -> f32 {
        let left = self.origin[0] + i as f32 * self.pitch + (self.pitch - self.dot) * 0.5;
        left - left.floor()
    }
}

#[cfg(test)]
#[path = "board_tests.rs"]
mod tests;
