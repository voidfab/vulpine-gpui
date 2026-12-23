//! The stage's boards: a flat surface standing in a world (the manifest's `[boards.<name>]`) whose face is a live GPUI
//! card, the choices the story put on it. A board lies face up in the grass until a `board: <name>` cue lifts it about
//! its bottom edge (with a little overshoot, as a page caught by the wind); `board: off` lays it down again and hides
//! it. The card's frames arrive from the host ([`EpisodeStage::board_upload`]); the pointer goes back through the scene
//! ([`EpisodeStage::board_route`]: a raycast from the world's camera, the hit's UV a point on the card, the panel's
//! route turning the stream into the card window's own events).
//!
//! A face that draws on the GPU skips the frames: it draws on the stage's own device ([`EpisodeStage::board_gpu`])
//! into a texture of its own, and the board samples that texture as it is ([`EpisodeStage::board_bind`]): no CPU
//! raster, no upload. The keyboard follows the panel's rule: a press on the standing board gives its face the keys, a
//! press off it gives them back ([`Routed::keys`]); Esc on the host's side gives them back too
//! ([`EpisodeStage::board_set_keys`]).

use std::f64::consts::FRAC_PI_2;

use three_rs::geometries::plane_geometry;
use three_rs::{Group, Mesh, MeshBasicNodeMaterial, Texture as ThreeTexture, TextureFilter};
use vulpine_gpui_scene3d_three::panel::{
    pick, PanelFrame, PanelHit, PanelRoute, PanelSize, PanelTexture, Routed, ScenePointer,
};

use super::*;
use crate::manifest::BOARD_OFF;
use crate::BoardEntry;

/// How long a board takes to stand up, seconds.
pub const BOARD_RISE_SECONDS: f64 = 1.25;
/// How long it takes to lie down again, seconds.
pub const BOARD_FALL_SECONDS: f64 = 0.7;
/// How far it lies above the ground when down, meters (clear of the grass's own faces).
const BOARD_LIFT_OFF: f64 = 0.03;
/// How many samples a board's face texture takes along a slant by default (anisotropic filtering): a board at a
/// grazing angle reads its sharp level along the axis the slant does not squeeze, instead of the blurred one the
/// squeezed axis picks. It needs linear mag, min and mip filters, so a face with one level samples without it.
pub const BOARD_ANISOTROPY: u16 = 8;

/// The stage's GPU, lent to a board's face that draws on it: the device and queue the scene renders with (cheap
/// handles; a face's texture made on them is sampled by the scene with no copy).
#[derive(Clone, Debug)]
pub struct BoardGpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// Where a board's face puts its caret on the stage's canvas ([`EpisodeStage::board_caret`]): `rect` is
/// `[x, y, width, height]` in canvas pixels, `canvas` the canvas's size at the render it was measured against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceCaret {
    pub rect: [f64; 4],
    pub canvas: [f64; 2],
}

impl FaceCaret {
    /// The caret in window points when the canvas is drawn at `canvas` (`[x, y, width, height]`, window points):
    /// where an input method puts its candidate window. The canvas's pixels stretch to its size in the window, so a
    /// render at any scale maps the same.
    pub fn window_rect(&self, canvas: [f32; 4]) -> [f32; 4] {
        let sx = f64::from(canvas[2]) / self.canvas[0].max(1.0);
        let sy = f64::from(canvas[3]) / self.canvas[1].max(1.0);
        let [x, y, w, h] = self.rect;
        [
            canvas[0] + (x * sx) as f32,
            canvas[1] + (y * sy) as f32,
            (w * sx) as f32,
            (h * sy) as f32,
        ]
    }
}

/// What a board's face is drawn from.
enum Skin {
    /// Nothing yet: the board stays hidden.
    Bare,
    /// The host's RGBA frames, uploaded into a texture of the board's own (boxed: it carries the dirty-rect state).
    Frames(Box<PanelTexture>),
    /// A texture the face draws on the stage's device, sampled as it is (the material holds it; its size in texels).
    Gpu((u32, u32)),
}

/// An ease out with a small overshoot past 1 (Penner's back-out, softened).
fn rise(x: f64) -> f64 {
    let t = x.clamp(0.0, 1.0) - 1.0;
    let c1 = 1.2;
    let c3 = c1 + 1.0;
    1.0 + c3 * t * t * t + c1 * t * t
}

pub(super) struct Board {
    pub(super) name: String,
    pub(super) world: usize,
    entry: BoardEntry,
    base: ObjectRef,
    hinge: ObjectRef,
    mesh: ObjectRef,
    skin: Skin,
    /// 0 lying down, 1 standing; `to` is where it is going.
    lift: Tween<f64>,
    route: PanelRoute,
}

impl Board {
    /// Puts `texture` on the board's mesh, sampled with up to `anisotropy` samples along a slant.
    fn wear(&self, texture: ThreeTexture, anisotropy: u16) {
        // set before the material takes it, so the first sampler three-rs makes for it already has it
        texture.set_anisotropy(anisotropy);
        let mut material = MeshBasicNodeMaterial::new();
        material.map = Some(texture);
        if let Some(mesh) = self.mesh.borrow_mut().mesh_mut() {
            mesh.material = Some(material);
        }
    }

    fn level(&self, now: f64) -> f64 {
        let t = if self.lift.seconds <= 0.0 {
            1.0
        } else {
            ((now - self.lift.start) / self.lift.seconds).clamp(0.0, 1.0)
        };
        let eased = if self.lift.to > self.lift.from {
            rise(t)
        } else {
            smooth(t)
        };
        self.lift.from + (self.lift.to - self.lift.from) * eased
    }

    pub(super) fn moving(&self, now: f64) -> bool {
        !self.lift.done(now)
    }

    fn standing(&self) -> bool {
        self.lift.to > 0.5
    }

    fn size(&self) -> PanelSize {
        PanelSize::new(self.entry.points[0], self.entry.points[1])
    }

    /// The hinge's turn, the board's height and its visibility at `now`.
    pub(super) fn apply(&self, now: f64) {
        let level = self.level(now);
        let at = self.entry.at;
        self.base.borrow_mut().position.set(
            at[0],
            at[1] + BOARD_LIFT_OFF + self.entry.rise * level,
            at[2],
        );
        self.hinge
            .borrow_mut()
            .set_rotation(-(1.0 - level) * FRAC_PI_2, 0.0, 0.0);
        let skinned = !matches!(self.skin, Skin::Bare);
        let shown = skinned && (self.standing() || self.moving(now));
        self.mesh.borrow_mut().visible = shown;
    }
}

/// Builds every board the manifest stands in one of `worlds`, each lying down and hidden.
pub(super) fn build_boards(
    package: &EpisodePackage,
    worlds: &[World],
    scenes: &BTreeMap<String, (usize, FrameStyle, Rig)>,
) -> Vec<Board> {
    let mut boards = Vec::new();
    for (name, entry) in &package.manifest.boards {
        let Some(&(world, _, _)) = scenes.get(&entry.scene) else {
            continue;
        };
        let [w, h] = entry.size;
        let base = Group::new();
        {
            let mut node = base.borrow_mut();
            node.position
                .set(entry.at[0], entry.at[1] + BOARD_LIFT_OFF, entry.at[2]);
            let rad = entry.turn.map(f64::to_radians);
            node.set_rotation(rad[0], rad[1], rad[2]);
        }
        let hinge = Group::new();
        let mesh = Mesh::new(
            Rc::new(plane_geometry(w, h, 1, 1)),
            MeshBasicNodeMaterial::new(),
        );
        {
            let mut node = mesh.borrow_mut();
            node.position.set(0.0, h / 2.0, 0.0);
            node.visible = false;
        }
        hinge.add(&mesh);
        base.add(&hinge);
        worlds[world].scene.borrow().add(&base);
        let board = Board {
            name: name.clone(),
            world,
            entry: entry.clone(),
            base,
            hinge,
            mesh,
            skin: Skin::Bare,
            lift: Tween::still(0.0),
            route: PanelRoute::new(),
        };
        board.apply(0.0);
        boards.push(board);
    }
    boards
}

impl EpisodeStage {
    /// `board: <name>` lifts that board (and lays any other down); `board: off` lays every board down.
    pub(super) fn cue_board(&mut self, value: &str, now: f64) {
        let name = value.split_whitespace().next().unwrap_or_default();
        if name != BOARD_OFF && !self.boards.iter().any(|b| b.name == name) {
            self.note(format!("board: {name} is not in the manifest"));
            return;
        }
        for board in &mut self.boards {
            let to = if board.name == name { 1.0 } else { 0.0 };
            if (board.lift.to - to).abs() < f64::EPSILON {
                continue;
            }
            let from = board.level(now).clamp(0.0, 1.0);
            let seconds = if to > 0.5 {
                BOARD_RISE_SECONDS
            } else {
                BOARD_FALL_SECONDS
            };
            board.lift = Tween {
                from,
                to,
                start: now,
                seconds,
            };
            if to < 0.5 {
                // the pointer leaves a board that lies down; a press it held is let go
                let _ = board.route.route(ScenePointer::Leave, |_| None);
                board.route = PanelRoute::new();
            }
        }
    }

    fn standing_board(&mut self) -> Option<&mut Board> {
        let current = self.current;
        self.boards
            .iter_mut()
            .find(|b| b.standing() && b.world == current)
    }

    /// The board a card frame goes to: the one standing in the current world, else one still lying down there (the
    /// taken row reaches the page while it falls; the host draws it a turn after the stage hears `board: off`).
    fn shown_board(&mut self, now: Option<f64>) -> Option<&mut Board> {
        let current = self.current;
        let at = self
            .boards
            .iter()
            .position(|b| b.world == current && b.standing())
            .or_else(|| {
                let now = now?;
                self.boards
                    .iter()
                    .position(|b| b.world == current && b.moving(now))
            })?;
        self.boards.get_mut(at)
    }

    /// The board standing now (lifted by `board: <name>`), by name.
    pub fn board(&self) -> Option<&str> {
        self.boards
            .iter()
            .find(|b| b.standing())
            .map(|b| b.name.as_str())
    }

    /// The card's size in points for board `name` (the GPUI window the host opens for its card).
    pub fn board_points(&self, name: &str) -> Option<[f32; 2]> {
        self.boards
            .iter()
            .find(|b| b.name == name)
            .map(|b| b.entry.points)
    }

    /// Puts a frame of the standing board's card (RGBA, rows top first, device pixels) on its face. The first frame
    /// (or one of another size) makes the board's texture. False when no board stands.
    pub fn board_upload(&mut self, frame: &PanelFrame) -> Result<bool, String> {
        self.upload_to(frame, None)
    }

    /// [`EpisodeStage::board_upload`] on the story's clock `now`: a board still lying down at `now` (its card showing
    /// the taken row) takes the frame too, when none stands. A live window's frames arrive this way.
    pub fn board_upload_at(&mut self, frame: &PanelFrame, now: f64) -> Result<bool, String> {
        self.upload_to(frame, Some(now))
    }

    fn upload_to(&mut self, frame: &PanelFrame, now: Option<f64>) -> Result<bool, String> {
        let anisotropy = self.board_anisotropy;
        let Some(board) = self.shown_board(now) else {
            return Ok(false);
        };
        let texels = (frame.width, frame.height);
        if texels.0 == 0 || texels.1 == 0 {
            return Err(format!("a frame of {} x {} pixels", texels.0, texels.1));
        }
        let fits = matches!(&board.skin, Skin::Frames(t) if t.texels() == texels);
        if !fits {
            let texture = PanelTexture::new(texels, board.size());
            board.wear(texture.texture(), anisotropy);
            board.skin = Skin::Frames(Box::new(texture));
        }
        if let Skin::Frames(texture) = &board.skin {
            texture.upload(frame)?;
        }
        Ok(true)
    }

    /// How many samples a board's face texture takes along a slant, 1 (none) to the renderer's ceiling
    /// ([`EpisodeStage::max_board_anisotropy`]); [`BOARD_ANISOTROPY`] unless a host set another. It applies to the
    /// textures boards wear from now on, so a host sets it before a board shows.
    pub fn set_board_anisotropy(&mut self, samples: u16) {
        self.board_anisotropy = samples.clamp(1, self.max_board_anisotropy());
    }

    /// The most samples a board's face texture may take along a slant: the renderer's own ceiling (three-rs's
    /// `get_max_anisotropy`, WebGPU's 16; wgpu clamps a sampler further to what the adapter takes).
    pub fn max_board_anisotropy(&self) -> u16 {
        self.renderer.get_max_anisotropy().max(1)
    }

    /// The samples a board's face texture takes along a slant ([`EpisodeStage::set_board_anisotropy`]).
    pub fn board_anisotropy(&self) -> u16 {
        self.board_anisotropy
    }

    /// The device and queue this stage renders with, for a board's face that draws on the GPU.
    pub fn board_gpu(&self) -> BoardGpu {
        self.gpu.clone()
    }

    /// Puts the face's own GPU texture on the board shown at `now` (see [`EpisodeStage::board_upload_at`]): the board
    /// samples it as it is, so every draw the face makes into it shows at the next render with no upload. The texture
    /// is an sRGB format made on [`EpisodeStage::board_gpu`]'s device with `TEXTURE_BINDING`, its first row the page's
    /// bottom (as a data texture's flipped rows); with more than one mip level the face keeps the levels current and
    /// the board samples through them. False when no board is shown; a board already wearing a texture of that size
    /// keeps it.
    pub fn board_bind(
        &mut self,
        texture: &wgpu::Texture,
        now: Option<f64>,
    ) -> Result<bool, String> {
        if !texture.format().is_srgb()
            || !texture
                .usage()
                .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        {
            return Err(format!(
                "a board's face texture is sRGB with TEXTURE_BINDING ({:?}, {:?})",
                texture.format(),
                texture.usage()
            ));
        }
        let anisotropy = self.board_anisotropy;
        let Some(board) = self.shown_board(now) else {
            return Ok(false);
        };
        let texels = (texture.width(), texture.height());
        if matches!(&board.skin, Skin::Gpu(t) if *t == texels) {
            return Ok(true);
        }
        let skin = ThreeTexture::external(texture.clone(), ColorSpace::Srgb);
        skin.set_mag_filter(TextureFilter::Linear);
        // a face that keeps a mip chain is sampled through it, as the RGBA frames' texture is: a board seen far
        // off or at a slant reads its smaller levels instead of aliasing
        skin.set_min_filter(if texture.mip_level_count() > 1 {
            three_rs::MinFilter::LinearMipmapLinear
        } else {
            three_rs::MinFilter::Linear
        });
        board.wear(skin, anisotropy);
        board.skin = Skin::Gpu(texels);
        Ok(true)
    }

    /// Whether the standing board's face holds the keyboard (the last press landed on it).
    pub fn board_keys(&self) -> bool {
        let current = self.current;
        self.boards
            .iter()
            .find(|b| b.standing() && b.world == current)
            .is_some_and(|b| b.route.keys())
    }

    /// Says who holds the keyboard when the host changed it (Esc gave the face's keys back): the next press on the
    /// board takes them again.
    pub fn board_set_keys(&mut self, keys: bool) {
        if let Some(board) = self.standing_board() {
            board.route.set_keys(keys);
        }
    }

    /// Where the canvas point `at` (pixels at the last render's size) meets the standing board's card.
    pub fn board_pick(&mut self, at: [f64; 2]) -> Option<PanelHit> {
        let viewport = [f64::from(self.size.0), f64::from(self.size.1)];
        let camera = self.worlds[self.current].camera.clone();
        let board = self.standing_board()?;
        let size = board.size();
        let mut camera = camera.borrow_mut();
        pick(&mut camera, viewport, at, &board.mesh, size)
    }

    /// Routes one pointer event over the canvas (pixels at the last render's size) to the standing board's card: the
    /// events for the card's window come back (enter and leave, a press captured until its release, the wheel). Off
    /// every board, or with none standing, nothing is routed.
    pub fn board_route(&mut self, event: ScenePointer) -> Routed {
        let viewport = [f64::from(self.size.0), f64::from(self.size.1)];
        let camera = self.worlds[self.current].camera.clone();
        let Some(board) = self.standing_board() else {
            return Routed::default();
        };
        let (mesh, size) = (board.mesh.clone(), board.size());
        let mut camera = camera.borrow_mut();
        board
            .route
            .route(event, |at| pick(&mut camera, viewport, at, &mesh, size))
    }

    /// Where the card point `target` (points) is drawn on the canvas (pixels at the last render's size): the standing
    /// board's UV for the point, through the board's mesh and the world's camera. The exact inverse of the pick
    /// ([`EpisodeStage::board_pick`] of the answer is `target` again); `None` with no board standing, or for a point
    /// behind the camera.
    pub fn board_project(&mut self, target: [f32; 2]) -> Option<[f64; 2]> {
        let (w, h) = (f64::from(self.size.0), f64::from(self.size.1));
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let camera = self.worlds[self.current].camera.clone();
        let board = self.standing_board()?;
        let points = board.size();
        let [mw, mh] = board.entry.size;
        let (u, v) = (
            f64::from(target[0] / points.width),
            1.0 - f64::from(target[1] / points.height),
        );
        board.mesh.update_world_matrix(true, true);
        let mut at = Vector3::new(-mw / 2.0 + u * mw, -mh / 2.0 + v * mh, 0.0);
        at.apply_matrix4(&board.mesh.borrow().matrix_world);
        let mut camera = camera.borrow_mut();
        camera.update_matrix_world();
        at.project(&*camera);
        if !(-1.0..=1.0).contains(&at.z) {
            return None;
        }
        Some([(at.x + 1.0) / 2.0 * w, (1.0 - at.y) / 2.0 * h])
    }

    /// Where the card rectangle `rect` (`[x, y, width, height]`, points: a face's caret) is drawn on the canvas: the
    /// box round its four projected corners ([`EpisodeStage::board_project`]). `None` with no board standing.
    pub fn board_caret(&mut self, rect: [f32; 4]) -> Option<FaceCaret> {
        let [x, y, w, h] = rect;
        let mut corners = Vec::with_capacity(4);
        for corner in [[x, y], [x + w, y], [x, y + h], [x + w, y + h]] {
            corners.push(self.board_project(corner)?);
        }
        let (mut lo, mut hi) = (corners[0], corners[0]);
        for c in &corners[1..] {
            lo = [lo[0].min(c[0]), lo[1].min(c[1])];
            hi = [hi[0].max(c[0]), hi[1].max(c[1])];
        }
        Some(FaceCaret {
            rect: [lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]],
            canvas: [f64::from(self.size.0), f64::from(self.size.1)],
        })
    }

    /// Searches the canvas for where the card point `target` (points) is drawn on the standing board, within
    /// `tolerance` points: the pick's inverse, by sampling (a coarse grid, then finer ones round the best). A film
    /// aims its pointer this way.
    pub fn board_locate(&mut self, target: [f32; 2], tolerance: f32) -> Option<[f64; 2]> {
        let (w, h) = (f64::from(self.size.0), f64::from(self.size.1));
        let mut best: Option<([f64; 2], f32)> = None;
        let (mut centre, mut span) = ([w / 2.0, h / 2.0], [w, h]);
        for _ in 0..4 {
            let steps = 24;
            for i in 0..=steps {
                for j in 0..=steps {
                    let at = [
                        (centre[0] - span[0] / 2.0 + span[0] * f64::from(i) / f64::from(steps))
                            .clamp(0.0, w),
                        (centre[1] - span[1] / 2.0 + span[1] * f64::from(j) / f64::from(steps))
                            .clamp(0.0, h),
                    ];
                    if let Some(hit) = self.board_pick(at) {
                        let d = (hit.at[0] - target[0]).hypot(hit.at[1] - target[1]);
                        if best.is_none_or(|(_, b)| d < b) {
                            best = Some((at, d));
                        }
                    }
                }
            }
            let (at, _) = best?;
            centre = at;
            span = [span[0] / 8.0, span[1] / 8.0];
        }
        best.filter(|(_, d)| *d <= tolerance).map(|(at, _)| at)
    }
}

#[cfg(test)]
mod tests {
    use super::FaceCaret;

    #[test]
    fn a_caret_on_the_canvas_maps_to_the_window_by_the_canvas_size_there() {
        // a 1920 x 1200 render (scale 2) of a canvas drawn at 960 x 600 points, offset 10, 40 in the window
        let caret = FaceCaret {
            rect: [400.0, 300.0, 3.0, 28.0],
            canvas: [1920.0, 1200.0],
        };
        assert_eq!(
            caret.window_rect([10.0, 40.0, 960.0, 600.0]),
            [210.0, 190.0, 1.5, 14.0]
        );
        // the same canvas rendered at scale 1 into the same rect: the same window place for its pixels
        let one = FaceCaret {
            rect: [200.0, 150.0, 1.5, 14.0],
            canvas: [960.0, 600.0],
        };
        assert_eq!(
            one.window_rect([10.0, 40.0, 960.0, 600.0]),
            [210.0, 190.0, 1.5, 14.0]
        );
        // a canvas that has not rendered yet maps without dividing by zero
        let none = FaceCaret {
            rect: [0.0, 0.0, 0.0, 0.0],
            canvas: [0.0, 0.0],
        };
        assert_eq!(none.window_rect([5.0, 6.0, 7.0, 8.0])[..2], [5.0, 6.0]);
    }
}
