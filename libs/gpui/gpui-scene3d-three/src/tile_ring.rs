//! A ring of live panels (feature `panel`): a row of GPUI panels, each on a glass tile, standing round a ring that
//! turns slowly in a three-rs scene. The pointer is raycast onto the tiles ([`crate::panel::pick`]): the tile under it
//! rises and the ring holds still, a click on a tile flies it to the front of the scene and flattens it there into
//! the rectangle [`RingSpec::card_rect`] names, where its host draws a flat card in its place; the host folds it back
//! ([`RingCommand::Fold`]), or a click beside that card does. Nothing else is in the scene but a thin floor ring and a
//! mark under each tile, and its clear color is transparent, so the host's page shows behind it.
//!
//! - [`RingSpec`] and [`RingMotion`] are the shape and the clock: pure numbers, no GPU, no GPUI.
//! - [`RingScene`] is the scene without a renderer: its meshes, its camera, the pointer's route and the motion. A test
//!   clicks a tile through it on any machine.
//! - [`TileRing`] is the scene with a renderer on the host's device, a `surface3d` scene ([`Scene3d`]): it takes each
//!   tile's newest frame from its [`PanelLink`], the view's routed pointer, the host's commands, and asks frames only
//!   while something moves: [`RingSpec::turning_fps`] (30) while the ring only turns, every frame while a tile rises,
//!   flies or folds. A small fleet stands in [`MIN_SLOTS`] slots, so at rest no tile stands edge-on.
//! - [`RingLink`] carries what happened ([`RingEvent`]) to GPUI's thread and the host's commands back.
//!
//! The host decides what the tiles show (one panel window each, `crate::panel::PanelWindow`) and what the flat card
//! says; [`crate::tile_ring_view`] (feature `panel-live`) is that host's GPUI half. No vulpine type: three-rs and the
//! engine only.

use std::f64::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use three_rs::geometries::{plane_geometry, ring_geometry};
use three_rs::materials::{Blending, Side};
use three_rs::{
    Color, Euler, Mesh, MeshBasicNodeMaterial, ObjectRef, PerspectiveCamera, Quaternion, Renderer,
    RendererParameters, Scene, Vector3,
};
use vulpine_gpui_surface::surface3d::input::Input;
use vulpine_gpui_surface::surface3d::{wgpu, Frame, Gpu, Scene3d, Wake};

use crate::panel::{
    pick, PanelButton, PanelFrame, PanelLink, PanelSize, PanelTexture, ScenePointer,
};
use crate::panel_stage::scene_pointer;

/// The camera's vertical field of view, degrees.
const FOV: f64 = 34.0;
/// How far above the ring's plane the camera looks down, as a share of its distance (about 12 degrees).
const ELEVATION: f64 = 0.21;
/// The share of the canvas's width the whole ring may take.
const FIT: f64 = 0.92;
/// The fewest slots a ring has: a small fleet stands in six, sixty degrees apart, so at rest no tile stands edge-on to
/// the camera (four tiles in four slots put two at ninety degrees).
pub const MIN_SLOTS: usize = 6;
/// Which of the six slots each tile of a small fleet stands in, by tile count: the front first, the rest balanced left
/// and right of it.
const SMALL: [&[usize]; MIN_SLOTS] = [
    &[],
    &[0],
    &[0, 3],
    &[0, 2, 4],
    &[0, 1, 3, 5],
    &[0, 1, 2, 4, 5],
];

/// The ring's shape and pace.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingSpec {
    /// Each tile's panel window, points.
    pub tile: PanelSize,
    /// A tile's height, world units (its width follows the panel's aspect).
    pub tile_height: f64,
    /// Seconds for one whole turn of the ring.
    pub turn_secs: f64,
    /// How far a tile under the pointer rises, world units.
    pub lift: f64,
    /// The flattened tile's height as a share of the canvas's height.
    pub card_share: f64,
    /// How long a tile takes to fly to the front and flatten, and to fold back, ms.
    pub open_ms: f64,
    pub fold_ms: f64,
    /// How long a tile takes to rise or settle, ms.
    pub lift_ms: f64,
    /// Frames a second while the ring only turns (a turn a minute moves a tile under a pixel a frame); a rise, a
    /// flight and a fold draw at the display's own rate.
    pub turning_fps: f64,
}

impl RingSpec {
    /// A ring of `tile`-sized panels at the default pace: a turn a minute drawn 30 times a second, a tile rising in
    /// 160 ms, flying to the front in 420 ms and folding back in 300 (those at the display's rate).
    pub const fn new(tile: PanelSize) -> RingSpec {
        RingSpec {
            tile,
            tile_height: 1.0,
            turn_secs: 60.0,
            lift: 0.12,
            card_share: 0.82,
            open_ms: 420.0,
            fold_ms: 300.0,
            lift_ms: 160.0,
            turning_fps: 30.0,
        }
    }

    /// A tile's width, world units.
    pub fn tile_width(&self) -> f64 {
        self.tile_height * f64::from(self.tile.width) / f64::from(self.tile.height.max(1.0))
    }

    /// The ring's radius for `count` tiles: its slots' widths with a third between, never under one tile's width.
    pub fn radius(&self, count: usize) -> f64 {
        let w = self.tile_width();
        (RingSpec::slots(count) as f64 * w * 1.33 / TAU).max(w)
    }

    /// The slots round a ring of `count` tiles: [`MIN_SLOTS`] for a small fleet (some stand empty), one a tile from
    /// there up.
    pub fn slots(count: usize) -> usize {
        count.max(MIN_SLOTS)
    }

    /// The slot tile `index` of `count` stands in (slot 0 faces the camera at rest).
    pub fn slot(count: usize, index: usize) -> usize {
        SMALL
            .get(count)
            .and_then(|layout| layout.get(index))
            .copied()
            .unwrap_or(index)
    }

    /// Tile `index` of `count`'s angle round the ring at `spin` radians (0: facing the camera).
    pub fn angle(count: usize, index: usize, spin: f64) -> f64 {
        spin + TAU * RingSpec::slot(count, index) as f64 / RingSpec::slots(count) as f64
    }

    /// Where the flattened tile lands on a canvas `size` (any unit): `[x, y, w, h]`, centered, `card_share` of its
    /// height, the tile's aspect. A host draws its flat card in this rectangle.
    pub fn card_rect(&self, size: [f64; 2]) -> [f64; 4] {
        let h = (size[1] * self.card_share)
            .min(size[0] * self.card_share * self.tile_height / self.tile_width());
        let w = h * self.tile_width() / self.tile_height;
        [(size[0] - w) / 2.0, (size[1] - h) / 2.0, w, h]
    }

    /// The camera for `count` tiles on a canvas of `aspect` (width over height): its eye and the point it looks at.
    /// Far enough that the whole ring fits the canvas's width and the front tile is about two fifths of its height.
    pub fn eye(&self, count: usize, aspect: f64) -> ([f64; 3], [f64; 3]) {
        let r = self.radius(count);
        let half = (FOV.to_radians() / 2.0).tan();
        let front = self.tile_height / (2.0 * half * 0.42);
        let wide = (r + self.tile_width() / 2.0) / (aspect.max(0.2) * half * FIT) - r;
        let d = front.max(wide);
        let z = r + d;
        (
            [0.0, z * ELEVATION, z],
            [0.0, -0.08 * self.tile_height, 0.0],
        )
    }
}

/// The colors of the ring's light (hex RGB): the tiles' rims, the floor ring, a tile's back, the risen tile's rim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RingLight {
    pub rim: u32,
    pub floor: u32,
    pub back: u32,
    pub accent: u32,
}

impl Default for RingLight {
    fn default() -> RingLight {
        RingLight {
            rim: 0x8fd0ff,
            floor: 0x5b8cc4,
            back: 0x0b1626,
            accent: 0xff8a3d,
        }
    }
}

/// Where the ring is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingState {
    /// Turning: nothing under the pointer, no tile open.
    Turning,
    /// A tile is under the pointer: the ring holds still.
    Held(usize),
    /// A tile flies to the front.
    Opening(usize),
    /// A tile lies flat at the front: the host's card is shown.
    Card(usize),
    /// A tile folds back into the ring.
    Folding(usize),
}

/// What happened in the ring, for the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingEvent {
    /// The tile under the pointer (`None`: none).
    Hover(Option<usize>),
    /// A click on a tile: it flies to the front.
    Opening(usize),
    /// It lies flat at the front: draw the card.
    Opened(usize),
    /// It folds back: take the card away.
    Folding(usize),
    /// It is back in the ring, which turns again.
    Folded,
}

/// What the host asks of the ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingCommand {
    /// Open tile `index` (a key, a list).
    Open(usize),
    /// Fold the open tile back (Escape, a Back button).
    Fold,
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// The ring's clock: its turn, each tile's rise, and the open tile's flight (0 in the ring, 1 flat at the front).
#[derive(Clone, Debug, PartialEq)]
pub struct RingMotion {
    pub spin: f64,
    pub hovered: Option<usize>,
    pub lifts: Vec<f64>,
    pub open: Option<usize>,
    pub flat: f64,
    pub folding: bool,
}

impl RingMotion {
    pub fn new(count: usize) -> RingMotion {
        RingMotion {
            spin: 0.0,
            hovered: None,
            lifts: vec![0.0; count],
            open: None,
            flat: 0.0,
            folding: false,
        }
    }

    pub fn phase(&self) -> RingState {
        match (self.open, self.hovered) {
            (Some(i), _) if self.folding => RingState::Folding(i),
            (Some(i), _) if self.flat >= 1.0 => RingState::Card(i),
            (Some(i), _) => RingState::Opening(i),
            (None, Some(i)) => RingState::Held(i),
            (None, None) => RingState::Turning,
        }
    }

    /// The tile under the pointer; a change while a tile is open is ignored. Whether it changed.
    pub fn hover(&mut self, index: Option<usize>) -> bool {
        let index = index.filter(|&i| i < self.lifts.len());
        if self.open.is_some() || self.hovered == index {
            return false;
        }
        self.hovered = index;
        true
    }

    /// Starts tile `index`'s flight to the front (only while none is open). Whether it started.
    pub fn open(&mut self, index: usize) -> bool {
        if self.open.is_some() || index >= self.lifts.len() {
            return false;
        }
        self.open = Some(index);
        self.flat = 0.0;
        self.folding = false;
        true
    }

    /// Starts the open tile's fold back (once it lies flat, or while it still flies). Whether it started.
    pub fn fold(&mut self) -> bool {
        if self.open.is_none() || self.folding {
            return false;
        }
        self.folding = true;
        true
    }

    /// Advances the clock `dt_ms`: the events it crossed, and whether anything still moves.
    pub fn step(&mut self, spec: &RingSpec, dt_ms: f64) -> (Vec<RingEvent>, bool) {
        let dt = dt_ms.max(0.0);
        let mut events = Vec::new();
        let mut moving = false;
        if self.open.is_none() && self.hovered.is_none() {
            self.spin = (self.spin + dt / 1000.0 * TAU / spec.turn_secs.max(1.0)).rem_euclid(TAU);
            moving = true;
        }
        let rate = dt / spec.lift_ms.max(1.0);
        for (i, lift) in self.lifts.iter_mut().enumerate() {
            let target = if self.hovered == Some(i) && self.open.is_none() {
                1.0
            } else {
                0.0
            };
            if *lift != target {
                *lift = if *lift < target {
                    (*lift + rate).min(target)
                } else {
                    (*lift - rate).max(target)
                };
                moving = true;
            }
        }
        if let Some(i) = self.open {
            if self.folding {
                self.flat -= dt / spec.fold_ms.max(1.0);
                if self.flat <= 0.0 {
                    self.flat = 0.0;
                    self.open = None;
                    self.folding = false;
                    self.hovered = None;
                    events.push(RingEvent::Folded);
                }
                moving = true;
            } else if self.flat < 1.0 {
                self.flat = (self.flat + dt / spec.open_ms.max(1.0)).min(1.0);
                if self.flat >= 1.0 {
                    events.push(RingEvent::Opened(i));
                }
                moving = true;
            }
        }
        (events, moving)
    }

    /// The open tile's flight, eased (0 in the ring, 1 flat at the front).
    pub fn flight(&self) -> f64 {
        ease(self.flat)
    }

    /// Whether the turn is all that moves: no tile open, none under the pointer, every tile settled in the ring.
    pub fn turning_only(&self) -> bool {
        self.open.is_none() && self.hovered.is_none() && self.lifts.iter().all(|l| *l == 0.0)
    }
}

/// The two ways between the ring's producer and GPUI's thread: what happened to GPUI, the host's commands to the
/// scene. Each side's wake is called when the other leaves it work.
#[derive(Default)]
pub struct RingLink {
    events: Mutex<Vec<RingEvent>>,
    commands: Mutex<Vec<RingCommand>>,
    wake_gpui: Mutex<Option<Box<dyn Fn() + Send>>>,
    wake_scene: Mutex<Option<Box<dyn Fn() + Send>>>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl RingLink {
    pub fn new() -> Arc<RingLink> {
        Arc::default()
    }

    pub fn on_gpui_wake(&self, wake: impl Fn() + Send + 'static) {
        *locked(&self.wake_gpui) = Some(Box::new(wake));
    }

    pub fn on_scene_wake(&self, wake: impl Fn() + Send + 'static) {
        *locked(&self.wake_scene) = Some(Box::new(wake));
    }

    /// The scene's side: events for GPUI (wakes it).
    pub fn send_events(&self, events: impl IntoIterator<Item = RingEvent>) {
        let mut queue = locked(&self.events);
        let before = queue.len();
        queue.extend(events);
        let sent = queue.len() > before;
        drop(queue);
        if sent && let Some(wake) = &*locked(&self.wake_gpui) {
            wake();
        }
    }

    /// GPUI's side: what happened since the last take.
    pub fn take_events(&self) -> Vec<RingEvent> {
        std::mem::take(&mut *locked(&self.events))
    }

    /// GPUI's side: a command for the scene (wakes it).
    pub fn command(&self, command: RingCommand) {
        locked(&self.commands).push(command);
        if let Some(wake) = &*locked(&self.wake_scene) {
            wake();
        }
    }

    /// The scene's side: the host's commands since the last take.
    pub fn take_commands(&self) -> Vec<RingCommand> {
        std::mem::take(&mut *locked(&self.commands))
    }
}

/// One tile: its face (the panel's texture), its back, its rim of light and the mark under it on the floor.
struct Tile {
    face: ObjectRef,
    back: ObjectRef,
    rim: ObjectRef,
    mark: ObjectRef,
    texture: PanelTexture,
}

fn light(color: u32, opacity: f64, side: Side) -> MeshBasicNodeMaterial {
    let mut m = MeshBasicNodeMaterial::new();
    m.color = Color::from_hex(color);
    m.opacity = opacity;
    m.transparent = true;
    m.side = side;
    m.blending = Blending::Additive;
    m.depth_write = false;
    m
}

fn set_opacity(node: &ObjectRef, opacity: f64) {
    if let Some(m) = node
        .borrow_mut()
        .mesh_mut()
        .and_then(|m| m.material.as_mut())
    {
        m.opacity = opacity;
    }
}

/// The ring's scene without a renderer: the meshes, the camera, the pointer's route and the clock. Not `Send` (three-rs
/// is `Rc`-based): built and used on one thread.
pub struct RingScene {
    pub spec: RingSpec,
    pub motion: RingMotion,
    scene: Scene,
    camera: PerspectiveCamera,
    tiles: Vec<Tile>,
    floor: Vec<ObjectRef>,
    /// The canvas, pixels.
    size: (u32, u32),
    /// The tile a primary press went down on, or `Some(None)` for a press beside the open card.
    press: Option<Option<usize>>,
    /// Events not yet handed to the host.
    events: Vec<RingEvent>,
}

impl RingScene {
    /// `count` tiles, each wearing a panel `texels` pixels big, in colors `look`.
    pub fn new(spec: RingSpec, look: RingLight, count: usize, texels: (u32, u32)) -> RingScene {
        let mut scene = Scene::new();
        scene.background = None;
        let (w, h) = (spec.tile_width(), spec.tile_height);
        let r = spec.radius(count);
        let floor_y = -h / 2.0 - 0.06;
        let mut floor = Vec::new();
        for (inner, outer, opacity) in [(r * 0.995, r * 1.005, 0.55), (r * 0.62, r * 0.625, 0.25)] {
            let ring = Mesh::new(
                Rc::new(ring_geometry(inner, outer, 128, 1)),
                light(look.floor, opacity, Side::Double),
            );
            {
                let mut n = ring.borrow_mut();
                n.set_rotation(-PI / 2.0, 0.0, 0.0);
                n.position.set(0.0, floor_y, 0.0);
            }
            scene.add(&ring);
            floor.push(ring);
        }
        let tiles = (0..count)
            .map(|_| {
                let texture = PanelTexture::new(texels, spec.tile);
                let rim = Mesh::new(
                    Rc::new(plane_geometry(w + 0.05, h + 0.05, 1, 1)),
                    light(look.rim, 0.2, Side::Double),
                );
                let mut glass = MeshBasicNodeMaterial::new();
                glass.map = Some(texture.texture());
                glass.transparent = true;
                glass.side = Side::Front;
                let face = Mesh::new(Rc::new(plane_geometry(w, h, 1, 1)), glass);
                let mut shade = MeshBasicNodeMaterial::new();
                shade.color = Color::from_hex(look.back);
                shade.opacity = 0.55;
                shade.transparent = true;
                shade.side = Side::Back;
                let back = Mesh::new(Rc::new(plane_geometry(w, h, 1, 1)), shade);
                let mark = Mesh::new(
                    Rc::new(plane_geometry(w * 0.5, 0.012, 1, 1)),
                    light(look.accent, 0.8, Side::Double),
                );
                for node in [&rim, &back, &face, &mark] {
                    scene.add(node);
                }
                Tile {
                    face,
                    back,
                    rim,
                    mark,
                    texture,
                }
            })
            .collect();
        let camera = PerspectiveCamera::new(FOV, 16.0 / 9.0, 0.05, 100.0);
        let mut ring = RingScene {
            spec,
            motion: RingMotion::new(count),
            scene,
            camera,
            tiles,
            floor,
            size: (0, 0),
            press: None,
            events: Vec::new(),
        };
        ring.resize((1600, 900));
        ring.pose();
        ring
    }

    /// How many tiles.
    pub fn count(&self) -> usize {
        self.tiles.len()
    }

    /// The canvas size the camera is set for, pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Sets the camera for a canvas `size` pixels big.
    pub fn resize(&mut self, size: (u32, u32)) {
        if self.size == size || size.0 == 0 || size.1 == 0 {
            return;
        }
        self.size = size;
        let aspect = f64::from(size.0) / f64::from(size.1);
        let (eye, at) = self.spec.eye(self.count(), aspect);
        self.camera.aspect = aspect;
        self.camera.update_projection_matrix();
        self.camera
            .node
            .borrow_mut()
            .position
            .set(eye[0], eye[1], eye[2]);
        self.camera.look_at(&Vector3::new(at[0], at[1], at[2]));
        self.camera.update_matrix_world();
    }

    /// One tile's newest panel frame.
    pub fn upload(&self, index: usize, frame: &PanelFrame) -> Result<(), String> {
        self.tiles
            .get(index)
            .ok_or_else(|| format!("no tile {index}"))?
            .texture
            .upload(frame)
    }

    /// Uploads so far, all tiles.
    pub fn uploads(&self) -> u64 {
        self.tiles.iter().map(|t| t.texture.uploads()).sum()
    }

    /// The flat pose at the front: on the camera's axis, facing it, `card_share` of the canvas's height.
    fn front(&self) -> (Vector3, Quaternion) {
        let node = self.camera.node.borrow();
        let eye = node.position;
        let mut forward = Vector3::new(0.0, 0.0, -1.0);
        forward.apply_quaternion(&node.quaternion);
        let half = (self.camera.fov.to_radians() / 2.0).tan();
        let [_, _, _, card_h] = self
            .spec
            .card_rect([f64::from(self.size.0), f64::from(self.size.1)]);
        let share = card_h / f64::from(self.size.1.max(1));
        let d = self.spec.tile_height / (2.0 * half * share);
        let at = Vector3::new(
            eye.x + forward.x * d,
            eye.y + forward.y * d,
            eye.z + forward.z * d,
        );
        (at, node.quaternion)
    }

    /// Tile `index`'s place and turn in the ring now (before any flight). Its turn is its slot's angle less the
    /// camera's perspective at its place, so from the eye it looks turned by its slot's angle, as it would from far
    /// away: a side tile sixty degrees round looks sixty degrees turned, not near edge-on (a close camera adds about
    /// twenty degrees at the sides). A tile at the front or the back keeps its angle.
    fn ring_pose(&self, index: usize) -> (Vector3, f64) {
        let r = self.spec.radius(self.count());
        let theta = RingSpec::angle(self.count(), index, self.motion.spin);
        let lift = ease(self.motion.lifts.get(index).copied().unwrap_or(0.0)) * self.spec.lift;
        let at = Vector3::new(r * theta.sin(), lift, r * theta.cos());
        let eye = self.camera.node.borrow().position;
        (at, theta + (eye.x - at.x).atan2(eye.z - at.z))
    }

    /// How far tile `index` looks turned from the eye now, radians from 0 (square to the camera) to pi (its back to
    /// the camera); over a quarter turn, the camera sees its back.
    pub fn apparent_turn(&self, index: usize) -> f64 {
        let (at, yaw) = self.ring_pose(index);
        let eye = self.camera.node.borrow().position;
        let turn = yaw - (eye.x - at.x).atan2(eye.z - at.z);
        turn.sin().atan2(turn.cos()).abs()
    }

    /// Every mesh at the clock's pose.
    pub fn pose(&mut self) {
        let (front_at, front_q) = self.front();
        let t = self.motion.flight();
        let r = self.spec.radius(self.count());
        let floor_y = -self.spec.tile_height / 2.0 - 0.06;
        for i in 0..self.count() {
            let (at, yaw) = self.ring_pose(i);
            let mut q = Quaternion::default();
            q.set_from_euler(&Euler::new(0.0, yaw, 0.0));
            let (mut pos, open) = (at, self.motion.open == Some(i));
            if open {
                q.slerp(&front_q, t);
                pos = Vector3::new(
                    at.x + (front_at.x - at.x) * t,
                    at.y + (front_at.y - at.y) * t,
                    at.z + (front_at.z - at.z) * t,
                );
            }
            let lifted = self.motion.lifts.get(i).copied().unwrap_or(0.0);
            let dim = if self.motion.open.is_some() && !open {
                1.0 - 0.6 * self.motion.flight()
            } else {
                1.0
            };
            let tile = &self.tiles[i];
            for (node, back) in [(&tile.face, 0.0), (&tile.back, 0.0), (&tile.rim, -0.012)] {
                let mut n = node.borrow_mut();
                n.set_rotation_from_quaternion(&q);
                let mut offset = Vector3::new(0.0, 0.0, back);
                offset.apply_quaternion(&q);
                n.position
                    .set(pos.x + offset.x, pos.y + offset.y, pos.z + offset.z);
                // the flat tile at the front is the host's card now: hidden under it
                n.visible = !(open && self.motion.flat >= 1.0 && !self.motion.folding);
            }
            set_opacity(&tile.face, dim);
            set_opacity(&tile.back, 0.55 * dim);
            set_opacity(
                &tile.rim,
                (0.2 + 0.5 * ease(lifted)) * dim * (1.0 - t * f64::from(u8::from(open))),
            );
            let mut m = tile.mark.borrow_mut();
            let theta = RingSpec::angle(self.count(), i, self.motion.spin);
            m.set_rotation(-PI / 2.0, theta, 0.0);
            m.position
                .set(r * theta.sin(), floor_y + 0.002, r * theta.cos());
            m.visible = !open;
        }
        for (k, ring) in self.floor.iter().enumerate() {
            let base = if k == 0 { 0.55 } else { 0.25 };
            set_opacity(
                ring,
                base * (1.0
                    - 0.5 * self.motion.flight() * f64::from(u8::from(self.motion.open.is_some()))),
            );
        }
    }

    /// The tile whose face the canvas point `at` (pixels) meets, nearest first (a tile seen from behind is not picked).
    pub fn pick_tile(&mut self, at: [f64; 2]) -> Option<usize> {
        let viewport = [f64::from(self.size.0), f64::from(self.size.1)];
        let eye = self.camera.node.borrow().position;
        let mut best: Option<(usize, f64)> = None;
        for i in 0..self.count() {
            let (pos, yaw) = self.ring_pose(i);
            let facing = yaw.sin() * (eye.x - pos.x) + yaw.cos() * (eye.z - pos.z);
            if facing <= 0.0 && self.motion.open != Some(i) {
                continue;
            }
            let face = self.tiles[i].face.clone();
            if let Some(hit) = pick(&mut self.camera, viewport, at, &face, self.spec.tile)
                && best.is_none_or(|(_, d)| hit.distance < d)
            {
                best = Some((i, hit.distance));
            }
        }
        best.map(|(i, _)| i)
    }

    /// The canvas point (pixels) where tile `index`'s middle is drawn now, if it faces the camera.
    pub fn tile_point(&mut self, index: usize) -> Option<[f64; 2]> {
        let (pos, _) = self.ring_pose(index);
        self.camera.update_matrix_world();
        let mut ndc = pos;
        ndc.project(&self.camera);
        let at = [
            (ndc.x + 1.0) / 2.0 * f64::from(self.size.0),
            (1.0 - ndc.y) / 2.0 * f64::from(self.size.1),
        ];
        (self.pick_tile(at) == Some(index)).then_some(at)
    }

    fn inside_card(&self, at: [f64; 2]) -> bool {
        let [x, y, w, h] = self
            .spec
            .card_rect([f64::from(self.size.0), f64::from(self.size.1)]);
        at[0] >= x && at[0] <= x + w && at[1] >= y && at[1] <= y + h
    }

    /// Routes one pointer event over the canvas: the tile under it rises, a click on a tile opens it, a click beside
    /// the open card folds it.
    pub fn route(&mut self, event: ScenePointer) {
        match event {
            ScenePointer::Move { at } => {
                let over = if self.motion.open.is_none() {
                    self.pick_tile(at)
                } else {
                    None
                };
                if self.motion.hover(over) {
                    self.events.push(RingEvent::Hover(over));
                }
            }
            ScenePointer::Leave => {
                if self.motion.hover(None) {
                    self.events.push(RingEvent::Hover(None));
                }
            }
            ScenePointer::Down {
                at,
                button: PanelButton::Primary,
                ..
            } => {
                self.press = Some(match self.motion.phase() {
                    RingState::Card(_) if self.inside_card(at) => return,
                    RingState::Card(_) => None,
                    RingState::Turning | RingState::Held(_) => self.pick_tile(at),
                    _ => return,
                });
            }
            ScenePointer::Up {
                at,
                button: PanelButton::Primary,
            } => match (self.press.take(), self.motion.phase()) {
                (Some(None), RingState::Card(_)) if !self.inside_card(at) => {
                    self.command(RingCommand::Fold)
                }
                (Some(Some(i)), RingState::Turning | RingState::Held(_))
                    if self.pick_tile(at) == Some(i) =>
                {
                    self.command(RingCommand::Open(i));
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Carries out one command of the host's (or of a click).
    pub fn command(&mut self, command: RingCommand) {
        match command {
            RingCommand::Open(i) => {
                if self.motion.open(i) {
                    self.events.push(RingEvent::Opening(i));
                }
            }
            RingCommand::Fold => {
                if let Some(i) = self.motion.open
                    && self.motion.fold()
                {
                    self.events.push(RingEvent::Folding(i));
                }
            }
        }
    }

    /// Advances the clock `dt_ms` and poses the meshes: whether anything still moves.
    pub fn step(&mut self, dt_ms: f64) -> bool {
        let (events, moving) = self.motion.step(&self.spec, dt_ms);
        self.events.extend(events);
        self.pose();
        moving
    }

    /// When the ring wants its next frame after one drawn at `now` (seconds, the surface's clock) whose step said
    /// `moving`: at rest none ([`Wake::Idle`]); while it only turns, one [`RingSpec::turning_fps`] later
    /// ([`Wake::At`], a timer and no frame loop); while a tile rises, settles, flies or folds, the next frame.
    pub fn wake(&self, now: f64, moving: bool) -> Wake {
        if !moving {
            Wake::Idle
        } else if self.motion.turning_only() && self.spec.turning_fps > 0.0 {
            Wake::At(now + 1.0 / self.spec.turning_fps)
        } else {
            Wake::Frame
        }
    }

    /// The events since the last take.
    pub fn take_events(&mut self) -> Vec<RingEvent> {
        std::mem::take(&mut self.events)
    }
}

/// What the ring counts (read from any thread): frames drawn, their CPU time, uploads and errors.
#[derive(Default)]
pub struct RingCounts {
    pub frames: AtomicU64,
    pub draw_ns: AtomicU64,
    pub uploads: AtomicU64,
    pub errors: AtomicU64,
}

/// The ring with a renderer on the host's device: a `surface3d` scene. Not `Send`: built on its producer thread.
pub struct TileRing {
    pub ring: RingScene,
    renderer: Renderer,
    /// The renderer's size, pixels.
    drawn: (u32, u32),
    link: Arc<RingLink>,
    panels: Vec<Arc<PanelLink>>,
    input: Option<Input>,
    last: Option<f64>,
    /// A pinned clock step (ms) for stills and films; `None` follows the frame clock.
    pub pinned_dt: Option<f64>,
    pub counts: Arc<RingCounts>,
}

impl TileRing {
    /// The ring on `gpu`'s device: one tile per panel link, each wearing a panel `texels` pixels big.
    pub fn open(
        gpu: &Gpu,
        spec: RingSpec,
        look: RingLight,
        texels: (u32, u32),
        panels: Vec<Arc<PanelLink>>,
        link: Arc<RingLink>,
    ) -> TileRing {
        let mut parameters = RendererParameters::default();
        parameters.antialias = true;
        let mut renderer = Renderer::with_device(
            parameters,
            gpu.adapter.clone(),
            gpu.device.clone(),
            gpu.queue.clone(),
        );
        renderer.set_clear_color(Color::from_hex(0x000000), 0.0);
        TileRing {
            ring: RingScene::new(spec, look, panels.len(), texels),
            renderer,
            drawn: (0, 0),
            link,
            panels,
            input: None,
            last: None,
            pinned_dt: None,
            counts: Arc::default(),
        }
    }

    /// Routes a view's pointer queue at each draw.
    pub fn with_input(mut self, input: Input) -> TileRing {
        self.input = Some(input);
        self
    }

    /// Takes the newest frame of every tile's panel.
    fn take_frames(&mut self) {
        for (i, link) in self.panels.iter().enumerate() {
            if let Some(frame) = link.take_frame() {
                match self.ring.upload(i, &frame) {
                    Ok(()) => self.counts.uploads.fetch_add(1, Relaxed),
                    Err(_) => self.counts.errors.fetch_add(1, Relaxed),
                };
            }
        }
    }

    /// One frame at `size` pixels, the clock moved `dt_ms`: whether anything still moves.
    pub fn render(&mut self, size: (u32, u32), dt_ms: f64) -> bool {
        self.ring.resize(size);
        if self.drawn != size {
            self.drawn = size;
            self.renderer.set_size(f64::from(size.0), f64::from(size.1));
        }
        let moving = self.ring.step(dt_ms);
        self.renderer
            .render(&self.ring.scene, &mut self.ring.camera);
        moving
    }

    /// The canvas as RGBA bytes (sRGB-encoded), after [`TileRing::render`] (stills and films).
    pub fn pixels(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        self.renderer.read_canvas_pixels().ok()
    }
}

impl Scene3d for TileRing {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let start = Instant::now();
        self.ring.resize(frame.size);
        for command in self.link.take_commands() {
            self.ring.command(command);
        }
        if let Some(input) = self.input.clone() {
            for pointer in input.take() {
                if let Some(event) = scene_pointer(pointer, frame.scale) {
                    self.ring.route(event);
                }
            }
        }
        self.take_frames();
        let dt = self.pinned_dt.unwrap_or_else(|| {
            self.last
                .map_or(0.0, |last| ((frame.now - last) * 1000.0).clamp(0.0, 100.0))
        });
        self.last = Some(frame.now);
        let _quiet = frame.gpu.submitting();
        let scope = frame
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let moving = self.render(frame.size, dt);
        let _ = self.renderer.present(frame.target, frame.format);
        if pollster::block_on(scope.pop()).is_some() {
            self.counts.errors.fetch_add(1, Relaxed);
        }
        self.link.send_events(self.ring.take_events());
        self.counts.frames.fetch_add(1, Relaxed);
        self.counts
            .draw_ns
            .fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
        let wake = self.ring.wake(frame.now, moving);
        if wake == Wake::Idle {
            // resting: the next frame starts the clock afresh, so a long rest is not one big step
            self.last = None;
        }
        wake
    }
}

#[cfg(test)]
#[path = "tile_ring_tests.rs"]
mod tests;
