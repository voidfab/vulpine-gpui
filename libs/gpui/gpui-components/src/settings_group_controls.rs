//! The settings group's controls drawn: a row's control by its [`Control`] (tiles, swatches, a level, a switch, a strip, a
//! reading, a row of buttons), the Labs tag chip. Split from `settings_group` (one file stays under the line ceiling).

use super::*;
// Each focusable control reports its box to its window's focus trail (none attached: as it was).
use crate::focus_trail::spot;

/// A [`Control::Strip`] row's strip as [`control_element`] draws it, as a node its host may style further
/// ([`segmented::wrapping`] lets it run onto a second line); none for another control.
pub fn strip_node(
    row_id: &SharedString,
    row: &Row,
    ink: SettingsInk,
    on_set: OnSet,
) -> Option<Node> {
    let Control::Strip { items, chosen } = &row.control else {
        return None;
    };
    let id = ElementId::Name(format!("{row_id}-strip").into());
    Some(strip(id, row, items, chosen, ink, on_set))
}

/// The strip of `row`, one segment per item, a pick setting the row to its key.
fn strip(
    id: ElementId,
    row: &Row,
    items: &[(SharedString, SharedString)],
    chosen: &SharedString,
    ink: SettingsInk,
    on_set: OnSet,
) -> Node {
    let key = row.key.clone();
    segmented::segmented_with(
        id,
        Name::from(row.label.clone()),
        items,
        chosen.as_ref(),
        Rc::new(move |pick, window, cx| on_set(&key, Set::Pick(pick.clone()), window, cx)),
        ink.ring,
    )
}

/// A row's control, as its [`Control::role`] says.
pub fn control_element(
    row_id: &SharedString,
    row: &Row,
    ink: SettingsInk,
    on_set: OnSet,
) -> AnyElement {
    let id = |what: &str| ElementId::Name(format!("{row_id}-{what}").into());
    let name = Name::from(row.label.clone());
    match &row.control {
        Control::Tiles {
            choices,
            chosen,
            side,
        } => {
            let grid = PictureGrid {
                side: *side,
                tags: choices
                    .iter()
                    .any(|c| c.picture.is_some() && c.tag.is_some()),
            };
            let mut group = labeled(id("choices"), Role::RadioGroup, name)
                .value(row.control.says())
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_x(px(8.0))
                .gap_y(px(if grid.tags { 2. } else { 8. }));
            for (i, choice) in choices.iter().enumerate() {
                let is_chosen = chosen.as_ref() == Some(&choice.key);
                let tid = ElementId::Name(format!("{row_id}-tile-{i}").into());
                group = group.child(spot(
                    tid.clone(),
                    tile(tid, &row.key, choice, is_chosen, grid, ink, on_set.clone()),
                ));
            }
            group.into_any_element()
        }
        Control::Swatches { choices, chosen } => {
            let mut group = labeled(id("swatches"), Role::RadioGroup, name)
                .value(row.control.says())
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0));
            for (i, choice) in choices.iter().enumerate() {
                let is_chosen = chosen.as_ref() == Some(&choice.key);
                let sid = ElementId::Name(format!("{row_id}-swatch-{i}").into());
                group = group.child(spot(
                    sid.clone(),
                    swatch(sid, &row.key, choice, is_chosen, ink, on_set.clone()),
                ));
            }
            group.into_any_element()
        }
        Control::Strip { items, chosen } => {
            strip(id("strip"), row, items, chosen, ink, on_set).into_any_element()
        }
        Control::Level {
            value,
            min,
            max,
            step,
            words,
        } => level(
            row_id,
            &row.key,
            name,
            (*value, *min, *max, *step),
            words.clone(),
            ink,
            on_set,
        )
        .into_any_element(),
        // No window here to hold the menu's open state: the chosen name as a reading (see [`dropdown_control`]).
        Control::Dropdown { .. } => labeled(id("words"), Role::Label, name)
            .value(row.control.says())
            .text_size(px(theme::SIZE_SMALL))
            .text_color(ink.plain)
            .child(row.control.says())
            .into_any_element(),
        Control::Switch { on } => spot(
            id("switch"),
            switch(id("switch"), &row.key, name, *on, ink, on_set),
        )
        .into_any_element(),
        Control::Words { words, warn } => labeled(id("words"), Role::Label, name)
            .value(words.clone())
            .text_size(px(theme::SIZE_SMALL))
            .text_color(if *warn { ink.labs } else { ink.plain })
            .child(words.clone())
            .into_any_element(),
        Control::Buttons { presses } => {
            let mut bar = labeled(id("buttons"), Role::Toolbar, name)
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.0));
            for (i, press) in presses.iter().enumerate() {
                let pid = ElementId::Name(format!("{row_id}-press-{i}").into());
                bar = bar.child(spot(
                    pid.clone(),
                    press_button(pid, &row.key, press, ink, on_set.clone()),
                ));
            }
            bar.into_any_element()
        }
    }
}

/// A [`Control::Dropdown`] row's control, drawn with the kit's [`crate::dropdown`] (it keeps its open state in
/// `window`). A pick tells `on_set` `Set::Pick(key)`, the chosen one too. Any other control draws as
/// [`control_element`] does.
pub fn dropdown_control(
    row_id: &SharedString,
    row: &Row,
    ink: SettingsInk,
    on_set: OnSet,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Control::Dropdown { choices, chosen } = &row.control else {
        return control_element(row_id, row, ink, on_set);
    };
    let items: Vec<crate::dropdown::Choice> = choices
        .iter()
        .map(|c| crate::dropdown::Choice::new(c.key.clone(), c.label.clone()))
        .collect();
    let key = row.key.clone();
    crate::dropdown::dropdown_ringed(
        format!("{row_id}-dropdown"),
        row.label.clone(),
        &items,
        chosen.as_ref().map_or("", |c| c.as_ref()),
        window,
        cx,
        Rc::new(move |pick, window, cx| on_set(&key, Set::Pick(pick.clone()), window, cx)),
        ink.ring,
        true,
    )
}

// The key and the switch thumb catch the same overhead light.
fn face_gradient(top: Rgba, bottom: Rgba) -> gpui::Background {
    gpui::linear_gradient(
        180.0,
        gpui::linear_color_stop(top, 0.0),
        gpui::linear_color_stop(bottom, 1.0),
    )
}

fn contact_shadow() -> gpui::BoxShadow {
    gpui::BoxShadow {
        color: gpui::rgba(0x00000059).into(),
        offset: gpui::point(px(0.0), px(1.0)),
        blur_radius: px(2.0),
        spread_radius: px(0.0),
        inset: false,
    }
}

/// One button of a [`Control::Buttons`] row.
pub(super) fn press_button(
    id: ElementId,
    row_key: &SharedString,
    press: &Press,
    ink: SettingsInk,
    on_set: OnSet,
) -> Node {
    let node = labeled(id, Role::Button, Name::from(press.label.clone()))
        .flex()
        .items_center()
        .h(px(26.0))
        .px(px(11.0))
        .rounded(px(theme::RADIUS))
        .border_1()
        .bg(ink.raised)
        .text_size(px(theme::SIZE_SMALL))
        .whitespace_nowrap()
        .child(press.label.clone())
        .ringed(ink.ring);
    match press_tip(press) {
        Some(why) => node
            .value("unavailable")
            .description(why.clone())
            .tooltip({
                let words = why.to_string();
                move |window, cx| Tooltip::new(words.clone()).build(window, cx)
            })
            .border_color(ink.line)
            .text_color(ink.hint)
            .opacity(0.55),
        None => {
            let (row_key, key) = (row_key.clone(), press.key.clone());
            let base = ink.raised;
            let lit = base.blend(gpui::rgba(0xffffff12));
            let caught = base.blend(gpui::rgba(0xffffff1f));
            let reflected = base.blend(Rgba {
                a: 0.16,
                ..ink.accent
            });
            node.border_color(ink.line)
                .bg(face_gradient(lit, base))
                .shadow(vec![contact_shadow()])
                .text_color(ink.plain)
                .cursor_pointer()
                .hover(move |s| s.border_color(ink.edge).bg(face_gradient(caught, lit)))
                // Reverse the light and lower the centred label by one point inside the fixed
                // target. Leave the shadow slot alone: keyboard focus uses it for the ring.
                .active(move |s| {
                    s.pt(px(2.0))
                        .border_color(ink.accent)
                        .bg(face_gradient(base, reflected))
                })
                .on_click(move |_, window, cx| on_set(&row_key, Set::Pick(key.clone()), window, cx))
        }
    }
}

/// The small tag after a name ("LABS").
pub fn tag_chip(words: SharedString, ink: SettingsInk) -> gpui::Div {
    let chip = div()
        .flex_none()
        .px(px(4.0))
        .rounded(px(3.0))
        .border_1()
        .border_color(ink.labs)
        .font_family(theme::MONO)
        .text_size(px(9.0))
        .font_weight(FontWeight::BOLD)
        .text_color(ink.labs);
    #[cfg(target_os = "macos")]
    let chip = if words.as_ref() == "LABS" {
        use vulpine_gpui_looks::metal::{Alloy, Ground, MetalLook};
        let ground = if ink.raised.g > 0.5 {
            Ground::Light
        } else {
            Ground::Dark
        };
        let look = MetalLook::preset(Alloy::Gold, ground);
        chip.relative()
            .child(crate::metal::inlay(look, 3.).absolute().inset(px(-1.)))
    } else {
        chip
    };
    chip.child(words)
}

/// Keep the columns aligned when some choices have a tag. A corner
/// overlay would cover the upper half of a small circular preview.
#[derive(Clone, Copy)]
pub(super) struct PictureGrid {
    pub side: f32,
    pub tags: bool,
}

impl PictureGrid {
    fn width(self) -> f32 {
        self.side + if self.tags { 52. } else { PICTURE_MARGIN }
    }
}

pub(super) fn tile(
    id: ElementId,
    row_key: &SharedString,
    choice: &Choice,
    is_chosen: bool,
    grid: PictureGrid,
    ink: SettingsInk,
    on_set: OnSet,
) -> Node {
    let mut description = Vec::new();
    if choice.tag.is_some() {
        description.push("a Labs choice");
    }
    if choice.worn {
        description.push("kept because it is worn");
    }
    let mut node = labeled(id, Role::RadioButton, Name::from(choice.label.clone()))
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(if grid.tags { 1. } else { 5. }))
        .rounded(px(theme::RADIUS))
        .bg(if is_chosen { ink.active } else { ink.raised })
        .ringed(ink.ring);
    if !description.is_empty() {
        node = node.description(description.join(", "));
    }
    // A worn choice's edge is dashed (drawn last, over the tile); every other tile has a solid one.
    node = if choice.worn {
        node.p(px(1.0))
    } else {
        node.border_1()
            .border_color(if is_chosen { ink.accent } else { ink.line })
    };
    let weight = if is_chosen {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::NORMAL
    };
    let color = if is_chosen { ink.accent } else { ink.plain };
    let side = grid.side;
    node = match &choice.picture {
        Some(picture) => node
            .w(px(grid.width()))
            .pt(px(if grid.tags { 2. } else { 7. }))
            .pb(px(if grid.tags { 1. } else { 5. }))
            .px(px(3.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(side))
                            .rounded(px(side / 2.0))
                            .overflow_hidden()
                            .child(img(picture.clone()).size_full()),
                    )
                    .children(choice.tag.clone().map(|tag| tag_chip(tag, ink))),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .truncate()
                    .text_size(px(theme::SIZE_TINY))
                    .font_weight(weight)
                    .text_color(color)
                    .child(choice.label.clone()),
            ),
        None => {
            let mut words = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .text_size(px(theme::SIZE_SMALL))
                .whitespace_nowrap()
                .font_weight(weight)
                .text_color(color)
                .child(choice.label.clone());
            if let Some(tag) = &choice.tag {
                words = words.child(tag_chip(tag.clone(), ink));
            }
            node.px(px(11.0)).py(px(6.0)).child(words)
        }
    };
    if choice.worn {
        node = node.child(dashed::frame(
            theme::RADIUS,
            if is_chosen { ink.accent } else { ink.labs },
            Dash::CSS,
        ));
    }
    if is_chosen {
        node.value("chosen")
    } else {
        let (row_key, key) = (row_key.clone(), choice.key.clone());
        let edge = ink.edge;
        node.cursor_pointer()
            .hover(move |s| s.border_color(edge))
            .on_click(move |_, window, cx| on_set(&row_key, Set::Pick(key.clone()), window, cx))
    }
}

fn swatch(
    id: ElementId,
    row_key: &SharedString,
    choice: &Choice,
    is_chosen: bool,
    ink: SettingsInk,
    on_set: OnSet,
) -> Node {
    let ring = match (is_chosen, choice.swatch) {
        (true, _) => ink.accent,
        // A word ("Auto") keeps a quiet ring so it reads as a choice.
        (false, None) => ink.line,
        (false, Some(_)) => Rgba {
            a: 0.0,
            ..ink.accent
        },
    };
    let mut node = labeled(id, Role::RadioButton, Name::from(choice.label.clone()))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(999.0))
        .border_2()
        .border_color(ring)
        .p(px(2.0))
        .ringed(ink.ring);
    node = match choice.swatch {
        Some(color) => node.size(px(28.0)).child(
            div()
                .size(px(20.0))
                .rounded(px(999.0))
                .bg(color)
                .border_1()
                .border_color(gpui::Rgba {
                    a: 0.25,
                    ..ink.plain
                }),
        ),
        None => node.h(px(28.0)).px(px(9.0)).child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(if is_chosen { ink.accent } else { ink.plain })
                .child(choice.label.clone()),
        ),
    };
    if is_chosen {
        node.value("chosen")
    } else {
        let (row_key, key) = (row_key.clone(), choice.key.clone());
        let edge = ink.edge;
        node.cursor_pointer()
            .hover(move |s| s.border_color(edge))
            .on_click(move |_, window, cx| on_set(&row_key, Set::Pick(key.clone()), window, cx))
    }
}

/// How much wider a picture tile is than its picture (room for a name under it), points.
pub const PICTURE_MARGIN: f32 = 30.0;

fn raised_thumb<S: Styled>(thumb: S) -> S {
    thumb.size(px(16.0)).shadow(vec![contact_shadow()])
}

fn pressed_thumb(style: gpui::StyleRefinement) -> gpui::StyleRefinement {
    style.w(px(20.0)).h(px(14.0)).shadow_none()
}

fn switch(
    id: ElementId,
    row_key: &SharedString,
    name: Name,
    on: bool,
    ink: SettingsInk,
    on_set: OnSet,
) -> Node {
    let row_key = row_key.clone();
    let node = labeled(id, Role::Switch, name)
        .value(if on { "on" } else { "off" })
        .flex()
        .flex_row()
        .flex_none()
        .items_center()
        .w(px(38.0))
        .h(px(22.0))
        .px(px(3.0))
        .rounded(px(999.0))
        .bg(if on { ink.accent } else { ink.line })
        .ringed(ink.ring);
    // The knob sits right when on.
    let node = if on {
        node.justify_end()
    } else {
        node.justify_start()
    };
    // A hover look (the gate's hover still found a switch drawing none): the track a step off its rest color.
    let hovered = if on {
        Rgba {
            a: 0.82,
            ..ink.accent
        }
    } else {
        ink.edge
    };
    let face = ink.knob.unwrap_or(if on { ink.plain } else { ink.hint });
    // The track owns the press. Its justification pins the outer edge of the thumb, so the
    // extra width extends toward the other stop without changing the value or the hit box.
    let thumb = raised_thumb(div().id("thumb"))
        // GPUI registers group-active listeners only on children with their own hitbox.
        .cursor_pointer()
        .rounded(px(999.0))
        .bg(face_gradient(
            face.blend(gpui::rgba(0xffffff29)),
            face.blend(gpui::rgba(0x00000014)),
        ))
        .group_active("settings-switch", pressed_thumb);
    node.group("settings-switch")
        .cursor_pointer()
        .hover(move |s| s.bg(hovered))
        .on_click(move |_, window, cx| on_set(&row_key, Set::Toggle(!on), window, cx))
        .child(thumb)
}

#[cfg(test)]
mod tests {
    use gpui::{px, Refineable, Style, StyleRefinement};

    #[test]
    fn pressed_thumb_flattens_without_crossing_the_opposite_stop() {
        let mut style = Style::default();
        style.refine(&super::raised_thumb(StyleRefinement::default()));
        assert_eq!(style.size.width, px(16.0).into());
        assert_eq!(style.size.height, px(16.0).into());
        assert_eq!(style.box_shadow.len(), 1);

        style.refine(&super::pressed_thumb(StyleRefinement::default()));
        // Either outer edge stays put. The centre travels only 2 of the 16 points to the other stop.
        assert_eq!(style.size.width, px(20.0).into());
        assert_eq!(style.size.height, px(14.0).into());
        assert!(style.box_shadow.is_empty());
    }

    #[test]
    fn a_tagged_preview_has_room_for_the_art_and_the_full_labs_chip() {
        let grid = super::PictureGrid {
            side: 30.,
            tags: true,
        };
        // 32pt chip, 5pt gap, 3pt padding + 1pt border each side.
        assert!(grid.width() >= grid.side + 32. + 5. + 8.);
        assert!(3. * grid.width() + 2. * 8. <= 264.);
        assert_eq!(
            super::PictureGrid {
                tags: false,
                ..grid
            }
            .width(),
            60.
        );
    }
}
