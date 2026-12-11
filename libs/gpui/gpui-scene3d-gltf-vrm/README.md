# vulpine-gpui-scene3d-gltf-vrm: the glTF and VRM loader of the GPUI library

The first loader crate of the renderers layer, on the core (`libs/gpui/gpui-scene3d`). Its scenes are behind its own
features: `meshy` (a static or rigged glTF model, lit; named for Meshy, the text-to-3D service whose GLB exports it
was first built to show) and `vrm-scene` (the VRM scene, with `vrm`). It holds no vulpine type;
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
  the gaze, the lips track, the mood, the director and the instinct; always on: no renderer in it), and a glTF model as
  a bring-your-own avatar (`GltfAvatar`, the core's `Avatar` trait): its clips played on the CPU (`advance`, `pose`),
  its morph targets set over them (named `"<node>:<index>"`: glTF names no target in a standard place), no gaze (a glTF
  has no look-at rig).
- `fixture` (feature `fixture`, and always in the tests): models authored in code (CC0: lit spheres, a rigged tail whose
  clips use every glTF interpolation and a morph) and the Khronos sample fox
  (`libs/gpui/gpui-scene3d-gltf-vrm/tests/fixtures/fox/Fox.glb`, CC0 model and CC-BY 4.0 rig, its `LICENSE.md` beside
  it).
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
- `vrm_scene` (feature `vrm-scene`): a VRM character drawn by omuzaki's
  renderer on the engine's device, with MToon, GPU morph targets, the rig and the file's own spring bones, driven by the
  avatar contract's picks. Its tests run offscreen.
- `meshy` (feature `meshy`): a static or rigged glTF model, lit (GGX with
  the ior/specular mapping, `meshy/lit.wgsl`), drawn on the engine's device; `VULPINE_MESHY_GLB` names a local model for
  the ignored measurement (run by hand).

## The VRM and Meshy scenes

- **A VRM character** (`vrm_scene`, feature `vrm-scene`). A humanoid VRM, 1.0 or 0.x,
  read and prepared by omuzaki (`VrmModel::load`). It is drawn by omuzaki's renderer on the view's own device, with
  MToon, GPU morph targets, the rig and the file's own spring bones. The scene is built on the producer thread, and this
  crate's own frame loop (`vrm_scene/stage.rs`) stands in for omuzaki's stage.
  - omuzaki's fifteen crates are vendored at `libs/gpui/vendor/omuzaki/` (MIT OR Apache-2.0, unpublished; the README
    there gives the trim and every upstream file's sha256).
  - Typed picks drive the face: blink, happy and aa, and typed answers in Vulpine's decision.v1 shape (its `noul`
    values) through `picks_from_nouls`. Each eases in, is held, and eases out.
  - The scene rests at 0 frames once the picks settle, the stream stops and the springs have had 90 frames.
  - It also lets a typed-decision model (one that answers in the decision.v1 shape) drive the face:
    - every VRM preset an expression names (the five emotions, blink, the lip vowels aa, ih, ou, ee and oh) is bound
      to a custom channel of its own (`vrm/route.rs`), so it reaches the model whole; a model without the preset
      falls back to omuzaki's ARKit channels, and `ModelInfo::missing` names what reaches nothing;
    - the decision.v1 `choice` question `expression` (`vrm/mood.rs`): a guarded reply's probabilities become the emotion
      presets' weights (a floor of 0.15), held until the next reply. The driver is a trait, `ExpressionDriver`:
      `FakeStream` for the tests and a host's own client for a live model;
    - The mouth shapes play as a `LipTrack` on the lip presets (`vrm/lips.rs`; the cues come from
      a host's viseme track, timed by the segments when the host sends them);
  - No model client is linked. The decision wire the avatar speaks is the avatar
    contract's (`vulpine_gpui_scene3d_gltf_vrm::avatar::wire`: the decision.v1 request, answer and reply guard).
- **A static glTF model, lit** (`meshy`, feature `meshy`). Static GLB files drawn on the view's own device. The
  module is named for Meshy, a text-to-3D service whose GLB exports it was first built to show; it reads any GLB in
  its bounds. The reader is this crate's `glb`; image's PNG, JPEG and WebP decoders read the textures.
  - `glb::read` is a bounded GLB reader: the default scene flattened into world-space triangles, metallic-roughness
    materials with KHR_materials_ior, KHR_materials_specular and KHR_materials_emissive_strength. An absent extension
    draws its defaults (core glTF's look); a value out of range draws the default and a finding names it; a file that
    requires Draco, meshopt or KTX2 is refused with the recipe.
  - `residency::plan` bills each texture from its header (RGBA8 with mips) against a `TextureBudget` (256 MiB by
    default): `Policy::Downscale` halves the costliest until the total fits, `Policy::Refuse` refuses it; the report
    says which.
  - `meshy/lit.wgsl` is GGX with the ior/specular F0/F90 mapping after
    [nanoraster](https://github.com/taucad/nanoraster)'s shader.wgsl (Apache-2.0, at commit e1fd0d1e86; its three.js
    r184 routines MIT), a key light, a sky/ground ambient, PBR Neutral and 4x MSAA. `Materials::Core` draws the same
    model as core glTF, to compare.
  - `MeshyScene` reads and uploads on its first frame (the producer thread), draws once and rests; `Control::spin`
    plays one 4 s turn. `meshy::wish()` asks for TEXTURE_COMPRESSION_ASTC (granted on an M2 Max); the ASTC
    encode is not built yet.
  - The tests (`cargo test --manifest-path libs/gpui/gpui-scene3d-gltf-vrm/Cargo.toml --features meshy --lib meshy::`)
    draw models authored in code (`meshy::fixture`, CC0) on a
    headless Metal device and read pixel statistics back; `measure_local` reads `VULPINE_MESHY_GLB` (ignored; run
    by name).
  - The model's own clips. `glb::read` keeps a model's skins, morph targets and animation clips as an `anim::Rig`
    (`libs/gpui/gpui-scene3d-gltf-vrm/src/glb/rig.rs`, every count bounded; a clip it cannot keep is a finding and the
    others play, a rig it cannot keep draws the model flattened as before). `anim::Keys` samples STEP, LINEAR (rotations
    by the shortest slerp) and CUBICSPLINE (tangents scaled by the key interval), re-derived with
    [GitTurtle](https://github.com/FernandoX7/GitTurtle)'s evaluator (MIT) as the code reference and held by
    `libs/gpui/gpui-scene3d-gltf-vrm/src/anim_tests.rs` to
    [caixa-bevy-animation](https://github.com/pleme-io/caixa-bevy-animation)'s `gltf_curves.rs` formulas. The scene
    poses on its producer thread: morph deltas, then `world(joint) * inverseBind` skinning on the CPU, the posed
    vertices written into the vertex buffer only on a frame whose clip time moved. The first clip plays once on load and
    rests; `Control::play(Playback::Loop | Once)`, `pause` and `set_clip` drive it, and `Control::load` swaps the model.
    The rigged fixtures are `fixture::tail()` (code, CC0: every interpolation, a morph target) and `fixture::FOX`, the
    Khronos sample fox (`libs/gpui/gpui-scene3d-gltf-vrm/tests/fixtures/fox/Fox.glb`, CC0 model and CC-BY 4.0 rig, its
    LICENSE.md beside it).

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
