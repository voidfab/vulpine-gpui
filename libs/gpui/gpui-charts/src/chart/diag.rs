//! Typed row diagnostics: a chart says what it could not draw instead of dropping it quietly. After generativecharts'
//! chart diagnostics (MIT, Copyright (c) 2026 Kasturi Khanke; `LICENSE-generativecharts` beside this crate's manifest:
//! packages/chartkit/src/diagnostics.tsx's `summarize` and types.ts' codes and missing-value strategies), written
//! from the MIT logic; no React.
//!
//! - [`diagnose`]: rows in, one [`Diagnostic`] per code and key that found anything: its [`DiagCode`], the key, how
//!   many rows and the first [`FIRST_ROWS`] row indices, and a sentence;
//! - [`Missing`]: what a chart does with a value it cannot draw (leave a gap, connect across, draw zero, drop the row),
//!   [`Missing::apply`] over a column.
//!
//! Rows are anything that answers [`RowFields::field`] with a [`Datum`]; a map of names to datums does.
//!
//! Library-shaped: names and numbers in, words out; no vulpine type.

use std::collections::BTreeMap;

/// A diagnostic names at most this many row indices (diagnostics.tsx's `slice(0, 8)`).
pub const FIRST_ROWS: usize = 8;

/// One cell of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Datum {
    Num(f64),
    Text(String),
    Empty,
}

/// A row a chart reads by key.
pub trait RowFields {
    /// The cell under `key` ([`Datum::Empty`] when the row has none).
    fn field(&self, key: &str) -> Datum;
}

impl RowFields for BTreeMap<String, Datum> {
    fn field(&self, key: &str) -> Datum {
        self.get(key).cloned().unwrap_or(Datum::Empty)
    }
}

/// What went wrong with a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagCode {
    /// A numeric value is there but is not a finite number.
    InvalidNumber,
    /// A numeric value is not there.
    MissingNumber,
    /// A structural (category) value is empty.
    InvalidCategory,
    /// The x value cannot be placed on the axis.
    InvalidX,
}

impl DiagCode {
    /// The code as generativecharts spells it.
    pub fn key(self) -> &'static str {
        match self {
            DiagCode::InvalidNumber => "invalid-number",
            DiagCode::MissingNumber => "missing-number",
            DiagCode::InvalidCategory => "invalid-category",
            DiagCode::InvalidX => "invalid-x",
        }
    }
}

/// One finding: a code, the key it is about, how many rows and which (the first [`FIRST_ROWS`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub code: DiagCode,
    pub key: String,
    pub count: usize,
    pub rows: Vec<usize>,
    pub message: String,
}

impl Diagnostic {
    fn new(code: DiagCode, key: &str, rows: Vec<usize>) -> Diagnostic {
        let n = rows.len();
        let s = if n == 1 { "row" } else { "rows" };
        let message = match code {
            DiagCode::MissingNumber => {
                format!("{n} {s} missing a number for \u{201c}{key}\u{201d}")
            }
            DiagCode::InvalidNumber => {
                format!("{n} {s} with a value that is not a number for \u{201c}{key}\u{201d}")
            }
            DiagCode::InvalidCategory => format!("{n} {s} with an empty \u{201c}{key}\u{201d}"),
            DiagCode::InvalidX => {
                format!("{n} {s} that cannot be placed on the \u{201c}{key}\u{201d} axis")
            }
        };
        Diagnostic {
            code,
            key: key.to_owned(),
            count: n,
            rows: rows.into_iter().take(FIRST_ROWS).collect(),
            message,
        }
    }

    /// A chip's words: "1 row missing a number for “barge stop”".
    pub fn chip(&self) -> &str {
        &self.message
    }
}

fn number(d: &Datum) -> Option<f64> {
    match d {
        Datum::Num(v) if v.is_finite() => Some(*v),
        Datum::Text(t) => t.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
        _ => None,
    }
}

fn empty(d: &Datum) -> bool {
    match d {
        Datum::Empty => true,
        Datum::Text(t) => t.trim().is_empty(),
        Datum::Num(_) => false,
    }
}

/// Every problem `rows` have for a chart reading `numeric` keys as numbers, `structural` keys as categories and `x`
/// (when given) as a numeric axis: missing and invalid numbers per numeric key, empty categories per structural key,
/// and x values that cannot be placed. Codes in that order, keys in the order given; a key with nothing wrong says
/// nothing.
pub fn diagnose<R: RowFields>(
    rows: &[R],
    numeric: &[&str],
    structural: &[&str],
    x: Option<&str>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for key in numeric {
        let (mut missing, mut invalid) = (Vec::new(), Vec::new());
        for (i, row) in rows.iter().enumerate() {
            let d = row.field(key);
            if empty(&d) {
                missing.push(i);
            } else if number(&d).is_none() {
                invalid.push(i);
            }
        }
        if !missing.is_empty() {
            out.push(Diagnostic::new(DiagCode::MissingNumber, key, missing));
        }
        if !invalid.is_empty() {
            out.push(Diagnostic::new(DiagCode::InvalidNumber, key, invalid));
        }
    }
    for key in structural {
        let bad: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| empty(&r.field(key)))
            .map(|(i, _)| i)
            .collect();
        if !bad.is_empty() {
            out.push(Diagnostic::new(DiagCode::InvalidCategory, key, bad));
        }
    }
    if let Some(key) = x {
        let bad: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| number(&r.field(key)).is_none())
            .map(|(i, _)| i)
            .collect();
        if !bad.is_empty() {
            out.push(Diagnostic::new(DiagCode::InvalidX, key, bad));
        }
    }
    out
}

/// What a chart does with a value it cannot draw (types.ts' MissingValueStrategy).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    /// Leave a gap where it would be.
    #[default]
    Gap,
    /// Draw across it, as if the row were not there (a line); a bar chart leaves a gap.
    Connect,
    /// Draw it as zero.
    Zero,
    /// Drop the row.
    Filter,
}

impl Missing {
    /// A column after the rule: `Gap` and `Connect` keep the row as `None` (the chart decides how to cross it),
    /// `Zero` makes it `Some(0)`, `Filter` drops it. Returns each kept value with its row index.
    pub fn apply(self, column: &[Option<f64>]) -> Vec<(usize, Option<f64>)> {
        column
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let v = v.filter(|v| v.is_finite());
                match (self, v) {
                    (_, Some(v)) => Some((i, Some(v))),
                    (Missing::Gap | Missing::Connect, None) => Some((i, None)),
                    (Missing::Zero, None) => Some((i, Some(0.0))),
                    (Missing::Filter, None) => None,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(label: &str, ms: Datum) -> BTreeMap<String, Datum> {
        BTreeMap::from([
            ("leg".to_owned(), Datum::Text(label.to_owned())),
            ("ms".to_owned(), ms),
            ("at".to_owned(), Datum::Num(1.0)),
        ])
    }

    #[test]
    fn four_codes_on_a_row_set_with_one_nan_and_one_empty_category() {
        let rows = vec![
            row("hearing", Datum::Num(960.0)),
            row("model", Datum::Num(f64::NAN)),
            row("", Datum::Num(370.0)),
            row("speech", Datum::Empty),
            BTreeMap::from([
                ("leg".to_owned(), Datum::Text("paint".to_owned())),
                ("ms".to_owned(), Datum::Text("9".to_owned())),
                ("at".to_owned(), Datum::Text("soon".to_owned())),
            ]),
        ];
        let found = diagnose(&rows, &["ms"], &["leg"], Some("at"));
        let codes: Vec<(DiagCode, usize, Vec<usize>)> = found
            .iter()
            .map(|d| (d.code, d.count, d.rows.clone()))
            .collect();
        assert_eq!(
            codes,
            vec![
                (DiagCode::MissingNumber, 1, vec![3]),
                (DiagCode::InvalidNumber, 1, vec![1]),
                (DiagCode::InvalidCategory, 1, vec![2]),
                (DiagCode::InvalidX, 1, vec![4]),
            ]
        );
        assert_eq!(
            found[0].chip(),
            "1 row missing a number for \u{201c}ms\u{201d}"
        );
        assert_eq!(found[1].code.key(), "invalid-number");
        assert!(
            diagnose(&rows[..1], &["ms"], &["leg"], Some("at")).is_empty(),
            "a clean row says nothing"
        );
    }

    #[test]
    fn a_diagnostic_names_at_most_eight_rows_but_counts_them_all() {
        let rows: Vec<_> = (0..20).map(|_| row("x", Datum::Empty)).collect();
        let found = diagnose(&rows, &["ms"], &[], None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].count, 20);
        assert_eq!(found[0].rows, (0..8).collect::<Vec<_>>());
        assert_eq!(
            found[0].message,
            "20 rows missing a number for \u{201c}ms\u{201d}"
        );
    }

    #[test]
    fn the_missing_rules() {
        let col = [Some(1.0), None, Some(f64::NAN), Some(4.0)];
        assert_eq!(
            Missing::Gap.apply(&col),
            vec![(0, Some(1.0)), (1, None), (2, None), (3, Some(4.0))]
        );
        assert_eq!(Missing::Connect.apply(&col), Missing::Gap.apply(&col));
        assert_eq!(
            Missing::Zero.apply(&col),
            vec![
                (0, Some(1.0)),
                (1, Some(0.0)),
                (2, Some(0.0)),
                (3, Some(4.0))
            ]
        );
        assert_eq!(
            Missing::Filter.apply(&col),
            vec![(0, Some(1.0)), (3, Some(4.0))]
        );
    }
}
