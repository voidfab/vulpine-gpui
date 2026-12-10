//! The options page: the three contour looks on one fixture at a time, a button per fixture, the ribbon's colours,
//! Reduce motion, and the weekly card. `examples/voice-contour.rs` is its window; the native gate draws it frozen.
//! Every contour on it is synthetic ([`super::fixtures`]): nothing is read or heard.

use gpui::{
    div, px, AppContext, Context, Div, Entity, IntoElement, ParentElement, Render, Rgba, Styled,
    Window,
};
use gpui_component::Selectable;

use super::fixtures::Fixture;
use super::paint::Variant;
use super::view::ContourView;
use super::week::{self, Week};
use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::elements::{button, toolbar};
use vulpine_gpui_components::motion_trace::TimeSource;
use vulpine_gpui_components::theme::{self, hex, rgb, Theme};
use vulpine_gpui_looks::paint::PaintMode;

/// The ribbon's colours, by name (a caller maps its own moods or themes to colours; the widget takes a colour).
pub const RIBBON_INKS: [(&str, u32); 4] = [
    ("Ember", 0xff7a3d),
    ("Tide", 0x4cc9f0),
    ("Moss", 0x9be564),
    ("Iris", 0xb18cff),
];

/// The contour's box on the page, px.
pub const CONTOUR_W: f32 = 640.0;
pub const CONTOUR_H: f32 = 150.0;

pub struct ContourGallery {
    views: Vec<Entity<ContourView>>,
    fixture: Fixture,
    ribbon_ink: usize,
    reduced: bool,
    week: Week,
    theme: Theme,
}

impl ContourGallery {
    fn build(clock: TimeSource, cx: &mut Context<Self>) -> ContourGallery {
        let theme = Theme::named(theme::DEFAULT_TOKENS).unwrap_or_else(Theme::fox);
        let ground = hex(&theme.color.card);
        let views = Variant::ALL
            .into_iter()
            .map(|v| cx.new(|_| ContourView::new(v, ground).with_clock(clock)))
            .collect();
        ContourGallery {
            views,
            fixture: Fixture::Question,
            ribbon_ink: 0,
            reduced: false,
            week: Week::sample(),
            theme,
        }
    }

    /// The live page, playing the rising question.
    pub fn new(cx: &mut Context<Self>) -> ContourGallery {
        let mut page = ContourGallery::build(TimeSource::Live, cx);
        page.load(Fixture::Question, cx);
        page
    }

    /// A still: every look with `fixture` heard and the clock frozen at `at` s into it.
    pub fn frozen(fixture: Fixture, at: f64, cx: &mut Context<Self>) -> ContourGallery {
        let page = ContourGallery::build(TimeSource::Fixed(at), cx);
        let samples = fixture.samples();
        for view in &page.views {
            view.update(cx, |v, cx| v.freeze_at(&samples, at, cx));
        }
        ContourGallery { fixture, ..page }
    }

    pub fn views(&self) -> &[Entity<ContourView>] {
        &self.views
    }

    /// Plays `fixture` in every look from now.
    pub fn play(&mut self, fixture: Fixture, cx: &mut Context<Self>) {
        self.load(fixture, cx);
        cx.notify();
    }

    /// Queues `fixture` in every look from now (the views redraw; the page does not).
    fn load(&mut self, fixture: Fixture, cx: &mut Context<Self>) {
        self.fixture = fixture;
        let samples = fixture.samples();
        for view in &self.views {
            view.update(cx, |v, cx| {
                v.set_clock(TimeSource::Live, cx);
                v.play(&samples, cx);
            });
        }
    }

    fn set_ribbon_ink(&mut self, i: usize, cx: &mut Context<Self>) {
        self.ribbon_ink = i;
        let ink = rgb(RIBBON_INKS[i].1);
        if let Some(view) = self.views.get(Variant::Ribbon as usize) {
            view.update(cx, |v, cx| v.set_ink(ink, cx));
        }
        cx.notify();
    }

    fn set_reduced(&mut self, reduced: bool, cx: &mut Context<Self>) {
        self.reduced = reduced;
        for view in &self.views {
            view.update(cx, |v, cx| v.set_reduced_motion(reduced, cx));
        }
        cx.notify();
    }
}

fn mono(text: impl Into<gpui::SharedString>, size: f32, color: Rgba) -> Div {
    div()
        .font_family(theme::MONO)
        .text_size(px(size))
        .text_color(color)
        .child(text.into())
}

impl Render for ContourGallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &self.theme.color;
        let (page, card, border, text, muted) = (
            hex(&c.page),
            hex(&c.card),
            hex(&c.border),
            hex(&c.text),
            hex(&c.muted),
        );
        let mut fixtures = toolbar("contour-fixtures", "Fixtures");
        for f in Fixture::ALL {
            fixtures = fixtures.child(
                button(
                    ("contour-fixture", f as usize),
                    format!("Play {}", f.word()),
                    f.word(),
                )
                .outline()
                .selected(f == self.fixture)
                .on_click(cx.listener(move |this, _, _, cx| this.play(f, cx))),
            );
        }
        let mut inks = toolbar("contour-inks", "Ribbon colour");
        for (i, (name, _)) in RIBBON_INKS.iter().enumerate() {
            inks = inks.child(
                button(("contour-ink", i), format!("Ribbon in {name}"), *name)
                    .outline()
                    .selected(i == self.ribbon_ink)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_ribbon_ink(i, cx))),
            );
        }
        let reduced = self.reduced;
        let motion = button("contour-reduce", "Reduce motion", "Reduce motion")
            .outline()
            .selected(reduced)
            .on_click(cx.listener(move |this, _, _, cx| this.set_reduced(!reduced, cx)));
        let mut cards = div().flex().flex_col().gap(px(14.0));
        for (i, view) in self.views.iter().enumerate() {
            let variant = Variant::ALL[i];
            cards = cards.child(
                labeled(("contour-card", i), gpui::Role::Region, variant.word())
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .p(px(14.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(border)
                    .bg(card)
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(theme::SIZE_HEADING))
                                    .child(variant.word()),
                            )
                            .child(mono(variant.blurb(), theme::SIZE_TINY, muted)),
                    )
                    .child(div().w(px(CONTOUR_W)).h(px(CONTOUR_H)).child(view.clone())),
            );
        }
        let week = week::card(&self.week, PaintMode::DotMatrix, rgb(0xff7a3d), &self.theme);
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .p(px(theme::PAD))
            .bg(page)
            .font_family(theme::SANS)
            .text_size(px(theme::SIZE_BODY))
            .text_color(text)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_TITLE))
                            .child("Your voice as a visual"),
                    )
                    .child(mono(
                        format!(
                            "{} · synthetic contours, nothing heard",
                            self.fixture.word()
                        ),
                        theme::SIZE_TINY,
                        muted,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(12.0))
                    .child(fixtures)
                    .child(inks)
                    .child(motion),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(20.0))
                    .child(cards)
                    .child(week),
            )
    }
}
