# vulpine-gpui-scene3d-scenes: the GPUI library's ready scenes

The GPUI library's ready scenes, each drawn on the kit's labeled 3D view (`vulpine_gpui_components::view3d::View3d`) and
woken only while it moves. A components-layer crate: it depends on the kit, the looks' passes, the engine and
vulpine-gpui-motion, and holds no vulpine type. macOS only, as the engine's Metal surface is; on every other target the
crate is empty.

| module | what it draws |
|---|---|
| `filaments` | the signal filaments: a voice as strands, on the kit's quality ladder and low-power rule |
| `strand_looks` | Signal Carrier and Signal Pelt, two styles on the filaments' link and ladder |
| `lattice` | the thinking lattice: a dot field lit the way the model is working |
| `life3d` | the living lattice: a 3D cellular automaton on a dot-matrix board |
| `chladni`, `stars`, `moments`, `spectro`, `ripple` | Chladni figures, a starfield, the moments tile, the spectrogram, the ripple field |

Callers name each as `vulpine_gpui_scene3d_scenes::<module>`.

## The lattice and the filaments

- **The model's work as a lattice** (`lattice`): `LatticeView::open(window, gpu, setup)` draws nodes on a
  jittered grid tied to their neighbors; `observe(Reading)` hands it what the window observed (the work: at rest,
  waiting on the model, a tool call, the reply; the turn's tool calls and reply bytes so far). The `Timeline` turns
  readings into what to draw (an amber sweep while the model is waited on, rings per tool call, token pulses at the
  reply's rate, a 1.2 s fade to rest) and answers `Wake::Idle` once rested, or after 30 s with no new reading, so a lost
  frame never keeps the GPU busy; `set_paused` keeps a hidden window's lattice still. It is drawn at `RESOLUTION` (half)
  of the drawable's size into a texture and blitted up (`Renderer::encode`; 1.0 draws it whole). The hashes are integers
  (PCG), so its captures hold across Metal GPUs. `render_offscreen` draws a `Drive` with no window (the gate's states),
  and `examples/lattice_bench.rs` reads its GPU time a frame from the driver's account
  (IOAccelerator by pid), full against half resolution. `lattice::snapshot()` counts the process's lattices from any
  thread.
- **Signal filaments** (`filaments`), on the kit's quality ladder: particles in curl noise
  held to a fox head's silhouette, drawn as lines into a fading trail and toned premultiplied over the view's ground.
  Three rungs (24,576 / 12,288 / 4,096 particles; the trail at full or half resolution; 2.0 / 1.0 / 0.5 ms).
  `FilamentsView::open(window, choice, look)` opens it transparent on its own device;
  `speak(Speech::Levels { ... } | Speech::Presence)` and `hush()` drive it from the window's thread; a
  `vulpine.level.v1` track (`Levels`) is numbers only. It grows 2.2 s when it opens, moves while the voice speaks and
  1.6 s after, then answers `Wake::Idle`; stopped by the low-power rule it steps nothing (a still at most) and looks
  again every 2 s only while the voice speaks; under Reduce Motion it draws one still.
  vulpine-gpui-surface's `surface3d::offscreen` draws any scene into a texture
  (`Gpu::headless_with(wish)`, `Offscreen::draw`, `read_rgba`: one target over many frames) for the gate's captures and
  the per-rung GPU times.

## Gates

The gates and their blessed sets: `libs/gpui/gpui-scene3d-scenes/tests/filaments_gate.rs`
(with the strand looks' `libs/gpui/gpui-scene3d-scenes/tests/strand_looks/gate.rs`),
`libs/gpui/gpui-scene3d-scenes/tests/lattice_gate.rs` and `libs/gpui/gpui-scene3d-scenes/tests/labels_gate.rs`, against
`tests/visual/<set>/metal-darwin`. The native gate runs them; each needs a Metal device and no window.

`libs/gpui/gpui-scene3d-scenes/tests/lattice_gate.rs` draws the thinking lattice's four states (at rest, waiting on the
model, a tool call, the reply) off screen at half resolution, on a wgpu device of its own, and holds them against
`libs/gpui/gpui-scene3d-scenes/tests/visual/lattice/metal-darwin` (suite `native-kit-lattice`); each working state must
also be brighter than the lattice at rest. A CAMetalLayer is not in GPUI's headless frame, so this is where the
lattice's pixels are read.

`libs/gpui/gpui-scene3d-scenes/tests/filaments_gate.rs` (on libs/gpui/gpui-gate, a dev-dependency) holds the signal
filaments off screen on a scripted clock, every rung of the quality ladder held under its GPU budget at a window's size
and at a showcase tile's (the frame's own timestamps; a device without them is BLOCKED), the rest rule, the low-power
rule and Reduce Motion's still on the scene, and its captures
(`libs/gpui/gpui-scene3d-scenes/tests/visual/filaments/metal-darwin`, each rung 1.5 s into the voice and the still), the
visual states `native/native-kit-filaments/*`.

`libs/gpui/gpui-scene3d-scenes/tests/labels_gate.rs` draws the kit's labels (`view3d::labels`) into a frame off screen,
over the thinking lattice at a tool call and on plates over a transparent frame, held against
`libs/gpui/gpui-scene3d-scenes/tests/visual/labels/metal-darwin` (the visual states `native/native-kit-labels/*`). Every
pixel outside the labels' boxes must be the scene's own, byte for byte (the pass loads the frame; a clear or a copy
fails it), a second frame of the same labels must rasterize and upload nothing and draw the same picture, and two label
passes on one device must compile the program once.

```sh
cargo test --release --manifest-path libs/gpui/gpui-scene3d-scenes/Cargo.toml --lib --test lattice_gate --test labels_gate
cargo test --release --manifest-path libs/gpui/gpui-scene3d-scenes/Cargo.toml --test filaments_gate
```

It builds and tests with plain cargo on macOS.

## Benches

`examples/lattice_bench.rs` (the lattice's GPU time, full against half resolution), `examples/life3d_bench.rs` and
`examples/strand_sheets` (`--features profile`).

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). A file whose technique came from elsewhere names its source in its
header. The Chladni grains (`src/chladni.rs`) follow cymatrox's grain dynamics
([YaogoGerard/cymatrox](https://github.com/YaogoGerard/cymatrox), MIT; notice in `LICENSE-cymatrox`).
