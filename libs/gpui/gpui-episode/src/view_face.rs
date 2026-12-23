//! A board's face drawn by the host (a [`BoardFace`]) instead of the player's own card: the seam an app-edge renderer
//! plugs into (an HTML/CSS page from the board's `html`, say) without the player naming its type. The face takes the
//! choice set as a [`BoardState`], the scene's routed pointer as the card's [`PanelPointer`]s, and hands back RGBA
//! frames when it changed; a click it reads as a choice comes back as that choice's index, and the view takes it as a
//! click.
//!
//! - **A film** attaches the face's state channel ([`EpisodeView::attach_face`]) and drives the face itself: the
//!   states it receives to [`BoardFace::show`], its frames to [`EpisodeStage::board_upload`], the stage's
//!   [`EpisodeStage::board_route`] events to [`BoardFace::pointer`], a choice back to [`EpisodeView::choose`].
//! - **Live** ([`EpisodeView::open_live_with_face`], feature `live-board`), the face is made on the stage's producer
//!   thread from the first board with a page, runs there before each frame (the window's pointer routed onto the
//!   standing board into it, its new frame onto the board's face) and sends its choices to GPUI's side. When the stage
//!   or the face cannot start, the view lets the face go and the choices show over the frame: the flat fallback.
//! - **On the GPU**: a face may draw on the stage's own device into a texture of its own
//!   ([`BoardFace::start_gpu`], [`BoardFace::draw_gpu`]); the board samples it as it is, so a changing face costs
//!   no CPU raster and no upload. A face that cannot (no GPU path, or it fails to start or to draw) gives RGBA
//!   frames instead: the CPU path stays the fallback. [`FaceOnStage`] runs either against the stage.
//! - **The keys** (the panel's keyboard rule): a press on the standing board gives its face the keyboard, a
//!   press off it gives it back. While the face holds it, the view hands it every key ([`BoardFace::key`]) instead of
//!   taking them for the scene, and Esc gives the keyboard back to the scene.
//! - **Text**: while the face holds the keyboard the view is also the window's text input (GPUI's
//!   [`EntityInputHandler`]), so typed characters, a paste and an input method's composition reach the face as
//!   [`BoardText`] ([`BoardFace::text`]): the page's own text inputs take them. A key that types a character still
//!   comes to [`BoardFace::key`] first (a face ignores it while a text input holds its focus), as in a browser.
//! - **The line**: Return in one of the face's text inputs gives the player's line ([`BoardFace::lines`]); it
//!   comes back beside the picks ([`FaceTurn::lines`]) and the view hands it to the story
//!   ([`EpisodeView::give_line`]): the hooks hear it and the story keeps it in its variable of the input's name.
//! - **The caret**: the face says where its text input's caret is on the page
//!   ([`BoardFace::caret`]); the stage maps it through the board onto the canvas ([`EpisodeStage::board_caret`]) and
//!   the view tells the input method, so its candidate window opens at the caret on the board in the world.
//!   Inside a composition the face also gives each composed character's box ([`BoardFace::composed`]), mapped the
//!   same way ([`FaceTurn::run`]), so the view answers the range the input method asks about (a clause at a time):
//!   the candidate window follows the clause being converted ([`EpisodeView::face_range_bounds`]), and a click on a
//!   clause gives the character under it ([`EpisodeView::face_index_for_point`]). The run carries the composition it
//!   measures ([`FaceRun::generation`]): the stage measures a frame after the text, and the view never answers from
//!   another composition's boxes.

use std::sync::mpsc::Sender;

use gpui::{
    canvas, point, px, size, Bounds, Context, ElementInputHandler, IntoElement, KeyDownEvent,
    Pixels, Styled, Window,
};
use vulpine_gpui_scene3d_three::panel::{PanelFrame, PanelPointer, ScenePointer};
use vulpine_gpui_surface::surface3d::wgpu;

use super::EpisodeView;
use crate::{BoardEntry, BoardGpu, EpisodeHooks, EpisodePackage, EpisodeStage, FaceCaret};

/// What a board's face shows: the board's title, the choices on offer, the keys' highlight and the taken choice
/// (0-based).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoardState {
    pub title: Option<String>,
    pub choices: Vec<String>,
    pub selected: Option<usize>,
    pub picked: Option<usize>,
}

/// One key for a face that holds the keyboard: GPUI's key name (`tab`, `enter`, `space`, `1`) and whether shift
/// was down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardKey {
    pub key: String,
    pub shift: bool,
}

impl BoardKey {
    pub fn new(key: &str, shift: bool) -> BoardKey {
        BoardKey {
            key: key.to_string(),
            shift,
        }
    }
}

/// Text for a face that holds the keyboard: what the window's text input took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoardText {
    /// Text to insert where the face's caret is (a typed character, a paste, an input method's commit); it ends
    /// any composition.
    Commit(String),
    /// An input method's composition so far, shown in place and not yet part of the value (empty: the composition
    /// was cleared), with its caret or selection in bytes of `text`.
    Compose {
        text: String,
        cursor: Option<(usize, usize)>,
    },
}

/// A line the player gave on a face: the text input's name (a page's `data-field`) and its text when return was
/// pressed in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardLine {
    pub field: String,
    pub text: String,
}

/// What the view tells the face about the keyboard (live: across the thread line to the producer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaceKeyNote {
    /// A key while the face holds the keyboard.
    Key(BoardKey),
    /// Text while the face holds the keyboard.
    Text(BoardText),
    /// Esc: the face gives the keyboard back to the scene.
    Release,
}

/// A board's face drawn by the host.
pub trait BoardFace {
    /// The choice set (or the keys' highlight, or the taken row) changed.
    fn show(&mut self, state: &BoardState);
    /// One pointer event on the card, routed through the scene; the choice (0-based) a click took, if any.
    fn pointer(&mut self, event: PanelPointer) -> Option<usize>;
    /// The face's new frame (RGBA, rows top first) when it changed since the last; `None` when nothing did. On the
    /// GPU path it is asked only after [`BoardFace::draw_gpu`] failed (the fallback).
    fn frame(&mut self) -> Option<PanelFrame>;
    /// The GPU path: the face draws its frames itself on the stage's device and returns the texture it draws into
    /// (sRGB with `TEXTURE_BINDING`, its first row the page's bottom). `Ok(None)` (the default) keeps the RGBA
    /// frames; an error is told and the RGBA frames are used.
    fn start_gpu(&mut self, gpu: &BoardGpu) -> Result<Option<wgpu::Texture>, String> {
        let _ = gpu;
        Ok(None)
    }
    /// On the GPU path: draws the face's new frame into its texture when it changed since the last; true when it
    /// drew. An error drops the face to the RGBA frames for good ([`BoardFace::stop_gpu`]).
    fn draw_gpu(&mut self) -> Result<bool, String> {
        Ok(false)
    }
    /// The GPU path ended (a draw or the board's binding failed): from now on the face hands RGBA frames, and its
    /// next [`BoardFace::frame`] draws the whole face.
    fn stop_gpu(&mut self) {}
    /// The face got the keyboard (`true`) or gave it back (`false`): a page shows or hides its focus.
    fn keys(&mut self, held: bool) {
        let _ = held;
    }
    /// One key while the face holds the keyboard; the choice (0-based) it took, if any.
    fn key(&mut self, key: &BoardKey) -> Option<usize> {
        let _ = key;
        None
    }
    /// Text while the face holds the keyboard (into the text input its focus is on; a face without one ignores it).
    fn text(&mut self, text: &BoardText) {
        let _ = text;
    }
    /// Whether the pointer is over something on the face a click takes (a way on offer): the live window shows the
    /// pointing hand while it is. A face that cannot say keeps the arrow.
    fn hand(&self) -> bool {
        false
    }
    /// The lines the player gave since the last call (return in one of the face's text inputs).
    fn lines(&mut self) -> Vec<BoardLine> {
        Vec::new()
    }
    /// Where the text input the keys are on puts its caret (inside an input method's composition, where the input
    /// method put it): `[x, y, width, height]` in the face's points. `None` (the default) without one.
    fn caret(&mut self) -> Option<[f32; 4]> {
        None
    }
    /// Inside an input method's composition in the text input the keys are on: one box per character of the composed
    /// text (Unicode scalars, in the text's order), `[x, y, width, height]` in the face's points, so a host can answer
    /// the input method for any range of the run (a clause). Empty (the default) without a composition.
    fn composed(&mut self) -> Vec<[f32; 4]> {
        Vec::new()
    }
}

/// How a face reaches its board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FacePath {
    /// It draws on the stage's device into this texture, which the board samples as it is.
    Gpu(wgpu::Texture),
    /// It hands RGBA frames, uploaded into the board's own texture (the CPU path; `why` the GPU path is not used).
    Frames { why: String },
}

/// What one turn of a face on the stage did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceTurn {
    /// The face drew a new frame (on the GPU, or an RGBA frame put on the board).
    pub drew: bool,
    /// The choices the face took (0-based): by clicks, or by keys when `by_key`.
    pub picks: Vec<usize>,
    pub by_key: bool,
    /// The keyboard changed hands: `Some(true)` the face got it, `Some(false)` it went back to the scene.
    pub keys: Option<bool>,
    /// The lines the player gave on the face (return in one of its text inputs).
    pub lines: Vec<BoardLine>,
    /// The caret moved: where the face's text input puts it on the canvas now (`Some(None)`: there is none).
    pub caret: Option<Option<FaceCaret>>,
    /// The composed run moved, or a new text reached the face: its characters' boxes on the canvas, one per character
    /// of the composition (`Some` of an empty run: there is none now), and the composition they measure.
    pub run: Option<FaceRun>,
}

/// The composed run's boxes on the stage's canvas, one per character of the composition, and which composition they
/// measure: `generation` counts the texts the face had been handed ([`FaceKeyNote::Text`]) when the stage measured,
/// and the view counts the texts it sends the same way, so it takes a run only for the composition it holds. The
/// stage measures a frame after a text arrives; without the count a re-conversion that keeps the count of characters
/// (きつね to キツネ) answered the last composition's boxes for that frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceRun {
    pub generation: u64,
    pub boxes: Vec<FaceCaret>,
}

/// A face run against the stage, on the stage's thread: the face's GPU texture on the shown board (or its RGBA frames
/// when it has no GPU path), the scene's pointer routed into it, the keyboard handed over by the panel's rule. The
/// live window runs one on its producer; a film or a test runs its own.
pub struct FaceOnStage<F: BoardFace + ?Sized> {
    face: Box<F>,
    path: FacePath,
    /// The GPU texture still to be put on a board (none was shown when the face drew).
    unbound: bool,
    /// An RGBA frame the stage could not take yet (no board shown).
    pending: Option<PanelFrame>,
    /// Whether the face holds the keyboard.
    keys: bool,
    /// The caret last told, on the canvas.
    caret: Option<FaceCaret>,
    /// The composed run's boxes last told, on the canvas, and the texts the face had been handed then.
    run: FaceRun,
    /// How many texts the view sent the face ([`FaceKeyNote::Text`]), counted as they arrive: the run's generation.
    texts: u64,
    /// Whether each draw asks the face where its caret is ([`FaceOnStage::set_caret_tracking`]).
    tracks_caret: bool,
}

impl<F: BoardFace + ?Sized> FaceOnStage<F> {
    /// Starts `face` on `stage`: the GPU path when the face has one and it starts on the stage's device, else the
    /// RGBA frames.
    pub fn start(mut face: Box<F>, stage: &EpisodeStage) -> FaceOnStage<F> {
        let path = match face.start_gpu(&stage.board_gpu()) {
            Ok(Some(texture)) => FacePath::Gpu(texture),
            Ok(None) => FacePath::Frames {
                why: "the face has no GPU path".into(),
            },
            Err(why) => {
                eprintln!(
                    "episode board face: the GPU path did not start ({why}); RGBA frames instead"
                );
                FacePath::Frames { why }
            }
        };
        FaceOnStage::with_path(face, path)
    }

    /// Runs `face` on the RGBA frames whatever it could do (`why`: what forced it).
    pub fn frames_only(face: Box<F>, why: &str) -> FaceOnStage<F> {
        FaceOnStage::with_path(face, FacePath::Frames { why: why.into() })
    }

    fn with_path(face: Box<F>, path: FacePath) -> FaceOnStage<F> {
        FaceOnStage {
            unbound: matches!(path, FacePath::Gpu(_)),
            face,
            path,
            pending: None,
            keys: false,
            caret: None,
            run: FaceRun::default(),
            texts: 0,
            tracks_caret: true,
        }
    }

    /// Whether each draw asks the face where its caret is and maps it through the board (on by default: an input
    /// method's candidate window opens there). A host with no input method can turn it off; the caret last told
    /// stays as it was until it is turned on again.
    pub fn set_caret_tracking(&mut self, on: bool) {
        self.tracks_caret = on;
    }

    /// Whether each draw tracks the face's caret ([`FaceOnStage::set_caret_tracking`]).
    pub fn caret_tracking(&self) -> bool {
        self.tracks_caret
    }

    /// The face.
    pub fn face(&mut self) -> &mut F {
        &mut self.face
    }

    /// The face, to read.
    pub fn face_ref(&self) -> &F {
        &self.face
    }

    /// How the face reaches its board.
    pub fn path(&self) -> &FacePath {
        &self.path
    }

    /// Whether the face draws on the GPU.
    pub fn on_gpu(&self) -> bool {
        matches!(self.path, FacePath::Gpu(_))
    }

    /// Whether the face holds the keyboard.
    pub fn holds_keys(&self) -> bool {
        self.keys
    }

    fn set_keys(&mut self, held: bool, turn: &mut FaceTurn) {
        if self.keys != held {
            self.keys = held;
            self.face.keys(held);
            turn.keys = Some(held);
        }
    }

    /// One scene pointer event onto the standing board and into the face: the choices its clicks took and a change
    /// of hands of the keyboard come back.
    pub fn route(&mut self, stage: &mut EpisodeStage, event: ScenePointer) -> FaceTurn {
        let mut turn = FaceTurn::default();
        let routed = stage.board_route(event);
        for e in routed.events {
            if let Some(pick) = self.face.pointer(e) {
                turn.picks.push(pick);
            }
        }
        if let Some(keys) = routed.keys {
            self.set_keys(keys, &mut turn);
        }
        turn.lines = self.face.lines();
        turn
    }

    /// What the view said about the keyboard: a key into the face, or Esc giving it back to the scene.
    pub fn key(&mut self, stage: &mut EpisodeStage, note: &FaceKeyNote) -> FaceTurn {
        let mut turn = FaceTurn::default();
        if matches!(note, FaceKeyNote::Text(_)) {
            // every text counts, taken or not: the view counts every text it sends
            self.texts += 1;
        }
        match note {
            FaceKeyNote::Key(key) if self.keys => {
                turn.picks.extend(self.face.key(key));
                turn.by_key = true;
            }
            FaceKeyNote::Text(text) if self.keys => self.face.text(text),
            FaceKeyNote::Key(_) | FaceKeyNote::Text(_) => {}
            FaceKeyNote::Release => {
                stage.board_set_keys(false);
                self.set_keys(false, &mut turn);
            }
        }
        turn.lines = self.face.lines();
        turn
    }

    /// Where the face's caret is on the canvas now, mapped through the standing board (none while the face does not
    /// hold the keyboard): told in the turn when it moved.
    fn track_caret(&mut self, stage: &mut EpisodeStage, turn: &mut FaceTurn) {
        let caret = if self.keys {
            self.face.caret().and_then(|rect| stage.board_caret(rect))
        } else {
            None
        };
        if caret != self.caret {
            self.caret = caret;
            turn.caret = Some(caret);
        }
        // the composed run's boxes, all of them or none (a box off the board leaves the caret to answer), told again
        // after each new text even where the boxes are the same (a re-conversion of the same width)
        let boxes = if self.keys {
            let boxes = self.face.composed();
            boxes
                .into_iter()
                .map(|rect| stage.board_caret(rect))
                .collect::<Option<Vec<_>>>()
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let run = FaceRun {
            generation: self.texts,
            boxes,
        };
        if run != self.run {
            self.run = run.clone();
            turn.run = Some(run);
        }
    }

    /// The caret last told, on the canvas.
    pub fn caret(&self) -> Option<FaceCaret> {
        self.caret
    }

    /// The composed run's boxes last told, on the canvas (empty without a composition).
    pub fn run(&self) -> &[FaceCaret] {
        &self.run.boxes
    }

    /// The generation of the run last told: how many texts the face had been handed when it was measured.
    pub fn run_generation(&self) -> u64 {
        self.run.generation
    }

    /// Before the stage renders: a board laid down takes the keyboard with it; the face's new frame drawn on the GPU
    /// (or put on the shown board as RGBA) at the story's clock `now` (`None`: only a standing board takes it); the
    /// caret's place on the canvas when it moved (while caret tracking is on).
    pub fn draw(&mut self, stage: &mut EpisodeStage, now: Option<f64>) -> FaceTurn {
        let mut turn = self.paint(stage, now);
        if self.tracks_caret {
            self.track_caret(stage, &mut turn);
        }
        turn
    }

    fn paint(&mut self, stage: &mut EpisodeStage, now: Option<f64>) -> FaceTurn {
        let mut turn = FaceTurn::default();
        if self.keys && !stage.board_keys() {
            self.set_keys(false, &mut turn);
        }
        if let FacePath::Gpu(texture) = &self.path {
            let texture = texture.clone();
            match self.face.draw_gpu() {
                Ok(drew) => {
                    turn.drew = drew;
                    self.unbound |= drew;
                    if self.unbound {
                        match stage.board_bind(&texture, now) {
                            Ok(bound) => self.unbound = !bound,
                            Err(e) => {
                                self.fall_back(format!("the board took no texture: {e}"));
                            }
                        }
                    }
                    if self.on_gpu() {
                        return turn;
                    }
                }
                Err(e) => self.fall_back(format!("a GPU draw failed: {e}")),
            }
        }
        if let Some(frame) = self.face.frame() {
            self.pending = Some(frame);
            turn.drew = true;
        }
        if let Some(frame) = self.pending.take() {
            let taken = match now {
                Some(now) => stage.board_upload_at(&frame, now),
                None => stage.board_upload(&frame),
            };
            match taken {
                Ok(true) => {}
                Ok(false) => self.pending = Some(frame),
                Err(e) => eprintln!("episode board face: {e}"),
            }
        }
        turn
    }

    fn fall_back(&mut self, why: String) {
        eprintln!("episode board face: {why}; RGBA frames from now on");
        self.face.stop_gpu();
        self.path = FacePath::Frames { why };
        self.unbound = false;
    }
}

/// Makes the face for board `name` of the package (its entry carries the page): run once, where the face will live
/// (live: the stage's producer thread).
pub type FaceMaker = Box<
    dyn FnOnce(&EpisodePackage, &str, &BoardEntry) -> Result<Box<dyn BoardFace>, String> + Send,
>;

/// The first board in the package with a page for a face.
pub fn face_board(package: &EpisodePackage) -> Option<(String, BoardEntry)> {
    package
        .manifest
        .boards
        .iter()
        .find(|(_, b)| b.html.is_some())
        .map(|(n, b)| (n.clone(), b.clone()))
}

/// The view's end of a face: where its states go, the last one sent, where its keys go, whether it holds them and
/// the input method's composition in progress (the text input's marked text).
pub(super) struct FaceLink {
    pub(super) states: Sender<BoardState>,
    pub(super) sent: Option<BoardState>,
    pub(super) keys: Option<Sender<FaceKeyNote>>,
    pub(super) holds_keys: bool,
    pub(super) composing: Option<String>,
    /// Where the face's caret is on the stage's canvas (the input method's candidate window goes there).
    pub(super) caret: Option<FaceCaret>,
    /// The composed run's boxes on the canvas, one per character of the composition the stage last measured.
    pub(super) run: FaceRun,
    /// How many texts the view sent the face: a run of another generation measures another composition.
    pub(super) texts: u64,
}

impl FaceLink {
    /// The composed run's boxes while they measure the composition the view holds (the stage has measured the last
    /// text the view sent); `None` without a composition or before the stage has measured it.
    pub(super) fn run_now(&self) -> Option<&[FaceCaret]> {
        (self.composing.is_some() && self.run.generation == self.texts)
            .then_some(self.run.boxes.as_slice())
    }
}

impl<H: EpisodeHooks + 'static> EpisodeView<H> {
    /// A host's face for this view's boards: every change to the choice set on a board goes to `states`, and the
    /// view's choice sets on boards stand in the world as with the player's own card.
    pub fn attach_face(&mut self, states: Sender<BoardState>, cx: &mut Context<Self>) {
        self.face = Some(FaceLink {
            states,
            sent: None,
            keys: None,
            holds_keys: false,
            composing: None,
            caret: None,
            run: FaceRun::default(),
            texts: 0,
        });
        self.sync_board(cx);
    }

    /// Where the face's keys go while it holds the keyboard ([`EpisodeView::face_keys`]): every key but Esc, and
    /// Esc as [`FaceKeyNote::Release`].
    pub fn attach_face_keys(&mut self, keys: Sender<FaceKeyNote>) {
        if let Some(face) = self.face.as_mut() {
            face.keys = Some(keys);
        }
    }

    /// The face got the keyboard (a press on its board) or gave it back (a press off it, its board laid down).
    pub fn face_keys(&mut self, held: bool, cx: &mut Context<Self>) {
        if let Some(face) = self.face.as_mut()
            && face.holds_keys != held
        {
            face.holds_keys = held;
            face.composing = None;
            cx.notify();
        }
    }

    /// Whether the face holds the keyboard.
    pub fn face_holds_keys(&self) -> bool {
        self.face.as_ref().is_some_and(|f| f.holds_keys)
    }

    /// One key press (GPUI's key name): to the face while it holds the keyboard (Esc gives it back to the scene),
    /// else the scene's own keys (1 to 9, up and down, return).
    pub fn press_key(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) {
        let to_face = self
            .face
            .as_mut()
            .filter(|f| f.holds_keys)
            .and_then(|f| f.keys.clone().map(|tx| (f, tx)));
        let Some((face, tx)) = to_face else {
            self.scene_key(key, cx);
            return;
        };
        let note = if key == "escape" {
            face.holds_keys = false;
            face.composing = None;
            FaceKeyNote::Release
        } else {
            FaceKeyNote::Key(BoardKey::new(key, shift))
        };
        if tx.send(note).is_err() {
            face.holds_keys = false;
        }
        self.request_stage_frame();
        cx.notify();
    }

    /// The window's key down: [`EpisodeView::press_key`] with GPUI's key name. Propagation goes on, so a key that
    /// types a character reaches the text input too while the face holds the keyboard.
    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        self.press_key(&key.key, key.modifiers.shift, cx);
    }

    /// Text into the face while it holds the keyboard (what the window's text input took); false when no face holds
    /// it, and the text goes nowhere.
    pub fn type_text(&mut self, text: BoardText, cx: &mut Context<Self>) -> bool {
        let Some(face) = self.face.as_mut().filter(|f| f.holds_keys) else {
            return false;
        };
        face.composing = match &text {
            BoardText::Compose { text, .. } if !text.is_empty() => Some(text.clone()),
            _ => None,
        };
        let sent = face
            .keys
            .as_ref()
            .is_some_and(|tx| tx.send(FaceKeyNote::Text(text)).is_ok());
        if sent {
            // the run measured before this text is no answer for it (FaceRun::generation)
            face.texts += 1;
        }
        self.request_stage_frame();
        cx.notify();
        sent
    }

    /// A line the player gave on the face: to the player, whose hooks hear it and whose story keeps it in its variable
    /// of the text input's name ([`crate::EpisodePlayer::give_line`]). True when the story kept it.
    pub fn give_line(&mut self, line: &BoardLine, cx: &mut Context<Self>) -> bool {
        let kept = match self.player.give_line(&line.field, &line.text) {
            Ok(kept) => kept,
            Err(e) => {
                self.error = Some(e.to_string());
                false
            }
        };
        cx.notify();
        kept
    }

    /// Where the face's caret is on the stage's canvas now (the stage's thread measured it): the input method's
    /// candidate window opens there.
    pub fn face_caret(&mut self, caret: Option<FaceCaret>) {
        if let Some(face) = self.face.as_mut() {
            face.caret = caret;
        }
    }

    /// The face's caret in window points, the stage's canvas drawn at `canvas` (the live surface's own place when the
    /// view has one): what [`EntityInputHandler::bounds_for_range`] answers. `None` without a caret.
    pub fn face_caret_bounds(&self, canvas: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        let caret = self.face.as_ref().filter(|f| f.holds_keys)?.caret?;
        let [x, y, w, h] = caret.window_rect(self.canvas_or(canvas));
        Some(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(w.max(1.0)), px(h.max(1.0))),
        })
    }

    /// Whether an input method's composition is in progress in the face.
    pub fn face_composing(&self) -> Option<&str> {
        self.face.as_ref().and_then(|f| f.composing.as_deref())
    }

    /// The element that makes the view the window's text input while the face holds the keyboard (a key that types
    /// goes to the input method, then to the face as text); without the face's keys it registers nothing, and the
    /// scene's keys stay plain keys.
    pub(super) fn text_input(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let holds = self.face_holds_keys();
        let focus = self.focus.clone();
        let view = cx.entity();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                if holds {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
                }
            },
        )
        .absolute()
        .size_full()
    }

    /// Lets the face go (it, or the stage it draws on, could not start): a choice set on a board shows over the
    /// frame again, the flat fallback.
    pub fn detach_face(&mut self, why: &str, cx: &mut Context<Self>) {
        if self.face.take().is_some() {
            eprintln!("episode board face: {why}; the choices show over the frame");
            self.sync_board(cx);
            cx.notify();
        }
    }

    /// Whether a host's face is attached.
    pub fn has_face(&self) -> bool {
        self.face.is_some()
    }

    /// Sends the face `state` when it differs from the last it was sent. True when sent.
    pub(super) fn send_face(&mut self, state: BoardState) -> bool {
        let Some(face) = self.face.as_mut() else {
            return false;
        };
        if face.sent.as_ref() == Some(&state) {
            return false;
        }
        if face.states.send(state.clone()).is_err() {
            return false;
        }
        face.sent = Some(state);
        self.request_stage_frame();
        true
    }
}

#[cfg(feature = "live-board")]
pub(super) use live::{pair, LiveFace, StageFace};

#[cfg(feature = "live-board")]
mod live {
    use std::sync::mpsc::{channel, Receiver};

    use gpui::{Context, Task, Window};
    use vulpine_gpui_scene3d_three::panel_stage::scene_pointer;
    use vulpine_gpui_surface::surface3d::input::{Input, Routing};

    use super::{
        face_board, BoardFace, BoardLine, BoardState, FaceKeyNote, FaceLink, FaceMaker,
        FaceOnStage, FaceRun, FaceTurn,
    };
    use crate::{ChoiceSource, EpisodeHooks, EpisodePackage, EpisodeStage, FaceCaret};

    use super::super::{Backdrop, EpisodeView};

    /// What the producer tells GPUI's side.
    pub(in super::super) enum FaceNote {
        /// A click (or a key) on the face took this choice.
        Pick(usize, ChoiceSource),
        /// The face got the keyboard (`true`) or gave it back.
        Keys(bool),
        /// The player gave a line on the face.
        Line(BoardLine),
        /// The face's caret moved on the canvas.
        Caret(Option<FaceCaret>),
        /// The composed run's boxes moved on the canvas (empty: no composition), or a new text reached the face.
        Run(FaceRun),
        /// The face (or the stage) could not start.
        Down(String),
        /// The pointer came onto something a click takes (`true`), or left it.
        Hand(bool),
    }

    /// The producer's half before the stage opens: the maker, the states, the window's pointer and the notes to
    /// GPUI. All of it is `Send`, so it moves onto the producer thread; the face itself (which need not be `Send`)
    /// is made there.
    pub(in super::super) struct FaceSeed {
        maker: FaceMaker,
        states: Receiver<BoardState>,
        keys: Receiver<FaceKeyNote>,
        inputs: [Input; 2],
        notes: async_channel::Sender<FaceNote>,
    }

    /// The producer's half once the face is made: the face on the stage (its GPU texture on the board, or its
    /// frames), its states and keys, the window's pointer and the notes to GPUI.
    pub(in super::super) struct StageFace {
        face: FaceOnStage<dyn BoardFace>,
        states: Receiver<BoardState>,
        keys: Receiver<FaceKeyNote>,
        inputs: [Input; 2],
        notes: async_channel::Sender<FaceNote>,
        /// The face's last hand, as told to GPUI's side.
        hand: bool,
    }

    impl FaceSeed {
        /// Makes the face on this (the producer's) thread; a stage that did not open, or a face that did not make,
        /// is told to GPUI's side, which falls back to the choices over the frame.
        pub(in super::super) fn start(
            self,
            package: &EpisodePackage,
            stage: Option<&EpisodeStage>,
        ) -> Option<StageFace> {
            let down = |why: String| {
                let _ = self.notes.try_send(FaceNote::Down(why));
            };
            let Some(stage) = stage else {
                down("the stage did not start".into());
                return None;
            };
            let Some((name, entry)) = face_board(package) else {
                down("no board names a page".into());
                return None;
            };
            match (self.maker)(package, &name, &entry) {
                Ok(face) => Some(StageFace {
                    face: FaceOnStage::start(face, stage),
                    states: self.states,
                    keys: self.keys,
                    inputs: self.inputs,
                    notes: self.notes,
                    hand: false,
                }),
                Err(e) => {
                    let _ = self.notes.try_send(FaceNote::Down(e));
                    None
                }
            }
        }
    }

    impl StageFace {
        /// Before the frame renders: the states and the keys to the face, the window's pointer onto the standing
        /// board and into the face, the face's new frame drawn on the GPU (or put on the board).
        pub(in super::super) fn before_render(
            &mut self,
            stage: &mut EpisodeStage,
            now: f64,
            scale: f32,
        ) {
            while let Ok(state) = self.states.try_recv() {
                self.face.face().show(&state);
            }
            let mut turns = Vec::new();
            while let Ok(note) = self.keys.try_recv() {
                turns.push(self.face.key(stage, &note));
            }
            for input in &self.inputs {
                for pointer in input.take() {
                    if let Some(event) = scene_pointer(pointer, scale) {
                        turns.push(self.face.route(stage, event));
                    }
                }
            }
            turns.push(self.face.draw(stage, Some(now)));
            for turn in turns {
                self.tell(turn);
            }
            let hand = self.face.face_ref().hand();
            if hand != self.hand && self.notes.try_send(FaceNote::Hand(hand)).is_ok() {
                self.hand = hand;
            }
        }

        fn tell(&self, turn: FaceTurn) {
            let source = if turn.by_key {
                ChoiceSource::Key
            } else {
                ChoiceSource::Click
            };
            for pick in turn.picks {
                let _ = self.notes.try_send(FaceNote::Pick(pick, source));
            }
            if let Some(held) = turn.keys {
                let _ = self.notes.try_send(FaceNote::Keys(held));
            }
            for line in turn.lines {
                let _ = self.notes.try_send(FaceNote::Line(line));
            }
            if let Some(caret) = turn.caret {
                let _ = self.notes.try_send(FaceNote::Caret(caret));
            }
            if let Some(run) = turn.run {
                let _ = self.notes.try_send(FaceNote::Run(run));
            }
        }
    }

    /// GPUI's half: the two pointer queues (moves while a board stands, presses only otherwise) and the task that
    /// takes the producer's notes.
    pub(in super::super) struct LiveFace {
        pub(in super::super) quiet: Input,
        pub(in super::super) hover: Input,
        pub(in super::super) hovering: Option<bool>,
        notes: Option<async_channel::Receiver<FaceNote>>,
        _task: Option<Task<()>>,
    }

    /// The two halves of a live face made by `maker`, and the view's end of its states.
    pub(in super::super) fn pair(maker: FaceMaker) -> (FaceSeed, LiveFace, FaceLink) {
        let quiet = Input::with(Routing {
            hover: false,
            scroll: false,
        });
        let hover = Input::with(Routing {
            hover: true,
            scroll: false,
        });
        let (tx, rx) = channel();
        let (keys_tx, keys_rx) = channel();
        let (notes_tx, notes_rx) = async_channel::unbounded();
        (
            FaceSeed {
                maker,
                states: rx,
                keys: keys_rx,
                inputs: [quiet.clone(), hover.clone()],
                notes: notes_tx,
            },
            LiveFace {
                quiet,
                hover,
                hovering: None,
                notes: Some(notes_rx),
                _task: None,
            },
            FaceLink {
                states: tx,
                sent: None,
                keys: Some(keys_tx),
                holds_keys: false,
                composing: None,
                caret: None,
                run: FaceRun::default(),
                texts: 0,
            },
        )
    }

    impl<H: EpisodeHooks + 'static> EpisodeView<H> {
        /// Takes the producer's notes (a click's choice, a face that could not start) and routes the window's
        /// pointer to the stage. Runs once, on the turn after the view opened.
        pub(in super::super) fn open_live_face(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let Some(notes) = self.live_face.as_mut().and_then(|f| f.notes.take()) else {
                return;
            };
            let task = cx.spawn(async move |view, cx| {
                while let Ok(note) = notes.recv().await {
                    let alive = view.update(cx, |view, cx| match note {
                        FaceNote::Pick(index, source) => view.choose(index, source, cx),
                        FaceNote::Keys(held) => view.face_keys(held, cx),
                        FaceNote::Line(line) => {
                            view.give_line(&line, cx);
                        }
                        FaceNote::Caret(caret) => view.face_caret(caret),
                        FaceNote::Run(run) => view.face_run(run),
                        FaceNote::Down(why) => view.detach_face(&why, cx),
                        FaceNote::Hand(over) => view.set_board_hand(over, cx),
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            });
            if let Some(face) = self.live_face.as_mut() {
                face._task = Some(task);
            }
            self.route_face_pointer(window);
        }

        /// The window's pointer to the stage for the face: moves too while a board stands, presses only otherwise.
        pub(in super::super) fn route_face_pointer(&mut self, window: &mut Window) {
            let standing = self.board_up.is_some();
            let (Some(face), Backdrop::Live(surface)) = (self.live_face.as_mut(), &self.backdrop)
            else {
                return;
            };
            if face.hovering == Some(standing) {
                return;
            }
            let input = if standing { &face.hover } else { &face.quiet };
            match surface.route_input(window, input) {
                Ok(()) => face.hovering = Some(standing),
                Err(e) => self.error = Some(format!("the board's pointer: {e}")),
            }
        }
    }
}
