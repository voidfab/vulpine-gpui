//! The panel's pieces as GPUI elements, each drawn from view-model data and a [`Tokens`].
//!
//! Each function draws one piece: the user's bubble, a reply's head and its blocks, a tool chip and the row the chips
//! wrap in, a question asked back, a divider, a notice, a card of typed blocks and the input row. An app composes
//! them in its own layout (the macOS window keeps its virtual list and follow) or takes the whole
//! [`crate::ConvoPanel`]. Every piece is a labeled node; the caller gives the id and the stable name, so an app keeps
//! the names it already publishes.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, point, px, relative, AnyElement, App, Div, ElementId, FontWeight,
    ImageSource, InteractiveElement, IntoElement, ObjectFit, ParentElement, PathBuilder, Rgba,
    Role, SharedString, Stateful, StatefulInteractiveElement, Styled, StyledImage, Window,
};

use crate::a11y::{clip, labeled};
use crate::blocks::{BlockKind, TextBlock};
use crate::inline::{self, InlineLook, Runs};
use crate::look::Tokens;
use crate::model::{
    Ask, Card, CardBlock, Chip, ChipState, Input, InputMode, LineState, LinkRow, Picture,
    ReplyState, Series, UserLine,
};
use crate::pictures::{self, Shown};

/// What a press on a link row does with its address: the host's opener, given by [`crate::ConvoPanel::on_open_link`].
/// Drawing never opens a link; without an opener a row is never pressable.
pub type OpenLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The longest value a node publishes, in bytes.
pub const VALUE_BYTES: usize = 2048;

/// A short line in the mono face at the small size: notes, a reply's state, a chip's words.
pub fn small(text: impl Into<SharedString>, color: Rgba, look: &Tokens) -> Div {
    div()
        .text_size(px(look.fonts.size_small))
        .font_family(look.fonts.mono.clone())
        .text_color(color)
        .child(text.into())
}

/// What an app may add to the user's bubble.
#[derive(Default)]
pub struct LineSlots {
    /// The words drawn another way (a decoding effect); the plain text when `None`.
    pub words: Option<AnyElement>,
    /// A row under the bubble (an attachment's thumbnails).
    pub below: Option<AnyElement>,
}

/// The user's line: a bubble at the trailing edge, its note under it.
pub fn user_line(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    line: &UserLine,
    look: &Tokens,
    slots: LineSlots,
) -> AnyElement {
    let k = &look.colors;
    let f = &look.fonts;
    let ink = match line.state {
        LineState::Settled => k.user_text,
        LineState::Hearing | LineState::Sending => k.user_echo,
    };
    let words = slots
        .words
        .unwrap_or_else(|| line.text.clone().into_any_element());
    div()
        .flex()
        .flex_col()
        .items_end()
        .gap(px(3.0))
        .child(
            labeled(id, Role::Paragraph, name)
                .aria_value(clip(&line.text, VALUE_BYTES))
                .when_some(line.note.clone(), |el, d| el.aria_description(d))
                .max_w(relative(0.86))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(look.space.bubble_radius))
                .bg(k.user_bubble)
                .text_size(px(f.size_body + 1.0))
                .text_color(ink)
                .child(words),
        )
        .children(slots.below)
        .child(small(
            line.note.clone().unwrap_or_default(),
            k.user_echo,
            look,
        ))
        .into_any_element()
}

/// Whether a reply's blocks are drawn yet: a pending reply shows "…" in their place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyBody {
    Pending,
    Shown,
}

/// A reply's head on its rule: the voice's badge (when it is not the usual one) and the state's word. The blocks
/// follow it, each drawn by [`reply_block`].
pub fn reply_head(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: ReplyState,
    voice: Option<&str>,
    body: ReplyBody,
    look: &Tokens,
) -> AnyElement {
    reply_head_with(id, name, state, voice, body, look, None)
}

/// [`reply_head`] with the state word drawn another way (a pending shimmer while the reply streams); the plain word
/// when `word` is `None`. A `word` replaces the plain word whole, including the cut marker's color an interrupted
/// reply gives it, so pass one only for a state that is not cut (the app passes it for a streaming reply).
pub fn reply_head_with(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    state: ReplyState,
    voice: Option<&str>,
    body: ReplyBody,
    look: &Tokens,
    word: Option<AnyElement>,
) -> AnyElement {
    let k = &look.colors;
    let cut = state == ReplyState::Interrupted;
    let badge = voice.map(str::to_string);
    labeled(id, Role::Paragraph, name)
        .aria_description(state.as_str())
        .flex()
        .flex_col()
        .gap(px(4.0))
        .pl(px(10.0))
        .border_l_2()
        .border_color(if cut { k.cut_marker } else { k.border })
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when_some(badge, |el, badge| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .rounded(px(4.0))
                            .bg(k.readout_badge)
                            .child(small(badge, k.readout_text, look)),
                    )
                })
                .child(match word {
                    Some(word) => word,
                    None => small(
                        state.word(),
                        if cut { k.cut_marker } else { k.user_echo },
                        look,
                    )
                    .into_any_element(),
                }),
        )
        .when(body == ReplyBody::Pending, |el| {
            el.child(div().text_color(k.assistant_text).child("…"))
        })
        .into_any_element()
}

/// The accessibility role a block is published with.
pub fn block_role(kind: BlockKind) -> Role {
    match kind {
        BlockKind::Paragraph => Role::Paragraph,
        BlockKind::Heading(_) => Role::Heading,
        BlockKind::Item => Role::ListItem,
        BlockKind::Code => Role::Code,
    }
}

/// One block of a reply. `code` draws a code block's words another way (syntax colors); plain text when `None`.
/// A paragraph's, a heading's or an item's inline marks are read ([`inline::parse`]) and drawn, not shown.
pub fn text_block(
    id: impl Into<ElementId>,
    block: &TextBlock,
    look: &Tokens,
    code: Option<AnyElement>,
) -> AnyElement {
    let runs = (block.kind != BlockKind::Code)
        .then(|| Runs::new(inline::parse(&block.text), &InlineLook::from_look(look)));
    text_block_read(id, block, runs.as_ref(), look, code)
}

/// [`text_block`] with the block's runs already built (`None`: drawn plain), for a host that keeps them across
/// renders and builds them again only when the block's words change (or its look). A link opens in the system's
/// browser; each link is a Link node of its own on the block's node, which a screen reader presses ([`LinkNodes`]).
///
/// [`LinkNodes`]: crate::inline::LinkNodes
pub fn text_block_read(
    id: impl Into<ElementId>,
    block: &TextBlock,
    runs: Option<&Runs>,
    look: &Tokens,
    code: Option<AnyElement>,
) -> AnyElement {
    text_block_with_ink(id, block, runs, look, code, None)
}

/// Decorate the single shaped text without replacing its links, copy
/// ranges or accessible node. `None` keeps the plain-text fast path.
pub fn text_block_with_ink(
    id: impl Into<ElementId>,
    block: &TextBlock,
    runs: Option<&Runs>,
    look: &Tokens,
    code: Option<AnyElement>,
    ink: Option<&dyn Fn(AnyElement, gpui::TextLayout) -> AnyElement>,
) -> AnyElement {
    let k = &look.colors;
    let f = &look.fonts;
    let runs = runs.filter(|r| !r.plain || ink.is_some());
    let shown = runs.map_or(block.text.as_str(), |r| r.text.as_ref());
    let (text, links) = match runs {
        Some(r) => {
            let (text, links, layout) =
                inline::styled_with_layout("words", r.clone(), |url, cx| cx.open_url(url));
            let text = match ink {
                Some(decorate) => decorate(text, layout),
                None => text,
            };
            (text, links)
        }
        None => (
            SharedString::from(block.text.clone()).into_any_element(),
            None,
        ),
    };
    let node = labeled(id, block_role(block.kind), block.kind.name())
        .aria_value(clip(shown, VALUE_BYTES))
        .w_full()
        .text_color(k.assistant_text);
    let node = match links {
        Some(links) => links.attach(node),
        None => node,
    };
    match block.kind {
        BlockKind::Heading(level) => node
            .text_size(px(if level <= 2 {
                f.size_heading + 2.0
            } else {
                f.size_heading
            }))
            .font_weight(FontWeight::SEMIBOLD)
            .child(text)
            .into_any_element(),
        BlockKind::Item => node
            .flex()
            .flex_row()
            .gap(px(6.0))
            .text_size(px(f.size_body + 1.0))
            .child(div().text_color(k.user_echo).child("•"))
            .child(div().flex_1().child(text))
            .into_any_element(),
        BlockKind::Code => node
            .p(px(8.0))
            .rounded(px(6.0))
            .bg(k.card)
            .font_family(f.mono.clone())
            .text_size(px(f.size_small))
            .child(code.unwrap_or(text))
            .into_any_element(),
        BlockKind::Paragraph => node
            .text_size(px(f.size_body + 1.0))
            .child(text)
            .into_any_element(),
    }
}

/// A reply's block on the reply's rule, at the turn's inset: how a block sits under its reply's head.
pub fn reply_block(block: impl IntoElement, look: &Tokens) -> Div {
    div().px(px(14.0)).child(
        div()
            .pl(px(10.0))
            .pt(px(4.0))
            .border_l_2()
            .border_color(look.colors.border)
            .child(block),
    )
}

/// A turn's column: its pieces stacked at the turn's inset (the caller adds them).
pub fn turn_column(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    labeled(id, Role::Group, name)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .px(px(14.0))
}

/// The row a turn's chips wrap in, side by side.
pub fn chip_row(chips: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(6.0))
        .children(chips)
}

/// One tool call as a chip: a dot and its words in the state's color.
pub fn chip(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    chip: &Chip,
    look: &Tokens,
) -> AnyElement {
    let k = &look.colors;
    let (color, ground) = match chip.state {
        ChipState::Ok => (k.action_ok, k.action_ok_bg),
        ChipState::Error => (k.action_error, k.action_error_bg),
        ChipState::Running => (k.job_running, k.card),
    };
    labeled(id, Role::Paragraph, name)
        .when_some(chip.value.clone(), |el, v| el.aria_value(v))
        .when_some(chip.note.clone(), |el, d| el.aria_description(d))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(10.0))
        .bg(ground)
        .border_1()
        .border_color(color)
        .child(div().size(px(6.0)).rounded(px(3.0)).bg(color))
        .child(small(chip.words.clone(), color, look))
        .into_any_element()
}

/// A question asked back: "asks", the question, and the options with the note.
pub fn ask(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    ask: &Ask,
    look: &Tokens,
) -> AnyElement {
    let k = &look.colors;
    let options = ask.options.join(" / ");
    labeled(id, Role::Group, name)
        .when_some(ask.note.clone(), |el, d| el.aria_description(d))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(k.card)
        .border_1()
        .border_color(k.border)
        .child(small("asks", k.cut_marker, look))
        .child(
            div()
                .text_size(px(look.fonts.size_body))
                .text_color(k.assistant_text)
                .child(ask.title.clone()),
        )
        .child(small(
            format!("{options} — {}", ask.note.clone().unwrap_or_default()),
            k.user_echo,
            look,
        ))
        .into_any_element()
}

/// A rule between sessions with its words in the middle.
pub fn divider(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    words: &str,
    look: &Tokens,
) -> AnyElement {
    let k = &look.colors;
    labeled(id, Role::Paragraph, name)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(16.0))
        .py(px(4.0))
        .child(div().flex_1().h(px(1.0)).bg(k.session_divider))
        .child(small(words.to_string(), k.user_echo, look))
        .child(div().flex_1().h(px(1.0)).bg(k.session_divider))
        .into_any_element()
}

/// An error: its code over its words, on the error's rule.
pub fn notice(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    code: &str,
    words: &str,
    note: Option<&str>,
    look: &Tokens,
) -> AnyElement {
    let k = &look.colors;
    div()
        .px(px(14.0))
        .child(
            labeled(id, Role::Status, name)
                .when_some(note.map(str::to_string), |el, d| el.aria_description(d))
                .aria_value(words.to_string())
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(k.card)
                .border_l_2()
                .border_color(k.action_error)
                .child(small(format!("error · {code}"), k.action_error, look))
                .child(
                    div()
                        .text_size(px(look.fonts.size_body))
                        .text_color(k.assistant_text)
                        .child(words.to_string()),
                ),
        )
        .into_any_element()
}

/// A card drawn from its typed blocks: the title, the summary, then each block.
pub fn card(id: impl Into<ElementId>, card: &Card, look: &Tokens) -> AnyElement {
    card_opening(id, card, look, None)
}

/// [`card`], its link rows with an address pressable when the host gives an `open`: a press hands the row's address to
/// it. With `None` it draws exactly as [`card`].
pub fn card_opening(
    id: impl Into<ElementId>,
    card: &Card,
    look: &Tokens,
    open: Option<&OpenLink>,
) -> AnyElement {
    let k = &look.colors;
    let f = &look.fonts;
    let id: ElementId = id.into();
    let blocks = card.blocks.iter().enumerate().map(|(n, block)| {
        labeled(
            (id.clone(), format!("block-{n}")),
            Role::Group,
            block_name(block),
        )
        .child(card_block(block, look, open))
    });
    labeled(id.clone(), Role::Region, format!("Panel: {}", card.title))
        .when_some(card.summary.clone(), |el, d| el.aria_description(d))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(k.card)
        .border_1()
        .border_color(k.border)
        .child(
            div()
                .text_size(px(f.size_body))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(k.text)
                .child(card.title.clone()),
        )
        .when_some(card.summary.clone(), |el, summary| {
            el.child(small(summary, k.user_echo, look))
        })
        .children(blocks)
        .into_any_element()
}

fn block_name(block: &CardBlock) -> &'static str {
    match block {
        CardBlock::Text(_) => "Text",
        CardBlock::Facts(_) => "Facts",
        CardBlock::Table { .. } => "Table",
        CardBlock::Bars(_) => "Chart",
        CardBlock::Line { spark: true, .. } => "Sparkline",
        CardBlock::Line { .. } => "Line chart",
        CardBlock::Links(_) => "Links",
        CardBlock::Picture(_) => "Picture",
    }
}

/// The tallest a picture is drawn, in points: a tall photograph is fitted inside it.
pub const PICTURE_HEIGHT_MAX: f32 = 360.0;
/// How tall a line chart is drawn, and a sparkline.
pub const LINE_HEIGHT: f32 = 96.0;
pub const SPARK_HEIGHT: f32 = 28.0;

/// The lowest and highest finite value across `series` (0 to 1 when none is finite; a flat range opens by 1).
pub fn line_range(series: &[Series]) -> (f64, f64) {
    let finite = series
        .iter()
        .flat_map(|s| s.values.iter().copied())
        .filter(|v| v.is_finite());
    let (lo, hi) = finite.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    });
    if lo > hi {
        return (0.0, 1.0);
    }
    if (hi - lo).abs() < f64::EPSILON {
        return (lo - 0.5, hi + 0.5);
    }
    (lo, hi)
}

/// Where a series' values sit in a box of `w` by `h`: x spread evenly, y from the range's low at the foot to its high
/// at the head; a value that is not finite leaves a gap (`None`).
pub fn line_points(values: &[f64], range: (f64, f64), w: f32, h: f32) -> Vec<Option<(f32, f32)>> {
    let (lo, hi) = range;
    let steps = values.len().saturating_sub(1).max(1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(n, v)| {
            v.is_finite().then(|| {
                let share = ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
                (w * n as f32 / steps, h * (1.0 - share))
            })
        })
        .collect()
}

/// The series' colors in turn: the running accent, then the cut marker, then the plain text.
fn series_color(n: usize, look: &Tokens) -> Rgba {
    let k = &look.colors;
    [k.job_running, k.cut_marker, k.assistant_text][n % 3]
}

fn line_block(series: &[Series], spark: bool, look: &Tokens) -> AnyElement {
    let k = &look.colors;
    let range = line_range(series);
    let height = if spark { SPARK_HEIGHT } else { LINE_HEIGHT };
    let lines: Vec<(Vec<f64>, Rgba)> = series
        .iter()
        .enumerate()
        .map(|(n, s)| (s.values.clone(), series_color(n, look)))
        .collect();
    let plot = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            for (values, color) in &lines {
                let mut path = PathBuilder::stroke(px(2.0));
                let mut open = false;
                for at in line_points(values, range, w, h) {
                    match at {
                        Some((x, y)) => {
                            let to = point(bounds.origin.x + px(x), bounds.origin.y + px(y));
                            if open {
                                path.line_to(to);
                            } else {
                                path.move_to(to);
                                open = true;
                            }
                        }
                        None => open = false,
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, *color);
                }
            }
        },
    )
    .w_full()
    .h(px(height));
    if spark {
        return div().w_full().child(plot).into_any_element();
    }
    let number = |v: f64| {
        if v.fract() == 0.0 && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{v:.1}")
        }
    };
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(36.0))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .h(px(height))
                        .child(small(number(range.1), k.user_echo, look))
                        .child(small(number(range.0), k.user_echo, look)),
                )
                .child(div().flex_1().min_w(px(0.0)).child(plot)),
        )
        .when(
            series.len() > 1 || series.first().is_some_and(|s| !s.label.is_empty()),
            |el| {
                el.child(div().flex().flex_row().flex_wrap().gap(px(10.0)).children(
                    series.iter().enumerate().map(|(n, s)| {
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(div().w(px(10.0)).h(px(2.0)).bg(series_color(n, look)))
                            .child(small(s.label.clone(), k.user_echo, look))
                    }),
                ))
            },
        )
        .into_any_element()
}

/// A destination as the host part a row shows (`https://www.example.org/a?b` reads `www.example.org`).
pub fn link_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    Some(host.split(':').next().unwrap_or(host)).filter(|h| !h.is_empty())
}

fn links_block(rows: &[LinkRow], look: &Tokens, open: Option<&OpenLink>) -> AnyElement {
    let k = &look.colors;
    let f = &look.fonts;
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .children(rows.iter().enumerate().map(|(n, row)| {
            let host = row.url.as_deref().and_then(link_host).map(str::to_string);
            let role = if row.url.is_some() {
                Role::Link
            } else {
                Role::ListItem
            };
            labeled(("link-row", n), role, row.label.clone())
                .when_some(row.url.clone(), |el, url| {
                    el.aria_value(clip(&url, VALUE_BYTES))
                })
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(f.size_body))
                        .text_color(if row.url.is_some() {
                            k.job_running
                        } else {
                            k.assistant_text
                        })
                        .child(row.label.clone()),
                )
                .when_some(row.detail.clone(), |el, detail| {
                    el.child(small(detail, k.assistant_text, look))
                })
                .when_some(host, |el, host| el.child(small(host, k.user_echo, look)))
                .when_some(open.cloned().zip(row.url.clone()), |el, (open, url)| {
                    el.debug_selector(move || format!("convo-panel-link-{n}"))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| open(&url, window, cx))
                })
        }))
        .into_any_element()
}

fn picture_block(picture: &Picture, look: &Tokens) -> AnyElement {
    let k = &look.colors;
    let words = |note: Option<String>| {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(10.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(k.border)
            .child(
                div()
                    .text_size(px(look.fonts.size_body))
                    .text_color(k.assistant_text)
                    .child(picture.alt.clone()),
            )
            .when_some(note, |el, note| el.child(small(note, k.user_echo, look)))
    };
    // A live picture is the host's element in a box of the height it asked for, clipped to the card's rounded corners.
    let live = pictures::live(&picture.key)
        .and_then(|(height, maker)| Some((height, maker()?)))
        .map(|(height, element)| {
            div()
                .w_full()
                .h(px(height.clamp(1.0, PICTURE_HEIGHT_MAX)))
                .rounded(px(6.0))
                .overflow_hidden()
                .child(element)
                .into_any_element()
        });
    let drawn = live.unwrap_or_else(|| match pictures::shown(&picture.key) {
        Some(Shown::Ready(image, width, height)) if width > 0 && height > 0 => {
            // The box takes the card's width and the picture's aspect (an image element sizes to its pixels), and
            // the picture is fitted inside it.
            div()
                .w_full()
                .aspect_ratio(width as f32 / height as f32)
                .max_h(px(PICTURE_HEIGHT_MAX))
                .child(
                    img(ImageSource::Render(image))
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .rounded(px(6.0)),
                )
                .into_any_element()
        }
        Some(Shown::Failed(why)) => words(Some(why)).into_any_element(),
        _ => words(None).into_any_element(),
    });
    labeled(("picture", 0usize), Role::Image, picture.alt.clone())
        .debug_selector(|| "convo-panel-picture".into())
        .w_full()
        .child(drawn)
        .into_any_element()
}

/// How wide a bar is drawn: its share of the largest value, 0 to 1 (no bar for a value at or under 0).
pub fn bar_share(value: f64, largest: f64) -> f32 {
    if largest <= 0.0 || value <= 0.0 || !value.is_finite() {
        return 0.0;
    }
    (value / largest).clamp(0.0, 1.0) as f32
}

fn card_block(block: &CardBlock, look: &Tokens, open: Option<&OpenLink>) -> AnyElement {
    let k = &look.colors;
    let f = &look.fonts;
    let body = || {
        div()
            .text_size(px(f.size_body))
            .text_color(k.assistant_text)
    };
    match block {
        CardBlock::Text(text) => body().child(text.clone()).into_any_element(),
        CardBlock::Facts(facts) => div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(facts.iter().map(|fact| {
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(small(fact.label.clone(), k.user_echo, look).w(px(96.0)))
                    .child(body().flex_1().child(fact.value.clone()))
            }))
            .into_any_element(),
        CardBlock::Table { columns, rows } => {
            let row = |cells: &[String], ink: Rgba| {
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .children(cells.iter().map(move |cell| {
                        small(cell.clone(), ink, look)
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                    }))
            };
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(row(columns, k.user_echo))
                .child(div().h(px(1.0)).bg(k.border))
                .children(rows.iter().map(|cells| row(cells, k.assistant_text)))
                .into_any_element()
        }
        CardBlock::Bars(bars) => {
            let largest = bars.iter().map(|b| b.value).fold(0.0_f64, f64::max);
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .children(bars.iter().map(|bar| {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            small(bar.label.clone(), k.user_echo, look)
                                .w(px(72.0))
                                .truncate(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h(px(8.0))
                                .rounded(px(4.0))
                                .bg(k.border)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded(px(4.0))
                                        .bg(k.job_running)
                                        .w(relative(bar_share(bar.value, largest))),
                                ),
                        )
                        .child(small(format!("{}", bar.value), k.assistant_text, look))
                }))
                .into_any_element()
        }
        CardBlock::Line { series, spark } => line_block(series, *spark, look),
        CardBlock::Links(rows) => links_block(rows, look, open),
        CardBlock::Picture(picture) => picture_block(picture, look),
    }
}

/// A finished reply's Play control: the host keeps the reply's audio and plays it again when the caller's `on_click`
/// asks. While it plays the button says so; the name stays "Play reply".
pub fn replay_button(id: impl Into<ElementId>, playing: bool, look: &Tokens) -> Stateful<Div> {
    let k = &look.colors;
    labeled(id, Role::Button, "Play reply")
        .debug_selector(|| "convo-panel-replay".into())
        .aria_description(if playing { "playing" } else { "ready" })
        .flex_none()
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(k.border)
        .text_size(px(look.fonts.size_small))
        .text_color(if playing { k.action_ok } else { k.user_echo })
        .cursor_pointer()
        .child(if playing { "Playing" } else { "Play" })
}

/// The Send control: a labeled button the caller wires with `on_click`.
pub fn send_button(look: &Tokens) -> Stateful<Div> {
    let k = &look.colors;
    labeled("composer-send", Role::Button, "Send")
        .flex_none()
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(k.user_bubble)
        .border_1()
        .border_color(k.border)
        .text_size(px(look.fonts.size_body))
        .text_color(k.text)
        .cursor_pointer()
        .child("Send")
}

/// The input row. Read only, it says why nothing can be typed. Open, it holds `field` (the app's text field; the
/// draft or the placeholder as text when `None`) beside `send` (usually [`send_button`], wired).
pub fn composer(
    input: &Input,
    look: &Tokens,
    field: Option<AnyElement>,
    send: Option<AnyElement>,
) -> AnyElement {
    composer_with(input, look, field, send, None)
}

/// [`composer`] with `over` drawn over the input box, out of the flow (the panel's probe of where the field is,
/// `crate::place`); with `None` it draws exactly as [`composer`].
pub fn composer_with(
    input: &Input,
    look: &Tokens,
    field: Option<AnyElement>,
    send: Option<AnyElement>,
    over: Option<AnyElement>,
) -> AnyElement {
    let k = &look.colors;
    let f = &look.fonts;
    let boxed = |el: Stateful<Div>| {
        el.min_h(px(44.0))
            .p(px(12.0))
            .rounded(px(10.0))
            .bg(k.page)
            .border_1()
            .border_color(k.border)
            .text_size(px(f.size_body))
    };
    let inner = match &input.mode {
        InputMode::ReadOnly(words) => boxed(
            labeled("composer", Role::MultilineTextInput, "Message")
                .aria_description(words.clone()),
        )
        .text_color(k.user_echo)
        .child(words.clone())
        .when_some(over, |el, over| el.relative().child(over))
        .into_any_element(),
        InputMode::Open => {
            let typed = !input.draft.is_empty();
            let field = field.unwrap_or_else(|| {
                div()
                    .text_color(if typed { k.assistant_text } else { k.user_echo })
                    .child(if typed {
                        input.draft.clone()
                    } else {
                        input.placeholder.clone()
                    })
                    .into_any_element()
            });
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    boxed(
                        labeled("composer", Role::MultilineTextInput, "Message")
                            .aria_value(clip(&input.draft, VALUE_BYTES)),
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .child(field)
                    .when_some(over, |el, over| el.relative().child(over)),
                )
                .children(send)
                .into_any_element()
        }
    };
    div()
        .px(px(14.0))
        .pt(px(10.0))
        .pb(px(6.0))
        .child(inner)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_scale_to_the_largest_and_never_past_it() {
        assert_eq!(bar_share(5.0, 10.0), 0.5);
        assert_eq!(bar_share(10.0, 10.0), 1.0);
        assert_eq!(bar_share(-1.0, 10.0), 0.0);
        assert_eq!(bar_share(3.0, 0.0), 0.0);
        assert_eq!(bar_share(f64::NAN, 10.0), 0.0);
    }

    #[test]
    fn every_block_kind_has_its_role() {
        assert_eq!(block_role(BlockKind::Heading(3)), Role::Heading);
        assert_eq!(block_role(BlockKind::Code), Role::Code);
        assert_eq!(block_role(BlockKind::Item), Role::ListItem);
        assert_eq!(block_role(BlockKind::Paragraph), Role::Paragraph);
    }
}
