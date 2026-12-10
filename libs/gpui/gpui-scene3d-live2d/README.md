# vulpine-gpui-scene3d-live2d: the GPUI library's Live2D loader

A Live2D model and the 2D puppet as surface3d scenes, on the engine's Metal device (`vulpine_gpui_surface`) and woken
only while they move. A renderers-layer crate, beside the glTF/VRM loader whose avatar puppeting contract
(`vulpine_gpui_scene3d_gltf_vrm::avatar`) drives both. It depends on the engine, the renderers' core, the glTF/VRM
loader and vulpine-gpui-motion, and holds no vulpine type. macOS only, as the engine's Metal surface is; on every other
target the crate is empty.

Models are read with A.R.I.A's MIT model core (`aria-model-core`, `aria-core`; vendored at libs/gpui/vendor/aria). No
Cubism code is linked or vendored.

| module | what it does |
|---|---|
| (the crate root) | `Live2d`, a `.model3.json` model drawn as a scene, with its `Framing`, `Staging` and `Link` |
| `moc`, `model`, `extras` | the `.moc3` reader, the drawable model, and the model's expressions, physics and poses |
| `drive`, `life` | the avatar contract's picks on the model's parameters, and the model's own motions at rest |
| `fixture` | a CC0 fox model authored in code, for tests and the showcase's default |
| `vulpi`, `vulpi_art`, `vulpi_paint` | the vulpi face (the fox window's Avatar look), its art atlas and its paint |
| `puppet2d` | the 2D puppet: a rig of flat parts, and the fox built on it (the pixel fox's) |

These were `vulpine_gpui_components::surface3d::{live2d, puppet2d}`; callers name `vulpine_gpui_scene3d_live2d` and
`vulpine_gpui_scene3d_live2d::puppet2d`.

## Tests and examples

The unit tests draw headless on a Metal device and need no window. `examples/scene3d_stills.rs` writes the model stills
the A/B holds byte for byte; it is the whole renderers' A/B (the Live2D fox, Meshy and the Khronos fox) and lives here
because this is the one crate that sees both loaders; `examples/live2d_bench.rs` and `examples/vulpi_sheet.rs` need
`--features profile`.

```sh
cargo test --manifest-path libs/gpui/gpui-scene3d-live2d/Cargo.toml
cargo run --release --manifest-path libs/gpui/gpui-scene3d-live2d/Cargo.toml --example scene3d_stills
```

It builds and tests with plain cargo on macOS.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). A.R.I.A's model core (MIT, `LICENSE-aria`) is vendored and linked
by path. A file whose technique came from elsewhere names its source in its header.
