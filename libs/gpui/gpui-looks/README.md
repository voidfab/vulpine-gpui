# vulpine-gpui-looks: the looks layer of the GPUI library

The proven shader looks as one library crate: dither, ASCII, CRT, dot matrix, pixel and wide-gamut HDR, with bloom,
foil, palettes and LUTs beside them. They apply over a surface3d frame (the post passes) or over any GPUI subtree (the
effect). The crate is the library's third layer: it builds on the engine (`libs/gpui/gpui-surface`) and vulpine-gpui-motion
and sits under the components (`libs/gpui/gpui-components`). It holds no vulpine type. It
was moved out of vulpine-gpui-components with no visible change.

## What is here

On every target (macOS, the iOS simulator, wasm):

- `color`: OKLab and OKLCh, CSS Color 4's P3 gamut map, the sRGB transfer, theme tokens in `oklch(...)`.
- `crt`: the CRT and display-emulation family's rules. `Beam` is Timothy Lottes's CRT filter (public domain) as
  [WickedEngine](https://github.com/turanszkij/WickedEngine) carries it (MIT, `crt_screenCS.hlsl:19-161`): the picture
  read at an emulated line count (160, 240, 320), the nearest three lines by a Gaussian down the screen, three or five
  texels by a Gaussian across, mixed in linear light, a slanted shadow mask on or off. `Classic` is `effect::Crt`'s flat
  look with that look's numbers, for a side by side inside a frame. `Feed` is a broadcast that drops sync on a fixed
  schedule (three ticks a second, a share of them drop, never more) and a VHS tape (still). The WGSL cites the source
  line by line; `Beam::flat` is the pass's CPU twin.
- `glow`: the hue-preserving resolve of additive strand sums, after gpui-maps' arc glow (`arc_glow.wgsl:31-43`,
  `arcs.rs:130-143`; MIT OR Apache-2.0, taken under MIT): the sum scaled by `t(m) / m`, `m` its brightest channel and
  `t(x) = 1 - exp(-k x)`, then a share `d` of the per-channel curve, so a dense bundle brightens in its own hue and a
  lone faint strand is unchanged to first order. The glow is the default; `Resolve::Clip`, the cut at white, stays a
  choice. The registry lists it as `glow` (a generator: the Look lab's Glow strands subject). The WGSL is
  `wgsl::GLOW_FN` (`glow_hue`, `glow_resolve`), binding nothing, so a one-pass shader calls it in place of its clamp
  (vulpine-gpui-orb-styles' Scope carries a held copy; the kit's signal filaments take it as `FilamentScene::glow`).
- `dither`: the dither look's rules (ordered Bayer thresholds, blue noise, OKLab palettes, crisp text).
- `dither_family`: the dither family side by side: Bayer 2/4/8 and blue noise as `dither` has them, a clustered-dot
  halftone on a 45° screen (an 8x8 tile ranked by the cosine, or round, spot function) and Atkinson's error diffusion,
  whose CPU twin gathers in the order the GPU's wavefront does. `passes::dither_sheet` shows them.
- `[diorama](https://github.com/sloemo01/diorama)`: diorama's printed-sticker post (`templates/post.js`, MIT, © 2026
  Nehal Kanak; the license is in `wgsl/diorama_pass.wgsl`): coverage disc, grade, ink contour, edge-gated Bayer 8, a
  weighted 64-color snap (a fox palette made here, or diorama's own) and a dissolving rim. `passes::diorama_pass` draws
  it.
- `echo`: one-tap video feedback's rules: the soft rail (untouched under `h/2`, then `h - h*h/(4x)`, never reaching the
  headroom), the texel-to-previous map (`Affine2`), the hue turn, the gain about mid-gray past unity, the settle bound
  behind `Echo::settled`, a voice drive (`EchoDrive`) and the loop's CPU twin (`Twin`). Technique after lightherder's
  feedback shader, re-derived from its formulas (it has no license; no code taken). `passes::echo` draws it.
- `exposure`: auto exposure's rules, after kajiya (MIT OR Apache-2.0, taken under MIT; the license is in
  `LICENSE-kajiya`): a histogram of log2 luminance with the darkest and brightest tenths clipped (`clipped_mean_log2`,
  kajiya's `read_back_histogram`), an exposure a share of the way to a key within a range, the eye's fast and slow
  filters (`Eye`) that snap to the target within 0.02 EV and then hold (0 frames at rest), and a highlight shoulder for
  a brightened picture. The pyramid's layout and every GPU stage's CPU twin (`pyramid`, `histogram`, `expose`) are here,
  so the passes' tests hold the GPU to them.
- `edr`: brighter than UI white (BT.2390's roll-off into the screen's EDR headroom, keep white, PQ).
- `lut` and `palette`: 3D lookup tables (`.cube`) and the palette, posterize, colormap and duotone looks baked into
  them.
- `palette_roles`: any palette as three roles (its darkest color, its most chromatic middle color, its lightest) and six
  operations on them. It is the CPU twin of the registry's WGSL prelude, so the tests hold both.
- `relief`: an outline inflated into a plush relief, after bot-avatars (MIT, © 2026 Jakub Antalik;
  `LICENSE-bot-avatars`): its coverage on a grid, a pillow height field (the torsion function, so lobes are domes and
  two lobes meet in a soft valley), its normals with the silhouette turned to graze and a horizon occlusion, built once;
  a 64 x 64 matcap (plastic, or Opal's sheen) lit again only when the light moves, and a lookup a texel. The kit's
  `relief_badge` wears it as the Vulpi Mark's plush face.
- `registry`: every look by name (see below).
- `wgsl`: the passes' WGSL, one file each under `libs/gpui/gpui-looks/src/wgsl/`. `BAYER` (`wgsl/bayer.wgsl`) is the one
  ordered-dither rank, `bayer(x, y, k)` (closed form, the 2^k x 2^k matrix) and `bayer_unit(cell, k)`, the WGSL twin of
  `dither::bayer`; the dither, dither sheet, palette and diorama passes are concatenated after it, and the PS1 scene and
  the ribbon example put it in front of theirs.
- `light`: light on one element: its lit marks as emitters (bars, discs, arc bands) whose Gaussian blur the GPU sums in
  closed form per pixel, a two-lobe bloom, a raster through the glow and a phosphor trail on the element's clock. The
  Metal shader is `libs/gpui/gpui-looks/src/msl/light.metal` and `Light::radiance` its CPU twin; the painter that draws
  it in GPUI's pass is the kit's (`vulpine_gpui_components::light`, on the in-frame GPU painter), so this crate takes no
  renderer dependency.
- `effect` (feature `effect`): a look over any GPUI subtree (ASCII, CRT, dither). The gpui-fast fork's renderer commit
  (gpui-fast-apple's feature `vulpine-effect`) draws it, and its motion rests at 0 frames on vulpine-gpui-motion.
- `generating` (feature `generating`): a loader that becomes the picture, after img-fx (MIT, © 2026 Jakub Antalik;
  `LICENSE-img-fx`). A `Card` per picture draws a pixel mosaic of one of img-fx's 26 color fields (the field on the CPU,
  one evaluation a cell; each cell two GPUI quads) while the picture loads; when it arrives the mosaic takes the
  picture's colors (`palette_from_image`: the slots by luminance rank, the 5th to 95th percentile) and resolves into it
  through a mask read from the live field (`cellfx::alpha`), chunky blocks dropping away in a `cellfx::Spread::Shuffle`
  order. At progress 1 the card is the picture pixel for pixel (`compose`, the CPU twin, holds it), and it asks for no
  frame at rest; Reduce Motion is a still and a plain fade. `view::generating` is the element; the presets are Chromium
  Flow, Nebula and Gradient Sweep, dark and light.

On macOS, with the `passes` feature:

- `passes`: the post passes over a surface3d frame: `dither_pass`, `glyphs` (ASCII cells), `dotmatrix`, `pixel`,
  `edr_pass`, `bloom`, `foil`, `palette_pass` and `crt_pass`. Each wraps any `Scene3d` and rests with its scene.
- `passes::crt_pass`: a scene through one `crt::Screen` (a tube under a feed), or through up to eight side by side
  (`Sheet`): the scene draws once at a panel's size, so words keep their size. A feed that drops sync answers a frame
  only while a drop plays and a timer (`Wake::At`) for the next one, so the frame counter stands still between drops;
  under Reduce Motion it is a still. The registry's `crt-beam` style is its schema.
- `passes::glow`: an additive scene summed One/One into an `Rgba16Float` accumulate target and resolved onto the
  drawable, cut at white or hue-kept (`GlowControl`); `Strands` and `MANY` are the many-line look it is judged on.
  `examples/glow_cost.rs` (feature `profile`) times it.
- `passes::echo`: the echo behind any scene's own frame. A window opts in by wrapping its scene in `EchoPass` with an
  `EchoSource`; while it runs the scene draws into a seed texture and one pass writes the next loop frame (two
  `Rgba16Float` textures, swapped) and the drawable. Once the source is at zero gain the pass lets go of its textures
  and the scene draws straight onto the drawable: 0 frames at rest. The orb window wears it (Labs, Look → Motion).
- `passes::spd`: a picture's log2 luminance averaged down to 1 x 1 by one compute dispatch, every level in one storage
  buffer: a 64 x 64 tile per workgroup of 256, the last workgroup (a global counter) reducing the tiles' means, after
  webgpu-spd and the FidelityFX single pass downsampler (both MIT; `LICENSE-webgpu-spd`).
- `passes::exposure`: auto exposure over any scene. A window wraps its scene in `ExposurePass` with an
  `ExposureControl`; the scene draws into a seed, its measure (`spd`, a histogram of one level, a copy of the bins) goes
  in the pass's own submission, and one full-screen pass shows the seed exposed. A rest waits for its own measure, so an
  hour changed in a still scene's last frame is still adapted to; under Reduce Motion each exposure lands at once.
- `passes::shaders`: the timed shader cache every pass compiles through.
- `passes::offscreen`: one frame of a scene drawn off screen into a readable picture. The tests and the gates use it.
- `passes::edr_orbs` and `passes::test_card`: the scenes the HDR and palette looks are judged on.

vulpine-gpui-components does not re-export these modules: a caller names `vulpine_gpui_looks`
(`vulpine_gpui_looks::passes::*` for the passes). Two
things stay in the kit because they need the kit's own code. The screen's live headroom read
(`vulpine_gpui_components::edr::screen_headroom`) uses the kit's AppKit helper. The pixel look's tests over the 2D fox
(`libs/gpui/gpui-looks/src/passes/pixel_fox_tests.rs`) and its profile cases (`vulpine_gpui_gate::pixel_bench`,
libs/gpui/gpui-gate) use the kit's puppet2d renderer.

## The registry

A `LookStyle` is one look on one surface. It has the same shape as `libs/gpui/gpui-orb-styles`' registry, so a picker, a reel or
the model lists looks the way it lists orbs. Each style has:

- an id (`dither`, `crt-subtree`), a label and a one-line note;
- a family (`Family::TOP` is the six favorites) and a surface (`Frame` for a post pass, `Subtree` for the effect);
- the pass's WGSL (none for a subtree look, which the renderer patch draws in Metal);
- a schema of numbers (`ParamDef`: key, label, range, step, default) and choices (`ChoiceDef`: the code's own words);
- presets that name values by key.

The defaults and presets are the code's own. The tests hold each one to the Rust value it names: `effect::Ascii::VIGIL`
and `TERMINAL`, `effect::Crt::DEFAULT`, `dither::Dither::new()`, `bloom::Settings::default()`, the enums' `ALL` lists.

`LookStyle::wgsl()` returns the whole shader: the palette-role prelude (`libs/gpui/gpui-looks/src/wgsl/palette_roles.wgsl`),
then the pass's source with its placeholders filled. A test parses and validates every one with naga, on every target.
The prelude defines `Pal3 { dark, mid, light }` and the roles `pal_at_luma`, `pal_lift`, `pal_lower`, `pal_vivid`,
`pal_hue_turn` and `pal_loop3`, all in OKLab. It binds no resource, so it goes before any shader. A look that takes a
palette's three roles as uniforms then works with any palette: the fox, Nord or the Game Boy's greens. The role names
follow @arraypress/shaders' palette helpers (MIT); the math is written here.

The passes still compile their own source without the prelude, exactly as before (the byte-identical proof below).
A new look that wants palette roles compiles `LookStyle::wgsl()`.

**vulpine-gpui-orb-styles stays a sibling.** It is a registry of voice-orb fragments driven by two voice signals and a
vulpine-gpui-motion driver, with no GPUI and no surface3d. Merging it here would make every orb consumer link gpui. The two
registries share a shape, not a crate.

## Build and test

A member of the library workspace (`libs/gpui/gpui-library`), on the GPUI toolchain (1.98.1), on macOS:

- The passes' GPU tests draw on a headless Metal device.

## A palette from one color

`palette::seed`: a `Seed` (an accent, light or dark, contrast -1 to 1) to `Palette12` (sunken, ground, raised, line, text,
muted, accent, on_accent, ok, warn, bad, info) through `palette::seed::mcu`, Google's material-color-utilities as
gpui-kit-material ported it to Rust (Apache-2.0 and MIT, `LICENSE-material-color-utilities` and
`LICENSE-gpui-kit-material` here); `tone(hue, chroma, l_star)` is the HCT solve. `fixtures/mcu-schemes.json` (416
upstream schemes) holds the port byte for byte. CPU once per theme change; no frame.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), and Apache-2.0 alone for the seed palette (`src/palette/seed/mcu`;
`LICENSE-material-color-utilities`) and the liquid metal (`src/metal.rs`, `src/metal/`, `src/msl/metal.metal`;
`LICENSE-metal-fx`). Code ported from other projects keeps its notice beside the crate (`LICENSE-audio-borealis`,
`LICENSE-beamterm`, `LICENSE-bot-avatars`, `LICENSE-flaresim`, `LICENSE-gpui-kit-material`, `LICENSE-img-fx`,
`LICENSE-kajiya`, `LICENSE-material-color-utilities`, `LICENSE-metal-fx`, `LICENSE-rough`, `LICENSE-vfx-js`,
`LICENSE-voice-glow`, `LICENSE-webgpu-spd`, `LICENSE-wickedengine`).
