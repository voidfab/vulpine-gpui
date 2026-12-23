//! The four inline schemas and their shared text and accessible readings. Based on glyph-kit
//! `core.mjs` and `areas/metrics.mjs`, MIT, Copyright (c) 2026 Alexander Traykov (LICENSE-glyph-kit.txt).

use super::{text, FigureError, FigureSpec, MetricKind, MAX_WIDTH};
use serde::Deserialize;
use serde_json::Value;

const ROWS: usize = 16;
const MAX_COUNT: u64 = 9_007_199_254_740_991;
const LABEL: usize = 24;
const EIGHTHS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const LEFT: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
const SHADES: [char; 5] = [' ', '░', '▒', '▓', '█'];
pub(super) const LEGEND: &str = "░ = projected at the current pace";

#[derive(Default)]
pub(super) struct Drawing {
    pub lines: Vec<String>,
    pub values: Vec<String>,
    // Zero heat cells at the right edge are blank even though the columns still exist.
    pub min_cols: usize,
}

pub(super) fn layout(spec: &FigureSpec, width: usize) -> Result<Drawing, FigureError> {
    if spec
        .options
        .as_object()
        .is_none_or(|map| map.len() > 3 || map.values().any(Value::is_null))
    {
        return Err(FigureError::Options);
    }
    let data = &spec.data;
    let options = &spec.options;
    match spec.kind {
        MetricKind::Funnel => funnel(data, options, width),
        MetricKind::Forecast => forecast(data, options, width),
        MetricKind::Sparkline => sparkline(data, options),
        MetricKind::Heatmap => heatmap(data, options, width),
    }
}

fn rows(data: &Value) -> Result<&[Value], FigureError> {
    data.as_array()
        .filter(|a| (1..=ROWS).contains(&a.len()))
        .map(Vec::as_slice)
        .ok_or(FigureError::Data("expected 1 to 16 rows"))
}

fn object<'a, T: Deserialize<'a>>(row: &'a Value) -> Result<T, FigureError> {
    if !row.is_object() {
        return Err(FigureError::Data("expected a labeled object"));
    }
    T::deserialize(row).map_err(|_| FigureError::Data("invalid fields for this figure kind"))
}

// Stay inside the exact integer range of the source's binary64 arithmetic. Keep scientific
// notation for tiny readings rather than silently rounding to zero or generating hundreds of cells.
fn in_range(v: f64) -> bool {
    v.abs() <= MAX_COUNT as f64
}

fn number(v: f64) -> Result<String, FigureError> {
    if !in_range(v) {
        return Err(FigureError::Data(
            "reading outside the supported numeric range",
        ));
    }
    Ok(if v != 0. && v.abs() < 0.000001 {
        format!("{v:e}")
    } else {
        v.to_string()
    })
}

fn bar_width(width: usize, preferred: usize, reserved: usize) -> Result<usize, FigureError> {
    if !(4..=MAX_WIDTH).contains(&preferred) {
        return Err(FigureError::Options);
    }
    let available = width.saturating_sub(reserved);
    if available < 4 {
        return Err(FigureError::Width);
    }
    Ok(available.min(preferred))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bars {
    #[serde(default = "default_width")]
    width: usize,
}
fn default_width() -> usize {
    30
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step<'a> {
    label: &'a str,
    value: u64,
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn bar(value: u64, start: u64, width: usize) -> String {
    // Round once in eighths: a carry is a full block, not a lost fraction. Positive counts
    // always get ink. The count bound keeps the product below u64::MAX.
    let units = ((value * width as u64 * 8 + start / 2) / start).max(u64::from(value > 0)) as usize;
    let mut out = "█".repeat(units / 8);
    if !units.is_multiple_of(8) {
        out.push(LEFT[units % 8]);
    }
    out
}

fn percent(value: u64, base: u64) -> String {
    if base == 0 {
        return "n/a".to_owned();
    }
    format!("{}%", (100 * value + base / 2) / base)
}

fn funnel(data: &Value, options: &Value, width: usize) -> Result<Drawing, FigureError> {
    let options = Bars::deserialize(options).map_err(|_| FigureError::Options)?;
    let data = match data.as_object() {
        Some(map) if map.len() == 1 && map.contains_key("steps") => &map["steps"],
        _ => data,
    };
    let mut steps = Vec::new();
    let mut label_w = 0;
    let mut prev = MAX_COUNT;
    for row in rows(data)? {
        let step: Step<'_> = object(row)?;
        text(step.label, LABEL)?;
        if step.value > prev || (step.value == 0 && steps.is_empty()) {
            return Err(FigureError::Data(
                "funnel counts must start positive and never grow",
            ));
        }
        prev = step.value;
        label_w = label_w.max(step.label.chars().count());
        steps.push(step);
    }
    let start = steps[0].value;
    let value_w = grouped(start).len();
    let reserved = label_w + value_w + if steps.len() > 1 { 23 } else { 10 };
    let width = bar_width(width, options.width, reserved)?;
    let mut out = Drawing::default();
    for (i, step) in steps.iter().enumerate() {
        let Step { label, value } = *step;
        let share = percent(value, start);
        let count = grouped(value);
        let mut line = format!(
            "{label:<label_w$}  {:<width$}  {count:>value_w$}  {share:>4}",
            bar(value, start, width)
        );
        let mut reading = format!("{label}: {count}, {share} of start");
        if i > 0 {
            let kept = percent(value, steps[i - 1].value);
            line.push_str(&format!("  ▼ {kept} kept"));
            reading.push_str(&format!(", {kept} kept"));
        }
        out.lines.push(line);
        out.values.push(reading);
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scale {
    #[serde(default = "forecast_width")]
    width: usize,
    max: Option<f64>,
}
fn forecast_width() -> usize {
    36
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reading<'a> {
    label: &'a str,
    measured: f64,
    #[serde(default)]
    projected: f64,
    text: Option<&'a str>,
}

fn forecast(data: &Value, options: &Value, width: usize) -> Result<Drawing, FigureError> {
    let scale = Scale::deserialize(options).map_err(|_| FigureError::Options)?;
    if scale.max.is_some_and(|top| top <= 0. || !in_range(top)) {
        return Err(FigureError::Options);
    }
    let mut readings = Vec::new();
    let mut out = Drawing::default();
    let (mut label_w, mut text_w) = (0, 0);
    let mut peak = 0.0_f64;
    let mut projected = false;
    for row in rows(data)? {
        let r: Reading<'_> = object(row)?;
        text(r.label, LABEL)?;
        if r.measured < 0. || r.projected < 0. {
            return Err(FigureError::Data("forecast amounts must be nonnegative"));
        }
        let total = r.measured + r.projected;
        if !in_range(total) {
            return Err(FigureError::Data(
                "forecast total outside the supported numeric range",
            ));
        }
        if scale
            .max
            .is_some_and(|top| total > top && total - top > top * f64::EPSILON)
        {
            return Err(FigureError::Data(
                "measured plus projected exceeds the scale",
            ));
        }
        peak = peak.max(total);
        let measured = number(r.measured)?;
        let mut reading = format!("{}: {measured} measured", r.label);
        let mut caption = measured;
        if r.projected > 0. {
            projected = true;
            let additional = number(r.projected)?;
            reading.push_str(&format!(", {additional} projected"));
            caption.push_str(&format!(" + {additional}"));
        }
        if let Some(s) = r.text {
            text(s, LABEL)?;
            caption = s.to_owned();
            reading.push_str(&format!(" ({s})"));
        }
        label_w = label_w.max(r.label.chars().count());
        text_w = text_w.max(caption.chars().count());
        out.values.push(reading);
        readings.push((r, total, caption));
    }
    let top = scale.max.unwrap_or(if peak == 0. { 1. } else { peak });
    let width = bar_width(width, scale.width, label_w + text_w + 3)?;
    let units = |v: f64| ((v / top).min(1.) * width as f64).round() as usize;
    for (r, total, caption) in readings {
        let m = units(r.measured);
        let body = "█".repeat(m) + &"░".repeat(units(total) - m);
        out.lines
            .push(format!("{:<label_w$} {body:<width$}  {caption}", r.label));
    }
    if projected {
        out.lines.push(LEGEND.to_owned());
    }
    Ok(out)
}

fn sparkline(data: &Value, options: &Value) -> Result<Drawing, FigureError> {
    if options.as_object().is_none_or(|o| !o.is_empty()) {
        return Err(FigureError::Options);
    }
    let shape = FigureError::Data("expected a label and an array of values");
    let series = data.as_object().filter(|s| s.len() == 2).ok_or(shape)?;
    let label = series.get("label").and_then(Value::as_str).ok_or(shape)?;
    text(label, LABEL)?;
    let points = series
        .get("values")
        .and_then(Value::as_array)
        .ok_or(shape)?;
    if points.is_empty()
        || points.len() > MAX_WIDTH
        || points[0].is_null()
        || points[points.len() - 1].is_null()
    {
        return Err(FigureError::Data(
            "expected a bounded series with numeric endpoints",
        ));
    }
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut values = Vec::new();
    for point in points {
        if point.is_null() {
            values.push("gap".to_owned());
            continue;
        }
        let v = point
            .as_f64()
            .ok_or(FigureError::Data("expected a number or a gap"))?;
        values.push(number(v)?);
        low = low.min(v);
        high = high.max(v);
    }
    let span = if low == high { 1. } else { high - low };
    let graph: String = points
        .iter()
        .map(|p| {
            p.as_f64()
                .map_or(' ', |v| EIGHTHS[((v - low) / span * 7.).round() as usize])
        })
        .collect();
    Ok(Drawing {
        lines: vec![format!(
            "{label}  {graph}  {} → {}",
            values[0],
            values[values.len() - 1]
        )],
        values: vec![format!("{label}: {}", values.join(", "))],
        ..Drawing::default()
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Axes<'a> {
    #[serde(borrow)]
    row_labels: Option<Vec<&'a str>>,
    col_labels: Option<&'a str>,
    #[serde(default = "heat_width")]
    cell_width: usize,
}
fn heat_width() -> usize {
    2
}

fn heatmap(data: &Value, options: &Value, width: usize) -> Result<Drawing, FigureError> {
    let rows = rows(data)?;
    if options
        .get("rowLabels")
        .and_then(Value::as_array)
        .is_some_and(|a| a.len() != rows.len())
    {
        return Err(FigureError::Options);
    }
    let axes = Axes::deserialize(options).map_err(|_| FigureError::Options)?;
    if !(1..=2).contains(&axes.cell_width) {
        return Err(FigureError::Options);
    }
    let mut label_w = 0;
    if let Some(labels) = &axes.row_labels {
        for label in labels {
            text(label, LABEL)?;
            label_w = label_w.max(label.chars().count());
        }
    }
    let cols = rows[0]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= MAX_WIDTH)
        .ok_or(FigureError::Data("expected a nonempty heatmap"))?
        .len();
    let prefix = if label_w > 0 { label_w + 1 } else { 0 };
    let min_cols = prefix + cols * axes.cell_width;
    if min_cols > width {
        return Err(FigureError::Width);
    }
    let mut out = Drawing {
        min_cols,
        ..Drawing::default()
    };
    if let Some(header) = axes.col_labels {
        text(header, cols * axes.cell_width)?;
        out.lines
            .push(format!("{}{}", " ".repeat(prefix), header.trim_end()));
        out.values.push(format!("Columns: {}", header.trim()));
    }
    for (index, row) in rows.iter().enumerate() {
        let cells = row
            .as_array()
            .filter(|a| a.len() == cols)
            .ok_or(FigureError::Data("heatmap rows must have equal lengths"))?;
        let mut line = String::new();
        let name = if let Some(labels) = &axes.row_labels {
            line = format!("{:<label_w$} ", labels[index]);
            labels[index].to_owned()
        } else {
            format!("Row {}", index + 1)
        };
        let mut values = Vec::new();
        for cell in cells {
            let v = cell
                .as_f64()
                .filter(|v| (0.0..=1.0).contains(v))
                .ok_or(FigureError::Data("heatmap densities must be in 0..=1"))?;
            line.extend(std::iter::repeat_n(
                SHADES[(v * 4.).ceil() as usize],
                axes.cell_width,
            ));
            values.push(number(v)?);
        }
        out.values.push(format!("{name}: {}", values.join(", ")));
        out.lines.push(line.trim_end().to_owned());
    }
    Ok(out)
}
