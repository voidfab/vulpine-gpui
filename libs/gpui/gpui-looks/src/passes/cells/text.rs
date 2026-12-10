//! What a cell grid shows: a character a cell with its ink, an optional fill and its lines, row after row; plain data,
//! no GPU. [`wrap`] breaks a line of words to a width, so a transcript fits its columns.

/// One cell's character and colours (sRGB bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub ink: [u8; 3],
    /// The cell's background; none shows the grid's ground.
    pub fill: Option<[u8; 3]>,
    pub underline: bool,
    pub strike: bool,
}

impl Cell {
    /// An empty cell (a space, no fill).
    pub const BLANK: Cell = Cell {
        ch: ' ',
        ink: [255, 255, 255],
        fill: None,
        underline: false,
        strike: false,
    };

    pub fn new(ch: char, ink: [u8; 3]) -> Cell {
        Cell {
            ch,
            ink,
            ..Cell::BLANK
        }
    }
}

/// A grid of cells, row 0 at the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cells {
    cols: u16,
    rows: u16,
    cells: Vec<Cell>,
}

impl Cells {
    /// `cols` x `rows` blank cells (at least one of each).
    pub fn new(cols: u16, rows: u16) -> Cells {
        let (cols, rows) = (cols.max(1), rows.max(1));
        Cells {
            cols,
            rows,
            cells: vec![Cell::BLANK; usize::from(cols) * usize::from(rows)],
        }
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// Every cell, row after row.
    pub fn as_slice(&self) -> &[Cell] {
        &self.cells
    }

    /// The cell at column `x`, row `y` (none outside the grid).
    pub fn get(&self, x: u16, y: u16) -> Option<&Cell> {
        (x < self.cols && y < self.rows)
            .then(|| &self.cells[usize::from(y) * usize::from(self.cols) + usize::from(x)])
    }

    /// Sets the cell at column `x`, row `y` (a cell outside the grid is ignored).
    pub fn set(&mut self, x: u16, y: u16, cell: Cell) {
        if x < self.cols && y < self.rows {
            self.cells[usize::from(y) * usize::from(self.cols) + usize::from(x)] = cell;
        }
    }

    /// Writes `text` from column `x` of row `y` in `ink`, one character a cell, clipped at the row's end (a control
    /// character is a space); the cells written.
    pub fn write(&mut self, x: u16, y: u16, text: &str, ink: [u8; 3]) -> u16 {
        if y >= self.rows {
            return 0;
        }
        let mut n = 0;
        for (k, ch) in text.chars().enumerate() {
            let Some(col) = u16::try_from(k).ok().and_then(|k| x.checked_add(k)) else {
                break;
            };
            if col >= self.cols {
                break;
            }
            let ch = if ch.is_control() { ' ' } else { ch };
            self.set(col, y, Cell::new(ch, ink));
            n += 1;
        }
        n
    }

    /// Fills row `y`'s background (none clears it).
    pub fn fill_row(&mut self, y: u16, fill: Option<[u8; 3]>) {
        for x in 0..self.cols {
            if let Some(mut cell) = self.get(x, y).copied() {
                cell.fill = fill;
                self.set(x, y, cell);
            }
        }
    }

    /// Every cell blank again.
    pub fn clear(&mut self) {
        self.cells.fill(Cell::BLANK);
    }
}

/// `text` broken at spaces into lines of at most `width` characters (a word longer than the width is cut at it);
/// runs of spaces fold to one, and an empty text is no lines.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut len = 0usize;
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        while word.len() > width {
            if len > 0 {
                lines.push(std::mem::take(&mut line));
                len = 0;
            }
            lines.push(word.drain(..width).collect());
        }
        let need = if len == 0 {
            word.len()
        } else {
            len + 1 + word.len()
        };
        if need > width {
            lines.push(std::mem::take(&mut line));
            len = 0;
        }
        if len > 0 {
            line.push(' ');
            len += 1;
        }
        line.extend(word.iter());
        len += word.len();
    }
    if len > 0 {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
