# Scene3d format and fixture baseline

This is a scoped inventory of what the two loader crates here read, not a claim that every file of a format works.
Registration selects a loader; it is not evidence of decoding, fidelity, or pixels. The core's `FormatRegistry` lets a
consumer register its own typed handlers. The built-in GLB reader registry has **GLB only**. The Meshy and glTF avatar
entrypoints use that handler for their GLB inputs. Meshy also accepts explicitly named bytes and a consumer-supplied
registry of GLB-normalizing handlers (including stateful closures); conversion findings appear in the model report.
This is an opt-in route, not automatic format discovery: a consumer that converts another format to GLB registers its
own handler, which receives bytes rather than a filesystem path; in-process handlers are not sandboxed.

| Format | Reader / renderer here | Fidelity and boundaries |
|---|---|---|
| Binary glTF (`.glb`) | Bounded reader registered as `glb` (`vulpine-gpui-scene3d-gltf-vrm`); Meshy prepares and draws it. Its avatar adapter exposes rig, morphs and clips. | Embedded images and metallic-roughness materials; required Draco, meshopt, KTX2/BasisU and quantization are refused. Not every optional extension is reproduced. |
| VRM (`.vrm`) | Separate feature-gated VRM importer and VRM scene; **not** registered as generic GLB, which would discard avatar semantics. | Import and preparation report findings and licensing metadata. |
| Live2D and the 2D puppet | `vulpine-gpui-scene3d-live2d`, on the core's `Puppet2d` trait. | See that crate's README. |
| Text glTF (`.gltf`), OBJ, FBX, Blender, USD / USDZ, STL, MMD, Gaussian splats | No loader here. | A consumer may register a converter to GLB of its own; do not infer support from this table. |

## Fixture evidence

- The [Khronos fox](../gpui-scene3d-gltf-vrm/tests/fixtures/fox/LICENSE.md) is an unmodified redistributable GLB:
  model CC0, rig and animation CC-BY 4.0. The registry test selects and loads it; the Meshy headless Metal test draws
  non-ground pixels and checks the rig and all three clip names. This is not a screenshot-baseline comparison or proof
  of every material, animation frame, device, or platform.
- The GLB reader's code-authored sphere and tail fixtures exercise materials, textures, rigs, morphs and clips in
  existing tests.
