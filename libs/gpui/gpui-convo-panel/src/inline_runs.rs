//! The GPUI half of [`crate::inline`]: a block's marks as one styled text.
//!
//! [`runs`] turns the marks into GPUI's range tables (a highlight per marked stretch, the mono family over code, the
//! links' ranges) and [`styled`] draws them as ONE `StyledText`, wrapped in an `InteractiveText` only when the block
//! has links, so a block stays one text element however many marks it carries. Colors come from the panel's
//! [`Tokens`] through [`InlineLook`].
//!
//! Ported from mdhtml2gpui (AnswerDotAI, https://github.com/AnswerDotAI/mdhtml2gpui, src/inline.rs:37-125, the `Runs`
//! builder and `paragraph`), licensed under the Apache License, Version 2.0
//! (http://www.apache.org/licenses/LICENSE-2.0; the notice is `LICENSE-mdhtml2gpui` beside this crate). Changed from
//! the original: it reads our own inline marks (not mdhtml's tree), keeps no images, footnotes or highlights, takes its
//! colors from a `Tokens`, and carries the source map.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    px, AnyElement, App, ElementId, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveText,
    IntoElement, SharedString, StrikethroughStyle, StyledText, UnderlineStyle,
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
    let Runs {
        text,
        styles,
        fonts,
        links,
        ..
    } = runs;
    let text = StyledText::new(text)
        .with_highlights(styles)
        .with_font_family_overrides(fonts);
    if links.is_empty() {
        return text.into_any_element();
    }
    let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    InteractiveText::new(id, text)
        .on_click(ranges, move |ix, _, cx| {
            if let Some(url) = urls.get(ix).filter(|url| openable(url)) {
                on_link(url, cx);
            }
        })
        .into_any_element()
}

// The tests take their colors from the panel's look, which is the view's.
#[cfg(all(test, feature = "view"))]
mod tests {
    use super::*;

    fn look() -> InlineLook {
        InlineLook::from_look(&Tokens::slate())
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
