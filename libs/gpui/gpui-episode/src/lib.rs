//! A native episode player for GPUI: a short choose-your-own-adventure as a folder of data, played on three-rs in a
//! GPUI window.
//!
//! An episode is data, never code: `episode.toml` ([`EpisodeManifest`]) names the story, the glTF scenes and their
//! looks and light, the actors and the hooks it uses; the story is ink ([`EpisodeStory`], on bladeink) whose lines
//! carry the words and whose tags carry the stage directions (`# scene: path`, `# play: fox wake`, `# lamp: porch`)
//! and the hooks' cards (`# card: forecast sun,rain`). The player ([`EpisodePlayer`]) paces the story on the host's
//! clock and answers when it next needs waking, so a view between beats schedules nothing; the stage
//! ([`EpisodeStage`], feature `three`) draws only while something moves, so a still world presents no frames.
//!
//! A host supplies [`EpisodeHooks`]: told when a line is narrated, choices are offered, a choice is made, a card is
//! shown or a cue passes, and asked whether it has a choice of its own (a voice). The trait names no host type; the
//! crate depends on nothing of the host's.

mod hooks;
mod manifest;
mod player;
#[cfg(all(target_os = "macos", feature = "three"))]
mod stage;
mod story;
#[cfg(all(target_os = "macos", feature = "view"))]
mod view;

pub use hooks::{ChoiceSource, EpisodeCard, EpisodeHooks, HookEvent, NoHooks, RecordingHooks};
pub use manifest::{
    parse_rgb, ActorEntry, BoardEntry, ChoicePlace, EpisodeError, EpisodeLight, EpisodeManifest,
    EpisodePackage, FrameStyle, SceneEntry, StoryFormat, KNOWN_HOOKS,
};
pub use player::{reading_time, EpisodePlayer, BEAT, STAGE_KEYS};
#[cfg(all(target_os = "macos", feature = "three"))]
pub use stage::{
    BoardGpu, EpisodeStage, FaceCaret, StageCounts, BOARD_ANISOTROPY, BOARD_FALL_SECONDS,
    BOARD_RISE_SECONDS, CELL_PX, CUT_SECONDS, LOOK_SECONDS, RING_SPEED, SHOT_SECONDS,
};
pub use story::{EpisodeStory, StoryBeat, StoryChoice, StoryLine, StoryTag};
#[cfg(all(target_os = "macos", feature = "view"))]
pub use view::{
    face_board, BoardFace, BoardHover, BoardKey, BoardLine, BoardPage, BoardPick, BoardPoint,
    BoardState, BoardText, DrawClock, EpisodeView, FaceKeyNote, FaceMaker, FaceOnStage, FacePath,
    FaceRun, FaceTurn, BOARD_INK, BOARD_ORANGE, BOARD_PAPER,
};
