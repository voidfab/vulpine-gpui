//! A table's text cost has a ceiling. A log or trace table can carry a hostile cell (a 1 MiB
//! line, a pasted file); wrapping it costs in proportion to its bytes, so one cell could stall a frame. A
//! [`WrapBudget`] admits each cell's text before it is laid out: at most [`PER_CELL`] bytes of one cell, at most
//! [`PER_FRAME`] bytes across a frame's pass, and at most [`MAX_LINES`] wrapped lines. A cell over either budget is
//! [`Admit::Clipped`] to what is left, drawn with [`CLIPPED_MARK`] so the reader sees it was cut, and counted
//! ([`WrapBudget::clamped_cells`]) so a gate can see it too.
//!
//! Pure policy (std only); the table draws the clipped text it is handed. Numbers after quarry's word wrap (MIT OR
//! Apache-2.0; crates/quarry-workbench/src/word_wrap.rs:16-34: 2 lines, 4 KiB a cell, 128 KiB a frame), re-derived.

/// The most bytes of one cell laid out.
pub const PER_CELL: usize = 4 * 1024;
/// The most bytes laid out across one frame's pass.
pub const PER_FRAME: usize = 128 * 1024;
/// The most wrapped lines a cell takes.
pub const MAX_LINES: u8 = 2;
/// Drawn after a clipped cell's text.
pub const CLIPPED_MARK: &str = " \u{2026} [clipped]";

/// What a cell may lay out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admit {
    /// All of it.
    Full,
    /// Only its first `keep` bytes (on a character boundary when clipped with [`clip`]).
    Clipped { keep: usize },
}

/// One frame's text budget for a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrapBudget {
    pub per_cell: usize,
    pub per_frame: usize,
    pub max_lines: u8,
    used: usize,
    clamped: u64,
}

impl Default for WrapBudget {
    fn default() -> Self {
        WrapBudget::new(PER_CELL, PER_FRAME, MAX_LINES)
    }
}

impl WrapBudget {
    pub fn new(per_cell: usize, per_frame: usize, max_lines: u8) -> WrapBudget {
        WrapBudget {
            per_cell,
            per_frame,
            max_lines,
            used: 0,
            clamped: 0,
        }
    }

    /// A new frame's pass: the frame budget is whole again (the clamped count carries on).
    pub fn begin_frame(&mut self) {
        self.used = 0;
    }

    /// Admits a cell `cell_len` bytes long, spending from the frame's budget.
    pub fn admit(&mut self, cell_len: usize) -> Admit {
        let left = self.per_frame.saturating_sub(self.used);
        let allowed = self.per_cell.min(left);
        if cell_len <= allowed {
            self.used += cell_len;
            return Admit::Full;
        }
        self.used += allowed;
        self.clamped += 1;
        Admit::Clipped { keep: allowed }
    }

    /// The bytes laid out so far in this frame.
    pub fn used(&self) -> usize {
        self.used
    }

    /// Cells clipped since the budget was made.
    pub fn clamped_cells(&self) -> u64 {
        self.clamped
    }

    /// `text` admitted: whole, or cut on a character boundary at or before the kept bytes, with whether it was cut.
    pub fn clip<'a>(&mut self, text: &'a str) -> (&'a str, bool) {
        clip(text, self.admit(text.len()))
    }
}

/// `text` as `admit` allows it: whole, or its longest prefix on a character boundary within the kept bytes.
pub fn clip(text: &str, admit: Admit) -> (&str, bool) {
    match admit {
        Admit::Full => (text, false),
        Admit::Clipped { keep } => {
            let mut end = keep.min(text.len());
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            (&text[..end], true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_ask::time_per_call;

    #[test]
    fn the_449th_cell_of_a_40_by_12_pass_is_clamped_by_the_frame_budget() {
        let mut budget = WrapBudget::default();
        let cell = 292; // 448 cells of 292 bytes is 130,816; the 449th would pass 131,072.
        let admitted: Vec<Admit> = (0..40 * 12).map(|_| budget.admit(cell)).collect();
        assert!(admitted[..448].iter().all(|a| *a == Admit::Full));
        assert_eq!(
            admitted[448],
            Admit::Clipped {
                keep: 131_072 - 448 * 292
            }
        );
        assert!(admitted[449..]
            .iter()
            .all(|a| *a == Admit::Clipped { keep: 0 }));
        assert_eq!(budget.used(), PER_FRAME);
        assert_eq!(budget.clamped_cells(), 480 - 448);
        budget.begin_frame();
        assert_eq!(
            budget.admit(cell),
            Admit::Full,
            "a new frame, a whole budget"
        );
    }

    #[test]
    fn a_one_mib_cell_is_clipped_to_the_cell_budget() {
        let mut budget = WrapBudget::default();
        assert_eq!(budget.admit(1 << 20), Admit::Clipped { keep: PER_CELL });
        assert_eq!(budget.clamped_cells(), 1);
    }

    #[test]
    fn clipping_keeps_whole_characters() {
        let text = "\u{e9}".repeat(10); // two bytes each
        assert_eq!(
            clip(&text, Admit::Clipped { keep: 5 }),
            ("\u{e9}\u{e9}", true)
        );
        assert_eq!(clip("short", Admit::Full), ("short", false));
    }

    #[test]
    fn three_hostile_rows_cost_a_bounded_pass() {
        // Receipt: three rows with a 1 MiB cell each, laid out unbounded vs through the budget.
        let huge = "x".repeat(1 << 20);
        let rows: Vec<[&str; 4]> = (0..3)
            .map(|_| ["id", "host", huge.as_str(), "ok"])
            .collect();
        let unbounded: usize = rows.iter().flatten().map(|c| c.len()).sum();
        let mut bounded = 0;
        let pass = |bounded: &mut usize| {
            let mut budget = WrapBudget::default();
            for row in &rows {
                for cell in row {
                    *bounded += budget.clip(cell).0.len();
                }
            }
            budget.clamped_cells()
        };
        let clamped = pass(&mut bounded);
        assert_eq!(clamped, 3);
        assert!(bounded <= 3 * PER_CELL + 64, "{bounded}");
        let per_pass = time_per_call(50, || {
            let mut n = 0;
            pass(&mut n);
        });
        println!(
            "receipt table-budget: unbounded {unbounded} B, bounded {bounded} B, {clamped} cells clipped, {:.1} us a pass",
            per_pass.as_secs_f64() * 1e6
        );
    }
}
