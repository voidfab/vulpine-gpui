//! A chart lint: the few chart choices that are wrong whatever the data, refused before a chart is painted (a creator
//! panel's test, a figure a model drew). The rules are a subset of tufte-viz's implementation guide (MIT; the agent
//! skill's skills/tufte-viz/references/implementation-guide.md, rules 2, 8, 11 and 18; its notice is
//! LICENSE-tufte-viz), as checks on a plain description of a chart; the guide's other rules stay prose for whoever makes
//! the panel.
//!
//! - a legend on a single series (the title says it; rule 2, direct labels);
//! - two y axes (two scales imply a correlation; small multiples instead; rule 11);
//! - more than [`MOST_HUES`] hues (gray first, one accent; rule 8);
//! - a chart whose words are only a label, not its point ([`ChartSpec::says`] empty), so the accessible value would
//!   say nothing (rule 18's "aria-label with the key finding").
//!
//! Library-shaped: a description in, problems out; runs at test time, costs nothing at paint.

/// Most distinct hues a chart may use (tufte-viz rule 8).
pub const MOST_HUES: usize = 4;

/// What a chart is, as far as the lint cares.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartSpec {
    pub series: usize,
    pub legend: bool,
    pub y_axes: usize,
    pub hues: usize,
    /// The chart's point in words (its accessible value).
    pub says: String,
}

/// A rule a chart breaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    LegendOnOneSeries,
    DualYAxes,
    TooManyHues(usize),
    SaysNothing,
}

impl Problem {
    /// The fix in a sentence.
    pub fn fix(&self) -> String {
        match self {
            Problem::LegendOnOneSeries => {
                "one series needs no legend: let the title name it".into()
            }
            Problem::DualYAxes => "two y axes imply a link: draw two charts on one x axis".into(),
            Problem::TooManyHues(n) => {
                format!("{n} hues: gray first and one accent, at most {MOST_HUES}")
            }
            Problem::SaysNothing => "say the chart's point in words, not only its name".into(),
        }
    }
}

/// Every rule `spec` breaks, in the order above.
pub fn lint(spec: &ChartSpec) -> Vec<Problem> {
    let mut out = Vec::new();
    if spec.legend && spec.series <= 1 {
        out.push(Problem::LegendOnOneSeries);
    }
    if spec.y_axes > 1 {
        out.push(Problem::DualYAxes);
    }
    if spec.hues > MOST_HUES {
        out.push(Problem::TooManyHues(spec.hues));
    }
    if spec.says.trim().is_empty() {
        out.push(Problem::SaysNothing);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> ChartSpec {
        ChartSpec {
            series: 1,
            legend: false,
            y_axes: 1,
            hues: 2,
            says: "the model's first text was 1.45 s, over its 1.30 s ceiling".into(),
        }
    }

    #[test]
    fn a_clean_chart_passes_and_each_rule_fires_alone() {
        assert!(lint(&good()).is_empty());
        let legend = ChartSpec {
            legend: true,
            ..good()
        };
        assert_eq!(lint(&legend), vec![Problem::LegendOnOneSeries]);
        assert!(
            lint(&ChartSpec {
                series: 3,
                ..legend
            })
            .is_empty(),
            "a legend on three series is fine"
        );
        assert_eq!(
            lint(&ChartSpec {
                y_axes: 2,
                ..good()
            }),
            vec![Problem::DualYAxes]
        );
        assert_eq!(
            lint(&ChartSpec { hues: 6, ..good() }),
            vec![Problem::TooManyHues(6)]
        );
        assert_eq!(
            lint(&ChartSpec {
                says: " ".into(),
                ..good()
            }),
            vec![Problem::SaysNothing]
        );
        assert!(Problem::TooManyHues(6).fix().contains("at most 4"));
    }
}
