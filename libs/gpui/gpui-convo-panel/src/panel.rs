//! The whole panel as one GPUI view: a header, the transcript that scrolls and keeps its newest turn in view, and the
//! input row at the foot.
//!
//! A host that has no conversation window of its own (the phone app) opens a [`ConvoPanel`], applies its events to
//! it and gets the user's lines back through [`ConvoPanel::on_send`]. The macOS window draws the same pieces
//! ([`crate::view`]) in its own virtual list instead.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, point, px, AnyElement, AnyView, App, Context, InteractiveElement, IntoElement,
    ParentElement, Render, Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Window,
};

use crate::a11y::labeled;
use crate::look::Tokens;
use crate::mark::MarkSlot;
#[cfg(feature = "mark")]
use crate::mark::MarkSource;
use crate::model::{Entry, Input, InputMode, Item, PanelEvent, Transcript, Turn};
use crate::place::{self, PanelPiece, Piece, PlacedFn};

use crate::scroll_anchor::ScrollAnchor;
use crate::view::VALUE_BYTES;
use crate::view::{self, LineSlots, ReplyBody};

type SendFn = Rc<dyn Fn(&mut Window, &mut App)>;
type ReplayFn = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The conversation panel: a [`Transcript`], an [`Input`] and the [`Tokens`] they are drawn with.
pub struct ConvoPanel {
    transcript: Transcript,
    input: Input,
    look: Tokens,
    title: SharedString,
    field: Option<AnyView>,
    on_send: Option<SendFn>,
    /// What a finished reply's Play does, and which replies (by the host's turn key) can play.
    on_replay: Option<ReplayFn>,
    replayable: Vec<String>,
    replaying: Option<String>,
    /// What a press on a card's link row does with its address; none: no row is pressable.
    on_open_link: Option<view::OpenLink>,
    /// The host's own view between the header and the conversation (the phone's Talk orb).
    hero: Option<AnyView>,
    /// The header's animated mark, its marker following the phase.
    mark: MarkSlot,
    /// The transcript's scroll, kept in place when older turns go in above or the look changes.
    anchor: ScrollAnchor,
    /// Where the pieces were last drawn, and the host that hears when that changes.
    placement: place::Shared,
    on_placed: Option<PlacedFn>,
}

impl ConvoPanel {
    /// A panel with an empty transcript.
    pub fn new(look: Tokens, input: Input) -> Self {
        let mark = MarkSlot::fox(&look);
        ConvoPanel {
            transcript: Transcript::new(),
            input,
            look,
            title: SharedString::new_static("Conversation"),
            field: None,
            on_send: None,
            on_replay: None,
            replayable: Vec::new(),
            replaying: None,
            on_open_link: None,
            hero: None,
            mark,
            anchor: ScrollAnchor::new(ScrollHandle::new()),
            placement: place::Shared::default(),
            on_placed: None,
        }
    }

    /// The host hears where the panel's pieces are whenever that changed (a new turn, a scroll, a
    /// new look): each readable or pressable piece's id, role, name, words and frame, in reading order
    /// ([`crate::place`]). For a host that publishes them to assistive technology itself; without it nothing is
    /// recorded.
    #[must_use]
    pub fn on_placed(
        mut self,
        placed: impl Fn(&[PanelPiece], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_placed = Some(Rc::new(placed));
        self
    }

    /// The pieces as last drawn (empty until a host wired [`Self::on_placed`] and the panel drew).
    pub fn placed(&self) -> Vec<PanelPiece> {
        self.placement.borrow().last().to_vec()
    }

    /// The transcript's frame as last drawn: the part of the window its pieces are seen in.
    pub fn transcript_frame(&self) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.placement.borrow().viewport()
    }

    /// Scrolls the transcript so the piece `id` (one [`Self::placed`] lists with `scrolls`) is in sight: a screen
    /// reader moved onto a row out of sight. False when it already is, or no such piece was drawn.
    pub fn reveal(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let by = {
            let placement = self.placement.borrow();
            let piece = placement
                .last()
                .iter()
                .find(|piece| piece.scrolls && piece.id.as_ref() == id);
            match (piece, placement.viewport()) {
                (Some(piece), Some(viewport)) => place::reveal_by(piece.bounds, viewport),
                _ => None,
            }
        };
        let Some(by) = by else {
            return false;
        };
        let handle = self.anchor.handle();
        let max = f32::from(handle.max_offset().y);
        let y = (-f32::from(handle.offset().y) + by).clamp(0.0, max.max(0.0));
        handle.set_offset(point(handle.offset().x, px(-y)));
        cx.notify();
        true
    }

    /// A probe recording one piece where its (positioned) parent is drawn, when a host listens.
    fn place(
        &self,
        id: impl Into<SharedString>,
        role: Role,
        name: impl Into<SharedString>,
        value: impl Into<SharedString>,
        scrolls: bool,
    ) -> Option<AnyElement> {
        self.on_placed.as_ref()?;
        Some(place::probe(
            &self.placement,
            Piece {
                id: id.into(),
                role,
                name: name.into(),
                value: value.into(),
                scrolls,
            },
        ))
    }

    /// The panel with the host's own mark in its header: a Lottie JSON document the player reads once, here, within
    /// [`vulpine_gpui_surface::vector::mark_limits`], its colours bound to the look ([`crate::mark`]); its `idle`, `thinking`
    /// and `speaking` markers follow the phase. A document the player refuses is refused here, with its error. For a
    /// host's asset read at run time, [`Self::load_mark`] reads it off the main thread.
    #[cfg(feature = "mark")]
    pub fn with_mark(mut self, data: &[u8]) -> Result<Self, vulpine_gpui_surface::vector::Error> {
        self.mark
            .set_source(Some(MarkSource::parse(data)?), &self.look)?;
        Ok(self)
    }

    /// Reads `data` as the header's mark off the main thread ([`Self::with_mark`]'s rules) and puts it in the header
    /// when it is read; the task answers the player's error when it refuses the document (the header keeps its mark).
    #[cfg(feature = "mark")]
    pub fn load_mark(
        &mut self,
        data: Vec<u8>,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<(), vulpine_gpui_surface::vector::Error>> {
        let look = self.look.clone();
        let read = cx.background_executor().spawn(async move {
            let source = MarkSource::parse(&data)?;
            let player = source.player(&look, "idle")?;
            Ok::<_, vulpine_gpui_surface::vector::Error>((source, player))
        });
        cx.spawn(async move |this, cx| {
            let (source, player) = read.await?;
            this.update(cx, |panel, cx| {
                panel.mark.put(Some(source), Some(player));
                cx.notify();
            })
            .map_err(|closed| {
                vulpine_gpui_surface::vector::Error::Invalid(format!("the panel closed: {closed}"))
            })
        })
    }

    /// The panel with no mark in its header.
    #[must_use]
    pub fn without_mark(mut self) -> Self {
        self.mark.clear();
        self
    }

    /// The mark's time moves only by its view's `advance` (a test's or a capture's clock).
    #[must_use]
    pub fn with_manual_mark_clock(mut self) -> Self {
        self.mark.manual_clock();
        self
    }

    /// The view playing the header's mark, once the panel has drawn (macOS and iOS).
    #[cfg(all(feature = "mark", any(target_os = "macos", target_os = "ios")))]
    pub fn mark_view(&self) -> Option<gpui::Entity<vulpine_gpui_surface::vector::VectorView>> {
        self.mark.view()
    }

    /// The panel with another title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// The panel with the app's own text field in its open input row (it takes the platform's keyboard).
    #[must_use]
    pub fn with_field(mut self, field: impl Into<AnyView>) -> Self {
        self.field = Some(field.into());
        self
    }

    /// What Send does: the app reads its field, sends the line and applies [`PanelEvent::Sent`].
    #[must_use]
    pub fn on_send(mut self, send: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_send = Some(Rc::new(send));
        self
    }

    /// What a finished reply's Play does: the host plays the reply it kept for that turn key again.
    #[must_use]
    pub fn on_replay(mut self, replay: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_replay = Some(Rc::new(replay));
        self
    }

    /// What a press on a card's link row does: the host opens the address (the phone hands a page.v1 card's page to
    /// the system browser). Without it a link row is drawn and never pressable.
    #[must_use]
    pub fn on_open_link(mut self, open: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_link = Some(Rc::new(open));
        self
    }

    /// The turn keys whose finished replies show Play (the host has their audio), and the one playing now. True when
    /// that changed what is drawn.
    pub fn set_replayable(
        &mut self,
        keys: impl IntoIterator<Item = String>,
        playing: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let keys: Vec<String> = keys.into_iter().collect();
        if keys == self.replayable && playing == self.replaying {
            return false;
        }
        self.replayable = keys;
        self.replaying = playing;
        cx.notify();
        true
    }

    /// Draws the panel with another look from now on (the host's appearance or text size changed, the phone).
    pub fn set_look(&mut self, look: Tokens, cx: &mut Context<Self>) {
        // A reader on the tail stays on it; any other keeps their place.
        self.anchor.hold_appearance();
        self.look = look;
        self.mark.set_look(&self.look, self.transcript.phase(), cx);
        cx.notify();
    }

    /// A view of the host's drawn between the header and the conversation, at its own height (`None` takes it away).
    /// True when that changed what is drawn.
    pub fn set_hero(&mut self, hero: Option<AnyView>, cx: &mut Context<Self>) -> bool {
        if hero.as_ref().map(AnyView::entity_id) == self.hero.as_ref().map(AnyView::entity_id) {
            return false;
        }
        self.hero = hero;
        cx.notify();
        true
    }

    /// Whether a host view sits between the header and the conversation.
    pub fn has_hero(&self) -> bool {
        self.hero.is_some()
    }

    /// The host view between the header and the conversation, if any.
    pub fn hero(&self) -> Option<AnyView> {
        self.hero.clone()
    }

    /// The title it draws.
    pub fn set_title(&mut self, title: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.title = title.into();
        cx.notify();
    }

    /// The transcript as it stands.
    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    /// The input row's state.
    pub fn input(&self) -> &Input {
        &self.input
    }

    /// Sets the input row's draft (an app without its own field keeps the draft here).
    pub fn set_draft(&mut self, draft: impl Into<String>, cx: &mut Context<Self>) {
        self.input.draft = draft.into();
        cx.notify();
    }

    /// Applies one event; when anything shown changed, the panel draws again and scrolls to its newest turn.
    pub fn apply(&mut self, event: PanelEvent, cx: &mut Context<Self>) -> bool {
        let changed = self.transcript.apply(event);
        if changed {
            self.anchor.follow_tail();
            cx.notify();
        }
        changed
    }

    /// Puts whole turns a host kept at the end, as they are ([`Transcript::restore`]), drawing once.
    pub fn restore(
        &mut self,
        turns: impl IntoIterator<Item = Turn>,
        cx: &mut Context<Self>,
    ) -> usize {
        let count = self.transcript.restore(turns);
        if count > 0 {
            self.anchor.follow_tail();
            cx.notify();
        }
        count
    }

    /// Puts whole turns a host kept in front of what is there ([`Transcript::restore_before`]), drawing once. What the
    /// reader is reading stays where it is on screen: the same frame that draws the older turns moves the scroll down
    /// by their height. Into an empty transcript they land as [`Self::restore`]'s do, at the tail.
    pub fn restore_before(
        &mut self,
        turns: impl IntoIterator<Item = Turn>,
        cx: &mut Context<Self>,
    ) -> usize {
        let was_empty = self.transcript.entries().is_empty();
        let count = self.transcript.restore_before(turns);
        if count > 0 {
            if was_empty {
                self.anchor.follow_tail();
            } else {
                self.anchor.hold_prepend();
            }
            cx.notify();
        }
        count
    }

    /// The transcript's scroll (a host's own "jump to" or a test's read of where the reader is).
    pub fn scroll_handle(&self) -> &ScrollHandle {
        self.anchor.handle()
    }

    /// Empties the transcript ([`Transcript::clear`]).
    pub fn clear(&mut self, cx: &mut Context<Self>) -> bool {
        let cleared = self.transcript.clear();
        if cleared {
            cx.notify();
        }
        cleared
    }

    /// Applies events in order, drawing once.
    pub fn apply_all(
        &mut self,
        events: impl IntoIterator<Item = PanelEvent>,
        cx: &mut Context<Self>,
    ) -> usize {
        let changed = events
            .into_iter()
            .map(|event| self.transcript.apply(event))
            .filter(|changed| *changed)
            .count();
        if changed > 0 {
            self.anchor.follow_tail();
            cx.notify();
        }
        changed
    }

    fn header(&self) -> AnyElement {
        let k = &self.look.colors;
        let f = &self.look.fonts;
        let phase = self.transcript.phase().to_string();
        let listening = matches!(phase.as_str(), "listening" | "armed");
        let mark = self.mark.badge(&self.look);
        let probe = self.place(
            "header",
            Role::Heading,
            self.title.clone(),
            phase.clone(),
            false,
        );
        labeled("header", Role::Status, "Header")
            .aria_value(phase.clone())
            .relative()
            .children(probe)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .pt(px(14.0))
            .pb(px(12.0))
            .pl(px(16.0))
            .pr(px(12.0))
            .children(mark)
            .child(
                labeled(
                    "listening-light",
                    Role::Image,
                    if listening {
                        "Listening"
                    } else {
                        "Not listening"
                    },
                )
                .size(px(12.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(k.listening)
                .when(listening, |el| el.bg(k.listening)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(f.size_heading + 2.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(k.text)
                            .truncate()
                            .child(self.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(f.size_small))
                            .text_color(k.user_echo)
                            .truncate()
                            .child(phase),
                    ),
            )
            .into_any_element()
    }

    fn turn(&self, entry_id: u64, ordinal: usize, turn: &Turn) -> Vec<AnyElement> {
        let look = &self.look;
        let mut column = view::turn_column(("turn", entry_id), format!("Turn {ordinal}"));
        if let Some(line) = &turn.user {
            column = column.child(place::over(
                view::user_line(
                    ("user", entry_id),
                    "You said",
                    line,
                    look,
                    LineSlots::default(),
                ),
                self.place(
                    format!("you-{entry_id}"),
                    Role::Paragraph,
                    "You said",
                    crate::a11y::clip(line.text.trim(), VALUE_BYTES),
                    true,
                ),
            ));
        }
        if !turn.chips.is_empty() {
            let tools = turn
                .chips
                .iter()
                .map(|chip| chip.words.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            column = column.child(place::over(
                view::chip_row(turn.chips.iter().enumerate().map(|(n, chip)| {
                    view::chip(
                        (SharedString::from(format!("chip-{entry_id}")), n),
                        format!("Tool: {}", chip.words),
                        chip,
                        look,
                    )
                })),
                self.place(
                    format!("tools-{entry_id}"),
                    Role::Status,
                    "Tools",
                    tools,
                    true,
                ),
            ));
        }
        let mut rows = Vec::new();
        if let Some(reply) = &turn.reply {
            let blocks = reply.blocks();
            let body = if blocks.is_empty() {
                ReplyBody::Pending
            } else {
                ReplyBody::Shown
            };
            let words = reply.text.trim();
            let words = if words.is_empty() {
                "Not yet".to_string()
            } else {
                crate::a11y::clip(words, VALUE_BYTES)
            };
            column = column.child(place::over(
                view::reply_head(
                    ("reply", entry_id),
                    "Reply",
                    reply.state,
                    reply.voice.as_deref(),
                    body,
                    look,
                ),
                self.place(
                    format!("reply-{entry_id}"),
                    Role::Paragraph,
                    "Reply",
                    words,
                    true,
                ),
            ));
            if let Some(play) = self.replay(entry_id, turn) {
                column = column.child(play);
            }
            rows.push(column.into_any_element());
            rows.extend(blocks.iter().enumerate().map(|(n, block)| {
                view::reply_block(
                    view::text_block(
                        (SharedString::from(format!("block-{entry_id}")), n),
                        block,
                        look,
                        None,
                    ),
                    look,
                )
                .into_any_element()
            }));
        } else {
            rows.push(column.into_any_element());
        }
        if let Some(ask) = &turn.ask {
            rows.push(
                div()
                    .px(px(14.0))
                    .pt(px(8.0))
                    .child(view::ask(("ask", entry_id), "Asks", ask, look))
                    .relative()
                    .children(self.place(
                        format!("ask-{entry_id}"),
                        Role::Paragraph,
                        "Asks",
                        ask.title.clone(),
                        true,
                    ))
                    .into_any_element(),
            );
        }
        rows.extend(turn.cards.iter().enumerate().map(|(n, card)| {
            let words = match &card.summary {
                Some(summary) => format!("{}. {summary}", card.title),
                None => card.title.clone(),
            };
            div()
                .px(px(14.0))
                .pt(px(8.0))
                .relative()
                .children(self.place(
                    format!("card-{entry_id}-{n}"),
                    Role::Group,
                    "Card",
                    words,
                    true,
                ))
                .child(view::card_opening(
                    (SharedString::from(format!("card-{entry_id}")), n),
                    card,
                    look,
                    self.on_open_link.as_ref(),
                ))
                .into_any_element()
        }));
        rows
    }

    /// A finished reply's Play button, when the host keeps that turn's audio and wired [`Self::on_replay`].
    fn replay(&self, entry_id: u64, turn: &Turn) -> Option<AnyElement> {
        let key = turn.key.as_deref()?;
        let done = turn.reply.as_ref()?.state == crate::model::ReplyState::Done;
        let replay = self.on_replay.clone()?;
        if !done || !self.replayable.iter().any(|k| k == key) {
            return None;
        }
        let playing = self.replaying.as_deref() == Some(key);
        let key = key.to_string();
        Some(
            div()
                .flex()
                .flex_row()
                .pt(px(4.0))
                .pl(px(12.0))
                .child(
                    view::replay_button(("replay", entry_id), playing, &self.look)
                        .relative()
                        .children(self.place(
                            format!("replay-{entry_id}"),
                            Role::Button,
                            "Play reply",
                            if playing { "Playing" } else { "Play" },
                            true,
                        ))
                        .on_click(move |_, window, cx| replay(&key, window, cx)),
                )
                .into_any_element(),
        )
    }

    fn entry(&self, entry: &Entry, ordinal: &mut usize) -> AnyElement {
        let look = &self.look;
        let gap = px(look.space.turn_gap + 2.0);
        let body = match &entry.item {
            Item::Turn(turn) => {
                *ordinal += 1;
                div()
                    .flex()
                    .flex_col()
                    .children(self.turn(entry.id, *ordinal, turn))
                    .into_any_element()
            }
            Item::Divider(words) => place::over(
                view::divider(("divider", entry.id), "Session", words, look),
                self.place(
                    format!("divider-{}", entry.id),
                    Role::Paragraph,
                    "Session",
                    words.clone(),
                    true,
                ),
            ),
            Item::Notice { code, words } => place::over(
                view::notice(("notice", entry.id), "Notice", code, words, None, look),
                self.place(
                    format!("notice-{}", entry.id),
                    Role::Status,
                    "Notice",
                    words.clone(),
                    true,
                ),
            ),
        };
        let id = entry.id;
        div()
            .w_full()
            .pt(gap)
            .debug_selector(move || format!("convo-panel-entry-{id}"))
            .child(body)
            .into_any_element()
    }
}

impl Render for ConvoPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.mark.sync(self.transcript.phase(), cx);
        let look = &self.look;
        let k = &look.colors;
        let mut ordinal = 0;
        let entries: Vec<AnyElement> = self
            .transcript
            .entries()
            .iter()
            .map(|entry| self.entry(entry, &mut ordinal))
            .collect();
        let empty = entries.is_empty();
        let send = match (&self.input.mode, self.on_send.clone()) {
            (InputMode::Open, Some(send)) => Some(
                view::send_button(look)
                    .relative()
                    .children(self.place("composer-send", Role::Button, "Send", "", false))
                    .on_click(move |_, window, cx| send(window, cx))
                    .into_any_element(),
            ),
            _ => None,
        };
        let field_probe = match &self.input.mode {
            InputMode::Open => self.place(
                "composer",
                Role::MultilineTextInput,
                "Message",
                crate::a11y::clip(&self.input.draft, VALUE_BYTES),
                false,
            ),
            InputMode::ReadOnly(words) => {
                self.place("composer", Role::Status, "Message", words.clone(), false)
            }
        };
        let flush = self
            .on_placed
            .clone()
            .map(|hook| place::flush(&self.placement, self.anchor.handle(), hook));
        let field = self.field.clone().map(IntoElement::into_any_element);
        let seam = || div().w_full().h(px(1.0)).flex_none().bg(k.border);
        labeled("panel", Role::Group, "Conversation panel")
            .size_full()
            .flex()
            .flex_col()
            .bg(k.page)
            .font_family(look.fonts.sans.clone())
            .text_color(k.text)
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "convo-panel-header".into())
                    .child(self.header()),
            )
            .children(self.hero.clone().map(|hero| {
                div()
                    .flex_none()
                    .debug_selector(|| "convo-panel-hero".into())
                    .child(hero)
            }))
            .child(seam())
            .child(
                labeled("log", Role::List, "Conversation")
                    .debug_selector(|| "convo-panel-log".into())
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .track_scroll(self.anchor.handle())
                    .pb(px(12.0))
                    .child(
                        self.anchor.probe(
                            div()
                                .flex()
                                .flex_col()
                                .when(empty, |el| {
                                    el.child(
                                        div()
                                            .px(px(18.0))
                                            .pt(px(18.0))
                                            .text_size(px(look.fonts.size_body))
                                            .text_color(k.user_echo)
                                            .child(
                                                "Nothing yet. The conversation lands here as it happens.",
                                            ),
                                    )
                                })
                                .children(entries),
                        ),
                    ),
            )
            .child(seam())
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "convo-panel-composer".into())
                    .pb(px(10.0))
                    .child(view::composer_with(
                        &self.input,
                        look,
                        field,
                        send,
                        field_probe,
                    )),
            )
            // Last, so every piece has been recorded when the list is handed out.
            .children(flush)
    }
}
