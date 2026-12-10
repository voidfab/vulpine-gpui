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

These were `vulpine_gpui_components::surface3d::<module>`; the paths keep their shape:
`vulpine_gpui_scene3d_scenes::<module>`.

## Gates

The gates and blessed sets moved with the scenes, unchanged: `libs/gpui/gpui-scene3d-scenes/tests/filaments_gate.rs`
(with the strand looks' `libs/gpui/gpui-scene3d-scenes/tests/strand_looks/gate.rs`),
`libs/gpui/gpui-scene3d-scenes/tests/lattice_gate.rs` and `libs/gpui/gpui-scene3d-scenes/tests/labels_gate.rs`, against
`tests/visual/<set>/metal-darwin`. The native gate runs them; each needs a Metal device and no window.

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
