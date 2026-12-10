//! Stat tiles. A tile is a small card that says one number big, a line of detail under it and, optionally, a chart: a
//! sparkline or bars under the number ([`StatTile`]), or a ring gauge beside it ([`GaugeTile`]). A dashboard's top row
//! is four of them.
//!
//! Library-shaped (the visuals library's rule): words, numbers and colors in, GPUI elements out; no vulpine type, no
//! read, no write. The caller says what the tile means in words: its label names the node, its value and detail are
//! the node's value (what a screen reader says), and a press is the caller's (a pressable tile is a `Role::Button`).
//! The chart inside is [`crate::chart::chart`], painted in the tile's [`PaintMode`].
//!
//! - [`TileInk`]: the colors, from a token file ([`TileInk::of`]) or Fox's (the default);
//! - [`Tone`]: plain, warn or alert, the number's ink and the card's edge;
//! - [`stat_tile`] and [`gauge_tile`]: the elements.
//!
//! Nothing here animates: a tile rests at 0 frames.

use gpui::{div, px, ElementId, FontWeight, ParentElement, Rgba, Role, SharedString, Styled};

use crate::chart::bars::Bars;
use crate::chart::chart;
use crate::chart::gauge::Gauge;
use crate::chart::spark::Sparkline;
use vulpine_gpui_components::a11y::{labeled, Node};
use vulpine_gpui_components::theme::{self, hex, Theme};
use vulpine_gpui_looks::paint::PaintMode;

/// What the number means for the operator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// Nothing to do.
    #[default]
    Plain,
    /// Worth a look (a leg over its budget, a component degraded).
    Warn,
    /// Something is wrong (a required part down).
    Alert,
}

impl Tone {
    /// The tone in words, after the tile's value (`None` for plain).
    pub fn words(self) -> Option<&'static str> {
        match self {
            Tone::Plain => None,
            Tone::Warn => Some("needs a look"),
            Tone::Alert => Some("needs attention"),
        }
    }
}

/// A tile's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileInk {
    pub card: Rgba,
    pub border: Rgba,
    /// The label (an eyebrow) and the detail line.
    pub muted: Rgba,
    /// The number, plain.
    pub value: Rgba,
    /// A chart's line, bars or ring.
    pub accent: Rgba,
    /// A gauge's empty track.
    pub track: Rgba,
    /// A budget guide.
    pub guide: Rgba,
    pub warn: Rgba,
    pub alert: Rgba,
}

impl TileInk {
    /// A token file's colors: its card, border, muted and text inks, its chart line, track, guide and warning ink, and
    /// its error ink for an alert.
    pub fn of(theme: &Theme) -> TileInk {
        let (c, k) = (&theme.color, &theme.chart);
        TileInk {
            card: hex(&c.card),
            border: hex(&c.border),
            muted: hex(&c.muted),
            value: hex(&c.text),
            accent: hex(&k.line),
            track: hex(&k.track),
            guide: hex(&k.guide),
            warn: hex(&k.warn),
            alert: hex(&c.error),
        }
    }

    /// The number's ink in `tone`.
    pub fn value_ink(&self, tone: Tone) -> Rgba {
        match tone {
            Tone::Plain => self.value,
            Tone::Warn => self.warn,
            Tone::Alert => self.alert,
        }
    }

    /// The card's edge in `tone` (a plain tile keeps its border).
    pub fn edge(&self, tone: Tone) -> Rgba {
        match tone {
            Tone::Plain => self.border,
            Tone::Warn => self.warn,
            Tone::Alert => self.alert,
        }
    }

    /// A chart's ink in `tone`: the accent while plain, the tone's ink otherwise.
    pub fn chart_ink(&self, tone: Tone) -> Rgba {
        match tone {
            Tone::Plain => self.accent,
            other => self.value_ink(other),
        }
    }
}

impl Default for TileInk {
    /// Fox's (the default token file, [`theme::DEFAULT_TOKENS`]).
    fn default() -> Self {
        TileInk::of(&Theme::fox())
    }
}

/// The chart under a stat tile's number.
#[derive(Clone, Debug, PartialEq)]
pub enum TileChart {
    Spark(Sparkline),
    Bars(Bars),
}

/// The height of a stat tile's chart, in px.
pub const CHART_H: f32 = 36.0;
/// A gauge tile's ring, in px.
pub const RING: f32 = 64.0;

/// A number, its label and detail, and an optional chart.
#[derive(Clone, Debug, PartialEq)]
pub struct StatTile {
    pub label: SharedString,
    pub value: SharedString,
    pub detail: Option<SharedString>,
    pub tone: Tone,
    pub chart: Option<TileChart>,
    /// What the chart shows, in words (its accessible value; the tile's words when `None`).
    pub chart_says: Option<String>,
    pub look: PaintMode,
    pub ink: TileInk,
    pub pressable: bool,
}

impl StatTile {
    /// `value` under `label`, plain, no detail, no chart, flat, in Fox's ink.
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> StatTile {
        StatTile {
            label: label.into(),
            value: value.into(),
            detail: None,
            tone: Tone::Plain,
            chart: None,
            chart_says: None,
            look: PaintMode::Flat,
            ink: TileInk::default(),
            pressable: false,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> StatTile {
        self.detail = Some(detail.into());
        self
    }

    pub fn tone(mut self, tone: Tone) -> StatTile {
        self.tone = tone;
        self
    }

    /// A sparkline under the number, saying `says`.
    pub fn spark(mut self, spark: Sparkline, says: impl Into<String>) -> StatTile {
        self.chart = Some(TileChart::Spark(spark));
        self.chart_says = Some(says.into());
        self
    }

    /// Bars under the number, saying `says`.
    pub fn bars(mut self, bars: Bars, says: impl Into<String>) -> StatTile {
        self.chart = Some(TileChart::Bars(bars));
        self.chart_says = Some(says.into());
        self
    }

    pub fn look(mut self, look: PaintMode) -> StatTile {
        self.look = look;
        self
    }

    pub fn ink(mut self, ink: TileInk) -> StatTile {
        self.ink = ink;
        self
    }

    /// Drawn and announced as a button (the caller adds the press).
    pub fn pressable(mut self) -> StatTile {
        self.pressable = true;
        self
    }

    /// What a screen reader says after the label: the value, the detail, the tone.
    pub fn says(&self) -> String {
        says(&self.value, self.detail.as_ref(), self.tone)
    }
}

fn says(value: &str, detail: Option<&SharedString>, tone: Tone) -> String {
    let mut out = value.to_string();
    for part in [detail.map(|d| d.as_ref()), tone.words()]
        .into_iter()
        .flatten()
    {
        if !part.is_empty() {
            out.push_str(", ");
            out.push_str(part);
        }
    }
    out
}

/// A share (0..1) on a ring beside the number.
#[derive(Clone, Debug, PartialEq)]
pub struct GaugeTile {
    pub label: SharedString,
    pub value: SharedString,
    pub detail: Option<SharedString>,
    /// The ring's share; `None` draws the empty track (nothing reported).
    pub share: Option<f32>,
    /// A short figure drawn inside the ring ("4/5"), none by default.
    pub inside: Option<SharedString>,
    pub tone: Tone,
    pub look: PaintMode,
    pub ink: TileInk,
    pub pressable: bool,
}

impl GaugeTile {
    pub fn new(
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        share: Option<f32>,
    ) -> GaugeTile {
        GaugeTile {
            label: label.into(),
            value: value.into(),
            detail: None,
            share,
            inside: None,
            tone: Tone::Plain,
            look: PaintMode::Flat,
            ink: TileInk::default(),
            pressable: false,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> GaugeTile {
        self.detail = Some(detail.into());
        self
    }

    pub fn tone(mut self, tone: Tone) -> GaugeTile {
        self.tone = tone;
        self
    }

    pub fn look(mut self, look: PaintMode) -> GaugeTile {
        self.look = look;
        self
    }

    pub fn ink(mut self, ink: TileInk) -> GaugeTile {
        self.ink = ink;
        self
    }

    /// A short figure inside the ring, centered (a ratio such as "4/5"); the tile's words stay its value.
    pub fn inside(mut self, figure: impl Into<SharedString>) -> GaugeTile {
        self.inside = Some(figure.into());
        self
    }

    pub fn pressable(mut self) -> GaugeTile {
        self.pressable = true;
        self
    }

    /// The ring it draws: the share (0 when none), in the tone's chart ink, over the track.
    pub fn gauge(&self) -> Gauge {
        Gauge::new(
            self.share.unwrap_or(0.0),
            self.ink.chart_ink(self.tone),
            self.ink.track,
        )
    }

    pub fn says(&self) -> String {
        says(&self.value, self.detail.as_ref(), self.tone)
    }
}

/// The card both tiles share: its node (a group, or a button when pressable), named by the label, its value the words.
fn card(
    id: impl Into<ElementId>,
    label: &SharedString,
    said: String,
    tone: Tone,
    ink: &TileInk,
    pressable: bool,
) -> Node {
    let role = if pressable { Role::Button } else { Role::Group };
    let node = labeled(id, role, label.clone())
        .value(said)
        .flex()
        .gap(px(10.0))
        .p(px(14.0))
        .min_w_0()
        .rounded(px(theme::RADIUS))
        .border_1()
        .border_color(ink.edge(tone))
        .bg(ink.card);
    if pressable {
        node.cursor_pointer()
    } else {
        node
    }
}

fn eyebrow(label: &SharedString, ink: &TileInk) -> gpui::Div {
    div()
        .text_size(px(theme::SIZE_TINY))
        .text_color(ink.muted)
        .child(label.to_uppercase())
}

fn number(value: &SharedString, tone: Tone, ink: &TileInk) -> gpui::Div {
    div()
        .text_size(px(22.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink.value_ink(tone))
        .child(value.clone())
}

fn detail_line(detail: &Option<SharedString>, ink: &TileInk) -> Option<gpui::Div> {
    detail.as_ref().map(|d| {
        div()
            .text_size(px(theme::SIZE_SMALL))
            .text_color(ink.muted)
            .truncate()
            .child(d.clone())
    })
}

/// A stat tile: the label, the number, the detail, then its chart filling the tile's width.
pub fn stat_tile(id: impl Into<ElementId>, tile: StatTile) -> Node {
    let said = tile.says();
    let chart_says = tile.chart_says.clone().unwrap_or_else(|| said.clone());
    let chart_name = SharedString::from(format!("{} chart", tile.label));
    let chart_id = ElementId::Name(chart_name.clone());
    let look = tile.look;
    let chart_el = tile.chart.clone().map(|c| {
        let el = match c {
            TileChart::Spark(spark) => chart(chart_id, chart_name, chart_says, look, spark),
            TileChart::Bars(bars) => chart(chart_id, chart_name, chart_says, look, bars),
        };
        div().h(px(CHART_H)).w_full().child(el.size_full())
    });
    card(id, &tile.label, said, tile.tone, &tile.ink, tile.pressable)
        .flex_col()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(eyebrow(&tile.label, &tile.ink))
                .child(number(&tile.value, tile.tone, &tile.ink))
                .children(detail_line(&tile.detail, &tile.ink)),
        )
        .children(chart_el)
}

/// A gauge tile: its ring on the left, the label, number and detail beside it.
pub fn gauge_tile(id: impl Into<ElementId>, tile: GaugeTile) -> Node {
    let said = tile.says();
    let ring_name = SharedString::from(format!("{} ring", tile.label));
    let ring = chart(
        ElementId::Name(ring_name.clone()),
        ring_name,
        said.clone(),
        tile.look,
        tile.gauge(),
    );
    card(id, &tile.label, said, tile.tone, &tile.ink, tile.pressable)
        .flex_row()
        .items_center()
        .child(
            div()
                .flex_none()
                .size(px(RING))
                .relative()
                .child(ring.size_full())
                .children(tile.inside.clone().map(|figure| {
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(theme::SIZE_SMALL))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tile.ink.value_ink(tile.tone))
                        .child(figure)
                })),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w_0()
                .child(eyebrow(&tile.label, &tile.ink))
                .child(number(&tile.value, tile.tone, &tile.ink))
                .children(detail_line(&tile.detail, &tile.ink)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::Chart;
    use vulpine_gpui_components::a11y::read_back;
    use vulpine_gpui_components::theme::rgb;

    #[test]
    fn a_tile_says_its_value_detail_and_tone() {
        let tile = StatTile::new("Commit to first text", "1.29 s").detail("budget 1.30 s");
        assert_eq!(tile.says(), "1.29 s, budget 1.30 s");
        assert_eq!(
            tile.clone().tone(Tone::Warn).says(),
            "1.29 s, budget 1.30 s, needs a look"
        );
        assert_eq!(
            StatTile::new("Fleet", "3 of 4").tone(Tone::Alert).says(),
            "3 of 4, needs attention"
        );
        assert_eq!(
            StatTile::new("Turns", "41").detail("").says(),
            "41",
            "an empty detail says nothing"
        );
    }

    #[test]
    fn tones_pick_their_ink_from_the_token_file() {
        let ink = TileInk::of(&Theme::fox());
        assert_eq!(ink, TileInk::default(), "Fox is the default");
        assert_eq!(ink.value_ink(Tone::Plain), rgb(0xe7eaef));
        assert_eq!(ink.value_ink(Tone::Warn), rgb(0xe0a43a));
        assert_eq!(ink.value_ink(Tone::Alert), rgb(0xff7b72));
        assert_eq!(ink.edge(Tone::Plain), rgb(0x2a3039));
        assert_eq!(ink.chart_ink(Tone::Plain), rgb(0xff7a3d));
        assert_eq!(ink.chart_ink(Tone::Warn), rgb(0xe0a43a));
        let slate = TileInk::of(&Theme::slate());
        assert_ne!(slate.accent, ink.accent);
    }

    #[test]
    fn the_tile_is_a_named_group_or_a_button_that_says_its_value() {
        let spark = Sparkline::new(vec![1.0, 2.0, 1.5], (0.0, 3.0), rgb(0xff7a3d));
        let node = read_back(stat_tile(
            "legs",
            StatTile::new("Commit to first text", "1.29 s")
                .detail("budget 1.30 s")
                .spark(spark, "p50 over the last 3 readings"),
        ))
        .expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (
                Role::Group,
                Some("Commit to first text"),
                Some("1.29 s, budget 1.30 s")
            )
        );
        let node = read_back(gauge_tile(
            "health",
            GaugeTile::new("Health", "4 of 5", Some(0.8))
                .detail("speech.tts degraded")
                .tone(Tone::Warn)
                .pressable(),
        ))
        .expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (
                Role::Button,
                Some("Health"),
                Some("4 of 5, speech.tts degraded, needs a look")
            )
        );
    }

    #[test]
    fn a_gauge_tile_with_nothing_reported_draws_only_its_track() {
        let tile = GaugeTile::new("Decision", "—", None);
        let gauge = tile.gauge();
        assert_eq!(gauge.share(), 0.0);
        // The track and its two round ends, all in the track's colour; it was the track alone, square at both ends.
        let shapes = gauge.shapes(PaintMode::Flat, RING, RING);
        assert_eq!(shapes.len(), 3, "the track and its two ends");
        assert!(shapes.iter().all(|s| match s {
            vulpine_gpui_components::look::Figure::Line { color, .. }
            | vulpine_gpui_components::look::Figure::Dot { color, .. } => *color == gauge.track,
            _ => false,
        }));
        let warn = GaugeTile::new("TTS", "50 %", Some(0.5)).tone(Tone::Warn);
        assert_eq!(warn.gauge().color, warn.ink.warn);
    }

    /// UA-A A6: a gauge can carry a short figure inside its ring ("4/5"); the tile still says its value, the ring's
    /// figure is part of the ring's own value.
    #[test]
    fn a_gauge_draws_its_figure_inside_the_ring() {
        let tile = GaugeTile::new("Fleet hosts", "3 of 4", Some(0.75)).inside("3/4");
        assert_eq!(tile.inside.as_ref().map(|s| s.as_ref()), Some("3/4"));
        assert_eq!(tile.says(), "3 of 4", "the tile's words are unchanged");
        assert_eq!(GaugeTile::new("Health", "4 of 5", None).inside, None);
        let node = read_back(gauge_tile("fleet", tile)).expect("a node");
        assert_eq!(node.label(), Some("Fleet hosts"));
    }
}
