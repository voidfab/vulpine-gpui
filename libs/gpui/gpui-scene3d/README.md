# vulpine-gpui-scene3d: the renderers layer's core of the GPUI library

What every model the library draws is posed and framed by, whatever file it came from. It is the core of the library's second layer,
the renderers: it sits on nothing (no dependency, no GPU, no window) and under the format loaders, one crate per
family, each turned on by its consumer's feature. It holds no vulpine type. Its first
modules were moved out of vulpine-gpui-components with no visible change.

## What is here

Every module builds on every target (macOS, the iOS simulator, wasm):

- `anim`: a model's own rig on the CPU: the node hierarchy, skins, morph targets and animation clips the asset
  already has, sampled at any time and applied to its vertices (glTF 2.0's order), bounded per model and per frame.
  `Pose::weights_mut` lets a director's morph weight sit over the clip's.
- `camera`: the camera's framing: `vertical_fov` keeps the reference horizontal field on a narrow view, and
  `centering_pan` slides a camera until a subject's drawn extent sits on the view's center.
- `avatar`: the bring-your-own avatar. One trait, `Avatar` (load, clips, play, morphs, set a morph, aim the gaze),
  that every loader's avatar implements, and `drive`, the director's side: a frame's named weights and gaze laid onto
  any avatar, with the names it has no morph for said back.
- `registry`: explicit, case-insensitive extension-to-handler registration; duplicate and malformed keys are refused.
  The consumer chooses the handler type; selecting one neither validates a file nor guarantees its fidelity.
- `puppet`: the 2D puppet. One trait, `Puppet2d` (parameters with ranges and rest values, set by id), and
  `drive_params`. The library defines the trait and nothing behind it: a Live2D model is drawn by an app-edge
  adapter that implements it, because the Cubism runtime is proprietary and never enters the library. vulpine-gpui-components's
  puppet2d fox implements it (`impl Puppet2d for &Link`).

## The loaders

The [format and fixture baseline](FORMATS.md) says what each loader reads and what its fixtures prove.

- `libs/gpui/gpui-scene3d-gltf-vrm`: glTF and VRM. The bounded GLB reader, a glTF model as an `Avatar`, the
  code-authored fixtures and the Khronos fox, and the VRM import through omuzaki's vendored crates (feature `vrm`).

## What moved, and the old paths

Callers name this crate:

| was (vulpine-gpui-components's module) | is | callers name |
|---|---|---|
| `surface3d::meshy::anim` (with `keys` and `math`) | `libs/gpui/gpui-scene3d/src/anim.rs` and `anim/` | `vulpine_gpui_scene3d::anim` |
| `surface3d::framing` | `libs/gpui/gpui-scene3d/src/camera.rs` | `vulpine_gpui_scene3d::camera` |

The rig's tests read glTF files, so they moved to the glTF loader (`libs/gpui/gpui-scene3d-gltf-vrm/src/anim_tests.rs`).
Lights and shadows have no CPU module to move yet: the lit glTF path's key light lives in the Meshy scene's camera
uniform and its WGSL, and the shadows in the kiss3d copy the file pane's viewer links; both stay where they are.

## Run and test

```
cargo test --manifest-path libs/gpui/gpui-scene3d/Cargo.toml
```

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). Code ported from other projects keeps its notice beside the crate
(`LICENSE-threers`).
