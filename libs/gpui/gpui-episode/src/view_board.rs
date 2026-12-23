//! A board's card: the choices the story put on a board, drawn by GPUI in a window of their own that never reaches the
//! screen (the stage shows its frames on the board's face). A page from a field notebook: warm paper, ink words, the
//! board's title in small capitals, one row a choice with its key number. The pointer routed through the scene hovers
//! a row (it inverts to ink) and a click takes it (it turns orange and stays so while the board lies down); the
//! episode's keys show as an orange outline on the row they would take. Whether the pointer is over a row it can take
//! goes to the host ([`BoardPage::on_hover`]): the live window shows the pointing hand there.

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder, px, rgb, App, ClickEvent, Context, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window,
};

/// The card's paper, ink and accent.
pub const BOARD_PAPER: u32 = 0xf1_e7_d0;
pub const BOARD_INK: u32 = 0x1c_18_14;
pub const BOARD_ORANGE: u32 = 0xff_7a_2a;
/// A row's words, points.
const ROW_TEXT: f32 = 25.0;

/// What a click on a row does: the host takes choice `index` (an episode view's `choose`).
pub type BoardPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Whether the pointer came onto a row it can take (`true`) or left the last one (`false`).
pub type BoardHover = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A board's card.
pub struct BoardPage {
    title: Option<String>,
    choices: Vec<String>,
    selected: Option<usize>,
    picked: Option<usize>,
    on_pick: BoardPick,
    /// The row under the pointer, and who hears when the pointer comes onto a row or leaves one.
    hovered: Option<usize>,
    on_hover: Option<BoardHover>,
}

impl BoardPage {
    pub fn new(on_pick: BoardPick) -> BoardPage {
        BoardPage {
            title: None,
            choices: Vec::new(),
            selected: None,
            picked: None,
            on_pick,
            hovered: None,
            on_hover: None,
        }
    }

    /// Tells `on_hover` when the pointer comes onto a row it can take, and when it leaves the last one.
    pub fn on_hover(mut self, on_hover: BoardHover) -> BoardPage {
        self.on_hover = Some(on_hover);
        self
    }

    /// The row under the pointer (one it can take).
    pub fn hovered(&self) -> Option<usize> {
        self.hovered
    }

    fn hover_row(&mut self, row: usize, over: bool, window: &mut Window, cx: &mut App) {
        let was = self.hovered.is_some();
        if over {
            self.hovered = Some(row);
        } else if self.hovered == Some(row) {
            self.hovered = None;
        }
        if was != self.hovered.is_some()
            && let Some(on_hover) = self.on_hover.clone()
        {
            on_hover(self.hovered.is_some(), window, cx);
        }
    }

    /// Shows `choices` under `title`, the keys' highlight on `selected`, and `picked` once one was taken.
    pub fn show(
        &mut self,
        title: Option<String>,
        choices: Vec<String>,
        selected: Option<usize>,
        picked: Option<usize>,
    ) -> bool {
        let changed = self.title != title
            || self.choices != choices
            || self.selected != selected
            || self.picked != picked;
        self.title = title;
        self.choices = choices;
        self.selected = selected;
        self.picked = picked;
        changed
    }

    pub fn title(&self) -> Option<String> {
        self.title.clone()
    }

    pub fn choices(&self) -> &[String] {
        &self.choices
    }

    pub fn picked(&self) -> Option<usize> {
        self.picked
    }
}

impl Render for BoardPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let taken = self.picked.is_some();
        let rows = self.choices.iter().enumerate().map(|(i, text)| {
            let picked = self.picked == Some(i);
            let keyed = self.selected == Some(i) && !taken;
            let pick = self.on_pick.clone();
            div()
                .id(("board-choice", i))
                .flex()
                .items_center()
                .gap(px(16.0))
                .px(px(18.0))
                .py(px(12.0))
                .rounded(px(6.0))
                .border_2()
                .border_color(if keyed {
                    rgb(BOARD_ORANGE)
                } else {
                    rgb(BOARD_PAPER)
                })
                .text_size(px(ROW_TEXT))
                .text_color(rgb(BOARD_INK))
                .when(picked, |d| d.bg(rgb(BOARD_ORANGE)))
                .when(!taken, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(rgb(BOARD_INK)).text_color(rgb(BOARD_PAPER)))
                        .on_click(move |_: &ClickEvent, window, cx| pick(i, window, cx))
                        .on_hover(cx.listener(move |page, over: &bool, window, cx| {
                            page.hover_row(i, *over, window, cx);
                        }))
                })
                .child(
                    div()
                        .flex_none()
                        .w(px(34.0))
                        .h(px(34.0))
                        .rounded(px(17.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(18.0))
                        .bg(rgb(if picked { BOARD_INK } else { BOARD_ORANGE }))
                        .text_color(rgb(BOARD_PAPER))
                        .child(format!("{}", i + 1)),
                )
                .child(text.clone())
        });
        div()
            .id("board-page")
            .size_full()
            .bg(rgb(BOARD_PAPER))
            .p(px(26.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .when_some(self.title.clone(), |d, title| {
                d.child(
                    div()
                        .pb(px(8.0))
                        .border_b_2()
                        .border_color(rgb(BOARD_INK))
                        .text_size(px(15.0))
                        .text_color(rgb(BOARD_INK))
                        .child(title.to_uppercase()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(10.0))
                    .children(rows),
            )
    }
}
