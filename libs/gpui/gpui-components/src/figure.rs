//! Sourced text figures with one seekable arrival for a terminal or a native cell grid.
//!
//! Port of glyph-kit (MIT, Copyright (c) 2026 Alexander Traykov; see `LICENSE-glyph-kit.txt`).
//! `guard` → [`validate`], `core` and `areas/metrics` → [`render`], `arrive` → [`arrive`] and
//! [`TextFigure::frame`], `live/grid` → [`CellLight`]. Four numeric kinds, inline data, one-column labels.
//! Source is a required attribution, not proof: a host must still establish its trust in a producer.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

mod metrics;

/// Maximum line length in display cells. A wider host gets the same layout.
pub const MAX_WIDTH: usize = 80;
/// The clock quantum, in milliseconds.
pub const STEP_MS: u64 = 40;
/// Reference time between live grid steps. Hosts can sample fractional steps.
pub const LIVE_STEP_MS: u64 = 120;
/// Last possible visible change, including both shade steps.
pub const MAX_MS: u64 = 600;
/// Time from the start of the arrival, in milliseconds.
pub type DelayMs = u64;
const STAMP: &str = "SAMPLE DATA";

/// Light on a character grid for one sample. Crossings take the brighter
/// packet, never an additive flash. No retained time or independent wake.
#[derive(Default)]
pub struct CellLight {
    levels: std::collections::BTreeMap<(u16, u16), f32>,
}

impl CellLight {
    /// Deposit a packet at a fractional route index, with a 3.2-cell tail.
    pub fn packet(&mut self, route: &[(u16, u16)], head: f32) {
        if !head.is_finite() || head < -1. || head > route.len() as f32 + 3. {
            return;
        }
        let start = (head - 3.2).max(0.).ceil() as usize;
        for (index, &cell) in route.iter().enumerate().skip(start).take(5) {
            let d = head - index as f32;
            let light = if d < 0. { 1. + d } else { 1. - d / 3.2 };
            if light > 0. {
                let level = self.levels.entry(cell).or_default();
                *level = level.max(light);
            }
        }
    }

    /// Shaded route, leaving unlit cells untouched.
    pub fn glyph(&self, cell: (u16, u16)) -> Option<char> {
        match *self.levels.get(&cell)? {
            v if v >= 0.82 => Some('▓'),
            v if v >= 0.58 => Some('▒'),
            v if v >= 0.33 => Some('░'),
            v if v >= 0.12 => Some('·'),
            _ => None,
        }
    }

    /// ASCII alternative where a shaded block would look like data.
    pub fn spark(&self, cell: (u16, u16)) -> Option<char> {
        let index = (self.levels.get(&cell)? * 7.).round() as usize;
        (index != 0).then(|| char::from(b" .:+*#%@"[index]))
    }
}

/// The four schemas supported by [`FigureSpec::data`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MetricKind {
    /// Decreasing counts, share of start and share retained at each step.
    Funnel,
    /// Measured amounts and optional additional projections on one scale.
    Forecast,
    /// A series with optional interior gaps.
    Sparkline,
    /// A rectangular density grid in 0..=1.
    Heatmap,
}

/// An untrusted figure request. Decoding the envelope does not admit the data: call [`render`].
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FigureSpec {
    /// Selects the data and option schemas.
    pub kind: MetricKind,
    /// Optional heading outside the figure body.
    pub title: Option<String>,
    /// Purpose, included in the accessible reading.
    pub intent: Option<String>,
    /// Required for all four kinds. `Sample` and `Illustrative` prefixes mark examples.
    pub source: Option<String>,
    /// Inline values; never a file or a command.
    pub data: Value,
    /// Only the selected kind's layout options, e.g. `{"width":30}` for a funnel.
    #[serde(default = "empty_options")]
    pub options: Value,
    /// Optional introduction, never a replacement for values or attribution.
    pub label: Option<String>,
}

fn empty_options() -> Value {
    Value::Object(Default::default())
}

/// A refusal, with a stable reason and no untrusted input reflected into the error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FigureError {
    /// Attribution absent or blank.
    Source,
    /// User text outside the one-column character set or length limits.
    Text,
    /// Data shape, range or relationship is invalid.
    Data(&'static str),
    /// A layout option does not apply or is out of bounds.
    Options,
    /// A full, unambiguous reading cannot fit the given width.
    Width,
}

impl fmt::Display for FigureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Source => {
                "numeric figures need a source; start with Sample for illustrative data"
            }
            Self::Text => "expected short, visible, single-column text without controls",
            Self::Data(reason) => reason,
            Self::Options => "invalid options for this figure kind",
            Self::Width => "not enough columns to show the complete figure",
        })
    }
}

impl std::error::Error for FigureError {}

// The native grid uses one scalar per cell. Accept a bounded single-column alphabet on both
// surfaces; don't treat an escape, invisible prefix, combining mark or wide glyph as one cell.
fn text(s: &str, limit: usize) -> Result<(), FigureError> {
    if s.len() > limit * 3 || s.trim().is_empty() || s.chars().count() > limit || !s.chars().all(|ch| {
        matches!(ch, ' '..='~' | '¡'..='¬' | '®'..='ÿ' | '–' | '—' | '…' | '’' | '“' | '”' | '→')
    }) {
        return Err(FigureError::Text);
    }
    Ok(())
}

/// Validate provenance and all input relationships at the full layout width.
///
/// # Errors
/// Returns the same refusal as [`render`] at [`MAX_WIDTH`].
pub fn validate(spec: &FigureSpec) -> Result<(), FigureError> {
    prepare(spec, MAX_WIDTH).map(|_| ())
}

struct Prepared<'a> {
    source: &'a str,
    sample: bool,
    drawing: metrics::Drawing,
}

fn prepare(spec: &FigureSpec, width: usize) -> Result<Prepared<'_>, FigureError> {
    // Every valid shape contains numbers, including zero. Check this before inspecting nested
    // data, so an unexpected shape or a string pretending to be a number can't evade the guard.
    let source = spec.source.as_deref().ok_or(FigureError::Source)?;
    if source.trim().is_empty() {
        return Err(FigureError::Source);
    }
    text(source, 256)?;
    let source = source.trim();
    let sample = ["sample", "illustrative"].iter().any(|prefix| {
        source
            .get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
    });
    for s in [&spec.title, &spec.intent, &spec.label]
        .into_iter()
        .flatten()
    {
        text(s, 256)?;
    }
    if width == 0 || (sample && width < STAMP.len()) {
        return Err(FigureError::Width);
    }
    let drawing = metrics::layout(spec, width)?;
    if drawing.lines.iter().any(|row| row.chars().count() > width) {
        return Err(FigureError::Width);
    }
    Ok(Prepared {
        source,
        sample,
        drawing,
    })
}

/// Lay out the entire body once. Short bars yield space to labels, never to the detriment of values.
///
/// # Errors
/// Rejects unsafe text, missing provenance, invalid shapes/options or a width too small for the data.
pub fn render(spec: &FigureSpec, width: usize) -> Result<TextFigure, FigureError> {
    let Prepared {
        source,
        sample,
        drawing,
    } = prepare(spec, width.min(MAX_WIDTH))?;
    let mut lines = drawing.lines;
    let mut cols = lines
        .iter()
        .map(|s| s.chars().count())
        .max()
        .unwrap_or(0)
        .max(drawing.min_cols);
    let mut reading = Vec::new();
    if sample {
        cols = cols.max(STAMP.len());
        lines.push(String::new());
        lines.push(format!("{STAMP:>cols$}"));
        reading.push(STAMP.to_owned());
    }
    reading.extend(
        [&spec.title, &spec.intent, &spec.label]
            .into_iter()
            .flatten()
            .cloned(),
    );
    reading.extend(drawing.values);
    reading.push(format!("Source: {source}"));
    let (delays, changes) = schedule(spec.kind, &lines, cols);
    Ok(TextFigure {
        title: spec.title.clone(),
        source: source.to_owned(),
        sample,
        label: reading.join(". "),
        lines,
        cols,
        delays,
        changes,
    })
}

/// Immutable layout and precomputed arrival. Short lines have implicit blank cells to the right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFigure {
    title: Option<String>,
    source: String,
    sample: bool,
    label: String,
    lines: Vec<String>,
    cols: usize,
    delays: Vec<DelayMs>,
    changes: Vec<DelayMs>,
}

/// A snapshot at a caller-supplied time, with no wall clock or running timer of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrivalFrame {
    /// Same row order and column positions as the settled body.
    pub lines: Vec<String>,
    /// Absolute elapsed milliseconds of the next visible change; `None` means idle.
    pub next_ms: Option<u64>,
}

impl TextFigure {
    /// The optional title, outside the measured cells.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Settled diagram only, including the sample stamp when applicable, without a final newline.
    pub fn body(&self) -> String {
        self.lines.join("\n")
    }

    /// Settled transcript, including the optional title and mandatory source outside the grid.
    pub fn text(&self) -> String {
        let title = self
            .title
            .as_ref()
            .map(|s| format!("{s}\n\n"))
            .unwrap_or_default();
        format!("{title}{}\n\nSource: {}", self.body(), self.source)
    }

    /// Borrow the final rows without copying or joining them.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }
    /// Grid width in cells, not UTF-8 bytes.
    pub fn cols(&self) -> usize {
        self.cols
    }
    /// Grid height including any stamp.
    pub fn rows(&self) -> usize {
        self.lines.len()
    }
    /// Full reading for the accessible value, including all numeric values and provenance.
    pub fn label(&self) -> &str {
        &self.label
    }
    /// Attribution as supplied, with outer spaces removed.
    pub fn source(&self) -> &str {
        &self.source
    }
    /// Whether the stamp is part of every frame.
    pub fn is_sample(&self) -> bool {
        self.sample
    }
    /// Time of the last change, not a fixed animation budget.
    pub fn duration_ms(&self) -> u64 {
        self.changes.last().copied().unwrap_or(0)
    }
    /// Start delays in row-major order, including padding. Zero means visible from the start.
    pub fn delays_ms(&self) -> &[DelayMs] {
        &self.delays
    }

    /// Seek freely. Under reduced motion the settled frame is immediate and never asks for a tick.
    pub fn frame(&self, elapsed_ms: u64, reduced: bool) -> ArrivalFrame {
        if reduced || elapsed_ms >= self.duration_ms() {
            return ArrivalFrame {
                lines: self.lines.clone(),
                next_ms: None,
            };
        }
        let lines = self
            .lines
            .iter()
            .zip(self.delays.chunks_exact(self.cols))
            .map(|(line, delays)| {
                line.chars()
                    .zip(delays)
                    .map(|(ch, &start)| {
                        if start == 0 {
                            return ch;
                        }
                        let Some(age) = elapsed_ms.checked_sub(start) else {
                            return ' ';
                        };
                        match age / STEP_MS {
                            0 => '░',
                            1 if ch != '░' => '▒',
                            _ => ch,
                        }
                    })
                    .collect()
            })
            .collect();
        ArrivalFrame {
            lines,
            next_ms: self.changes.iter().copied().find(|&t| t > elapsed_ms),
        }
    }
}

/// Owned copy of [`TextFigure::delays_ms`] for a host which needs a separate timing buffer.
pub fn arrive(grid: &TextFigure) -> Vec<DelayMs> {
    grid.delays.clone()
}

// Labels, numbers, legends and the provenance stamp are readable even at time zero. Bars enter
// by row, measured before projected, a trend left to right, and heat from densest to lightest.
fn schedule(kind: MetricKind, lines: &[String], cols: usize) -> (Vec<DelayMs>, Vec<DelayMs>) {
    let mut marks = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        if line == metrics::LEGEND {
            continue;
        }
        for (col, ch) in line.chars().enumerate() {
            if !matches!(ch, '▁'..='▏' | '░'..='▓') {
                continue;
            }
            let rank = match kind {
                MetricKind::Funnel => row,
                MetricKind::Forecast => row + if ch == '░' { lines.len() } else { 0 },
                MetricKind::Sparkline => col,
                MetricKind::Heatmap => match ch {
                    '█' => 0,
                    '▓' => 1,
                    '▒' => 2,
                    _ => 3,
                },
            };
            marks.push((rank, row * cols + col, ch));
        }
    }
    marks.sort_unstable_by_key(|&(rank, _, _)| rank);
    let groups = || marks.chunk_by(|a, b| a.0 == b.0);
    let count = groups().count();
    let mut delays = vec![0; cols * lines.len()];
    let mut changes = [false; (MAX_MS / STEP_MS + 1) as usize];
    for (i, group) in groups().enumerate() {
        let start = stagger(i, count);
        for &(_, index, ch) in group {
            delays[index] = start;
            let steps = match ch {
                '░' => 0,
                '▒' => 1,
                _ => 2,
            };
            let first = (start / STEP_MS) as usize;
            changes[first..=first + steps].fill(true);
        }
    }
    let changes = changes
        .into_iter()
        .enumerate()
        .filter(|(_, changed)| *changed)
        .map(|(tick, _)| tick as u64 * STEP_MS)
        .collect();
    (delays, changes)
}

// Inverse quadratic ease-out, sampled on the 40 ms clock. Dense series share ticks rather than
// spending the budget on the first few cells. Reserve the initial blank tick and two shade steps.
fn stagger(i: usize, n: usize) -> DelayMs {
    if i == 0 {
        return STEP_MS;
    }
    let span = (2 * (n - 1) as u64).min(MAX_MS / STEP_MS - 3);
    let at = |index| 1.0 - (1.0 - index as f64 / n as f64).sqrt();
    STEP_MS * (1 + (span as f64 * at(i) / at(n - 1)).round() as u64)
}
