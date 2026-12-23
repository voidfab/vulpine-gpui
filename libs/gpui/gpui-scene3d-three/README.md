# vulpine-gpui-scene3d-three: three-rs scenes for the GPUI library

A member of the renderers layer: scenes drawn by [three-rs](https://github.com/voidfab/three-rs) (Tom O'Neill's Rust
port of three.js, MIT; pinned to the fork at `8c0c28e5`) on the engine's `surface3d` (`vulpine-gpui-surface`, feature
`metal`). It holds no vulpine type and depends on the engine only, so a consumer above it (the looks, the
components, a window) may link it. The whole crate is macOS-only today: on any other target it is an empty library.



## What is here

- `Kind`, `Counters`, `Pick`, `three_scene` and the scenes behind them (`stream.rs`, feature `three`): the plain lit
  mesh, the morph-target face and RobotExpressive with its expression stream.
- `animation`: the bounded clip plan the robot's stream follows (no three-rs type; always built).
- `demo::beat` and `demo::transport`: a beat clock (bars, beats, sixteenths at a tempo) and a transport (play, pause,
  restart over a length; 0 frames at rest) for any scripted scene. Always built, no GPU type, no piece in them.
- `panel`: a live GPUI subtree as a texture on any mesh, with the pointer routed back. The always-built part has no
  GPU type: `panel_point` (a hit's mesh UV to a point in the panel), `PanelRoute` (scene pointer events to the
  panel's own: enter and leave once, a press held by the panel until it is released, the wheel) and `PanelLink` (the
  two threads' mailbox: pointers one way, newest frame the other). Behind feature `panel`: `PanelTexture` (a
  frame's rows into a three-rs texture, sRGB and mipmapped), `pick` (a screen point to a hit through three-rs's
  raycaster), `platform_input` and `dispatch` (a panel event into the panel's own GPUI window), and `panel_stage`, a
  ready scene: the panel on a quad or a curved screen, a floor grid, a camera to place, `route` and `locate`. The
  panel's window never reaches the screen; its pixels come from GPUI's Metal renderer, read back, so a frame costs a
  draw, a read-back and an upload. A test window reads back through the gate's `capture`; a shipped one through
  feature `panel-live`: `read` (the window drawn and its frame read back) and `PanelHost` (GPUI's half of the round
  trip: the routed pointer dispatched, the frame read and sent, a key handed on while the panel holds the keyboard,
  each frame's cost kept), on the gpui-fast fork's `offscreen-image` feature (tag `vulpine-0.1.17-8` and later). On a
  Mac the host app also turns on `gpui-fast-macos/offscreen-image`, where the window's real read-back lives. A panel
  that changes on its own (a clock, a log a task fills, a text field's caret) is a `PanelWindow` (also `panel-live`):
  it listens to its window (the fork's `Window::on_invalidate`, tag `vulpine-0.1.17-9`), so any notify in it draws the
  window and sends its frame to the scene on GPUI's next turn, one draw however many notifies came in that turn, and a
  turn a pointer or key already drew is skipped (`PanelHost::frames` moved); nothing changes, nothing is drawn. Its
  root view (and any entity named with `watch`) is also watched, and its notify draws with the turn's own effects.
  Its host's pump draws with that same one draw, so a click whose handler notifies the page reads it back once, not
  twice. With `PanelHost::set_moves_draw_on_notify(true)` a pump of moves alone (no button held) dispatches them and
  draws nothing itself: GPUI's hover notifies the view it repaints, which the `PanelWindow` draws, so a pointer held
  on one row reads nothing back. `PanelWindow::resize` changes the window's size in place and sends no frame until
  the window has it. `PanelWindow::open_on` (and `options_on`) opens the window on a named display, so it draws and
  reads back at that display's scale: a host passes the display its own window is on (with none, the primary
  display's). `PanelHost::pumps` keeps each pump's cost (0 for the draw when it drew nothing or left it to the
  turn's one draw).
  `PanelRoute` and `PanelLink` also say who holds the keyboard: a press on the panel takes it, a press off it or Esc
  gives it back, and `PanelStage` draws a focus ring round the panel while it holds it. The host offers keys from a
  keystroke interceptor, which runs before the window's own key bindings; a key no binding takes types its character
  into the panel's focused text input. IME composition is the OS's text input, so the host registers `PanelIme`
  (`PanelWindow::ime`) as its own window's input handler while the panel holds the keyboard, and it hands each call to
  the panel's focused input (the fork's `Window::with_input_handler`). A panel window is never the active window, so
  GPUI sends it no blur and a blinking caret keeps blinking after Esc (two draws a second, the caret itself never
  shown): set the steady caret (`CursorBlink::steady()`) for panel windows.
  `PanelStage::with_input` takes a `surface3d` view's routed pointer at each frame, and `PanelShape::surface` gives a
  window point's world point and normal on the mesh.
- `point_sprites` (feature `three`): `RoundPoints`, a point cloud as one instanced draw: one quad a point, round with a
  soft edge at any size, each `RoundPoint` with its own place, size and linear color. A new cloud is one upload into the
  texture it has, so a moving one builds nothing after its first frame.
- `gallery`: the three-rs parity gallery, one scene per entry of `ENTRIES`, keyed by the page's three.js name (`find`).
  Each scene (`ParityScene`, feature `gallery`) is the fork's own port of the page (`three-rs-pages`: its `init`,
  `animate` and `resize`) built on the view's device through `three_rs::renderer::adopt_device`. A scene plays for
  `PLAY_S` (8 s) after it opens or restarts and then rests on its last frame (`Wake::Idle`). A page that reads
  three.js's textures or models needs a three.js checkout named by the host (`open(.., Some(root), ..)`); three's
  assets are never redistributed here.
  The 94 scenes are held three ways, and each entry's `grade` says which:
  - 61 are graded against three.js's own reference picture by three's e2e comparator: 58 on Metal, and 3
    (`webgl_loader_texture_hdr`, `webgl_loader_texture_exr`, `webgl_loader_texture_ultrahdr`) in the fork's WebGL
    column.
  - 24 are graded locally. three.js's own frame misses its reference on the grading Mac, so the port's frame is held
    to three's own frame there, by the same comparator and limit: 21 on the full frame, 3 on the canvas alone
    (`webgpu_loader_texture_ktx2`, `webgpu_rendertarget_2d_array_3d`, `webgpu_compute_reduce`). None is
    graded against three's reference.
  - 9 have no three.js page to be graded against, so their frame is ungraded and tests hold what they draw:
    `gltf_authored_shot`, `gltf_pointer_dusk`, `video_curved_screen`, `basic_env_glass`, `glass_panes_overlap`,
    `msaa_pass_panels`, `dashed_fat_lines`, `hairline_dashes` and `hud_chrome`.

  A test holds every entry to a page the pinned `three-rs-pages` builds, with the same assets flag.
- Behind the `demo` feature, off by default: FOXFIRE, a scripted demoscene piece (below). The showcase turns it on.

## FOXFIRE

A demo in the demoscene sense: eleven parts cut to the bar of its own track, 84 bars at 125 BPM (2 min 41 s), in two
colors (Vulpi blue and fox orange) with cream for light. The showcase's `foxfire` tile plays it.

| Part | Bars | What it is |
| --- | --- | --- |
| boot | 4 | dot-matrix lines type on over a lattice and embers |
| signal | 8 | 2,200 instanced dots: a rippling sphere, then a torus, then a waving plane |
| tunnel | 8 | the polar tunnel, its wall a lattice of dots a wave travels down |
| glenz | 8 | additive glenz solids bouncing on the beat over a checker floor |
| rotozoom | 8 | a plane of fox heads turned and zoomed over a plasma |
| twister | 8 | three twisted bars over raster bars |
| foxfire | 12 | the breakdown: a wire landscape under curtains of light, the fox rising in the sky |
| metaballs | 8 | five sphere-traced blobs, chromed |
| constellation | 8 | 1,800 dots in a storm that settles into the fox |
| greets | 8 | a sine scroller in dot matrix, mirrored in the floor |
| end | 4 | the title card |

- `beat` is the clock (bars, beats, sixteenths) and `timeline` the script: `cue(t)` says which part, how far in, how
  hard the drums just hit, the cut's flash and the ends' fades. Every frame is a pure function of its time, so frame N
  is the same picture on every run.
- `music` is the track: an original piece written as patterns and rendered by a small synth (kick, snare, hats, a
  filtered bass, an arpeggio, a lead, a pad, an echo), with no samples and no module file. The timeline reads the
  same patterns for its kick and snare cues, so the picture and the sound cannot drift. `Track::wav()` is the file a
  film is muxed with.
- `font` is a 5 by 7 dot font drawn here and the atlas the shaders read; `fox` is the fox head the shaders draw, on
  the CPU, for the constellation.
- `transport` is play, pause and restart. A transport that is not playing answers `Wake::Idle`: 0 frames at rest.
  `poster()` rests on the title card until it is played, and Reduce Motion holds that card (play, restart and seek
  do nothing). Its clock is the frames it is asked for: a hidden window draws none, so the piece picks up where it
  was last seen. `timeline::transport()` is the one for this piece.
- `stage` (feature `three`) is three-rs: a scene and a camera for each part, one scene pass pointed at the cue's
  part, a bloom, and one WGSL composite as the pipeline's output (a color split the snare kicks, a five-bit ordered
  dither, scanlines, a vignette, the flash and the fades). The parts' shaders are `src/demo/shaders/*.wgsl`.
- `scene` (feature `three`) is `DemoScene`, the `Scene3d` a window draws at the transport's time; a film draws the
  stage itself, frame by frame.

Everything in it was written here; nothing is ported or sampled. The references read (Second Reality and
others) informed which effects a demo has, not their code.

The window plays silent: the showcase has no audio output, so the track is in the film only.

## Run and test

- `cargo test --manifest-path libs/gpui/gpui-scene3d-three/Cargo.toml` works as for every member: Cargo finds the
  library root from here.
- A host films each gallery scene through `ParityScene::render` and `ParityScene::pixels` (the canvas read back),
  a still at a pixel ratio of 2 through `ParityScene::set_pixel_ratio`; three-rs itself reads `THREE_JS_DIR` for the
  pages that need assets.
- `cargo test --manifest-path libs/gpui/gpui-scene3d-three/Cargo.toml --features demo` adds FOXFIRE's contract; with
  `--test demo_stage -- --ignored --nocapture` it draws every part on a Metal device: lit pixels, no
  validation error, the same frame for the same time, and each part's cost per frame. It reads no environment.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). The morph-target box in `src/stream.rs` is three.js's
`webgpu_morphtargets` geometry as three-rs ports it; both notices are beside the crate (`LICENSE-threejs`,
`LICENSE-three-rs`).
