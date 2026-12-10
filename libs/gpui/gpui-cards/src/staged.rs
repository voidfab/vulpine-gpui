//! What a card's pictures wear on a glamour stage: the chart program's palette and tile shape and the lit pictures'
//! paint, from a look, and the place a picture holds while its view opens. The cards' blocks on a stage (card.v1's
//! forecast, heatmap and lit blocks) are the card.v1 host's; these parts are a look's alone, so any window that holds a
//! stage dresses its pictures with them.

use vulpine_gpui_components::a11y::{labeled, Node};
use vulpine_gpui_components::view3d::chart::{Dots, PlotColors, Tiling, MAX_SERIES};

use crate::glamour::stage::Dress;
use crate::gpui::{Role, Styled};
use crate::look::{color, PanelLook, PanelTokens};

/// A heatmap row's height and the gap between rows and columns, points (the flat grid's).
pub const HEAT_CELL_H: f32 = 13.0;
pub const HEAT_GAP: f32 = 3.0;

/// The cool end of the temperature ramp per look (none of Vigil's looks has a blue token; porcelain's is darker to read
/// on bone). The Gateway's Fox set has one, its info cyan (the kit's fox.json `ui.info`).
fn cool(look: PanelLook) -> u32 {
    match look {
        PanelLook::Graphite => 0x6aa8ff,
        PanelLook::FieldKit => 0x5cc8ff,
        PanelLook::Porcelain => 0x2457c5,
        PanelLook::Fox => 0x5cc3d6,
    }
}

/// The picture's colors from the card's look: its well, hairline, ink and quiet, its heat ramp (the empty tile is the
/// look's `mark_soft` and the full one its accent, as the flat grid), a cold-mild-warm ramp of blue, the look's good
/// and its bad, and a plot's mark and series (the look's series tokens, as the flat lines).
pub fn palette(look: PanelLook) -> PlotColors {
    let l = look.look();
    let mut series = [[0.0f32; 4]; MAX_SERIES];
    for (s, slot) in series.iter_mut().enumerate() {
        *slot = PlotColors::rgb(l.series_token(s) & 0x00ff_ffff);
    }
    PlotColors {
        mark: PlotColors::rgb(l.mark),
        series,
        ground: PlotColors::rgb(l.well),
        grid: PlotColors::rgb(l.hairline),
        ink: PlotColors::rgb(l.ink),
        quiet: PlotColors::rgb(l.quiet),
        cool: PlotColors::rgb(cool(look)),
        mild: PlotColors::rgb(l.good),
        warm: PlotColors::rgb(l.bad),
        empty: PlotColors::rgb(l.mark_soft),
        heat: PlotColors::rgb(l.accent & 0x00ff_ffff),
    }
}

/// The tiles' shape from the look (field kit's are square); `dots`: drawn as a dot matrix.
pub fn shape(look: PanelLook, dots: Option<Dots>) -> Tiling {
    Tiling {
        radius: look.look().bar_radius,
        gap: HEAT_GAP,
        dots,
    }
}

/// What a stage's pictures wear for a card in `look`: the chart's palette and shape, the lit pictures' paint.
pub fn dress(look: PanelLook, dots: Option<Dots>) -> Dress {
    Dress {
        palette: palette(look),
        shape: shape(look, dots),
        paint: crate::glamour::paint(&look.look()),
    }
}

/// A heatmap picture's height for `rows` rows, points (the row labels beside it line up).
pub fn heat_height(rows: usize) -> f32 {
    (rows as f32 * (HEAT_CELL_H + HEAT_GAP) - HEAT_GAP).max(1.0)
}

/// The picture's place while its view opens: the same node and size, the card's well. The host names it and says
/// what it is doing (`state`, such as "opening") in its own words.
pub fn placeholder(i: usize, name: &'static str, state: &'static str, look: &PanelTokens) -> Node {
    labeled(("shader-plot", i), Role::Image, name)
        .description(state)
        .bg(color(look.well))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::GRAPHITE;

    #[test]
    fn the_dress_is_the_looks() {
        let d = dress(PanelLook::Graphite, None);
        assert_eq!(d.palette.ground, PlotColors::rgb(GRAPHITE.well));
        assert_eq!(
            d.paint.ground, d.palette.ground,
            "both programs sit in the well"
        );
        assert_eq!(d.paint.track, PlotColors::rgb(GRAPHITE.mark_soft));
        assert_eq!(shape(PanelLook::FieldKit, None).radius, 0.0, "square tiles");
        assert!(shape(PanelLook::Graphite, Some(Dots::default()))
            .dots
            .is_some());
        assert_eq!(heat_height(3), 3.0 * 16.0 - 3.0);
    }
}
