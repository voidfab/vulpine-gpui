# vulpine-gpui-scene3d-three: three-rs scenes for the GPUI library

A member of the renderers layer: scenes drawn by [three-rs](https://github.com/voidfab/three-rs) (Tom O'Neill's Rust
port of three.js, MIT; pinned to the fork at `a6425ff3`) on the engine's `surface3d` (`vulpine-gpui-surface`, feature
`metal`). It holds no vulpine type and depends on the engine only, so a consumer above it (the looks, the
components, a window) may link it. The whole crate is macOS-only today: on any other target it is an empty library.

It was lifted from a spike, the first three-rs render; the showcase now depends on this crate.

## What is here

- `Kind`, `Counters`, `Pick`, `three_scene` and the scenes behind them (`stream.rs`, feature `three`): the plain lit
  mesh, the morph-target face and RobotExpressive with its expression stream, as the spike drew them.
- `animation`: the bounded clip plan the robot's stream follows (no three-rs type; always built).
- `demo::beat` and `demo::transport`: a beat clock (bars, beats, sixteenths at a tempo) and a transport (play, pause,
  restart over a length; 0 frames at rest) for any scripted scene. Always built, no GPU type, no piece in them.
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
- `cargo test --manifest-path libs/gpui/gpui-scene3d-three/Cargo.toml --features demo` adds FOXFIRE's contract; with
  `--test demo_stage -- --ignored --nocapture` it draws every part on a Metal device: lit pixels, no
  validation error, the same frame for the same time, and each part's cost per frame. It reads no environment.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
