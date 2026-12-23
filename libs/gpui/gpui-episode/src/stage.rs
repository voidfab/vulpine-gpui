//! The episode's stage on three-rs (feature `three`): the package's glTF worlds, a camera that moves between their
//! `shot.*` nodes, the manifest's light rigs, the actors and their clips, and one look pass over the frame. It reads
//! the stage tags the player queues ([`STAGE_KEYS`](crate::STAGE_KEYS)) and draws only while something moves, so a
//! still world asks for no frames ([`EpisodeStage::moving`]).
//!
//! glTF carries the stage's marks as named empty nodes, because three-rs reads neither glTF cameras nor
//! `KHR_lights_punctual` yet:
//!
//! * `shot.<name>`: a camera pose (the node looks down its -Z, as a glTF camera does); a scene's entry shot is
//!   `shot.<scene id>`.
//! * `lamp.<name>`: a lamp; its children are shown when it is lit (the flame) and a point light is placed at it.
//! * `sway.<n>`: a thing the field moves when it is awake (grass, reeds), about its own origin.
//! * `float.<n>`: a thing that hangs in the air while the field is still and drifts once it wakes (a moth).
//! * `actor.<id>`: where actor `<id>`'s glTF is placed.
//! * `weather.<kind>` (`sun`, `clouds`, `rain`): shown under that weather; the children of `weather.rain` fall.
//!
//! The manifest's boards (`[boards.<name>]`) stand in their scene's world: a `board: <name>` cue lifts one, its face a
//! live GPUI card the host draws, and the pointer is routed back through the scene to the card (`stage_board.rs`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use three_rs::animation::{ActionHandle, AnimationMixer, LoopMode};
use three_rs::loaders::{Gltf, GltfLoader};
use three_rs::math::ColorSpace;
use three_rs::nodes::node::{SettableValue, Type};
use three_rs::nodes::tsl::{
    call_wgsl, screen_coordinate, screen_size, screen_uv, uniform_settable, wgsl_fn,
};
use three_rs::{
    pass, Background, Color, DirectionalLight, Fog, HemisphereLight, Matrix4, ObjectRef, PassNode,
    PerspectiveCamera, PointLight, Quaternion, RenderPipeline, Renderer, RendererParameters, Scene,
    SceneFog, SceneRef, Vector3,
};
use vulpine_gpui_surface::surface3d::{wgpu, Gpu};

use crate::story::{bounded_seconds, tag_seconds};
use crate::{EpisodeError, EpisodeLight, EpisodePackage, FrameStyle, StoryTag};

#[path = "stage_world.rs"]
mod world;
use world::load_world;
#[path = "stage_board.rs"]
mod board;
use board::{build_boards, Board};
pub use board::{BoardGpu, FaceCaret, BOARD_ANISOTROPY, BOARD_FALL_SECONDS, BOARD_RISE_SECONDS};

const LOOK: &str = include_str!("shaders/look.wgsl");

/// A camera move's length when a tag names none, seconds.
pub const SHOT_SECONDS: f64 = 2.5;
/// A look's cross-fade when a tag names none, seconds.
pub const LOOK_SECONDS: f64 = 1.2;
/// A cut between two files: the fade out and the fade in, seconds each.
pub const CUT_SECONDS: f64 = 0.45;
/// How fast a wake or rest ring travels, meters a second.
pub const RING_SPEED: f64 = 3.0;
/// How long one blade takes to wake or settle once the ring reaches it, seconds.
pub const RING_EASE: f64 = 0.8;
/// A lamp's fade, seconds.
pub const LAMP_SECONDS: f64 = 0.6;
/// A lit lamp's point light, candela.
pub const LAMP_INTENSITY: f64 = 6.0;
/// The ascii look's cell, in target pixels at scale 1.
pub const CELL_PX: f64 = 7.0;

/// A 0..1 number for an index, the same every run.
fn scatter(index: usize) -> f64 {
    let mut n = (index as u32).wrapping_mul(374_761_393) ^ 668_265_263;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    n ^= n >> 16;
    f64::from(n & 0x00ff_ffff) / 16_777_216.0
}

fn smooth(x: f64) -> f64 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn rgb(bytes: Option<[u8; 3]>, fallback: u32) -> Color {
    match bytes {
        Some([r, g, b]) => {
            Color::from_hex((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
        }
        None => Color::from_hex(fallback),
    }
}

fn look_index(look: FrameStyle) -> f64 {
    match look {
        FrameStyle::Plain => 0.0,
        FrameStyle::Dither => 1.0,
        FrameStyle::Ascii => 2.0,
    }
}

/// A value easing from `from` to `to` over `[start, start + seconds]`.
#[derive(Clone, Copy, Debug)]
struct Tween<T: Copy> {
    from: T,
    to: T,
    start: f64,
    seconds: f64,
}

impl<T: Copy> Tween<T> {
    fn still(value: T) -> Self {
        Tween {
            from: value,
            to: value,
            start: 0.0,
            seconds: 0.0,
        }
    }

    fn progress(&self, now: f64) -> f64 {
        if self.seconds <= 0.0 {
            1.0
        } else {
            smooth((now - self.start) / self.seconds)
        }
    }

    fn done(&self, now: f64) -> bool {
        self.seconds <= 0.0 || now >= self.start + self.seconds
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    at: [f64; 3],
    turn: [f64; 4],
}

impl Pose {
    fn of(node: &ObjectRef) -> Pose {
        let p = node.get_world_position();
        let q = node.get_world_quaternion();
        Pose {
            at: [p.x, p.y, p.z],
            turn: [q.x, q.y, q.z, q.w],
        }
    }

    fn mix(a: Pose, b: Pose, t: f64) -> Pose {
        let mut q = Quaternion::new(a.turn[0], a.turn[1], a.turn[2], a.turn[3]);
        q.slerp(
            &Quaternion::new(b.turn[0], b.turn[1], b.turn[2], b.turn[3]),
            t,
        );
        Pose {
            at: [
                a.at[0] + (b.at[0] - a.at[0]) * t,
                a.at[1] + (b.at[1] - a.at[1]) * t,
                a.at[2] + (b.at[2] - a.at[2]) * t,
            ],
            turn: [q.x, q.y, q.z, q.w],
        }
    }
}

/// A light rig's numbers, so two can be mixed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rig {
    sky: [f64; 3],
    ground: [f64; 3],
    sun: [f64; 3],
    sun_intensity: f64,
    hemisphere: f64,
}

impl Rig {
    fn of(light: &EpisodeLight) -> Rig {
        let c = |c: Color| [c.r, c.g, c.b];
        Rig {
            sky: c(rgb(light.sky_rgb(), 0x9f_b7_d9)),
            ground: c(rgb(light.ground_rgb(), 0x2a_22_38)),
            sun: c(rgb(light.sun_rgb(), 0xff_ff_ff)),
            sun_intensity: light.sun_intensity,
            hemisphere: light.hemisphere_intensity,
        }
    }

    fn mix(a: Rig, b: Rig, t: f64) -> Rig {
        let m = |x: [f64; 3], y: [f64; 3]| {
            [
                x[0] + (y[0] - x[0]) * t,
                x[1] + (y[1] - x[1]) * t,
                x[2] + (y[2] - x[2]) * t,
            ]
        };
        Rig {
            sky: m(a.sky, b.sky),
            ground: m(a.ground, b.ground),
            sun: m(a.sun, b.sun),
            sun_intensity: a.sun_intensity + (b.sun_intensity - a.sun_intensity) * t,
            hemisphere: a.hemisphere + (b.hemisphere - a.hemisphere) * t,
        }
    }

    /// The rig under a weather: brightness and a cooler sky as it turns.
    fn under(self, weather: Weather) -> Rig {
        let (sun, sky, tint) = match weather {
            Weather::Clear => (1.0, 1.0, [1.0, 1.0, 1.0]),
            Weather::Sun => (1.35, 1.15, [1.08, 1.0, 0.86]),
            Weather::Clouds => (0.45, 0.8, [0.86, 0.9, 1.0]),
            Weather::Rain => (0.25, 0.6, [0.72, 0.8, 0.98]),
        };
        let t = |c: [f64; 3], k: f64| [c[0] * k * tint[0], c[1] * k * tint[1], c[2] * k * tint[2]];
        Rig {
            sky: t(self.sky, sky),
            ground: self.ground,
            sun: t(self.sun, 1.0),
            sun_intensity: self.sun_intensity * sun,
            hemisphere: self.hemisphere,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Weather {
    Clear,
    Sun,
    Clouds,
    Rain,
}

impl Weather {
    fn named(word: &str) -> Option<Weather> {
        match word {
            "clear" => Some(Weather::Clear),
            "sun" => Some(Weather::Sun),
            "clouds" => Some(Weather::Clouds),
            "rain" => Some(Weather::Rain),
            _ => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Weather::Clear => "clear",
            Weather::Sun => "sun",
            Weather::Clouds => "clouds",
            Weather::Rain => "rain",
        }
    }
}

/// A thing the field moves: its rest turn and place, where it stands on the ground (x, z) and its own phase.
struct Mover {
    node: ObjectRef,
    rest_turn: Quaternion,
    rest_at: [f64; 3],
    ground: [f64; 2],
    phase: f64,
}

struct Lamp {
    name: String,
    light: ObjectRef,
    flame: Vec<ObjectRef>,
    level: Tween<f64>,
}

struct Placement {
    actor: String,
    /// The `actor.<id>` node the actor's glTF hangs from; `place:` moves it.
    root: ObjectRef,
    glide: Option<Tween<Pose>>,
    mixer: AnimationMixer,
    clips: BTreeMap<String, ActionHandle>,
    playing: Option<ActionHandle>,
}

struct World {
    file: String,
    scene: SceneRef,
    camera: Rc<RefCell<PerspectiveCamera>>,
    hemisphere: ObjectRef,
    sun: ObjectRef,
    shots: BTreeMap<String, Pose>,
    sway: Vec<Mover>,
    floats: Vec<Mover>,
    lamps: Vec<Lamp>,
    actors: Vec<Placement>,
    weather: BTreeMap<String, ObjectRef>,
    rain: Vec<(ObjectRef, [f64; 3])>,
    marks: BTreeMap<String, Pose>,
}

/// The field's state: still, waking from a ring, awake, or settling ring by ring.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    Still,
    /// Since, and the ring's center (x, z).
    Waking(f64, [f64; 2]),
    /// Since, the center, and the farthest mover's distance from it (the ring starts there).
    Resting(f64, [f64; 2], f64),
}

/// What the stage drew, for the view's counter and a film's log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StageCounts {
    /// Frames rendered.
    pub frames: u64,
    /// Stage tags taken.
    pub cues: u64,
    /// Tags the stage did not understand (named in [`EpisodeStage::notes`]).
    pub unknown: u64,
}

/// The stage: one renderer, a world per glTF file, a camera, the look pass.
pub struct EpisodeStage {
    renderer: Renderer,
    /// The device and queue the renderer draws with, lent to a board's face that draws on the GPU.
    gpu: board::BoardGpu,
    pipeline: RenderPipeline,
    pass: PassNode,
    look: SettableValue,
    misc: SettableValue,
    cell: SettableValue,
    worlds: Vec<World>,
    scenes: BTreeMap<String, (usize, FrameStyle, Rig)>,
    boards: Vec<Board>,
    current: usize,
    scene: String,
    camera: Tween<Pose>,
    rig: Tween<Rig>,
    weather: Weather,
    look_tween: Tween<f64>,
    fade: Tween<f64>,
    /// A cut to another file: when it swaps, the scene it lands on.
    cut: Option<(f64, String)>,
    field: Field,
    last: Option<f64>,
    size: (u32, u32),
    scale: f64,
    /// The samples a board's face texture takes along a slant ([`EpisodeStage::set_board_anisotropy`]).
    board_anisotropy: u16,
    counts: StageCounts,
    notes: Vec<String>,
}

impl EpisodeStage {
    /// Loads every world the package's scenes name and stands on the entry scene's shot.
    pub fn open(gpu: &Gpu, package: &EpisodePackage) -> Result<EpisodeStage, EpisodeError> {
        let mut parameters = RendererParameters::default();
        parameters.antialias = true;
        let mut renderer = Renderer::with_device(
            parameters,
            gpu.adapter.clone(),
            gpu.device.clone(),
            gpu.queue.clone(),
        );
        renderer.set_pixel_ratio(1.0);
        // The look pass tone maps and encodes itself.
        renderer.set_output_color_space(ColorSpace::LinearSrgb);

        let mut worlds: Vec<World> = Vec::new();
        let mut scenes = BTreeMap::new();
        for (id, entry) in &package.manifest.scenes {
            let light = entry.light.clone().unwrap_or_default();
            let index = match worlds.iter().position(|w| w.file == entry.file) {
                Some(index) => index,
                None => {
                    worlds.push(load_world(package, &entry.file, &light)?);
                    worlds.len() - 1
                }
            };
            scenes.insert(id.clone(), (index, entry.look, Rig::of(&light)));
        }
        let boards = build_boards(package, &worlds, &scenes);
        let entry = package.manifest.entry.clone();
        let Some(&(current, look, rig)) = scenes.get(&entry) else {
            return Err(EpisodeError::Stage(format!(
                "entry {entry:?} is not one of the package's scenes"
            )));
        };
        let first = &worlds[current];
        let pose = first.shots.get(&entry).copied().unwrap_or(Pose {
            at: [0.0, 1.6, 6.0],
            turn: [0.0, 0.0, 0.0, 1.0],
        });
        let scene_pass = pass(first.scene.clone(), first.camera.clone());
        let (look_node, look_value) = uniform_settable(
            Type::Vec4,
            vec![look_index(look), look_index(look), 0.0, 1.0],
        );
        let (misc_node, misc) = uniform_settable(Type::Vec4, vec![CELL_PX, 1.0, 0.0, 0.0]);
        let (cell_node, cell) = uniform_settable(Type::Vec2, vec![CELL_PX, CELL_PX]);
        let cell_uv = screen_coordinate()
            .div(cell_node.clone())
            .floor()
            .add(0.5)
            .mul(cell_node)
            .div(screen_size());
        let def = wgsl_fn(LOOK, vec![]);
        let mut pipeline = RenderPipeline::new();
        pipeline.output_color_transform = false;
        pipeline.output_node = Some(call_wgsl(
            &def,
            vec![
                ("uv", screen_uv()),
                ("px", screen_coordinate()),
                ("color", scene_pass.sample(screen_uv())),
                ("cellcolor", scene_pass.sample(cell_uv)),
                ("look", look_node),
                ("misc", misc_node),
            ],
        ));
        // the samples a sampler may take along a slant, as the renderer reports its ceiling
        let max_anisotropy = renderer.get_max_anisotropy();
        let mut stage = EpisodeStage {
            renderer,
            gpu: board::BoardGpu {
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
            },
            pipeline,
            pass: scene_pass,
            look: look_value,
            misc,
            cell,
            worlds,
            scenes,
            boards,
            current,
            scene: entry,
            camera: Tween::still(pose),
            rig: Tween::still(rig),
            weather: Weather::Clear,
            look_tween: Tween::still(look_index(look)),
            fade: Tween::still(1.0),
            cut: None,
            field: Field::Still,
            last: None,
            size: (0, 0),
            scale: 1.0,
            board_anisotropy: board::BOARD_ANISOTROPY.min(max_anisotropy),
            counts: StageCounts::default(),
            notes: Vec::new(),
        };
        stage.apply(0.0);
        Ok(stage)
    }

    fn world(&self) -> &World {
        &self.worlds[self.current]
    }

    fn note(&mut self, text: String) {
        self.counts.unknown += 1;
        if self.notes.len() < 32 {
            self.notes.push(text);
        }
    }

    /// What the stage could not follow (an unknown scene, shot, clip or weather).
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    pub fn counts(&self) -> StageCounts {
        self.counts
    }

    /// The scene the stage stands in.
    pub fn scene(&self) -> &str {
        &self.scene
    }

    fn current_pose(&self, now: f64) -> Pose {
        Pose::mix(self.camera.from, self.camera.to, self.camera.progress(now))
    }

    fn current_rig(&self, now: f64) -> Rig {
        Rig::mix(self.rig.from, self.rig.to, self.rig.progress(now))
    }

    fn current_look(&self, now: f64) -> f64 {
        let t = self.look_tween.progress(now);
        if t >= 1.0 {
            self.look_tween.to
        } else {
            self.look_tween.from
        }
    }

    fn move_to(&mut self, pose: Pose, seconds: f64, now: f64) {
        self.camera = Tween {
            from: self.current_pose(now),
            to: pose,
            start: now,
            seconds,
        };
    }

    /// Moves the camera to `eye`, looking at `target` (world meters, up the world's +Y), over `seconds` from `now`: a
    /// host's own framing beside the world's named shots (a close look at a board, a view low over the grass). The
    /// next `shot` or `scene` cue moves it on as usual. Seconds are read as a tag's are (finite, not negative, an hour at
    /// most; else at once); a place that is not finite moves nothing and is noted.
    pub fn frame_camera(&mut self, eye: [f64; 3], target: [f64; 3], seconds: f64, now: f64) {
        if !eye.iter().chain(&target).all(|v| v.is_finite()) {
            self.note(format!("frame_camera: {eye:?} to {target:?} is no place"));
            return;
        }
        let seconds = bounded_seconds(seconds).unwrap_or(0.0);
        let mut m = Matrix4::default();
        m.look_at(
            &Vector3::new(eye[0], eye[1], eye[2]),
            &Vector3::new(target[0], target[1], target[2]),
            &Vector3::new(0.0, 1.0, 0.0),
        );
        let mut q = Quaternion::default();
        q.set_from_rotation_matrix(&m);
        let pose = Pose {
            at: eye,
            turn: [q.x, q.y, q.z, q.w],
        };
        self.move_to(pose, seconds, now);
    }

    fn set_look(&mut self, look: f64, seconds: f64, now: f64) {
        let from = self.current_look(now);
        self.look_tween = Tween {
            from,
            to: look,
            start: now,
            seconds,
        };
    }

    fn set_rig(&mut self, rig: Rig, seconds: f64, now: f64) {
        self.rig = Tween {
            from: self.current_rig(now),
            to: rig,
            start: now,
            seconds,
        };
    }

    fn enter(&mut self, id: &str, seconds: f64, now: f64) {
        let Some(&(world, look, rig)) = self.scenes.get(id) else {
            self.note(format!("scene: {id} is not in the manifest"));
            return;
        };
        if world != self.current {
            // A cut: fade out, swap at the dark, fade in.
            self.fade = Tween {
                from: 1.0,
                to: 0.0,
                start: now,
                seconds: CUT_SECONDS,
            };
            self.cut = Some((now + CUT_SECONDS, id.to_string()));
            return;
        }
        self.scene = id.to_string();
        if let Some(pose) = self.world().shots.get(id).copied() {
            self.move_to(pose, seconds, now);
        }
        self.set_rig(rig, seconds, now);
        if (look_index(look) - self.current_look(now)).abs() > f64::EPSILON {
            self.set_look(look_index(look), seconds.min(LOOK_SECONDS * 1.5), now);
        }
    }

    fn land(&mut self, id: String, now: f64) {
        let (world, look, rig) = self.scenes[&id];
        self.current = world;
        let w = &self.worlds[world];
        self.pass.set_scene(w.scene.clone(), w.camera.clone());
        let pose = w.shots.get(&id).copied().unwrap_or(self.camera.to);
        self.camera = Tween::still(pose);
        self.rig = Tween::still(rig);
        self.look_tween = Tween::still(look_index(look));
        self.scene = id;
        self.fade = Tween {
            from: 0.0,
            to: 1.0,
            start: now,
            seconds: CUT_SECONDS,
        };
    }

    /// Takes one stage tag (`scene`, `shot`, `look`, `play`, `wake`, `rest`, `lamp`, `weather`, `place`, `board`)
    /// at `now`, seconds.
    pub fn cue(&mut self, tag: &StoryTag, now: f64) {
        self.counts.cues += 1;
        let words: Vec<&str> = tag.value.split_whitespace().collect();
        let seconds_at =
            |i: usize, default: f64| words.get(i).and_then(|w| tag_seconds(w)).unwrap_or(default);
        match tag.key.as_str() {
            "scene" => match words.first() {
                Some(id) => self.enter(id, seconds_at(1, SHOT_SECONDS), now),
                None => self.note("scene: names no scene".into()),
            },
            "shot" => {
                let pose = words
                    .first()
                    .and_then(|name| self.world().shots.get(*name).copied());
                match pose {
                    Some(pose) => self.move_to(pose, seconds_at(1, SHOT_SECONDS), now),
                    None => self.note(format!(
                        "shot: {} is not in {}",
                        tag.value,
                        self.world().file
                    )),
                }
            }
            "look" => match words.first().and_then(|w| FrameStyle::named(w)) {
                Some(look) => self.set_look(look_index(look), seconds_at(1, LOOK_SECONDS), now),
                None => self.note(format!("look: {} is not a look", tag.value)),
            },
            "play" => self.play(&words, now),
            "wake" => {
                if !matches!(self.field, Field::Waking(..)) {
                    self.field = Field::Waking(now, self.center());
                }
            }
            "rest" => {
                if matches!(self.field, Field::Waking(..)) {
                    let c = self.center();
                    let world = self.world();
                    let reach = world
                        .sway
                        .iter()
                        .chain(world.floats.iter())
                        .map(|m| (m.ground[0] - c[0]).hypot(m.ground[1] - c[1]))
                        .fold(0.0, f64::max);
                    self.field = Field::Resting(now, c, reach);
                }
            }
            "place" => self.place(&words, now),
            "board" => self.cue_board(&tag.value, now),
            "lamp" => {
                let on = words.get(1).is_none_or(|w| *w != "off");
                let name = words.first().copied().unwrap_or_default();
                let world = &mut self.worlds[self.current];
                match world.lamps.iter_mut().find(|l| l.name == name) {
                    Some(lamp) => {
                        let level = lamp.level.from
                            + (lamp.level.to - lamp.level.from) * lamp.level.progress(now);
                        lamp.level = Tween {
                            from: level,
                            to: if on { 1.0 } else { 0.0 },
                            start: now,
                            seconds: LAMP_SECONDS,
                        };
                    }
                    None => self.note(format!("lamp: {name} is not in this world")),
                }
            }
            "weather" => match words.first().and_then(|w| Weather::named(w)) {
                Some(weather) => {
                    let base = self
                        .scenes
                        .get(&self.scene)
                        .map(|s| s.2)
                        .unwrap_or(self.rig.to);
                    self.weather = weather;
                    self.set_rig(base.under(weather), 1.0, now);
                    let world = &self.worlds[self.current];
                    for (kind, node) in &world.weather {
                        node.borrow_mut().visible = kind == weather.word();
                    }
                }
                None => self.note(format!("weather: {} is not a weather", tag.value)),
            },
            _ => self.note(format!("{tag} is not a stage tag")),
        }
    }

    /// The ring's center: where the first actor stands (x, z), else the origin.
    fn center(&self) -> [f64; 2] {
        self.world().actors.first().map_or([0.0, 0.0], |p| {
            let at = p.root.borrow().position;
            [at.x, at.z]
        })
    }

    /// `place: <actor> <mark> [seconds]`: the actor glides to `mark.<mark>` (at once without seconds).
    fn place(&mut self, words: &[&str], now: f64) {
        let (Some(actor), Some(mark)) = (words.first(), words.get(1)) else {
            self.note(format!(
                "place: {} names no actor and mark",
                words.join(" ")
            ));
            return;
        };
        let seconds = words.get(2).and_then(|w| tag_seconds(w)).unwrap_or(0.0);
        let world = &mut self.worlds[self.current];
        let Some(&to) = world.marks.get(*mark) else {
            self.note(format!("place: no mark {mark}"));
            return;
        };
        let mut found = false;
        for placement in world.actors.iter_mut().filter(|p| p.actor == *actor) {
            found = true;
            let from = {
                let node = placement.root.borrow();
                let q = &node.quaternion;
                Pose {
                    at: [node.position.x, node.position.y, node.position.z],
                    turn: [q.x, q.y, q.z, q.w],
                }
            };
            placement.glide = Some(Tween {
                from,
                to,
                start: now,
                seconds,
            });
        }
        if !found {
            self.note(format!("place: no actor {actor} here"));
        }
    }

    fn play(&mut self, words: &[&str], now: f64) {
        let _ = now;
        let (Some(actor), Some(clip)) = (words.first(), words.get(1)) else {
            self.note(format!("play: {} names no actor and clip", words.join(" ")));
            return;
        };
        let looped = words.get(2) == Some(&"loop");
        let mut found = false;
        for placement in &mut self.worlds[self.current].actors {
            if placement.actor != *actor {
                continue;
            }
            let Some(&action) = placement.clips.get(*clip) else {
                continue;
            };
            found = true;
            let mixer = &mut placement.mixer;
            mixer.reset(action);
            if looped {
                mixer.set_loop(action, LoopMode::Repeat, f64::INFINITY);
            } else {
                mixer.set_loop(action, LoopMode::Once, 1.0);
                mixer.action_mut(action).clamp_when_finished = true;
            }
            mixer.play(action);
            if let Some(old) = placement.playing.filter(|old| *old != action) {
                mixer.cross_fade_from(action, old, 0.35, false);
            }
            placement.playing = Some(action);
        }
        if !found {
            self.note(format!("play: {actor} has no clip {clip} here"));
        }
    }

    /// Whether the next frame would differ from the last one: a camera, light, look or lamp still easing, a clip
    /// playing, the field awake over something it moves or a cut under way. While this is false the view asks for no frames.
    pub fn moving(&self, now: f64) -> bool {
        let world = self.world();
        !self.camera.done(now)
            || !self.rig.done(now)
            || !self.look_tween.done(now)
            || !self.fade.done(now)
            || self.cut.is_some()
            || (self.field != Field::Still && !(world.sway.is_empty() && world.floats.is_empty()))
            || world.lamps.iter().any(|l| !l.level.done(now))
            || world
                .actors
                .iter()
                .any(|p| p.playing.is_some_and(|a| p.mixer.is_running(a)) || p.glide.is_some())
            || (self.weather == Weather::Rain && !world.rain.is_empty())
            || self.boards.iter().any(|b| b.moving(now))
    }

    /// Moves everything to `now`: the camera, the rig, the look, the field, the lamps, the clips and the rain.
    fn apply(&mut self, now: f64) {
        if let Some((at, id)) = self.cut.clone()
            && now >= at
        {
            self.cut = None;
            self.land(id, now);
        }
        let delta = self.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.25));
        self.last = Some(now);
        let pose = self.current_pose(now);
        let rig = self.current_rig(now);
        let fade = self.fade.from + (self.fade.to - self.fade.from) * self.fade.progress(now);
        let look_t = self.look_tween.progress(now);
        self.look
            .set(vec![self.look_tween.from, self.look_tween.to, look_t, fade]);
        let cell = CELL_PX * self.scale;
        self.misc.set(vec![cell, self.scale, now, 0.0]);
        self.cell.set(vec![cell, cell]);
        let field = self.field;
        let world = &mut self.worlds[self.current];
        {
            let mut camera = world.camera.borrow_mut();
            let mut node = camera.node.borrow_mut();
            node.position.set(pose.at[0], pose.at[1], pose.at[2]);
            node.quaternion =
                Quaternion::new(pose.turn[0], pose.turn[1], pose.turn[2], pose.turn[3]);
            drop(node);
            let _ = &mut camera;
        }
        {
            let sky = Color::new(rig.sky[0], rig.sky[1], rig.sky[2]);
            let mut scene = world.scene.borrow_mut();
            scene.background = Some(Background::Color(sky));
            if let Some(SceneFog::Linear(fog)) = scene.fog.as_mut() {
                fog.color = sky;
            }
            if let Some(light) = world.hemisphere.borrow_mut().light_mut() {
                light.light.color = sky;
                light.light.intensity = rig.hemisphere;
            }
            if let Some(light) = world.sun.borrow_mut().light_mut() {
                light.light.color = Color::new(rig.sun[0], rig.sun[1], rig.sun[2]);
                light.light.intensity = rig.sun_intensity;
            }
        }
        // The field: each mover's share of the wind, by its distance from the ring's center.
        let share = |ground: [f64; 2]| -> f64 {
            match field {
                Field::Still => 0.0,
                Field::Waking(t0, c) => {
                    let d = (ground[0] - c[0]).hypot(ground[1] - c[1]);
                    smooth((now - t0 - d / RING_SPEED) / RING_EASE)
                }
                Field::Resting(t0, c, reach) => {
                    let d = (ground[0] - c[0]).hypot(ground[1] - c[1]);
                    1.0 - smooth((now - t0 - (reach - d) / RING_SPEED) / RING_EASE)
                }
            }
        };
        let mut settled = true;
        for mover in &world.sway {
            let a = share(mover.ground);
            if a > 0.0 {
                settled = false;
            }
            let bend = a * 0.22 * (1.9 * now + mover.phase).sin();
            let lean = a * 0.08 * (1.3 * now + mover.phase * 1.7).cos();
            let mut wind = Quaternion::default();
            wind.set_from_euler(&three_rs::Euler::new(lean, 0.0, bend));
            let mut turn = mover.rest_turn;
            turn.multiply(&wind);
            mover.node.borrow_mut().quaternion = turn;
        }
        for mover in &world.floats {
            let a = share(mover.ground);
            if a > 0.0 {
                settled = false;
            }
            let t = now + mover.phase;
            let mut node = mover.node.borrow_mut();
            node.position.set(
                mover.rest_at[0] + a * 0.35 * (0.7 * t).sin(),
                mover.rest_at[1] + a * 0.12 * (2.3 * t).sin(),
                mover.rest_at[2] + a * 0.35 * (0.5 * t).cos(),
            );
            let mut wobble = Quaternion::default();
            wobble.set_from_euler(&three_rs::Euler::new(
                0.0,
                a * 0.7 * t,
                a * 0.5 * (9.0 * t).sin(),
            ));
            let mut turn = mover.rest_turn;
            turn.multiply(&wobble);
            node.quaternion = turn;
        }
        if let Field::Resting(t0, _, _) = field
            && settled
            && now > t0
        {
            self.field = Field::Still;
        }
        for board in &self.boards {
            board.apply(now);
        }
        let world = &mut self.worlds[self.current];
        for lamp in &world.lamps {
            let level =
                lamp.level.from + (lamp.level.to - lamp.level.from) * lamp.level.progress(now);
            if let Some(light) = lamp.light.borrow_mut().light_mut() {
                light.light.intensity = LAMP_INTENSITY * level;
            }
            for flame in &lamp.flame {
                let mut node = flame.borrow_mut();
                node.visible = level > 0.02;
                let s = 0.4 + 0.6 * level;
                node.scale.set(s, s, s);
            }
        }
        for placement in &mut world.actors {
            if let Some(glide) = placement.glide {
                // the glide turns her toward where she is going, then to the mark's own heading at the end
                let t = glide.progress(now);
                let pose = Pose::mix(glide.from, glide.to, t);
                let mut node = placement.root.borrow_mut();
                node.position.set(pose.at[0], pose.at[1], pose.at[2]);
                let dx = glide.to.at[0] - glide.from.at[0];
                let dz = glide.to.at[2] - glide.from.at[2];
                let heading = if dx.hypot(dz) > 0.05 && t < 0.85 {
                    let mut q = Quaternion::default();
                    q.set_from_axis_angle(&Vector3::new(0.0, 1.0, 0.0), dx.atan2(dz));
                    q
                } else {
                    Quaternion::new(pose.turn[0], pose.turn[1], pose.turn[2], pose.turn[3])
                };
                node.quaternion = heading;
                drop(node);
                if glide.done(now) {
                    placement.root.borrow_mut().quaternion = Quaternion::new(
                        glide.to.turn[0],
                        glide.to.turn[1],
                        glide.to.turn[2],
                        glide.to.turn[3],
                    );
                    placement.glide = None;
                }
            }
            placement.mixer.update(delta);
        }
        if self.weather == Weather::Rain {
            for (index, (drop, rest)) in world.rain.iter().enumerate() {
                let fall = (now * 6.0 + scatter(index) * 4.0) % 4.0;
                drop.borrow_mut()
                    .position
                    .set(rest[0], rest[1] - fall, rest[2]);
            }
        }
    }

    /// Renders the frame at `now` into three-rs's canvas at `size` (target pixels; `scale` is the display's, for
    /// the ascii cell).
    pub fn render(&mut self, now: f64, size: (u32, u32), scale: f64) {
        let size = (size.0.max(1), size.1.max(1));
        self.scale = scale.max(1.0);
        if self.size != size {
            self.size = size;
            self.renderer.set_size(f64::from(size.0), f64::from(size.1));
            let aspect = f64::from(size.0) / f64::from(size.1);
            for world in &self.worlds {
                let mut camera = world.camera.borrow_mut();
                camera.aspect = aspect;
                camera.update_projection_matrix();
            }
        }
        self.apply(now);
        self.pipeline.render(&mut self.renderer);
        self.counts.frames += 1;
    }

    /// Copies the canvas into the host's target; false when three-rs has none.
    pub fn present(&mut self, target: &wgpu::TextureView, format: wgpu::TextureFormat) -> bool {
        self.renderer.present(target, format)
    }

    /// The canvas read back as RGBA8 (a film's frame or a test's).
    pub fn pixels(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        self.renderer.read_canvas_pixels().ok()
    }
}
