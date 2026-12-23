//! The episode package: a folder of data with `episode.toml` at its root. Nothing in a package is
//! compiled into the player: the manifest names the story, the scenes (glTF) and the actors (glTF) by relative path,
//! and [`EpisodePackage::open`] refuses, by name, every rule a broken package breaks before anything is drawn.
//!
//! ```toml
//! id = "field-listens"          # lowercase letters, digits, dashes and underscores
//! title = "The Field Listens"
//! version = "0.1.0"             # major.minor.patch
//! entry = "field"               # the scene the episode opens on
//! story = "story.ink.json"      # compiled ink (or `.ink` source, with the `ink-source` feature)
//! hooks = ["narrate", "offer"]  # the hooks the episode uses (a host may supply fewer: they are optional)
//! choices = "in-scene"          # where a choice set offered on a board shows: in-scene or overlay
//!
//! [scenes.field]
//! file = "scenes/meadow.glb"    # scenes that share a file share one world: the camera travels between them
//! look = "dither"               # plain, dither or ascii
//! [scenes.field.light]
//! sky = "#2a3350"               # the hemisphere's sky and ground and the background
//! ground = "#1a1424"
//! sun = "#ffb38a"               # one directional light
//! sun_intensity = 1.6
//! sun_direction = [-0.5, -1.0, -0.2]
//! fog = [6.0, 40.0]             # linear fog in the sky's color, near and far
//!
//! [actors.fox]
//! file = "actors/field-fox.glb" # placed at every `actor.fox` node of a scene
//! scale = 0.8
//!
//! [boards.fork]                 # a surface in the world a story's `# board: fork` puts the next choices on
//! scene = "path"                # it stands in that scene's world
//! title = "Where the path splits" # the card's heading (none: no heading)
//! at = [0.4, 0.0, -11.7]        # where it lies: the middle of its bottom edge, meters in the world
//! rise = 1.5                    # how far it floats up as it stands, meters
//! turn = [-6.0, -20.0, 3.0]     # Euler XYZ, degrees, once standing: leaned back 6, turned 20 toward the left
//! size = [1.05, 0.7]            # width and height, meters
//! points = [480.0, 320.0]       # the card's own size, GPUI points (its words are laid out at this size)
//! html = "cards/fork.html"      # optional: the card authored as a page, drawn by a host's board face (see below)
//! ```
//!
//! A board's `html` names a file in the package that a host may draw the board's face from instead of the player's
//! own card ([`crate::BoardFace`], e.g. an HTML/CSS renderer at the app's edge). The player never reads it; the
//! package rule only keeps it inside the package and present.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

/// Every way loading or playing an episode can fail, each with the words a host shows.
#[derive(Debug)]
pub enum EpisodeError {
    /// A file or folder could not be read.
    Io { path: PathBuf, message: String },
    /// The manifest breaks a rule (its syntax, a value, a path).
    Manifest(String),
    /// The story does not compile, load or accept a choice.
    Story(String),
    /// A scene or actor could not be built (the stage's glTF loads).
    Stage(String),
}

impl std::fmt::Display for EpisodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EpisodeError::Io { path, message } => write!(f, "{}: {message}", path.display()),
            EpisodeError::Manifest(m) => write!(f, "episode.toml: {m}"),
            EpisodeError::Story(m) => write!(f, "story: {m}"),
            EpisodeError::Stage(m) => write!(f, "stage: {m}"),
        }
    }
}

impl std::error::Error for EpisodeError {}

/// The hooks an episode may name (see `EpisodeHooks`).
pub const KNOWN_HOOKS: [&str; 5] = ["narrate", "offer", "chose", "card", "cue"];

/// A scene's look, the stage's last pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FrameStyle {
    /// The scene as lit.
    #[default]
    Plain,
    /// An ordered (Bayer 4x4) dither to a few levels a channel.
    Dither,
    /// The frame as a grid of text glyphs, by brightness.
    Ascii,
}

impl FrameStyle {
    /// The look named by a `look:` tag, if any.
    pub fn named(word: &str) -> Option<FrameStyle> {
        match word.trim() {
            "plain" => Some(FrameStyle::Plain),
            "dither" => Some(FrameStyle::Dither),
            "ascii" => Some(FrameStyle::Ascii),
            _ => None,
        }
    }
}

/// How the story file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryFormat {
    /// ink source (`.ink`), compiled at load (feature `ink-source`).
    InkSource,
    /// Compiled ink (`.ink.json`), read by the runtime alone.
    InkJson,
}

/// A scene's light rig: a hemisphere (sky over ground), one sun, and optional linear fog in the sky's color. glTF
/// carries no lights the stage can read yet (three-rs does not port `KHR_lights_punctual`), so they are data here.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EpisodeLight {
    pub sky: String,
    pub ground: String,
    #[serde(default = "white")]
    pub sun: String,
    #[serde(default = "one")]
    pub sun_intensity: f64,
    #[serde(default = "down")]
    pub sun_direction: [f64; 3],
    #[serde(default = "one")]
    pub hemisphere_intensity: f64,
    #[serde(default)]
    pub fog: Option<[f64; 2]>,
}

fn white() -> String {
    "#ffffff".into()
}
fn one() -> f64 {
    1.0
}
fn down() -> [f64; 3] {
    [-0.3, -1.0, -0.4]
}

/// `#rrggbb` as bytes.
pub fn parse_rgb(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

impl EpisodeLight {
    pub fn sky_rgb(&self) -> Option<[u8; 3]> {
        parse_rgb(&self.sky)
    }
    pub fn ground_rgb(&self) -> Option<[u8; 3]> {
        parse_rgb(&self.ground)
    }
    pub fn sun_rgb(&self) -> Option<[u8; 3]> {
        parse_rgb(&self.sun)
    }
}

impl Default for EpisodeLight {
    fn default() -> Self {
        EpisodeLight {
            sky: "#9fb7d9".into(),
            ground: "#2a2238".into(),
            sun: white(),
            sun_intensity: 1.0,
            sun_direction: down(),
            hemisphere_intensity: 1.0,
            fog: None,
        }
    }
}

/// One scene: a glTF file, its look and its light.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SceneEntry {
    pub file: String,
    #[serde(default)]
    pub look: FrameStyle,
    #[serde(default)]
    pub light: Option<EpisodeLight>,
}

/// One actor: a glTF file (its clips play on `play:` tags), placed at a scene's `actor.<id>` nodes.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ActorEntry {
    pub file: String,
    #[serde(default = "one")]
    pub scale: f64,
}

/// Where a choice set the story offers on a board (`# board: <name>`) is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChoicePlace {
    /// On the board's surface in the world: a live card on a mesh, picked by the pointer through the scene.
    #[default]
    InScene,
    /// Over the frame, as every other choice set (the fallback).
    Overlay,
}

/// A board: a flat surface standing in a world, where a choice set the story names it for is drawn as a live card.
/// It lies flat at `at` until the choices are offered, then lifts up about its bottom edge.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BoardEntry {
    /// The scene whose world the board stands in.
    pub scene: String,
    /// The card's heading, over its choices.
    #[serde(default)]
    pub title: Option<String>,
    /// Where it lies: the middle of the board's bottom edge, world meters.
    pub at: [f64; 3],
    /// How far it floats up while it stands, meters (0: it stands where it lay).
    #[serde(default)]
    pub rise: f64,
    /// Its turn once standing, Euler XYZ in degrees (three.js's order).
    #[serde(default)]
    pub turn: [f64; 3],
    /// Width and height, meters.
    pub size: [f64; 2],
    /// The card's size in GPUI points; its aspect should match `size`'s.
    #[serde(default = "board_points")]
    pub points: [f32; 2],
    /// A page the board's face may be drawn from by a host's face (a file in the package; the player never reads it).
    #[serde(default)]
    pub html: Option<String>,
}

fn board_points() -> [f32; 2] {
    [480.0, 320.0]
}

/// `episode.toml`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EpisodeManifest {
    pub id: String,
    pub title: String,
    pub version: String,
    pub entry: String,
    pub story: String,
    #[serde(default)]
    pub hooks: Vec<String>,
    pub scenes: BTreeMap<String, SceneEntry>,
    #[serde(default)]
    pub actors: BTreeMap<String, ActorEntry>,
    /// Where a choice set offered on a board shows (in-scene unless the episode says overlay; a viewer may switch).
    #[serde(default)]
    pub choices: ChoicePlace,
    #[serde(default)]
    pub boards: BTreeMap<String, BoardEntry>,
}

/// The word a stage's `board` cue lays every board down by; no board may take it as its name.
pub(crate) const BOARD_OFF: &str = "off";

fn slug(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 64
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn semver(word: &str) -> bool {
    let parts: Vec<_> = word.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// A relative path that stays inside the package (no root, no `..`).
pub(crate) fn inside(rel: &str) -> bool {
    let path = Path::new(rel);
    !rel.is_empty()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// Whether `path` is under `root` with every link on the way followed. Both must exist.
pub(crate) fn really_inside(root: &Path, path: &Path) -> bool {
    match (root.canonicalize(), path.canonicalize()) {
        (Ok(root), Ok(path)) => path.starts_with(root),
        _ => false,
    }
}

/// The file `rel` of the package folder `root`: a relative path without `..`, present, and inside the package with its
/// links followed.
fn package_file(root: &Path, what: &str, rel: &str) -> Result<PathBuf, EpisodeError> {
    let refused = |why: &str| {
        Err(EpisodeError::Manifest(format!(
            "{what} file {rel:?} must stay inside the package ({why})"
        )))
    };
    if !inside(rel) {
        return refused("a relative path, no ..");
    }
    let path = root.join(rel);
    if !path.is_file() {
        return Err(EpisodeError::Manifest(format!(
            "{what} file {rel:?} is missing from {}",
            root.display()
        )));
    }
    if !really_inside(root, &path) {
        return refused("a link leads out of it");
    }
    Ok(path)
}

impl EpisodeManifest {
    /// Reads the manifest's text and checks every rule that needs no file.
    pub fn parse(text: &str) -> Result<EpisodeManifest, EpisodeError> {
        let m: EpisodeManifest =
            toml::from_str(text).map_err(|e| EpisodeError::Manifest(e.to_string()))?;
        let bad = |what: String| Err(EpisodeError::Manifest(what));
        if !slug(&m.id) {
            return bad(format!(
                "id {:?}: lowercase letters, digits, dashes and underscores",
                m.id
            ));
        }
        if m.title.trim().is_empty() {
            return bad("title is empty".into());
        }
        if !semver(&m.version) {
            return bad(format!("version {:?}: major.minor.patch", m.version));
        }
        if !m.scenes.contains_key(&m.entry) {
            return bad(format!("entry {:?} is not one of [scenes]", m.entry));
        }
        if let Some(hook) = m.hooks.iter().find(|h| !KNOWN_HOOKS.contains(&h.as_str())) {
            return bad(format!(
                "hook {hook:?} is not one of {}",
                KNOWN_HOOKS.join(", ")
            ));
        }
        if !(m.story.ends_with(".ink") || m.story.ends_with(".ink.json")) {
            return bad(format!("story {:?}: a .ink or .ink.json file", m.story));
        }
        for (id, scene) in &m.scenes {
            if !slug(id) {
                return bad(format!("scene id {id:?}"));
            }
            if let Some(light) = &scene.light {
                for (what, value) in [
                    ("sky", &light.sky),
                    ("ground", &light.ground),
                    ("sun", &light.sun),
                ] {
                    if parse_rgb(value).is_none() {
                        return bad(format!("scenes.{id}.light.{what} {value:?}: #rrggbb"));
                    }
                }
                let fog = light.fog.unwrap_or_default();
                for (what, values) in [
                    ("sun_intensity", &[light.sun_intensity][..]),
                    ("sun_direction", &light.sun_direction[..]),
                    ("hemisphere_intensity", &[light.hemisphere_intensity][..]),
                    ("fog", &fog[..]),
                ] {
                    if !values.iter().all(|v| v.is_finite()) {
                        return bad(format!("scenes.{id}.light.{what}: a finite number"));
                    }
                }
            }
        }
        for (id, board) in &m.boards {
            if id == BOARD_OFF {
                return bad(format!(
                    "board {id:?}: the word that lays every board down, not a name"
                ));
            }
            let finite =
                board.at.iter().chain(&board.turn).all(|v| v.is_finite()) && board.rise.is_finite();
            let sized = board.size.iter().all(|v| *v > 0.0 && v.is_finite())
                && board.points.iter().all(|v| *v >= 16.0 && *v <= 4096.0);
            if !slug(id) || !finite || !sized {
                return bad(format!(
                    "board {id:?}: a slug id, a finite place and turn, a positive size and points of 16 to 4096"
                ));
            }
            if !m.scenes.contains_key(&board.scene) {
                return bad(format!(
                    "boards.{id}.scene {:?} is not one of [scenes]",
                    board.scene
                ));
            }
        }
        for (id, actor) in &m.actors {
            if !slug(id) || !(actor.scale > 0.0 && actor.scale.is_finite()) {
                return bad(format!("actor {id:?}: a slug id and a positive scale"));
            }
        }
        Ok(m)
    }

    /// Checks every path the manifest names against the package folder `root`: inside it (links followed), and present.
    pub fn check(&self, root: &Path) -> Result<(), EpisodeError> {
        let files = std::iter::once(("story", &self.story))
            .chain(self.scenes.values().map(|s| ("scene", &s.file)))
            .chain(self.actors.values().map(|a| ("actor", &a.file)))
            .chain(
                self.boards
                    .values()
                    .filter_map(|b| b.html.as_ref().map(|h| ("board page", h))),
            );
        for (what, rel) in files {
            package_file(root, what, rel)?;
        }
        Ok(())
    }

    pub fn story_format(&self) -> StoryFormat {
        if self.story.ends_with(".ink.json") {
            StoryFormat::InkJson
        } else {
            StoryFormat::InkSource
        }
    }
}

/// An episode folder, opened: its root and its checked manifest.
#[derive(Clone, Debug)]
pub struct EpisodePackage {
    pub root: PathBuf,
    pub manifest: EpisodeManifest,
}

impl EpisodePackage {
    /// Reads and checks `root/episode.toml` and every file it names.
    pub fn open(root: &Path) -> Result<EpisodePackage, EpisodeError> {
        let path = root.join("episode.toml");
        let text = std::fs::read_to_string(&path).map_err(|e| EpisodeError::Io {
            path: path.clone(),
            message: e.to_string(),
        })?;
        let manifest = EpisodeManifest::parse(&text)?;
        manifest.check(root)?;
        Ok(EpisodePackage {
            root: root.to_path_buf(),
            manifest,
        })
    }

    /// A path the manifest names, under the package's root.
    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    /// The file `rel`, checked again as it is opened ([`EpisodeManifest::check`]'s rule): a package built by hand never
    /// passed that check, and a link can change after it.
    pub(crate) fn file(&self, what: &str, rel: &str) -> Result<PathBuf, EpisodeError> {
        package_file(&self.root, what, rel)
    }

    /// The story's text, as the manifest names it.
    pub fn story_text(&self) -> Result<String, EpisodeError> {
        let path = self.file("story", &self.manifest.story)?;
        std::fs::read_to_string(&path).map_err(|e| EpisodeError::Io {
            path,
            message: e.to_string(),
        })
    }
}
