//! Small charts at Admin sizes: a sparkline, bars, a heatmap and a ring gauge beside the existing line [`Plot`], each
//! paintable in every [`PaintMode`]. Drawn on the CPU with GPUI paths and quads; a live, large or animated chart takes
//! `surface3d::chart` instead, which rests at 0 frames.
//!
//! Library-shaped (the visuals library's rule): numbers and colors in, nothing about what they mean, no vulpine type.
//! The caller names the chart and says its point in words (the accessible node's name and value, `plot`'s rule) and
//! draws its own words beside it, as selectable GPUI text.
//!
//! - [`spark::Sparkline`]: a line of values over a box, its area, an optional dashed guide (a budget) and an end dot;
//! - [`bars::Bars`]: values in equal slots from zero, one of them highlighted;
//! - [`heat::Heat`]: rows x columns of 0..1 mixed from an empty color to a hot one;
//! - [`gauge::Gauge`]: a 270 degree ring filled to a share;
//! - [`arc::ArcGauge`]: a 220 degree arc over the top, swept through color stops, a knob at the value;
//! - [`treemap::Treemap`]: a squarified treemap of keyed items; a keyed reflow moves each tile from where it was;
//! - [`pips::Pips`]: a row of square pips lit to a share, a warning color past a share;
//! - [`tally::Tally`]: columns of dots by kind, each dot about a nice unit, grown in and swollen under the pointer;
//! - [`radar::Radar`]: N axes, polygon rings, the values against a dashed baseline;
//! - [`plexus::PlexusChart`]: a graph as a seeded 3D cloud turned to a yaw, edges faded with depth, a lit path;
//! - [`inspo::InspoPanels`]: two design-reference panels (inspo: inspiration) drawn with them
//!   (`examples/chart-gallery.rs --panels`);
//! - [`Plot`] too: `chart` over a plot paints it in the look, where `plot::plot` stays flat;
//! - [`chart`]: any of them as an element, `Role::Image` named by the caller, painted in a look;
//! - [`gallery::ChartGallery`]: every chart in every look, the gallery the native gate draws.
//!
//! Each chart's geometry is a pure [`Chart::shapes`] (px in its box), so a test checks the mapping without a window.

use gpui::{canvas, App, ElementId, ParentElement, Role, Styled, Window};

use vulpine_gpui_components::a11y::{labeled, Name, Node};

pub use crate::plot::{plot, Guide, Mark, Plot, Series};
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_looks::paint::PaintMode;

// Two design-reference panels: an arc gauge, a pip meter, a radar and the panels drawn with them
pub mod arc;
pub mod bars;
pub mod gallery;
pub mod gauge;
pub mod heat;
pub mod inspo;
pub mod pips;
pub mod radar;
// The inspo panels' charts (a tick ring, a beeswarm, tracks, a dot grid, a fan-out burst, spike bars, a step area; the
// LED rows and the arc are the `pips` and `arc` above) and the selective treatments they share (`fx`, with `fx::Lit`, a
// glow any chart can wear).
pub mod burst;
pub mod dots;
pub mod fx;
pub mod spike;
pub mod step_area;
pub mod swarm;
pub mod ticks;
pub mod tracks;
// end: four more inspo panels' charts: a latency histogram, an hour dial, a split track, an orbit.
pub mod dial;
pub mod histo;
pub mod orbit;
pub mod split;
// end: latency as lanes, each against its millisecond ceiling, red at the limit.
pub mod budget;
// A seeded 3D graph turning slowly, its edges faded with depth and a lit path from the hub.
pub mod plexus;
// Wheel zoom, a brush and a snapping crosshair with a tooltip.
pub mod interact;
// The chart foundations: the moving charts' one frame rule (`settle`), values that glide to new data
// and retarget mid-flight (`glide`), bars that grow in behind a front (`reveal`), a contrast-safe series ink rule
// (`ink`), a plot of long streams the pointer reads and zooms (`interact_plot`), the paint cost of a cell-heavy chart
// measured before any batching (`quad_batch`) and the page that shows them (`foundations`).
mod cell_grid;
mod cell_paint;
pub mod foundations;
pub mod glide;
pub mod ink;
pub mod interact_plot;
pub mod quad_batch;
pub mod reveal;
pub mod settle;
// The live turn charts: a live line that glides and bursts (`live`), a binned strip and a color-free
// trend badge (`strip`, `trend`), a level meter's ballistics, taper and LED ladder (`meter`), row diagnostics, a
// leg waterfall and a chart lint (`diag`, `waterfall`, `lint`), a one-shot path replay with a contrast-safe fade
// (`replay`), a live flow graph (`flow`) and the page that tells one turn with all of them (`live_turn`).
pub mod diag;
pub mod flow;
pub mod lint;
pub mod live;
pub mod live_turn;
pub mod meter;
pub mod replay;
pub mod strip;
pub mod trend;
pub mod waterfall;
// Hex charts in every look: the shared honeycomb painter, the value motion, the hex meters, the hexbin and their
// gallery (the voice backdrop is `crate::hex_voice`).
pub mod hex_cells;
pub mod hex_gallery;
pub mod hex_meter;
pub mod hex_motion;
pub mod hexbin;
// end: `Plot` painted in any look through `chart`.
mod plot_look;
pub mod spark;
// A squarified treemap with a keyed 0.5 s reflow.
pub mod treemap;
// Parts of a whole as one bar of cells: a scan, a focus, a burn-back in sparks.
pub mod shares;
// Dot columns, a tally by kind that grows in and swells under the pointer.
pub mod tally;
// How every look fits its chart's box (mirror, centred grid, Flat's edges, the lit share).
#[cfg(test)]
mod look_fit_tests;
// The dither patterns through the charts (from the kit's look/sharp_tests.rs).
#[cfg(test)]
mod dither_tests;

/// A chart's geometry in a look: what to paint in a `w` x `h` box, in px from its top-left corner.
pub trait Chart {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure>;

    /// The light the GPU draws under this chart's shapes in the same box (`vulpine_gpui_components::light`), when the
    /// chart's treatment is on the GPU; its shapes then carry no painted halo. `None` (the default): no GPU light.
    fn light(
        &self,
        _look: PaintMode,
        _w: f32,
        _h: f32,
    ) -> Option<vulpine_gpui_looks::light::Light> {
        None
    }

    /// How many of this chart's shapes paint before its light (the rest paint over it). 0, the default: the light is
    /// under every shape. A chart whose lit mark sits on a dark one of its own (the burst's point on its core disc)
    /// puts its light between them.
    fn light_after(&self, _look: PaintMode, _w: f32, _h: f32) -> usize {
        0
    }
}

/// A chart whose numbers do not move (a sample, a still): drawn inside [`vulpine_gpui_components::look::still`], so the
/// Dither look's Atkinson pattern applies to it. Any other chart takes blue noise under Atkinson (Atkinson is kept
/// for stills and slow scenes; its grain reshuffles whenever the numbers change).
#[derive(Clone)]
pub struct Still<C>(pub C);

impl<C: Chart> Chart for Still<C> {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        vulpine_gpui_components::look::still(|| self.0.shapes(look, w, h))
    }

    fn light(&self, look: PaintMode, w: f32, h: f32) -> Option<vulpine_gpui_looks::light::Light> {
        self.0.light(look, w, h)
    }

    fn light_after(&self, look: PaintMode, w: f32, h: f32) -> usize {
        self.0.light_after(look, w, h)
    }
}

/// The share of `v` across `(lo, hi)`, clamped to 0..1; an empty or broken range, or a value that is not a number,
/// maps to the middle (the [`Plot::to_px`] rule).
pub fn share(v: f32, (lo, hi): (f32, f32)) -> f32 {
    let span = hi - lo;
    if !(span.is_finite() && span != 0.0 && v.is_finite()) {
        return 0.5;
    }
    ((v - lo) / span).clamp(0.0, 1.0)
}

/// The value at fraction `t` (0..1) along `values`, linear between samples; 0 for no values.
pub fn at(values: &[f32], t: f32) -> f32 {
    match values {
        [] => 0.0,
        [only] => *only,
        _ => {
            let f = t.clamp(0.0, 1.0) * (values.len() - 1) as f32;
            let i = (f.floor() as usize).min(values.len() - 1);
            let j = (i + 1).min(values.len() - 1);
            let k = f - i as f32;
            values[i] * (1.0 - k) + values[j] * k
        }
    }
}

/// `chart` as an element: `Role::Image` named `name`, its value `says` (the chart's point in words), painted in
/// `look` on a canvas filling it. Size it like any element.
pub fn chart(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    says: impl Into<String>,
    look: PaintMode,
    chart: impl Chart + 'static,
) -> Node {
    labeled(id, Role::Image, name).value(says.into()).child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window: &mut Window, cx: &mut App| {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                // The chart's GPU light under its crisp shapes (after the ones it sits on).
                let shapes = chart.shapes(look, w, h);
                #[cfg(target_os = "macos")]
                if let Some(light) = chart.light(look, w, h) {
                    let at = chart.light_after(look, w, h).min(shapes.len());
                    cell_paint::paint(look, &shapes[..at], origin, window, cx);
                    vulpine_gpui_components::light::paint(window, bounds, light);
                    cell_paint::paint(look, &shapes[at..], origin, window, cx);
                    return;
                }
                cell_paint::paint(look, &shapes, origin, window, cx);
            },
        )
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::a11y::read_back;
    use vulpine_gpui_components::theme::rgb;

    /// Every corner a shape names (a line's points, a rect's corners, a dot's centre, a text's top-left).
    fn corners(shape: &Figure) -> Vec<(f32, f32)> {
        match shape {
            Figure::Line { points, .. } | Figure::Area { points, .. } => points.clone(),
            Figure::Rect { x, y, w, h, .. } => vec![(*x, *y), (x + w, y + h)],
            Figure::Dot { x, y, .. } => vec![(*x, *y)],
            Figure::Text { x, y, .. } => vec![(*x, *y)],
        }
    }

    fn charts() -> Vec<(&'static str, Box<dyn Chart>)> {
        let fox = rgb(0xff7a3d);
        let values: Vec<f32> = (0..40)
            .map(|i| (i as f32 * 0.4).sin() * 50.0 + 60.0)
            .collect();
        vec![
            (
                "spark",
                Box::new(spark::Sparkline::new(values.clone(), (0.0, 120.0), fox).guide(80.0, fox)),
            ),
            (
                "bars",
                Box::new(bars::Bars::new(values[..12].to_vec(), 120.0, fox).lit(3, fox)),
            ),
            (
                "heat",
                Box::new(heat::Heat::new(
                    4,
                    10,
                    (0..40).map(|i| i as f32 / 39.0).collect(),
                    rgb(0x171b21),
                    fox,
                )),
            ),
            (
                "gauge",
                Box::new(gauge::Gauge::new(0.72, fox, rgb(0x2a3039))),
            ),
        ]
    }

    #[test]
    fn every_chart_paints_inside_its_box_in_every_look() {
        let (w, h) = (240.0, 96.0);
        for (name, chart) in charts() {
            for look in PaintMode::ALL {
                let shapes = chart.shapes(look, w, h);
                assert!(!shapes.is_empty(), "{name} in {look:?} paints nothing");
                for shape in &shapes {
                    for (x, y) in corners(shape) {
                        assert!(
                            (-0.01..=w + 0.01).contains(&x) && (-0.01..=h + 0.01).contains(&y),
                            "{name} in {look:?}: ({x}, {y}) outside {w}x{h}: {shape:?}"
                        );
                    }
                }
                // ASCII's block elements are exact cells (a terminal's), so ASCII bars hold no text; text is still
                // ASCII's alone.
                let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
                assert!(
                    !text || look == PaintMode::Ascii,
                    "{name} in {look:?}: text only in ASCII"
                );
                if look == PaintMode::Ascii && name != "bars" {
                    assert!(text, "{name} in ASCII draws glyphs");
                }
            }
        }
    }

    #[test]
    fn a_box_with_no_room_paints_nothing() {
        for (name, chart) in charts() {
            for look in PaintMode::ALL {
                assert!(chart.shapes(look, 0.0, 40.0).is_empty(), "{name} {look:?}");
            }
        }
    }

    #[test]
    fn share_and_at_follow_the_plot_rules() {
        assert_eq!(share(5.0, (0.0, 10.0)), 0.5);
        assert_eq!(share(-1.0, (0.0, 10.0)), 0.0);
        assert_eq!(share(11.0, (0.0, 10.0)), 1.0);
        assert_eq!(share(f32::NAN, (0.0, 10.0)), 0.5);
        assert_eq!(share(3.0, (3.0, 3.0)), 0.5);
        assert_eq!(at(&[], 0.5), 0.0);
        assert_eq!(at(&[4.0], 0.9), 4.0);
        assert_eq!(at(&[0.0, 10.0], 0.25), 2.5);
        assert_eq!(at(&[0.0, 10.0, 20.0], 1.0), 20.0);
    }

    #[test]
    fn the_chart_is_a_named_image_that_says_its_point() {
        let node = read_back(chart(
            "legs",
            "Commit to first text",
            "p50 1.29 s, budget 1.30 s",
            PaintMode::Dither,
            spark::Sparkline::new(vec![1.0, 2.0], (0.0, 3.0), rgb(0xff7a3d)),
        ))
        .expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (
                Role::Image,
                Some("Commit to first text"),
                Some("p50 1.29 s, budget 1.30 s")
            )
        );
    }
}
