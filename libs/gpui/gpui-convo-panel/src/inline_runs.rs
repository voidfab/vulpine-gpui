//! The GPUI half of [`crate::inline`]: a block's marks as one styled text.
//!
//! [`runs`] turns the marks into GPUI's range tables (a highlight per marked stretch, the mono family over code, the
//! links' ranges) and [`styled`] draws them as ONE `StyledText`, wrapped in an `InteractiveText` only when the block
//! has links, so a block stays one text element however many marks it carries. Colors come from the panel's
//! [`Tokens`] through [`InlineLook`].
//!
//! [`styled_linked`] draws the same one text element and hands back its links as [`LinkNodes`]: on the block's own
//! accessible node each link becomes a node of its own, role Link, named by its words, its address as
//! the value, over its words, with a Click action that calls the same opener (which re-checks the scheme). The pointer
//! turns to a hand over a link's words already: gpui-fast's `InteractiveText` sets that cursor over its click ranges.
//!
//! Ported from mdhtml2gpui (AnswerDotAI, https://github.com/AnswerDotAI/mdhtml2gpui, src/inline.rs:37-125, the `Runs`
//! builder and `paragraph`), licensed under the Apache License, Version 2.0
//! (http://www.apache.org/licenses/LICENSE-2.0; the notice is `LICENSE-mdhtml2gpui` beside this crate). Changed from
//! the original: it reads our own inline marks (not mdhtml's tree), keeps no images, footnotes or highlights, takes its
//! colors from a `Tokens`, and carries the source map.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::accesskit::{Action, Node, NodeId, Rect};
use gpui::{
    canvas, px, A11ySubtreeBuilder, AnyElement, App, Div, ElementId, FontStyle, FontWeight,
    HighlightStyle, Hsla, InteractiveText, IntoElement, ParentElement, Pixels, Point, Role,
    SharedString, Stateful, StatefulInteractiveElement, StrikethroughStyle, Styled, StyledText,
    TextLayout, UnderlineStyle,
};

use super::{openable, parse, Inline, Marks};
#[cfg(feature = "view")]
use crate::look::Tokens;

/// The colors and the family the marks are drawn with.
#[derive(Clone, Debug, PartialEq)]
pub struct InlineLook {
    /// The chip behind inline code.
    pub code_bg: Hsla,
    /// A link's words and underline.
    pub link: Hsla,
    /// The family of inline code.
    pub mono: SharedString,
}

#[cfg(feature = "view")]
impl InlineLook {
    /// The panel's own: code on the card's ground, links in the running accent (as a card's link rows).
    pub fn from_look(look: &Tokens) -> Self {
        InlineLook {
            code_bg: look.colors.card.into(),
            link: look.colors.job_running.into(),
            mono: look.fonts.mono.clone(),
        }
    }
}

/// A block's words with GPUI's range tables: highlights, family overrides and links, each in order and never
/// overlapping. Built once per change of the words (a host keeps it); a render clones the tables, never the words.
#[derive(Clone, Debug, Default)]
pub struct Runs {
    pub text: SharedString,
    pub styles: Vec<(Range<usize>, HighlightStyle)>,
    pub fonts: Vec<(Range<usize>, SharedString)>,
    pub links: Vec<(Range<usize>, String)>,
    /// Nothing in the source was a mark: draw the source as plain text.
    pub plain: bool,
    /// Where each drawn stretch starts in the source (the parse's map, moved in, shared by clones).
    map: Arc<[(usize, usize)]>,
}

fn highlight(marks: Marks, look: &InlineLook) -> HighlightStyle {
    let mut style = HighlightStyle::default();
    if marks.bold {
        style.font_weight = Some(FontWeight::BOLD);
    }
    if marks.italic {
        style.font_style = Some(FontStyle::Italic);
    }
    if marks.strike {
        style.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        });
    }
    if marks.code {
        style.background_color = Some(look.code_bg);
    }
    if marks.link {
        style.color = Some(look.link);
        style.underline = Some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        });
    }
    style
}

impl Runs {
    /// The range tables for marks already read; the parse is moved in, not copied.
    pub fn new(inline: Inline, look: &InlineLook) -> Self {
        let plain = inline.is_plain();
        Runs {
            plain,
            styles: inline
                .spans
                .iter()
                .map(|(range, marks)| (range.clone(), highlight(*marks, look)))
                .collect(),
            fonts: inline
                .spans
                .iter()
                .filter(|(_, marks)| marks.code)
                .map(|(range, _)| (range.clone(), look.mono.clone()))
                .collect(),
            links: inline.links,
            map: inline.map.into(),
            text: SharedString::from(inline.text),
        }
    }

    /// The source byte the drawn byte `rendered` came from.
    pub fn source_offset(&self, rendered: usize) -> usize {
        let at = self.map.partition_point(|(r, _)| *r <= rendered);
        match at.checked_sub(1).and_then(|i| self.map.get(i)) {
            Some((r, s)) => s + (rendered - r),
            None => rendered,
        }
    }

    /// Invert the retained copy map. Hidden markup maps to the nearest
    /// seam between visible runs, never to a guessed span of letters.
    pub fn rendered_range(&self, source: Range<usize>) -> Option<Range<usize>> {
        let edge = |byte| {
            let n = self.map.partition_point(|&(_, s)| s <= byte);
            let end = self.map.get(n).map_or(self.text.len(), |&(r, _)| r);
            match n.checked_sub(1).and_then(|i| self.map.get(i)) {
                Some(&(r, s)) => r.saturating_add(byte - s).min(end),
                None if self.map.is_empty() => byte,
                None => 0,
            }
        };
        let span = edge(source.start)..edge(source.end);
        (!self.text.get(span.clone())?.is_empty()).then_some(span)
    }
}

/// `src`'s marks read and turned into range tables.
pub fn runs(src: &str, look: &InlineLook) -> Runs {
    Runs::new(parse(src), look)
}

/// The source byte the drawn byte `rendered` came from.
pub fn source_offset(runs: &Runs, rendered: usize) -> usize {
    runs.source_offset(rendered)
}

/// The runs as one text element; a click on a link's words calls `on_link` with its destination, and only when the
/// destination is one a link may open (http, https, mailto): a host that built its own `Runs` cannot open another
/// scheme through it.
pub fn styled(
    id: impl Into<ElementId>,
    runs: Runs,
    on_link: impl Fn(&str, &mut App) + 'static,
) -> AnyElement {
    styled_linked(id, runs, on_link).0
}

/// What opens a link: the host's opener, shared by the words' click and each link node's Click action.
type Opener = Rc<dyn Fn(&str, &mut App)>;

/// [`styled`], with the block's links handed back as [`LinkNodes`] (`None` when it has none) for the block's own
/// accessible node to carry ([`LinkNodes::attach`]).
pub fn styled_linked(
    id: impl Into<ElementId>,
    runs: Runs,
    on_link: impl Fn(&str, &mut App) + 'static,
) -> (AnyElement, Option<LinkNodes>) {
    let (text, links, _) = styled_with_layout(id, runs, on_link);
    (text, links)
}

pub(crate) fn styled_with_layout(
    id: impl Into<ElementId>,
    runs: Runs,
    on_link: impl Fn(&str, &mut App) + 'static,
) -> (AnyElement, Option<LinkNodes>, TextLayout) {
    let Runs {
        text,
        styles,
        fonts,
        links,
        ..
    } = runs;
    let words: Vec<String> = links
        .iter()
        .map(|(range, _)| text.get(range.clone()).unwrap_or_default().to_string())
        .collect();
    let text = StyledText::new(text)
        .with_highlights(styles)
        .with_font_family_overrides(fonts);
    let layout = text.layout().clone();
    if links.is_empty() {
        return (text.into_any_element(), None, layout);
    }
    let open: Opener = Rc::new(on_link);
    let nodes = LinkNodes {
        layout: layout.clone(),
        links: links
            .iter()
            .zip(words)
            .map(|((range, url), words)| (range.clone(), words, url.clone()))
            .collect(),
        open: open.clone(),
        scale: Rc::new(Cell::new(1.0)),
        made: Rc::default(),
    };
    let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    let element = InteractiveText::new(id, text)
        .on_click(ranges, move |ix, _, cx| {
            if let Some(url) = urls.get(ix).filter(|url| openable(url)) {
                open(url, cx);
            }
        })
        .into_any_element();
    (element, Some(nodes), layout)
}

/// A block's links as accessible nodes: each one a Link named by its words, its address the value, its bounds over
/// its words (the first line's part when it wraps), with a Click action that opens it as a click on its words does.
/// The nodes hang off the block's own node (they are synthetic children, so the block stays one text element); a
/// link whose address may not be opened (not http, https or mailto) is a Link with no Click action.
#[derive(Clone)]
pub struct LinkNodes {
    layout: TextLayout,
    /// Each link's range in the drawn text, its words and its address.
    links: Vec<(Range<usize>, String, String)>,
    open: Opener,
    /// The window's scale, read when the block is laid out (a node's bounds are in device pixels).
    scale: Rc<Cell<f32>>,
    /// The nodes the last layout made, with their addresses, for their Click actions.
    made: Rc<RefCell<Vec<(NodeId, String)>>>,
}

impl LinkNodes {
    /// How many links the block has.
    pub fn len(&self) -> usize {
        self.links.len()
    }

    /// Whether the block has none.
    pub fn is_empty(&self) -> bool {
        self.links.is_empty()
    }

    /// The block's node (`block`: labeled, with an id and a role) carrying a node per link, and an empty element that
    /// reads the window's scale as the block is laid out and wires each node's Click action as it is painted.
    pub fn attach(self, block: Stateful<Div>) -> Stateful<Div> {
        let (scale, made, open) = (self.scale.clone(), self.made.clone(), self.open.clone());
        let wire = canvas(
            move |_, window, _| scale.set(window.scale_factor()),
            move |_, (), window, _| {
                for (node, url) in made.borrow().iter() {
                    let (url, open) = (url.clone(), open.clone());
                    window.on_a11y_action(*node, Action::Click, move |_, _, cx| {
                        if openable(&url) {
                            open(&url, cx);
                        }
                    });
                }
            },
        )
        .absolute()
        .size_0();
        block
            .child(wire)
            .a11y_synthetic_children(move |builder| self.synthesize(builder))
    }

    fn synthesize(&self, builder: &mut A11ySubtreeBuilder) {
        let scale = self.scale.get();
        let mut made = self.made.borrow_mut();
        made.clear();
        for (n, (range, words, url)) in self.links.iter().enumerate() {
            let mut node = Node::new(Role::Link);
            node.set_label(words.clone());
            node.set_value(url.clone());
            if let Some(bounds) = self.bounds_of(range) {
                node.set_bounds(Rect {
                    x0: f64::from(f32::from(bounds.0.x) * scale),
                    y0: f64::from(f32::from(bounds.0.y) * scale),
                    x1: f64::from(f32::from(bounds.1.x) * scale),
                    y1: f64::from(f32::from(bounds.1.y) * scale),
                });
            }
            let id = builder.synthetic_node_id(("link", n));
            if openable(url) {
                node.add_action(Action::Click);
                made.push((id, url.clone()));
            }
            builder.push_child(id, node);
        }
    }

    /// The top left and bottom right of a link's words in the window, on the line where they start.
    fn bounds_of(&self, range: &Range<usize>) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let start = self.layout.position_for_index(range.start)?;
        let end = self.layout.position_for_index(range.end)?;
        let line = self.layout.line_height();
        let right = if end.y == start.y {
            end.x
        } else {
            let b = self.layout.bounds();
            b.origin.x + b.size.width
        };
        Some((start, Point::new(right, start.y + line)))
    }
}

// The tests take their colors from the panel's look, which is the view's.
#[cfg(all(test, feature = "view"))]
mod tests {
    use super::*;

    fn look() -> InlineLook {
        InlineLook::from_look(&Tokens::slate())
    }

    #[test]
    fn director_caption_lights_only_letters_the_reader_can_see() {
        let source = "**Café** [guide](https://somewhere.invalid) and `fox`";
        let drawn = runs(source, &look());
        for (word, expected) in [
            ("**Café**", Some("Café")),
            ("[guide](https://somewhere.invalid)", Some("guide")),
            ("https://somewhere.invalid", None),
            ("**", None),
            ("`fox`", Some("fox")),
        ] {
            let start = source.find(word).unwrap();
            let visible = drawn.rendered_range(start..start + word.len());
            assert_eq!(visible.map(|bytes| &drawn.text[bytes]), expected);
        }
        assert_eq!(drawn.rendered_range(5..6), None, "half a glyph");
    }

    #[test]
    fn a_reply_line_becomes_one_bold_one_mono_and_one_link_range() {
        let got = runs(
            "Set **Signal** look, see `fox --look` or [docs](https://x)",
            &look(),
        );
        assert_eq!(got.text.as_ref(), "Set Signal look, see fox --look or docs");
        let bold: Vec<&str> = got
            .styles
            .iter()
            .filter(|(_, s)| s.font_weight == Some(FontWeight::BOLD))
            .map(|(r, _)| &got.text[r.clone()])
            .collect();
        assert_eq!(bold, ["Signal"]);
        let mono: Vec<&str> = got
            .fonts
            .iter()
            .map(|(r, _)| &got.text[r.clone()])
            .collect();
        assert_eq!(mono, ["fox --look"]);
        assert_eq!(got.fonts[0].1, look().mono);
        let (link, url) = &got.links[0];
        assert_eq!(
            (&got.text[link.clone()], url.as_str()),
            ("docs", "https://x")
        );
        let underlined = got.styles.iter().find(|(r, _)| r == link).unwrap();
        assert_eq!(underlined.1.color, Some(look().link));
        assert!(underlined.1.underline.is_some());
        assert_eq!(
            source_offset(&got, 4),
            6,
            "Signal's S sits after the two stars"
        );
    }

    #[test]
    fn the_runs_keep_the_source_map_and_say_when_nothing_was_marked() {
        assert!(runs("nothing marked here", &look()).plain);
        let got = runs("a **b** c", &look());
        assert!(!got.plain);
        assert_eq!(got.source_offset(2), 4);
        assert_eq!(got.clone().source_offset(2), 4);
    }

    #[test]
    fn nested_marks_are_one_highlight_and_the_ranges_never_overlap() {
        let got = runs("***x*** and ~~*y*~~ `z`", &look());
        let x = &got.styles[0].1;
        assert_eq!(x.font_weight, Some(FontWeight::BOLD));
        assert_eq!(x.font_style, Some(FontStyle::Italic));
        let y = &got.styles[1].1;
        assert!(y.strikethrough.is_some() && y.font_style == Some(FontStyle::Italic));
        assert_eq!(got.styles[2].1.background_color, Some(look().code_bg));
        for pair in got.styles.windows(2) {
            assert!(pair[0].0.end <= pair[1].0.start, "{pair:?}");
        }
    }
}
