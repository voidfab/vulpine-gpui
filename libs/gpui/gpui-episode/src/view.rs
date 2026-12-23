//! The episode's GPUI view (feature `view`): the stage under the words. Live, the stage runs on the surface's producer
//! thread ([`EpisodeView::open_live`]) and the view sends it the story's stage tags; filmed, the host draws the stage
//! itself and hands the view each frame as a picture ([`EpisodeView::film`], [`EpisodeView::set_frame`]). Over it: the
//! caption with its speaker, the choices (a click, keys 1 to 9, or up and down then return), the card, and the frame
//! counter in the corner, which reads the frames the stage really drew in the last second and fades out at 0.
//!
//! A choice set the story put on a board (`# board: <name>`) is shown in the world instead, on the board's card
//! ([`BoardPage`], a window of its own the host opens and attaches with [`EpisodeView::attach_board`]): the view tells
//! the stage to lift the board, keeps the card's choices and the keys' highlight current, and leaves the overlay's
//! choices out. The keys still pick; a quiet line under the caption says so and offers the overlay instead, which
//! [`EpisodeView::set_choice_place`] also selects. The branch, the hooks and their order are the same either way.

use std::collections::BTreeMap;
use std::rc::Rc;

use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    deferred, div, img, prelude::FluentBuilder, px, rgb, rgba, AnyWindowHandle, App, Context,
    Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Render, RenderImage, Styled, Task, Window,
};
use vulpine_gpui_surface::surface3d::{Frame, Scene3d, Surface3d, Wake};

use crate::manifest::BOARD_OFF;
use crate::{
    BoardEntry, ChoicePlace, ChoiceSource, EpisodeError, EpisodeHooks, EpisodePackage,
    EpisodePlayer, EpisodeStage, EpisodeStory, StoryTag,
};

#[path = "view_board.rs"]
mod board;
pub use board::{BoardHover, BoardPage, BoardPick, BOARD_INK, BOARD_ORANGE, BOARD_PAPER};
#[path = "view_clock.rs"]
mod clock;
pub use clock::DrawClock;
use clock::{Counter, Settled};
#[path = "view_face.rs"]
mod face;
pub use face::{
    face_board, BoardFace, BoardKey, BoardLine, BoardState, BoardText, FaceKeyNote, FaceMaker,
    FaceOnStage, FacePath, FaceRun, FaceTurn,
};
#[cfg(feature = "live-board")]
#[path = "view_live.rs"]
mod live;
#[path = "view_parts.rs"]
mod parts;
use parts::{caption_box, card_box, end_card, pointer_ring, window_hand};
#[path = "view_text.rs"]
mod text;

/// A board's card window, attached by the host.
struct BoardLink {
    window: AnyWindowHandle,
    page: Entity<BoardPage>,
}

/// The stage's answer to [`EpisodeView::board_window_point`].
pub struct BoardPoint {
    answer: std::sync::mpsc::Receiver<Option<[f64; 2]>>,
    element: [f32; 4],
    scale: f32,
}

impl BoardPoint {
    /// The answer once the stage gave it: the window point (window points), or `None` inside when the card point is
    /// not on a standing board. The outer `None`: not answered yet.
    pub fn take(&self) -> Option<Option<[f32; 2]>> {
        let at = self.answer.try_recv().ok()?;
        Some(at.map(|px| {
            [
                self.element[0] + px[0] as f32 / self.scale,
                self.element[1] + px[1] as f32 / self.scale,
            ]
        }))
    }
}

/// Without the live board (feature `live-board`) the live window shows a board's choices over the frame: nothing to
/// ask, nothing drawn.
#[cfg(not(feature = "live-board"))]
impl<H: EpisodeHooks + 'static> EpisodeView<H> {
    pub fn board_window_point(&self, _target: [f32; 2], _tolerance: f32) -> Option<BoardPoint> {
        None
    }

    pub fn board_redraws(&self) -> Option<u64> {
        None
    }

    pub fn board_costs(&self) -> Vec<[u64; 2]> {
        Vec::new()
    }

    pub fn board_pumps(&self) -> (u64, Vec<[u64; 2]>) {
        (0, Vec::new())
    }

    pub fn board_reads(&self) -> u64 {
        0
    }
}

/// How long the corner counter keeps showing after the stage reached 0 frames a second, seconds.
const COUNTER_FADE_S: f64 = 2.0;
/// How long after a caption the last thing that fades in with it is whole (the caption, the place line), seconds.
const SETTLED_S: f64 = 2.0;
/// How long the view's timer keeps looking for a stage that has not opened yet, seconds.
const STAGE_OPENS_S: f64 = 30.0;
/// A card's items appear one at a time, this far apart (seconds): a forecast's days, one by one.
pub const CARD_STEP_S: f64 = 1.5;

/// The live stage on the producer thread: takes the view's tags, draws while anything moves.
struct LiveStage {
    stage: Option<EpisodeStage>,
    tags: Receiver<(StoryTag, f64)>,
    start: Instant,
    draws: Arc<DrawClock>,
    /// The boards' half on the producer: the window's pointer onto the standing board, the card's frames onto it.
    #[cfg(feature = "live-board")]
    board: Option<live::StageBoard>,
    /// Or a host's face for the board, run here: the same pointer into it, its frames onto the board.
    #[cfg(feature = "live-board")]
    face: Option<face::StageFace>,
}

impl Scene3d for LiveStage {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let Some(stage) = self.stage.as_mut() else {
            return Wake::Idle;
        };
        let began = Instant::now();
        let now = self.start.elapsed().as_secs_f64();
        while let Ok((tag, at)) = self.tags.try_recv() {
            stage.cue(&tag, at.min(now));
        }
        #[cfg(feature = "live-board")]
        if let Some(board) = self.board.as_mut() {
            board.before_render(stage, now, frame.scale);
        }
        #[cfg(feature = "live-board")]
        if let Some(face) = self.face.as_mut() {
            face.before_render(stage, now, frame.scale);
        }
        stage.render(now, frame.size, f64::from(frame.scale));
        stage.present(frame.target, frame.format);
        self.draws.push(began.elapsed().as_nanos() as u64);
        if stage.moving(now) {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }
}

enum Backdrop {
    Live(Surface3d),
    Picture(Arc<RenderImage>),
    Empty,
}

/// Where the view's clock comes from: the wall (live) or the host (a film).
enum Clock {
    Wall(Instant),
    Pinned(f64),
}

/// The episode in a GPUI view.
pub struct EpisodeView<H: EpisodeHooks + 'static> {
    player: EpisodePlayer<H>,
    title: String,
    clock: Clock,
    backdrop: Backdrop,
    tags: Option<Sender<(StoryTag, f64)>>,
    selected: usize,
    focus: FocusHandle,
    counter: Counter,
    timer: Option<Task<()>>,
    error: Option<String>,
    /// Why the last choice was not taken; gone once one is.
    choice_error: Option<String>,
    /// Live: why the stage did not start, from the producer thread.
    stage_error: Option<Receiver<String>>,
    /// Nothing on screen changed at the last tick (a choice waits, all is faded in and out): the next one like it
    /// paints nothing.
    settled: Settled,
    /// A film's pictures already replaced, freed from the window's atlas at the next draw.
    retired: Vec<Arc<RenderImage>>,
    /// Where a choice set on a board shows, the boards' titles by name, the card's window, and the board the stage
    /// was last told to lift.
    place: ChoicePlace,
    boards: BTreeMap<String, Option<String>>,
    board: Option<BoardLink>,
    board_up: Option<String>,
    /// The card changed since the host last drew it.
    board_dirty: bool,
    /// The pointer is over a way the standing board's card can take: the window shows the pointing hand there.
    board_hand: bool,
    /// Board cues for a film's host, handed out with the story's stage tags by the next `advance_to`.
    pending: Vec<StoryTag>,
    /// A film's pointer: where it is (points) and whether it is pressed, drawn as a ring.
    pointer: Option<([f32; 2], bool)>,
    /// Live: what the stage's frames cost on the producer.
    draws: Option<Arc<DrawClock>>,
    /// A host's face for the boards (instead of the player's card): where the choice sets go.
    face: Option<face::FaceLink>,
    /// Live: the boards' GPUI half and the window the view lives in.
    #[cfg(feature = "live-board")]
    live_board: Option<live::LiveBoard>,
    /// Live: a host's face's GPUI half.
    #[cfg(feature = "live-board")]
    live_face: Option<face::LiveFace>,
    #[cfg(feature = "live-board")]
    live_window: Option<AnyWindowHandle>,
}

impl<H: EpisodeHooks + 'static> EpisodeView<H> {
    fn with(player: EpisodePlayer<H>, title: String, clock: Clock, cx: &mut Context<Self>) -> Self {
        EpisodeView {
            player,
            title,
            clock,
            backdrop: Backdrop::Empty,
            tags: None,
            selected: 0,
            focus: cx.focus_handle(),
            counter: Counter::default(),
            timer: None,
            error: None,
            choice_error: None,
            stage_error: None,
            settled: Settled::default(),
            retired: Vec::new(),
            place: ChoicePlace::default(),
            boards: BTreeMap::new(),
            board: None,
            board_up: None,
            board_dirty: false,
            board_hand: false,
            pending: Vec::new(),
            pointer: None,
            draws: None,
            face: None,
            #[cfg(feature = "live-board")]
            live_board: None,
            #[cfg(feature = "live-board")]
            live_face: None,
            #[cfg(feature = "live-board")]
            live_window: None,
        }
    }

    /// The package's boards (their titles) and where a choice set on one shows by default.
    pub fn set_boards(&mut self, boards: &BTreeMap<String, BoardEntry>, place: ChoicePlace) {
        self.boards = boards
            .iter()
            .map(|(name, entry)| (name.clone(), entry.title.clone()))
            .collect();
        self.place = place;
    }

    /// A card for this view's boards: a click on one of its rows takes that choice here, as a click; the pointer on a
    /// row shows the pointing hand.
    pub fn board_page(&self, cx: &mut Context<Self>) -> BoardPage {
        let (view, hand) = (cx.weak_entity(), cx.weak_entity());
        BoardPage::new(Rc::new(move |index, _window, cx: &mut App| {
            let _ = view.update(cx, |view, cx| view.choose(index, ChoiceSource::Click, cx));
        }))
        .on_hover(Rc::new(move |over, _window, cx: &mut App| {
            let _ = hand.update(cx, |view, cx| view.set_board_hand(over, cx));
        }))
    }

    /// Whether the pointer is over a way the standing board can take now (the window's pointing hand).
    pub fn board_hand(&self) -> bool {
        self.board_hand && self.board_up.is_some()
    }

    /// The board's card or face says the pointer came onto a way it can take, or left it.
    pub fn set_board_hand(&mut self, over: bool, cx: &mut Context<Self>) {
        if self.board_hand != over {
            self.board_hand = over;
            cx.notify();
        }
    }

    /// The card's window (opened by the host, never shown): the view keeps it current while a board stands.
    pub fn attach_board(
        &mut self,
        window: AnyWindowHandle,
        page: Entity<BoardPage>,
        cx: &mut Context<Self>,
    ) {
        self.board = Some(BoardLink { window, page });
        self.sync_board(cx);
    }

    /// The card's window, once attached.
    pub fn board_window(&self) -> Option<AnyWindowHandle> {
        self.board.as_ref().map(|b| b.window)
    }

    /// Where a choice set on a board shows now.
    pub fn choice_place(&self) -> ChoicePlace {
        self.place
    }

    /// Shows a choice set on a board in the world or over the frame (the visible option under the caption sets this
    /// too). A choice set on offer moves at once.
    pub fn set_choice_place(&mut self, place: ChoicePlace, cx: &mut Context<Self>) {
        self.place = place;
        self.sync_board(cx);
        cx.notify();
    }

    /// The board a choice set on offer can stand on: named by the story, in the manifest, its card attached.
    fn offered_board(&self) -> Option<String> {
        let name = self.player.board()?;
        ((self.board.is_some() || self.face.is_some()) && self.boards.contains_key(name))
            .then(|| name.to_string())
    }

    /// Whether the choices on offer are shown on a board in the world now (not over the frame).
    pub fn in_scene(&self) -> bool {
        self.place == ChoicePlace::InScene && self.offered_board().is_some()
    }

    /// Whether the card changed since the last call: a film's host draws its window and hands the stage the frame.
    pub fn take_board_dirty(&mut self) -> bool {
        std::mem::take(&mut self.board_dirty)
    }

    /// A film's pointer, drawn as a ring at `at` (points; filled while `pressed`), or none.
    pub fn set_pointer(&mut self, at: Option<[f32; 2]>, pressed: bool, cx: &mut Context<Self>) {
        self.pointer = at.map(|at| (at, pressed));
        cx.notify();
    }

    /// Puts the card's content in step with the choices on offer, and tells the stage to lift the board or lay it down.
    fn sync_board(&mut self, cx: &mut Context<Self>) {
        let want = if self.in_scene() {
            self.offered_board()
        } else {
            None
        };
        if let (Some(name), Some(link)) = (&want, &self.board) {
            let title = self.boards.get(name).cloned().flatten();
            let choices: Vec<String> = self
                .player
                .choices()
                .iter()
                .map(|c| c.text.clone())
                .collect();
            let selected = Some(self.selected);
            let changed = link.page.update(cx, |page, cx| {
                let changed = page.show(title, choices, selected, None);
                if changed {
                    cx.notify();
                }
                changed
            });
            self.board_dirty |= changed;
        }
        if let Some(name) = &want
            && self.face.is_some()
        {
            let state = BoardState {
                title: self.boards.get(name).cloned().flatten(),
                choices: self
                    .player
                    .choices()
                    .iter()
                    .map(|c| c.text.clone())
                    .collect(),
                selected: Some(self.selected),
                picked: None,
            };
            self.board_dirty |= self.send_face(state);
        }
        if want != self.board_up {
            let value = want.clone().unwrap_or_else(|| BOARD_OFF.into());
            self.emit(
                StoryTag {
                    key: "board".into(),
                    value,
                },
                cx,
            );
            self.board_up = want;
            #[cfg(feature = "live-board")]
            self.reroute_board_pointer(cx);
        }
    }

    /// A cue of the view's own for the stage: sent live, or held for a film's host.
    fn emit(&mut self, tag: StoryTag, cx: &mut Context<Self>) {
        let now = self.now();
        match (&self.backdrop, &self.tags) {
            (Backdrop::Live(surface), Some(tx)) => {
                let _ = tx.send((tag, now));
                surface.request_frame();
            }
            _ => self.pending.push(tag),
        }
        cx.notify();
    }

    /// The episode live in `window`: the stage on the surface's producer thread, the player on the wall clock.
    pub fn open_live(
        package: EpisodePackage,
        story: EpisodeStory,
        hooks: H,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::open_live_inner(package, story, hooks, None, window, cx)
    }

    /// [`EpisodeView::open_live`] with a host's face for the first board that names a page (its `html`), made by
    /// `maker` on the stage's producer thread, in place of the player's own card. A package without such a board, a
    /// stage that does not start or a face that does not make falls back to the choices over the frame.
    #[cfg(feature = "live-board")]
    pub fn open_live_with_face(
        package: EpisodePackage,
        story: EpisodeStory,
        hooks: H,
        maker: FaceMaker,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::open_live_inner(package, story, hooks, Some(maker), window, cx)
    }

    fn open_live_inner(
        package: EpisodePackage,
        story: EpisodeStory,
        hooks: H,
        maker: Option<FaceMaker>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(not(feature = "live-board"))]
        let _ = maker;
        let title = package.manifest.title.clone();
        let (boards, place) = (package.manifest.boards.clone(), package.manifest.choices);
        let start = Instant::now();
        let (tx, rx) = channel();
        let mut view = Self::with(
            EpisodePlayer::new(story, hooks),
            title,
            Clock::Wall(start),
            cx,
        );
        view.set_boards(&boards, place);
        let draws = Arc::new(DrawClock::default());
        view.draws = Some(draws.clone());
        // a package with boards: their card lives in a window of its own (the standing board's size), drawn into the
        // world, the window's pointer routed back into it
        // a host's face for a board with a page takes that board instead (made on the producer)
        #[cfg(feature = "live-board")]
        let faced = match maker {
            Some(maker) if face::face_board(&package).is_some() => Some(face::pair(maker)),
            _ => None,
        };
        #[cfg(feature = "live-board")]
        let (stage_board, live_board) = match boards.values().next() {
            Some(first) if faced.is_none() => {
                let (stage, live) = live::pair(&boards, first.points);
                (Some(stage), Some(live))
            }
            _ => (None, None),
        };
        #[cfg(feature = "live-board")]
        let (face_seed, live_face) = match faced {
            Some((stage, live, link)) => (Some(stage), Some((live, link))),
            None => (None, None),
        };
        let (refused, stage_error) = channel();
        view.stage_error = Some(stage_error);
        let opened = Surface3d::open_on_producer(window, move |gpu, _format| {
            // the view shows why at its next tick, over an empty stage
            let stage = EpisodeStage::open(gpu, &package)
                .map_err(|e| refused.send(e.to_string()))
                .ok();
            #[cfg(feature = "live-board")]
            let stage_face = face_seed.and_then(|seed| seed.start(&package, stage.as_ref()));
            LiveStage {
                stage,
                tags: rx,
                start,
                draws,
                #[cfg(feature = "live-board")]
                board: stage_board,
                #[cfg(feature = "live-board")]
                face: stage_face,
            }
        });
        match opened {
            Ok(surface) => {
                #[cfg(feature = "live-board")]
                if let Some(board) = live_board {
                    board.wake_with(&surface);
                    view.live_board = Some(board);
                    view.live_window = Some(window.window_handle());
                    cx.defer_in(window, |view, window, cx| view.open_live_board(window, cx));
                }
                #[cfg(feature = "live-board")]
                if let Some((live, link)) = live_face {
                    view.live_face = Some(live);
                    view.face = Some(link);
                    view.live_window = Some(window.window_handle());
                    cx.defer_in(window, |view, window, cx| view.open_live_face(window, cx));
                }
                view.backdrop = Backdrop::Live(surface);
                view.tags = Some(tx);
            }
            Err(e) => view.error = Some(format!("the stage's surface: {e}")),
        }
        window.focus(&view.focus, cx);
        view.tick(cx);
        view
    }

    /// The episode for a film: the host owns the stage and the clock ([`EpisodeView::advance_to`]) and hands over
    /// each frame ([`EpisodeView::set_frame`]).
    pub fn film(
        title: impl Into<String>,
        story: EpisodeStory,
        hooks: H,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with(
            EpisodePlayer::new(story, hooks),
            title.into(),
            Clock::Pinned(0.0),
            cx,
        )
    }

    fn now(&self) -> f64 {
        match &self.clock {
            Clock::Wall(start) => start.elapsed().as_secs_f64(),
            Clock::Pinned(t) => *t,
        }
    }

    pub fn player(&self) -> &EpisodePlayer<H> {
        &self.player
    }

    pub fn player_mut(&mut self) -> &mut EpisodePlayer<H> {
        &mut self.player
    }

    /// Live: the frames the stage's surface has presented since it opened.
    pub fn stage_frames(&self) -> Option<u64> {
        match &self.backdrop {
            Backdrop::Live(surface) => Some(surface.stats().presents),
            _ => None,
        }
    }

    /// Live: asks the stage for one frame now (a host's own redraw; the stage draws by itself while anything moves).
    pub fn request_stage_frame(&self) {
        if let Backdrop::Live(surface) = &self.backdrop {
            surface.request_frame();
        }
    }

    /// Live: what the stage's frames cost on the producer, ns each, oldest first (the last [`DrawClock::KEEP`]).
    pub fn stage_draw_costs(&self) -> Vec<u64> {
        self.draws.as_ref().map(|d| d.rows()).unwrap_or_default()
    }

    /// Live: how many frames the stage has drawn since it opened (with [`EpisodeView::stage_draw_costs`], the costs
    /// of the last few).
    pub fn stage_draws(&self) -> u64 {
        self.draws.as_ref().map(|d| d.drawn()).unwrap_or(0)
    }

    /// The frames a second the corner shows now.
    pub fn frame_rate(&self) -> f64 {
        self.counter.rate
    }

    /// A film's clock moves to `now`: the player plays what is due and the stage tags it queued are answered for the
    /// host's stage.
    pub fn advance_to(
        &mut self,
        now: f64,
        cx: &mut Context<Self>,
    ) -> Result<Vec<StoryTag>, EpisodeError> {
        self.clock = Clock::Pinned(now);
        self.player.advance(now)?;
        let mut tags = self.player.take_stage_cues();
        if !tags.is_empty() {
            self.selected = 0;
        }
        self.sync_board(cx);
        tags.append(&mut self.pending);
        cx.notify();
        Ok(tags)
    }

    /// A film's frame: the stage's canvas (RGBA8; none when the stage drew nothing new) and its running frame count
    /// (frames it really rendered), which the corner counter reads.
    pub fn set_frame(
        &mut self,
        canvas: Option<(u32, u32, Vec<u8>)>,
        frames: u64,
        cx: &mut Context<Self>,
    ) {
        if let Some((width, height, mut rgba)) = canvas {
            for px in rgba.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            if let Some(buffer) = image::RgbaImage::from_raw(width, height, rgba) {
                let picture = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
                if let Backdrop::Picture(old) =
                    std::mem::replace(&mut self.backdrop, Backdrop::Picture(picture))
                {
                    self.retired.push(old);
                }
            }
        }
        let now = self.now();
        self.counter.sample(now, frames);
        cx.notify();
    }

    /// Highlights choice `index` (as up and down do).
    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.player.choices().len() {
            self.selected = index;
            self.sync_board(cx);
            cx.notify();
        }
    }

    /// Picks choice `index` as `source` would.
    pub fn choose(&mut self, index: usize, source: ChoiceSource, cx: &mut Context<Self>) {
        // a host's face keeps the taken row too
        if self.in_scene()
            && index < self.player.choices().len()
            && let Some(sent) = self.face.as_ref().and_then(|f| f.sent.clone())
        {
            let state = BoardState {
                selected: None,
                picked: Some(index),
                ..sent
            };
            self.board_dirty |= self.send_face(state);
        }
        // the card keeps the taken row, orange, while its board lies down
        if self.in_scene()
            && index < self.player.choices().len()
            && let Some(link) = &self.board
        {
            link.page.update(cx, |page, cx| {
                let (title, choices) = (page.title(), page.choices().to_vec());
                if page.show(title, choices, None, Some(index)) {
                    cx.notify();
                }
            });
            self.board_dirty = true;
        }
        match self.player.choose(index, source) {
            Ok(()) => {
                self.choice_error = None;
                self.selected = 0;
                self.sync_board(cx);
                // live, the next beat plays now; a film's host advances the clock itself
                if matches!(self.clock, Clock::Wall(_)) {
                    self.tick(cx);
                }
            }
            Err(e) => self.choice_error = Some(e.to_string()),
        }
        cx.notify();
    }

    /// Live: takes what the producer said of the stage (why it did not start is the view's error). True while it may
    /// still say something: the timer keeps ticking for it, [`STAGE_OPENS_S`] at most.
    fn stage_opening(&mut self, now: f64) -> bool {
        match self.stage_error.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => return now < STAGE_OPENS_S,
            Some(Ok(why)) => {
                self.error = Some(why);
            }
            Some(Err(TryRecvError::Disconnected)) | None => {}
        }
        self.stage_error = None;
        false
    }

    /// Live: plays what is due, sends the stage its tags, samples the counter and sets the next timer.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = self.now();
        let opening = self.stage_opening(now);
        let offered = self.player.choices().to_vec();
        if let Err(e) = self.player.advance(now) {
            self.error = Some(e.to_string());
        }
        let tags = self.player.take_stage_cues();
        self.sync_board(cx);
        if let Backdrop::Live(surface) = &self.backdrop {
            if !tags.is_empty() {
                if let Some(tx) = &self.tags {
                    for tag in tags {
                        let _ = tx.send((tag, now));
                    }
                }
                surface.request_frame();
            }
            self.counter.sample(now, surface.stats().presents);
        }
        // The next tick: the player's next beat, or a quarter second while the counter still has to reach 0 and
        // fade; none at all when the story waits on a choice and the stage has rested.
        let counting = opening
            || self
                .counter
                .zero_since
                .is_none_or(|t| now - t < COUNTER_FADE_S);
        let next = match (self.player.next_wake(), counting) {
            (Some(at), true) => Some((at - now).clamp(0.0, 0.25)),
            (Some(at), false) => Some((at - now).max(0.0)),
            (None, true) => Some(0.25),
            // a choice waits: poll the hooks twice a second (a voice may pick); the stage stays at rest
            (None, false) if self.player.waiting_for_choice() => Some(0.5),
            (None, false) => None,
        };
        let still = !counting
            && self.player.waiting_for_choice()
            && self.player.choices() == offered
            && now - self.player.caption_since() > SETTLED_S
            && self
                .player
                .card()
                .is_none_or(|(card, since)| now - since > CARD_STEP_S * card.items.len() as f64);
        self.timer = next.map(|seconds| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(clock::timer_wait(seconds))
                    .await;
                let _ = this.update(cx, |view, cx| view.tick(cx));
            })
        });
        // the poll of a waiting choice repaints nothing once the screen has settled
        if self.settled.paints(still, self.error.as_deref()) {
            cx.notify();
        }
    }

    /// The scene's keys: 1 to 9 pick, up and down (or tab) move the highlight, return or space take it.
    fn scene_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let count = self.player.choices().len();
        if count == 0 {
            return;
        }
        match key {
            "up" => {
                self.selected = (self.selected + count - 1) % count;
                self.sync_board(cx);
            }
            "down" | "tab" => {
                self.selected = (self.selected + 1) % count;
                self.sync_board(cx);
            }
            "enter" | "space" => self.choose(self.selected, ChoiceSource::Key, cx),
            digit => {
                if let Some(n) = digit
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=count).contains(n))
                {
                    self.choose(n - 1, ChoiceSource::Key, cx);
                }
            }
        }
        cx.notify();
    }
}

impl<H: EpisodeHooks + 'static> Focusable for EpisodeView<H> {
    /// The view takes the keys (1 to 9, up and down, return) while it holds the focus.
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl<H: EpisodeHooks + 'static> EpisodeView<H> {
    /// The quiet line under the caption while a choice set could stand on a board: in the world, how to pick and the
    /// way back to the overlay; over the frame, the way into the world. Fades in, so a film's moment is not a form.
    fn place_line(&self, now: f64, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        self.offered_board()?;
        let since = self.player.caption_since();
        let a = (((now - since) - 1.0) / 0.6).clamp(0.0, 1.0);
        let a = (a * 255.0) as u32;
        let count = self.player.choices().len();
        let (said, offer, place) = if self.in_scene() {
            (
                format!("Choose on the board, or press 1 to {count}"),
                "Show the choices here",
                ChoicePlace::Overlay,
            )
        } else {
            (
                String::new(),
                "Put the choices on the board",
                ChoicePlace::InScene,
            )
        };
        Some(
            div()
                .id("episode-choice-place")
                .flex()
                .gap(px(14.0))
                .items_center()
                .text_size(px(13.0))
                .text_color(rgba(0xc9_cf_dc_00 | (a * 0xc0 / 255)))
                .when(!said.is_empty(), |d| d.child(said))
                .child(
                    div()
                        .id("episode-choice-place-switch")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(rgba(0xff_9a_4a_00 | (a * 0x90 / 255)))
                        .text_color(rgba(0xff_9a_4a_00 | a))
                        .child(offer)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                                view.set_choice_place(place, cx);
                            }),
                        ),
                ),
        )
    }
}

impl<H: EpisodeHooks + 'static> Render for EpisodeView<H> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in self.retired.drain(..) {
            let _ = window.drop_image(old);
        }
        let now = self.now();
        let backdrop = match &self.backdrop {
            Backdrop::Live(surface) => div()
                .size_full()
                .child(surface.layout_canvas(false))
                .when(self.board_hand(), |d| d.child(window_hand())),
            Backdrop::Picture(picture) => div().size_full().child(img(picture.clone()).size_full()),
            Backdrop::Empty => div().size_full().bg(rgb(0x05_06_0a)),
        };
        let caption = self.player.caption().map(|line| {
            let since = now - self.player.caption_since();
            let alpha = (since / 0.35).clamp(0.0, 1.0);
            caption_box(line.speaker.as_deref(), &line.text, alpha)
        });
        let in_scene = self.in_scene();
        let choices: Vec<_> = self
            .player
            .choices()
            .iter()
            .enumerate()
            .filter(|_| !in_scene)
            .map(|(i, choice)| {
                let picked = i == self.selected;
                div()
                    .id(("episode-choice", i))
                    .px(px(18.0))
                    .py(px(10.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(if picked {
                        rgb(0xff_9a_4a)
                    } else {
                        rgb(0x4a_52_66)
                    })
                    .bg(if picked {
                        rgba(0x2a_18_0c_e6)
                    } else {
                        rgba(0x0b_0e_16_d8)
                    })
                    .text_size(px(18.0))
                    .text_color(rgb(0xf4_ee_e4))
                    .flex()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_color(rgb(0xff_9a_4a))
                            .child(format!("{}", i + 1)),
                    )
                    .child(choice.text.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                            view.choose(i, ChoiceSource::Click, cx);
                        }),
                    )
            })
            .collect();
        let card = self.player.card().map(|(card, since)| {
            let shown = ((now - since) / CARD_STEP_S).floor().max(0.0) as usize + 1;
            card_box(card, shown)
        });
        let rate = self.counter.rate;
        let counter_alpha = self.counter.alpha(now);
        let counter = (counter_alpha > 0.0).then(|| {
            let a = (counter_alpha * 255.0) as u32;
            div()
                .absolute()
                .top(px(14.0))
                .right(px(16.0))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(rgba(0x05_06_0a_00 | (a * 0xb0 / 255)))
                .text_size(px(12.0))
                .text_color(rgba(0x8f_e3_a8_00 | a))
                .child(format!("{rate:.0} fps"))
        });
        let ended = self.player.ended();
        let overlay = div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .gap(px(14.0))
            .pb(px(34.0))
            .when(ended, |d| d.justify_center().child(end_card(&self.title)))
            .when_some(card, |d, card| d.child(card))
            .when_some(caption.filter(|_| !ended), |d, caption| d.child(caption))
            .when(!choices.is_empty(), |d| {
                d.child(div().flex().flex_col().gap(px(8.0)).children(choices))
            })
            .when_some(self.place_line(now, cx), |d, line| d.child(line))
            .when_some(self.error.clone().or(self.choice_error.clone()), |d, e| {
                d.child(div().text_color(rgb(0xff_6b_6b)).child(e))
            })
            .when_some(counter, |d, c| d.child(c))
            .when_some(self.pointer, |d, (at, pressed)| {
                d.child(pointer_ring(at, pressed))
            });
        div()
            .id("episode")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(self.text_input(cx))
            .child(backdrop)
            .child(deferred(overlay))
    }
}
