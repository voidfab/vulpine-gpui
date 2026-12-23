# Changes

What is new for someone who uses the library, and what to change when you update. The crates carry no released version
yet, so each entry is one update of this repository.

## December 2026, second update

**A new crate.** vulpine-gpui-episode plays short branching episodes from a folder of data: a manifest, an ink story and
glTF scenes.

**New in the crates**

- vulpine-gpui-charts: live lines, waterfalls, meters, flow and force graphs, contour lines, a vector map, replay and a
  chart lint.
- vulpine-gpui-looks: planet, pond, ridgeline and glass-slab passes, dither fields, dot lettering and one grade for a
  whole scene.
- vulpine-gpui-motion: scenes written as data, layer tilt, a reticle, callouts, moving plots, text effects, water and
  koi.
- vulpine-gpui-components: diagrams, a drawing pen, a spectrum, a frosted lens, a reveal planner, dot switches, state
  tiles and a live plan card.
- vulpine-gpui-orb-styles: Petal Halo, Liquid and Wave Silk.
- vulpine-gpui-scene3d-three: a live GPUI view on a mesh you can click into, and a gallery of ported three.js pages.
- vulpine-gpui-surface: video clips as a source, looks drawn over them, glass optics and an encoded extended-range color
  output.

**Before you update**

- The lens flare's prescriptions changed. `tessar-100mm-f4.5` is now `tessar-100mm-f5.6`, the Sonnar's and the Nikkor's
  `Lens::name` strings changed, the semi-aperture column holds half widths (the old files held full diameters), and so
  every baked flare looks different: take new baselines.
- The GPUI pin moved. Copy the `[patch.crates-io]` table from the [README](README.md) into your workspace root again.
- The three-rs pin moved too. If you name three-rs yourself, use the revision in
  `libs/gpui/gpui-scene3d-three/Cargo.toml`.
- These public structs have new fields, so code that builds them field by field must set them:
  vulpine-gpui-cards' `CardLook` and `PanelTokens` (`colormap`) and its stage's `Placed` (`highlight`, `values`);
  vulpine-gpui-charts' `Budget` and `Legs` (`words`); vulpine-gpui-cues' `Layer` (`contour`, `grain`, `pulse`) and
  `Recipe` (`trim_db`); vulpine-gpui-orb-styles' `FaceInputs` (`tools`).
- An exhaustive `match` needs the new variants `OutputColor::EdrEncoded` (vulpine-gpui-surface) and `Shot::Reflected`
  (vulpine-gpui-cards' stage).
- `STYLES` (vulpine-gpui-orb-styles) holds 33 styles, up from 30.
- vulpine-gpui-motion's license expression is now `(MIT OR Apache-2.0) AND Apache-2.0`: its water, koi and ghost pointer
  are ported from Apache-2.0 code.
