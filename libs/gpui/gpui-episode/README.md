# vulpine-gpui-episode: short branching episodes, played natively

A member of the components layer: a player for short choose-your-own-adventure episodes drawn by
[three-rs](https://github.com/voidfab/three-rs) (pinned in Cargo.toml) in a GPUI window. An episode is a folder of
data (a manifest, an [ink](https://github.com/inkle/ink) story and binary glTF scenes), loaded at runtime; the player
reaches its host through one typed trait. It holds no vulpine type: a host supplies the hooks and the episodes.

## What is here

- `manifest`: `EpisodeManifest` and `EpisodePackage`, the folder's `episode.toml` checked against the folder (no
  unknown key, paths inside the folder with links followed, every named file present, a light's numbers finite; a
  broken rule is an `EpisodeError` naming it). The buffers and images a glTF names must stay inside the folder too: the
  stage refuses one that does not before its loader reads it. Always built.
- `story`: `EpisodeStory` over bladeink 2.1 (Apache-2.0): the compiled `.ink.json` the package ships, read as
  `StoryBeat`s: a line (`StoryLine`: its text, its speaker if it reads `Name: text`, its tags), a set of choices, or
  the end. `EpisodeStory::compile`
  (feature `ink-source`) turns `.ink` source into that JSON, for tests and authoring. Always built.
- `hooks`: the trait `EpisodeHooks` (`narrate`, `offer`, `chose`, `card`, `cue`, `line`, `poll_choice`, `ended`, each
  with a do-nothing default), `NoHooks`, `RecordingHooks` and `EpisodeCard` (`# card: forecast sun,sun,clouds,rain`).
- `player`: `EpisodePlayer`, the story on a clock: how long a line stays up (`reading_time`), the `(beat)` pause,
  which tags are stage directions (`STAGE_KEYS`) and which go to the hooks. `give_line` takes a line the player typed
  on a board's page: the hooks hear it (`line`) and the story keeps it in its string `VAR` of the text input's name
  (`EpisodeStory::set_text`), so a later line says it back (`{note}`).
- `stage` (feature `three`, macOS): `EpisodeStage`, the scenes on three-rs. One world per glTF file; empty nodes by
  name carry what three-rs's glTF loader does not read: `shot.<name>` (camera poses), `lamp.<name>` (lit by a
  `lamp:` tag), `mark.<name>` and `actor.<id>` (where actors stand; an actor is its own glTF with its clips),
  `sway.*`, `float.*` and `weather.<kind>`. Camera moves, light and sky changes, look changes (plain, an ordered
  dither, ASCII cells) and cuts between files are eased; the wake and rest rings spread from the first actor.
  `frame_camera(eye, target, seconds, now)` frames the camera on a host's own pose beside the named shots.
  `moving()` says whether the next frame would differ.
- `view` (feature `view`, macOS): `EpisodeView`, the GPUI view: the stage on a `Surface3d` (live) or a picture (a
  film), captions, choices by click or key (arrows, tab, digits, enter), cards, the end card and a frame counter.
  It asks for a frame only while the stage is moving, so a still scene costs zero frames.
- live boards (feature `live-board`, macOS; off by default): in `EpisodeView::open_live`, a board's card (`BoardPage`)
  lives in a window of its own that never reaches the screen (vulpine-gpui-scene3d-three's `PanelWindow`). The card
  redraws only when it notifies and its frames go onto the board on the stage's producer thread; the live window's own
  pointer goes through gpui-fast's composition to the stage, which raycasts it onto the standing board and hands the
  card its hover and clicks (moves are routed only while a board stands). The card's window is the standing board's
  size (a board of another size resizes the card's window in place); a move that changes nothing on the card reads
  nothing back, and a click reads it back once; over a row it can take (or a way on a host's face, `BoardFace::hand`)
  the view's `board_hand` is set and the window shows the pointing hand (painted window-wide, since the stage's
  native surface hides GPUI hitboxes). The
  keys and the overlay switch work as without it. `stage_draw_costs`, `board_costs`, `board_pumps`, `board_reads`
  and `board_redraws` read what it costs. A host turns on gpui-fast-macos's `offscreen-image` beside it (the Mac
  window's read-back).
- board faces (feature `view`; live with `live-board`): a host may draw a board's face itself instead of the player's
  card, from a page the board names (`html = "cards/x.html"` in its `[boards.<name>]`; the player never reads the
  file, it only keeps it inside the package). The host implements `BoardFace` (the choice set in as a `BoardState`,
  the scene's routed pointer in as `PanelPointer`s, RGBA frames out when it changed, a click's choice back) and opens
  the view with `EpisodeView::open_live_with_face`, which makes the face on the stage's producer thread and runs it
  there before each frame; a film attaches it with `attach_face`. A stage or face that cannot start lets the face go
  (`detach_face`) and the choices show over the frame. The seam names no renderer: an HTML/CSS face (Blitz, say,
  whose Stylo is MPL-2.0) lives in the host, never in this library.
  A face may also draw on the stage's own device. `BoardFace::start_gpu` lends it `EpisodeStage::board_gpu` (the wgpu
  device and queue) and takes back a texture that the board samples as it is (`EpisodeStage::board_bind`), and
  `draw_gpu` draws into it when the face changed. A face that cannot do this hands RGBA frames as before.
  `FaceOnStage` runs a face either way, the live producer's and a film's alike. The keyboard follows the panel's rule:
  a press on the standing board gives the face the keys (`BoardFace::keys`, then `BoardFace::key` for each one), a
  press off it gives them back, and so does Esc (`EpisodeView::press_key`). While the face holds the keys the view is
  also the window's text input (GPUI's `EntityInputHandler`): typed characters, a paste and an input method's
  composition reach the face as `BoardText` (`BoardFace::text`), for the text inputs on its page. A face texture with
  a mip chain is sampled through it (`board_bind` sets the mipmap filter when the texture has more than one level).
  Both board textures (the face's own and the uploaded frames' one) take 8 anisotropic samples along a slant
  (`BOARD_ANISOTROPY`; `EpisodeStage::set_board_anisotropy` sets another count, 1 to the renderer's ceiling
  `EpisodeStage::max_board_anisotropy`, for boards worn after it),
  so a board at a grazing angle stays sharp along the axis the slant does not squeeze.
  Return in one of the page's text inputs gives a `BoardLine` (`BoardFace::lines`, beside the picks in `FaceTurn`),
  which the view hands to the player (`EpisodeView::give_line`). The face also says where its caret is on the page
  (`BoardFace::caret`); the stage projects it through the standing board onto the canvas (`EpisodeStage::board_caret`,
  a `FaceCaret`; `board_project` is the exact inverse of the pick), and the view answers the input method's
  `bounds_for_range` with it, so the candidate window opens at the caret on the board in the world. A host with no
  input method can stop each draw asking for it (`FaceOnStage::set_caret_tracking(false)`; on by default). Inside a
  composition the face gives each composed character's box too (`BoardFace::composed`), projected the same way
  (`FaceTurn::run`), and the view answers the range the input method asks about from them
  (`EpisodeView::face_range_bounds`): its candidate window follows the clause being converted.

## The package

```toml
id = "tiny"
title = "A tiny episode"
version = "0.1.0"
entry = "room"
story = "story.ink.json"
hooks = ["narrate", "offer", "chose"]

[scenes.room]
file = "scenes/room.glb"
look = "dither"
```

[`libs/gpui/gpui-episode/tests/fixtures/tiny`](tests/fixtures/tiny) is a whole package (ours, CC0; it names its `.ink` source, which needs
`ink-source`). The ink tags the stage reads: `scene:`, `shot:`, `look:`, `play: <actor> <clip> [loop]`, `wake`,
`rest`, `lamp: <name> [off]`, `weather: <kind>`, `place: <actor> <mark> [seconds]`; the player reads `wait:`,
`hold:`, `card:`, `uncard` and `board: <name>` (the next choices go on that board); anything else is a cue for the
hooks. Seconds are finite and not negative (another word is no time, so the tag's default holds), and a larger number
than an hour is held to an hour. A story that goes round without a held line or a choice is an `EpisodeError`, not a
hang.

## Tests

```sh
cargo test --manifest-path libs/gpui/gpui-library/Cargo.toml -p vulpine-gpui-episode \
    --no-default-features --features ink-source --tests
```

`manifest` (the package rules), `story` (ink through bladeink) and `player` (the clock and the hooks, on
`RecordingHooks`). `stage` needs a Metal device, so it is ignored by default and run by name:

```sh
cargo test --manifest-path libs/gpui/gpui-library/Cargo.toml -p vulpine-gpui-episode --test stage -- --ignored
```

It checks that the stage comes to rest after every cue, whatever seconds the cue names. The view is not tested here
beyond its clocks (`--lib`): a host tests it in a window of its own.

## Why ink

Ink brings choices, gathers, visit counts, conditionals and variables, an editor authors already use (Inky) and a
Rust runtime that assumes no engine (bladeink). Yarn Spinner's Rust port is built around Bevy, and a hand-rolled
graph would need its own authoring format.

## License

MIT or Apache-2.0, at your choice ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).
