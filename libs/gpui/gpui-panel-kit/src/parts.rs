//! A panel's chrome: the card a panel's sections sit on, the eyebrow over it, the line that says a read
//! failed, the status row of two eyebrows, and the hero figure, each in the host's [`Tones`](crate::Tones) and
//! [`Fonts`](crate::Fonts) from the panel's [`Input`]. Twenty creator panels built these by hand, about eleven lines
//! each, and their cards' corners drifted between 10, 12 and 14 px; here they are one spelling and one corner.
//!
//! Every part returns the element unfinished, so a panel adds to it (`card(...).gap(px(10.0)).child(...)`, a later
//! style wins) and draws the same words its `words` lists. Nothing moves; nothing asks for a frame.

use gpui::{
    div, px, Div, ElementId, FontWeight, ParentElement, Rgba, Role, SharedString, Stateful, Styled,
};

use crate::{named, Input};

/// A card's corner, px: the corner of the host's own cards (vulpine-gpui-components' `theme::RADIUS`, which the Admin's
/// cards and sections draw with; the Admin's creator tests hold the two equal), so a panel's cards sit in the window
/// like the host's pages. The contract takes GPUI alone (its layer rule: the panel kit names no other library,
/// vulpine-gpui-components included), so the value is written here rather than read from there.
pub const CARD_RADIUS: f32 = 8.0;
/// The space inside a card and between its children, px.
pub const CARD_PADDING: f32 = 20.0;
pub const CARD_GAP: f32 = 14.0;

/// A card a screen reader finds as a group named `name`: a column on the sunken tone inside the edge tone, at the
/// host's corner. Add a different gap or a width after it when a panel needs one.
pub fn card(
    input: &Input<'_>,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
) -> Stateful<Div> {
    card_of(input, id, Role::Group, name)
}

/// A [`card`] in another role, for a card a screen reader should find as a list or a region.
pub fn card_of(
    input: &Input<'_>,
    id: impl Into<ElementId>,
    role: Role,
    name: impl Into<SharedString>,
) -> Stateful<Div> {
    let t = input.tones;
    named(id, role, name)
        .flex()
        .flex_col()
        .gap(px(CARD_GAP))
        .p(px(CARD_PADDING))
        .rounded(px(CARD_RADIUS))
        .bg(t.sunken)
        .border_1()
        .border_color(t.edge)
}

/// The small mono words over a card's figure or a column (what the card counts, when it was read).
pub fn eyebrow(input: &Input<'_>, words: impl Into<SharedString>) -> Div {
    div()
        .font_family(input.fonts.mono.clone())
        .text_size(px(input.fonts.tiny))
        .text_color(input.tones.muted)
        .child(words.into())
}

/// A warning line under a card's heading, such as the one that says the last read failed and the panel shows the
/// answer from before.
pub fn stale_line(input: &Input<'_>, words: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(input.fonts.small))
        .text_color(input.tones.warn)
        .child(words.into())
}

/// A card's top row: an eyebrow at the start and, when there is one, a second at the end. Add another child after it
/// for a mark instead of the second eyebrow.
pub fn status_row(
    input: &Input<'_>,
    start: impl Into<SharedString>,
    end: Option<SharedString>,
) -> Div {
    div()
        .flex()
        .justify_between()
        .items_center()
        .child(eyebrow(input, start))
        .children(end.map(|words| eyebrow(input, words)))
}

/// The page's one large figure (a count, a sum): twice the title's size, semibold, in the strong tone.
pub fn figure(input: &Input<'_>, words: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(input.fonts.title * 2.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(input.tones.strong)
        .child(words.into())
}

/// `color` at alpha `a` (a fill under a mark, a wash behind a row): the one every panel used to keep a copy of. The
/// same as vulpine-gpui-components' `look::with_alpha` (the Admin's creator tests hold the two equal).
pub fn with_alpha(mut color: Rgba, a: f32) -> Rgba {
    color.a = a;
    color
}

/// The hero: the [`figure`] with the line that reads it beside it, on the figure's baseline side.
pub fn hero(
    input: &Input<'_>,
    words: impl Into<SharedString>,
    line: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .items_end()
        .gap(px(10.0))
        .child(figure(input, words))
        .child(
            div()
                .pb(px(6.0))
                .text_size(px(input.fonts.body))
                .text_color(input.tones.soft)
                .child(line.into()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Fonts, Tones};
    use gpui::{rgb, StyleRefinement};

    fn style(mut el: impl Styled) -> StyleRefinement {
        el.style().clone()
    }

    #[test]
    fn a_card_is_the_hosts_corner_on_the_sunken_tone_inside_the_edge() {
        let feeds = serde_json::Map::new();
        let input = Input::new(&feeds);
        let t = Tones::slate();
        let drawn = style(card(&input, "c", "Card"));
        // What the panels spelled, at the one corner.
        let spelled = style(
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .p(px(20.0))
                .rounded(px(CARD_RADIUS))
                .bg(t.sunken)
                .border_1()
                .border_color(t.edge),
        );
        assert_eq!(drawn, spelled);
        assert_eq!(CARD_RADIUS, 8.0, "the host's cards' corner");
        // A later style wins: a panel keeps its own gap or padding.
        let tighter = style(card(&input, "c", "Card").gap(px(10.0)));
        assert_eq!(tighter.gap, style(div().gap(px(10.0))).gap);
        // A card in another role draws the same.
        assert_eq!(style(card_of(&input, "c", Role::List, "Cards")), drawn);
    }

    #[test]
    fn the_words_parts_take_the_hosts_type_and_tones() {
        let feeds = serde_json::Map::new();
        let tones = Tones {
            muted: rgb(0x111111),
            warn: rgb(0x222222),
            strong: rgb(0x333333),
            soft: rgb(0x444444),
            ..Tones::slate()
        };
        let fonts = Fonts {
            mono: "Mono".into(),
            title: 21.0,
            tiny: 10.5,
            small: 12.5,
            body: 13.5,
            ..Fonts::system()
        };
        let input = Input::new(&feeds)
            .with_tones(tones)
            .with_fonts(fonts.clone());
        assert_eq!(
            style(eyebrow(&input, "The last hour")),
            style(
                div()
                    .font_family(fonts.mono.clone())
                    .text_size(px(10.5))
                    .text_color(tones.muted)
            )
        );
        assert_eq!(
            style(stale_line(&input, "The last read failed.")),
            style(div().text_size(px(12.5)).text_color(tones.warn))
        );
        assert_eq!(
            style(figure(&input, "42")),
            style(
                div()
                    .text_size(px(42.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tones.strong)
            )
        );
        assert_eq!(
            style(status_row(&input, "Spent today", Some("Sunday".into()))),
            style(div().flex().justify_between().items_center())
        );
        assert_eq!(
            style(hero(&input, "42", "spoken turns")),
            style(div().flex().items_end().gap(px(10.0)))
        );
    }

    #[test]
    fn with_alpha_sets_the_alpha_and_keeps_the_color() {
        let c: Rgba = rgb(0x336699);
        let washed = with_alpha(c, 0.25);
        assert_eq!(
            (washed.r, washed.g, washed.b, washed.a),
            (c.r, c.g, c.b, 0.25)
        );
    }
}
