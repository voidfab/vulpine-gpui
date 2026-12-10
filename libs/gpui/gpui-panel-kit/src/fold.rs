//! A panel's folding section: a header that says what its body holds ("Voice", "20 parts, all well") and, only while
//! open, the body. The open or closed choice is the host's to keep ([`crate::Folds`] on the panel's [`Input`]); a
//! section never pressed takes the default the panel names (closed, unless [`Fold::open_at_first`]). The body closure
//! runs only while the section is open, so a closed section lays out one line.
//!
//! A screen reader finds a `Group` named by the title (or its [`Fold::label`]) holding a `Button` of the same name whose value is
//! "collapsed" or "expanded", then the summary ("collapsed, 20 parts, all well"); the button's expanded state is set.
//! Drawn in the host's tones and type; nothing animates (the body appears with the next draw).

use gpui::{
    div, px, AnyElement, Div, ElementId, FontWeight, InteractiveElement, ParentElement, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled,
};

use crate::{named, Input};

/// One folding section of a panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Fold {
    id: SharedString,
    title: SharedString,
    /// The name a screen reader says, when the title alone would repeat another control's (a sidebar page's).
    label: Option<SharedString>,
    summary: Option<SharedString>,
    default_open: bool,
}

/// The chevron and the state word for an open or closed section.
fn marks(open: bool) -> (&'static str, &'static str) {
    if open {
        ("\u{25be}", "expanded")
    } else {
        ("\u{25b8}", "collapsed")
    }
}

impl Fold {
    /// Section `id` (stable: the host keeps the choice under it) titled `title`, closed at first.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Fold {
        Fold {
            id: id.into(),
            title: title.into(),
            label: None,
            summary: None,
            default_open: false,
        }
    }

    /// What the body holds, in a few words, on the header (open or closed).
    pub fn summary(mut self, words: impl Into<SharedString>) -> Fold {
        self.summary = Some(words.into());
        self
    }

    /// The name a screen reader says for the section and its header (it should hold the title: "Voice parts" for
    /// "Voice"), when the title alone would repeat another control's name in the window.
    pub fn label(mut self, name: impl Into<SharedString>) -> Fold {
        self.label = Some(name.into());
        self
    }

    /// Open until the person closes it (a panel's primary detail).
    pub fn open_at_first(mut self) -> Fold {
        self.default_open = true;
        self
    }

    /// Whether it is open in `input`'s host now.
    pub fn is_open(&self, input: &Input<'_>) -> bool {
        input.folds().open(&self.id, self.default_open)
    }

    /// The header's words as a panel's `words` lists them: the title, then the summary.
    pub fn words(&self) -> Vec<String> {
        let mut out = vec![self.title.to_string()];
        out.extend(self.summary.as_ref().map(ToString::to_string));
        out
    }

    /// What the header's button says after its name: the state word, then the summary.
    pub fn says(&self, open: bool) -> String {
        let (_, state) = marks(open);
        match &self.summary {
            Some(words) if !words.is_empty() => format!("{state}, {words}"),
            _ => state.to_string(),
        }
    }

    /// The section, `body` drawn only while it is open. A press on the header flips it in the host and redraws the
    /// window.
    pub fn draw(self, input: &Input<'_>, body: impl FnOnce() -> AnyElement) -> Stateful<Div> {
        let open = self.is_open(input);
        let (chevron, _) = marks(open);
        let value = self.says(open);
        let tones = input.tones;
        let fonts = &input.fonts;
        let folds = input.folds();
        let key = self.id.clone();
        let name = self.label.clone().unwrap_or_else(|| self.title.clone());
        let button = named(
            ElementId::Name(format!("{}-toggle", self.id).into()),
            Role::Button,
            name.clone(),
        )
        .aria_value(value)
        .aria_expanded(open)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .cursor_pointer()
        .text_size(px(fonts.body))
        .text_color(tones.soft)
        .hover(move |s| s.text_color(tones.strong))
        .on_click(move |_, window, _| {
            folds.set(&key, !open);
            window.refresh();
        })
        .child(
            div()
                .flex_none()
                .w(px(12.0))
                .text_color(tones.muted)
                .child(chevron),
        )
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .text_color(tones.strong)
                .child(self.title.clone()),
        )
        .children(self.summary.clone().map(|words| {
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_color(tones.muted)
                .child(words)
        }));
        let mut group = named(ElementId::Name(self.id.clone()), Role::Group, name)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(button);
        if open {
            group = group.child(div().pl(px(20.0)).child(body()));
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ThreadFolds;
    use gpui::IntoElement;

    #[test]
    fn a_fold_is_closed_until_pressed_and_says_what_it_holds() {
        ThreadFolds::reset();
        let feeds = serde_json::Map::new();
        let input = Input::new(&feeds);
        let fold = || Fold::new("voice", "Voice").summary("20 parts, all well");
        assert!(!fold().is_open(&input), "closed at first");
        assert!(Fold::new("brain", "Brain").open_at_first().is_open(&input));
        assert_eq!(fold().words(), ["Voice", "20 parts, all well"]);
        assert_eq!(fold().says(false), "collapsed, 20 parts, all well");
        assert_eq!(Fold::new("core", "Core").says(true), "expanded");
        input.folds().set("voice", true);
        assert!(fold().is_open(&input), "the press wins");
        let mut drawn = false;
        let _ = fold().draw(&input, || {
            drawn = true;
            div().into_any_element()
        });
        assert!(drawn, "open: the body is drawn");
        input.folds().set("voice", false);
        let mut drawn = false;
        let _ = fold().draw(&input, || {
            drawn = true;
            div().into_any_element()
        });
        assert!(!drawn, "closed: no body");
        ThreadFolds::reset();
    }
}
