//! The live window's boards (feature `live-board`): the card of a choice set the story put on a board, live in the
//! world of [`EpisodeView::open_live`]. The card is a [`BoardPage`] in a [`PanelWindow`] that never reaches the screen;
//! the stage on the surface's producer thread shows its frames on the board's face, and the window's own pointer goes
//! back through the scene into the card:
//!
//! - **The pointer.** The stage's surface takes the window's pointer ([`Surface3d::route_input`], gpui-fast's window
//!   composition): while a board stands, moves too (hover); while none does, presses only, so a pointer passing over
//!   the world at rest wakes nothing. At each frame the stage raycasts each event onto the standing board
//!   ([`EpisodeStage::board_route`]) and sends the card's events through the [`PanelLink`]; GPUI's side dispatches them
//!   into the card's window ([`PanelWindow::pump`]), where GPUI's own hover and click run, and a click on a row takes
//!   that choice as a click.
//! - **The frames.** The card redraws when it notifies (its choices, the keys' highlight, the taken row, a row the
//!   pointer came onto or left: [`PanelWindow`] watches it), once per GPUI turn, and when a press, a release or a
//!   wheel was routed to it. A move with no button held is drawn only through the notify it causes, so a pointer held
//!   on one row reads nothing back ([`PanelHost::set_moves_draw_on_notify`]); a press asks for the turn's one draw,
//!   which the notify its click causes shares, so a click reads the card back once (every [`PanelWindow`]'s host
//!   pump does). Each frame goes to the producer through the link and onto the board
//!   at its next frame. Nothing changes: nothing is drawn, read back or uploaded.
//! - **The size.** The card's window is the standing board's size (its `points`): when a board of another size stands,
//!   the card's window takes that size in place ([`PanelWindow::resize`]; no frame goes out until it has it), so every
//!   point of the board reaches the card.
//! - **The cursor.** While the pointer is over a row the card can take, the window shows the pointing hand.
//! - **The keys** stay the episode view's (1 to N, up and down, return), and the overlay switch lays the board down and
//!   shows the choices over the frame, as without a board.

use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use gpui::{AnyWindowHandle, AppContext as _, Context, Entity, Task, Window};
use vulpine_gpui_scene3d_three::panel::{PanelHost, PanelLink, PanelSize, PanelWindow};
use vulpine_gpui_scene3d_three::panel_stage::scene_pointer;
use vulpine_gpui_surface::surface3d::input::{Input, Routing};
use vulpine_gpui_surface::surface3d::Surface3d;

use super::{Backdrop, BoardPage, BoardPoint, EpisodeView};
use crate::{BoardEntry, EpisodeHooks, EpisodeStage};

/// A question for the stage: where on the canvas (pixels) the card point (points) is drawn, within a tolerance
/// (points); the answer comes back on the sender.
type Ask = ([f32; 2], f32, Sender<Option<[f64; 2]>>);

/// The producer's half: the pointer queues, the link, the questions.
pub(super) struct StageBoard {
    link: Arc<PanelLink>,
    inputs: [Input; 2],
    asks: Receiver<Ask>,
}

impl StageBoard {
    /// Before the frame renders: routes the window's pointer onto the standing board, puts the card's newest frame on
    /// its face, answers the questions.
    pub(super) fn before_render(&mut self, stage: &mut EpisodeStage, now: f64, scale: f32) {
        for input in &self.inputs {
            for pointer in input.take() {
                if let Some(event) = scene_pointer(pointer, scale) {
                    let routed = stage.board_route(event);
                    if !routed.events.is_empty() {
                        self.link.send_pointers(routed.events);
                    }
                }
            }
        }
        if let Some(frame) = self.link.take_frame()
            && let Err(e) = stage.board_upload_at(&frame, now)
        {
            eprintln!("episode board: {e}");
        }
        while let Ok((target, tolerance, answer)) = self.asks.try_recv() {
            let _ = answer.send(stage.board_locate(target, tolerance));
        }
    }
}

/// GPUI's half: the link, the two pointer queues, the card's window and the task that pumps it.
pub(super) struct LiveBoard {
    link: Arc<PanelLink>,
    quiet: Input,
    hover: Input,
    asks: Sender<Ask>,
    /// The card window's size now, and every board's.
    points: [f32; 2],
    sizes: BTreeMap<String, [f32; 2]>,
    panel: Option<PanelWindow>,
    hovering: Option<bool>,
    _pump: Option<Task<()>>,
}

/// The two halves of a live board for `boards`, its card first `points` large.
pub(super) fn pair(
    boards: &BTreeMap<String, BoardEntry>,
    points: [f32; 2],
) -> (StageBoard, LiveBoard) {
    let link = PanelLink::new();
    let quiet = Input::with(Routing {
        hover: false,
        scroll: false,
    });
    let hover = Input::with(Routing {
        hover: true,
        scroll: false,
    });
    let (tx, rx) = channel();
    (
        StageBoard {
            link: link.clone(),
            inputs: [quiet.clone(), hover.clone()],
            asks: rx,
        },
        LiveBoard {
            link,
            quiet,
            hover,
            asks: tx,
            points,
            sizes: boards.iter().map(|(n, b)| (n.clone(), b.points)).collect(),
            panel: None,
            hovering: None,
            _pump: None,
        },
    )
}

impl LiveBoard {
    /// The scene's frames wake the surface.
    pub(super) fn wake_with(&self, surface: &Surface3d) {
        let waker = surface.waker();
        self.link.on_scene_wake(move || waker.wake());
    }

    /// The card's window, once open.
    pub(super) fn panel(&self) -> Option<&PanelWindow> {
        self.panel.as_ref()
    }
}

impl<H: EpisodeHooks + 'static> EpisodeView<H> {
    /// Opens the card's window (never shown), attaches it, and routes the window's pointer to the stage. Runs once,
    /// on the turn after the view opened.
    pub(super) fn open_live_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(points) = self.live_board.as_ref().map(|b| b.points) else {
            return;
        };
        let page = self.board_page(cx);
        if let Err(e) = self.open_card(points, page, cx) {
            self.error = Some(e);
            return;
        }
        self.route_board_pointer(window);
    }

    /// Opens a card window `points` large for `page`, attaches it to the link (the frames to the stage, the routed
    /// pointer back), and takes it as the board's card.
    fn open_card(
        &mut self,
        points: [f32; 2],
        page: BoardPage,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(link) = self.live_board.as_ref().map(|b| b.link.clone()) else {
            return Ok(());
        };
        let handle = cx
            .open_window(
                PanelWindow::options(PanelSize::new(points[0], points[1])),
                |_, cx| cx.new(|_| page),
            )
            .map_err(|e| format!("the board's window: {e}"))?;
        let entity: Entity<BoardPage> = handle
            .entity(&*cx)
            .map_err(|e| format!("the board's page: {e}"))?;
        let panel = PanelWindow::attach(handle, link.clone(), cx)?;
        // a move with no button held draws only through the notify it causes (a row lit or let go): the card is not
        // read back while the pointer stays on one row; a press asks for the turn's one draw (PanelWindow's default),
        // which its click's notify shares
        panel.host().set_moves_draw_on_notify(true);
        // the scene's routed pointer wakes GPUI's side, which dispatches it into the card and draws the card
        let (tx, rx) = async_channel::bounded::<()>(1);
        link.on_gpui_wake(move || {
            let _ = tx.try_send(());
        });
        let host: std::rc::Rc<PanelHost> = panel.host().clone();
        let pump = cx.spawn(async move |_, cx| {
            while rx.recv().await.is_ok() {
                if let Err(e) = cx.update(|cx| host.pump(cx)) {
                    eprintln!("episode board: {e}");
                }
            }
        });
        if let Some(board) = self.live_board.as_mut() {
            board.points = points;
            board.panel = Some(panel);
            board._pump = Some(pump);
        }
        self.attach_board(AnyWindowHandle::from(handle), entity, cx);
        Ok(())
    }

    /// The standing board's card window is its size: a board of another size than the card's window resizes that
    /// window in place (the card keeps its choices, the keys' highlight and the taken row).
    fn fit_card(&mut self, cx: &mut Context<Self>) {
        let Some(board) = self.live_board.as_mut() else {
            return;
        };
        let Some(points) = self
            .board_up
            .as_ref()
            .and_then(|n| board.sizes.get(n))
            .copied()
        else {
            return;
        };
        let Some(panel) = board.panel.as_ref() else {
            return;
        };
        if points == board.points {
            return;
        }
        match panel.resize(PanelSize::new(points[0], points[1]), cx) {
            Ok(()) => board.points = points,
            Err(e) => self.error = Some(e),
        }
    }

    /// The window's pointer to the stage: moves too while a board stands, presses only while none does.
    pub(super) fn route_board_pointer(&mut self, window: &mut Window) {
        let standing = self.board_up.is_some();
        let (Some(board), Backdrop::Live(surface)) = (self.live_board.as_mut(), &self.backdrop)
        else {
            return;
        };
        if board.hovering == Some(standing) {
            return;
        }
        let input = if standing { &board.hover } else { &board.quiet };
        match surface.route_input(window, input) {
            Ok(()) => board.hovering = Some(standing),
            Err(e) => self.error = Some(format!("the board's pointer: {e}")),
        }
    }

    /// After the board stood up or lay down: the card's window fits the board that stands, the hand goes until the
    /// pointer is over a row again, and the pointer's routing follows, on the next turn.
    pub(super) fn reroute_board_pointer(&mut self, cx: &mut Context<Self>) {
        let live = self.live_board.is_some() || self.live_face.is_some();
        let (true, Some(handle)) = (live, self.live_window) else {
            return;
        };
        self.board_hand = false;
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = view.update(cx, |view, cx| {
                    view.fit_card(cx);
                    view.route_board_pointer(window);
                    view.route_face_pointer(window);
                });
            });
        });
    }

    /// Asks where the card point `target` (points) is drawn in the live window now, within `tolerance` points: the
    /// stage answers at its next frame ([`BoardPoint::take`]). `None` when the window has no stage or no board.
    pub fn board_window_point(&self, target: [f32; 2], tolerance: f32) -> Option<BoardPoint> {
        let (Some(board), Backdrop::Live(surface)) = (self.live_board.as_ref(), &self.backdrop)
        else {
            return None;
        };
        let (element, scale) = surface.element_bounds()?;
        let (tx, rx) = channel();
        board.asks.send((target, tolerance, tx)).ok()?;
        surface.request_frame();
        Some(BoardPoint {
            answer: rx,
            element,
            scale,
        })
    }

    /// The card's window in the live window: how many frames its notifies drew (the pointer's not counted).
    pub fn board_redraws(&self) -> Option<u64> {
        self.live_board
            .as_ref()
            .and_then(LiveBoard::panel)
            .map(PanelWindow::redraws)
    }

    /// The card's frames drawn on GPUI's side in the live window: `[events, draw + read-back]` ns each, oldest first.
    pub fn board_costs(&self) -> Vec<[u64; 2]> {
        self.live_board
            .as_ref()
            .and_then(LiveBoard::panel)
            .map(|p| p.host().costs().rows())
            .unwrap_or_default()
    }

    /// How many times the card's window was drawn and read back on GPUI's side in the live window (its first frame,
    /// the notifies' and the pointer's frames).
    pub fn board_reads(&self) -> u64 {
        self.live_board
            .as_ref()
            .and_then(LiveBoard::panel)
            .map_or(0, |p| p.host().frames())
    }

    /// The routed pointer batches the card took on GPUI's side in the live window: how many so far, and the last few
    /// as `[events, draw + read-back]` ns (the second 0 when the batch drew nothing), oldest first.
    pub fn board_pumps(&self) -> (u64, Vec<[u64; 2]>) {
        self.live_board
            .as_ref()
            .and_then(LiveBoard::panel)
            .map(|p| (p.host().pumps().pushed(), p.host().pumps().rows()))
            .unwrap_or_default()
    }
}
