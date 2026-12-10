# vulpine-gpui-scene3d-gltf-vrm: the glTF and VRM loader of the GPUI library

The first loader crate of the renderers layer, on the core (`libs/gpui/gpui-scene3d`). Its scenes are behind its own
features: `meshy` (the Meshy scene) and `vrm-scene` (the VRM scene, with `vrm`). It holds no vulpine type;
omuzaki, which `vrm` and `vrm-scene` link, is MIT OR Apache-2.0.

## What is here

- `glb`: a bounded GLB reader: the default scene's nodes flattened into world-space triangles, metallic-roughness
  materials with KHR_materials_ior and KHR_materials_specular, the embedded images, and the model's skins, morph
  targets and clips as the core's `anim::Rig`. It refuses what it cannot read (Draco, meshopt, KTX2) with a hint and
  never crashes on a bad file.
- `registry`: registers the bounded GLB reader with the core's format registry. Meshy and `GltfAvatar` use this
  known-GLB route; VRM remains a separate importer and is not registered as plain GLB. Meshy's separate opt-in
  `Source::Registered` accepts caller-registered, stateful bytes-only converters to GLB and surfaces their findings; the
  [format baseline](../gpui-scene3d/FORMATS.md) distinguishes the tested native OBJ/FBX adapters from built-in formats.
- `avatar`: the avatar puppeting contract every avatar scene speaks, whatever the rig (`Command`, `Pick`, `Expression`,
  the gaze, the lips track, the mood, the director and the instinct; vulpine-gpui-components's `surface3d::avatar`,
  always on: no renderer in it), and a glTF model as a bring-your-own avatar (`GltfAvatar`, the core's `Avatar` trait):
  its clips played on the CPU (`advance`, `pose`), its morph targets set over them (named `"<node>:<index>"`: glTF names
  no target in a standard place), no gaze (a glTF has no look-at rig).
- `fixture` (feature `fixture`, and always in the tests): models authored in code (CC0: lit spheres, a rigged tail
  whose clips use every glTF interpolation and a morph) and the Khronos sample fox
  (`libs/gpui/gpui-scene3d-gltf-vrm/tests/fixtures/fox/Fox.glb`, CC0 model and CC-BY 4.0 rig, its `LICENSE.md` beside it).
- `vrm` (feature `vrm`): a VRM 1.0 file, else a 0.x one, imported by omuzaki's importers and prepared as a humanoid
  avatar, with the import's and the preparation's findings counted and in words (`finding_details`). Its meta comes with
  it in words (`vrm::Meta`: title, authors, the license as an SPDX or `LicenseRef-` id, who may use the avatar,
  commercial use, redistribution, modification, the credit line), so a window can show the license the VRM spec asks it
  to.
- `vrma`: a VRM animation (`.vrma`, `VRMC_vrm_animation-1.0`) read through the GLB reader: each humanoid bone's rotation
  retargeted into VRM's normalized space (the spec's rest-pose formula), the hips' motion as an offset from the clip's
  rest hips, and the expression nodes' weights; sampled into a caller's buffer with no allocation. No VRM type is
  needed. `fixture::vrma::idle_vrma` is a four-second CC0 idle loop authored in code. omuzaki is vendored with vulpine's
  patch at `libs/gpui/vendor/omuzaki` (the libraries' shared vendor folder; excluded from the workspace, so the
  library's lints never judge upstream code). Drawing the avatar (omuzaki's renderer, the rig's springs, the expression
  routes) is the VRM scene's, `vrm_scene` (below).
- `vrm_scene` (feature `vrm-scene`; vulpine-gpui-components's `surface3d::vrm`): a VRM character drawn by omuzaki's
  renderer on the engine's device, with MToon, GPU morph targets, the rig and the file's own spring bones, driven by the
  avatar contract's picks. Its tests run offscreen.
- `meshy` (feature `meshy`; vulpine-gpui-components's `surface3d::meshy`): a static or rigged glTF model, lit (GGX with
  the ior/specular mapping, `meshy/lit.wgsl`), drawn on the engine's device; `VULPINE_MESHY_GLB` names a local model for
  the ignored measurement (an operator step).

## What moved, and the old paths

The kit's re-exports at the old paths have ended; callers name this crate.

| was (in vulpine-gpui-components) | is | callers name |
|---|---|---|
| `surface3d::meshy::glb` (with `json`, `material` and `rig`) | `libs/gpui/gpui-scene3d-gltf-vrm/src/glb.rs` and `glb/` | `vulpine_gpui_scene3d_gltf_vrm::glb` |
| `surface3d::meshy::fixture` (with `rigged`) | `libs/gpui/gpui-scene3d-gltf-vrm/src/fixture.rs` and `fixture/` | `vulpine_gpui_scene3d_gltf_vrm::fixture` |
| the Khronos fox among the kit's test fixtures | `libs/gpui/gpui-scene3d-gltf-vrm/tests/fixtures/fox/` | (read through `fixture::FOX`) |
| the import half of `VrmModel::from_bytes` | `vrm::import` | `VrmModel::from_bytes` calls it |
| `surface3d::avatar` (merged) | `libs/gpui/gpui-scene3d-gltf-vrm/src/avatar.rs` and `avatar/` | `vulpine_gpui_scene3d_gltf_vrm::avatar` |
| `surface3d::vrm` | `libs/gpui/gpui-scene3d-gltf-vrm/src/vrm_scene.rs` and `vrm_scene/` | `vulpine_gpui_scene3d_gltf_vrm::vrm_scene` |
| `surface3d::meshy` | `libs/gpui/gpui-scene3d-gltf-vrm/src/meshy.rs` and `meshy/` | `vulpine_gpui_scene3d_gltf_vrm::meshy` |

## Run and test

- The Meshy and VRM scenes' GPU tests need their features (`--features meshy`, `--features vrm-scene`) and a Metal
  device; run cargo on a build host.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). The avatar's face director and instinct take only numbers and a
question set from [open-annie](https://github.com/rehan-remade/open-annie) (Apache-2.0, at commit 1a3aebfe32), and
`meshy/lit.wgsl` only the math of [nanoraster](https://github.com/taucad/nanoraster)'s shaders (Apache-2.0,
at commit e1fd0d1e86); no code of either is copied, so no
notice of theirs is carried. `src/vrm_scene/upload.rs` and `src/vrm_scene/stage.rs` are ported from omuzaki-stage
(MIT OR Apache-2.0): its notice is `LICENSE-omuzaki`.
