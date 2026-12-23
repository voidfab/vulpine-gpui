//! A look picker. One tile per [`PaintMode`], each the same sample chart painted in its look with the look's name under
//! it; the chosen tile carries the accent edge and says so. A press on another tile tells the caller which look it
//! names through one callback; the picker keeps no state and makes no reads or writes.
//!
//! Library-shaped: a chart, colors and the chosen look in, GPUI elements
//! out. It knows no caller's types. Nothing here animates (0 frames at rest): the caller's window changes the look
//! and redraws.
//!
//! - [`tiles`]: the picker's model, a tile per look in the order given and the chosen one marked (pure, so a test reads
//!   it without a window);
//! - [`look_picker`]: the element, a `Role::RadioGroup` named by the caller, each tile a `Role::RadioButton` named by
//!   its look's word, `chosen` as the chosen tile's value, its chart a `Role::Image`.

use std::rc::Rc;

use gpui::{
    div, px, App, ElementId, FontWeight, InteractiveElement, ParentElement, Rgba, Role,
    StatefulInteractiveElement, Styled, Window,
};

use crate::chart::{chart, Chart};
use vulpine_gpui_components::a11y::{labeled, Name, Node};
use vulpine_gpui_components::focus_ring::Ringed;
use vulpine_gpui_components::theme::{self, hex, Theme};
use vulpine_gpui_looks::paint::PaintMode;

/// What a press on a tile does: the look it names.
pub type OnMode = Rc<dyn Fn(PaintMode, &mut Window, &mut App)>;

/// Like [`OnMode`], with the tile center in window points, including keyboard picks.
pub type OnModeAt = Rc<dyn Fn(PaintMode, (f32, f32), &mut Window, &mut App)>;

/// The picker's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickerInk {
    pub card: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    /// The chosen tile's edge and word.
    pub chosen: Rgba,
    /// The keyboard focus ring's color: none draws no ring, the default, so a window opts in by setting it.
    pub ring: Option<Rgba>,
}

impl PickerInk {
    /// A token file's colors: its card, border, words and focus accent.
    pub fn of(theme: &Theme) -> PickerInk {
        let c = &theme.color;
        PickerInk {
            card: hex(&c.card),
            border: hex(&c.border),
            text: hex(&c.text),
            muted: hex(&c.muted),
            chosen: hex(&c.focus),
            ring: None,
        }
    }
}

/// One tile of the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub look: PaintMode,
    pub chosen: bool,
}

/// A tile per look in `looks` (each once, in order), `chosen` marked. A `chosen` not among them marks none.
pub fn tiles(looks: &[PaintMode], chosen: PaintMode) -> Vec<Tile> {
    let mut out: Vec<Tile> = Vec::with_capacity(looks.len());
    for look in looks {
        if !out.iter().any(|t| t.look == *look) {
            out.push(Tile {
                look: *look,
                chosen: *look == chosen,
            });
        }
    }
    out
}

/// The word a tile's value says.
pub const CHOSEN: &str = "chosen";

/// The picker: a tile per look over `sample` (painted in each look at `chart_height` px), `chosen` marked, `on_pick`
/// told a press on any other tile. Tiles wrap to the width they are given, `tile_width` px each.
#[allow(clippy::too_many_arguments)]
pub fn look_picker<C: Chart + Clone + 'static>(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    looks: &[PaintMode],
    chosen: PaintMode,
    sample: C,
    says: &str,
    ink: PickerInk,
    tile_width: f32,
    chart_height: f32,
    on_pick: OnMode,
) -> Node {
    look_picker_at(
        id,
        name,
        looks,
        chosen,
        sample,
        says,
        ink,
        tile_width,
        chart_height,
        Rc::new(move |look, _, window, cx| on_pick(look, window, cx)),
    )
}

/// [`look_picker`] with the actual location of the selected tile after wrapping and scrolling.
#[allow(clippy::too_many_arguments)]
pub fn look_picker_at<C: Chart + Clone + 'static>(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    looks: &[PaintMode],
    chosen: PaintMode,
    sample: C,
    says: &str,
    ink: PickerInk,
    tile_width: f32,
    chart_height: f32,
    on_pick: OnModeAt,
) -> Node {
    let mut group = labeled(id, Role::RadioGroup, name)
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(12.0));
    for (i, tile) in tiles(looks, chosen).into_iter().enumerate() {
        let word = tile.look.word();
        let mut node = labeled(("look-tile", i), Role::RadioButton, word)
            .description(format!("the sample chart drawn {}", phrase(tile.look)))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .w(px(tile_width))
            .p(px(10.0))
            .rounded(px(theme::RADIUS))
            .border_1()
            .border_color(if tile.chosen { ink.chosen } else { ink.border })
            .bg(ink.card)
            .child(
                div().h(px(chart_height)).w_full().child(
                    chart(
                        ("look-tile-chart", i),
                        format!("{word} sample"),
                        says.to_string(),
                        tile.look,
                        sample.clone(),
                    )
                    .size_full(),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(theme::SIZE_SMALL))
                            .font_weight(if tile.chosen {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if tile.chosen { ink.chosen } else { ink.text })
                            .child(word),
                    )
                    .children(tile.chosen.then(|| {
                        div()
                            .font_family(theme::MONO)
                            .text_size(px(theme::SIZE_TINY))
                            .text_color(ink.muted)
                            .child(CHOSEN)
                    })),
            );
        if tile.chosen {
            node = node.value(CHOSEN);
        } else {
            let on_pick = on_pick.clone();
            let look = tile.look;
            let center = Rc::new(std::cell::Cell::new((0., 0.)));
            let measured = center.clone();
            node = node
                .relative()
                .child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            let p = bounds.center();
                            measured.set((f32::from(p.x), f32::from(p.y)));
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .cursor_pointer()
                .hover(move |s| s.border_color(ink.muted))
                .on_click(move |_, window, cx| on_pick(look, center.get(), window, cx));
        }
        // The tile wears the window's ring and reports to its focus trail (none attached: as it was).
        group = group.child(vulpine_gpui_components::focus_trail::spot(
            ("look-tile", i),
            node.ringed(ink.ring),
        ));
    }
    group
}

/// How a look draws, in words (a tile's description).
fn phrase(look: PaintMode) -> &'static str {
    match look {
        PaintMode::Flat => "flat: a line over its area",
        PaintMode::Dither => "dithered: an ordered fill thinning toward the bottom",
        PaintMode::DotMatrix => "as a dot matrix: LEDs lit to the value",
        PaintMode::Crt => "through a CRT: phosphor glow and scanlines",
        PaintMode::Pixel => "in pixels: stepped 6 px blocks",
        PaintMode::Ascii => "as ASCII: block glyphs in the mono face",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::spark::Sparkline;
    use vulpine_gpui_components::a11y::read_back;
    use vulpine_gpui_components::theme::rgb;

    #[test]
    fn every_look_has_one_tile_and_only_the_chosen_one_is_marked() {
        let t = tiles(&PaintMode::ALL, PaintMode::Crt);
        assert_eq!(
            t.iter().map(|t| t.look).collect::<Vec<_>>(),
            PaintMode::ALL.to_vec()
        );
        assert_eq!(
            t.iter()
                .filter(|t| t.chosen)
                .map(|t| t.look)
                .collect::<Vec<_>>(),
            vec![PaintMode::Crt]
        );
        // A look twice is one tile; a chosen look not offered marks none.
        let t = tiles(
            &[PaintMode::Flat, PaintMode::Pixel, PaintMode::Flat],
            PaintMode::Ascii,
        );
        assert_eq!(t.len(), 2);
        assert!(t.iter().all(|t| !t.chosen));
    }

    #[test]
    fn the_picker_is_a_named_radio_group() {
        let pressed: OnMode = Rc::new(|_, _, _| {});
        let picker = look_picker(
            "picker",
            "Looks",
            &PaintMode::ALL,
            PaintMode::Flat,
            Sparkline::new(vec![1.0, 3.0, 2.0], (0.0, 4.0), rgb(0xff7a3d)),
            "a sample line",
            PickerInk::of(&Theme::fox()),
            160.0,
            56.0,
            pressed,
        );
        let node = read_back(picker).expect("the picker publishes a node");
        assert_eq!(
            (node.role(), node.label()),
            (Role::RadioGroup, Some("Looks"))
        );
    }

    #[test]
    fn every_look_says_how_it_draws() {
        for look in PaintMode::ALL {
            assert!(!phrase(look).is_empty());
        }
        let fox = PickerInk::of(&Theme::fox());
        assert_eq!(fox.chosen, rgb(0xff7a3d));
    }
}
