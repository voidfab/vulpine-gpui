//! vulpine-gpui-looks: the looks layer of the GPUI library (layer 3), the proven shader looks applied over a frame or
//! over any GPUI subtree: dither, ASCII, CRT, dot matrix, pixel, wide-gamut HDR, bloom, foil, palettes and LUTs. On the
//! engine (`vulpine-gpui-surface`) and vulpine-gpui-motion, under the components (`vulpine-gpui-components`, which
//! re-exported every module here at its old path). No vulpine type.
//!
//! On every target (macOS, iOS, wasm):
//!
//! - [`annotations`]: `// @param key "Label" 0..1 step 0.01 = 0.5 @group g @showif ...` comments in a WGSL header,
//!   parsed into a settings sheet (params, choices, groups, show-if rules) with no Rust;
//! - [`aura`]: the listening glow: seven soft lobes, an edge ring, a bloom and a fringed band rising from a box's foot
//!   with a voice, after voice-glow (MIT), in one Metal pass ([`aura::MSL`]) with its CPU twin;
//! - [`color`]: OKLab and OKLCh, CSS Color 4's P3 gamut map, sRGB transfer, theme tokens in `oklch(...)`;
//! - [`crt`]: the CRT and display-emulation family's rules (the Lottes beam at an emulated line count, the slanted
//!   shadow mask, broadcast sync drops and VHS tape on a schedule that rests between bursts);
//! - [`dither`]: the dither look's rules (ordered thresholds, blue noise, OKLab palettes, crisp text);
//! - [`dither_family`] and [`diorama`]: the family's techniques side by side (the 45° halftone, Atkinson) and
//!   diorama's printed-sticker post (edge-gated Bayer 8, a 64-color snap, an ink contour, a dissolving rim);
//! - [`edr`]: brighter than UI white (BT.2390's roll-off into the screen's EDR headroom, PQ);
//! - [`glass_slab`]: a box as a slab of clear glass (no refraction): its bevel lit through [`relief`]'s matcap with
//!   Opal's sheen, a thin rainbow edge, hashed glints that flare with the view angle, one band of light on entry;
//! - [`glass_quad`]: the same slab as one rounded-box signed-distance quad: true round corners, a bevel whose normal
//!   turns with the distance, a rainbow rim, any perspective; its Metal shader ([`glass_quad::MSL`]) and its CPU twin
//!   (`glass_slab` is its oracle and a host's fallback);
//! - [`glow`]: the hue-preserving resolve of additive strand sums, so a dense bundle brightens in its own hue instead
//!   of washing white (after gpui-maps' arc glow; `passes::glow` draws it over a float target);
//! - [`lattice`]: the thinking lattice's rules (the model's work over time) and the lattice as dots;
//! - [`lift`]: a chart's rows laid flat to the same rows as a relief, a pure function of progress (flat and relief
//!   exact), the hidden parts of each line cut by the rows in front, a range ring that lights what it crosses and iso
//!   lines at a few heights; [`ridgeline`]'s spectra feed it and a chart's series feeds the ridgeline;
//! - [`light`]: light on one element (a bloom, a phosphor trail, a raster through the glow) as closed-form blurs of its
//!   lit marks, with the Metal shader the kit's in-frame painter draws it with;
//! - [`echo`]: one-tap video feedback's rules (the soft rail that keeps an overdriven loop under its headroom, the
//!   texel-to-previous map, the settle bound, a voice drive and the loop's CPU twin; `passes::echo` draws it);
//! - [`dotfont`]: the 5 x 7 dot font (A to Z, 0 to 9, a few marks) the dot-matrix readouts spell in;
//! - [`dot_type`]: text set in that font as dot cells with an ignite schedule on vulpine-gpui-motion's cellfx orders (a
//!   wave, a counter's roll, a rare one-row flicker), at rest at 0 frames;
//! - [`paint`]: the chart painter's modes (flat, dither, dot matrix, CRT, pixel, ASCII);
//! - [`lut`] and [`palette`]: 3D lookup tables (`.cube`) and the palette, posterize, colormap and duotone looks;
//! - [`palette_roles`]: any palette as three roles and six operations, the CPU twin of the registry's WGSL prelude;
//! - [`relief`]: an outline inflated into a plush relief (a pillow height field, normals, occlusion) and lit through a
//!   64 x 64 matcap, after bot-avatars (MIT); plastic or Opal's sheen;
//! - [`registry`]: every look by name, with its WGSL, param schema and presets (vulpine-gpui-orb-styles' shape);
//! - [`rough`]: rough.js 4.6.4's seeded hand-drawn geometry (outlines, hachure, cross-hatch, zigzag and dot fills) as
//!   move, line and cubic ops a painter strokes; [`sketch`]: those ops painted with GPUI's paths (a card, plot bars);
//! - [`slice_cut`]: a headline cut into 5 to 9 sideways-jumping slices with a colour fringe, healed by [`mosh`]'s rules,
//!   the identity at both ends;
//! - [`wgsl`]: the passes' WGSL sources;
//! - `effect` (feature `effect`): a look over any GPUI subtree (ASCII, CRT, dither), drawn by the kit's renderer patch;
//! - `generating` (feature `generating`): a loader that becomes the picture, img-fx's pixel mosaic recoloured from the
//!   arriving picture and resolving into it, drawn as GPUI quads.
//!
//! On macOS, with the `passes` feature: `passes`, the post passes over a surface3d frame, their timed shader cache,
//! the off-screen render their tests draw with, and their test cards.

// Shader parameter annotations (`// @param ...`) parsed into a settings sheet.
pub mod annotations;
// The listening glow (voice-glow's layer shader and band, MIT; driven by vulpine-gpui-motion's voice_env).
pub mod aura;
pub mod color;
pub mod crt;
pub mod dither;
// The dither family side by side (Bayer, blue noise, the 45° halftone, Atkinson).
pub mod dither_family;
pub mod dither_field;
#[cfg(test)]
mod dither_field_tests;
// Diorama's edge-gated Bayer 8 + 64-color palette snap, ink contour and dissolving rim.
pub mod diorama;
pub mod dotfont;
// Text in the dot font with an ignite schedule.
pub mod dot_type;
// A card as a slab of clear glass: a bevel lit through relief's matcap, a rainbow edge, glints, one sweep.
pub mod glass_slab;
// The glass slab as one rounded-box signed-distance quad on the GPU, with its CPU twin.
pub mod glass_quad;
// Phosphor ghosting's rule (a trail that fades over frames); `passes::ghost` draws it.
pub mod ghost;
// One-tap video feedback's rules (the soft rail, the map, the settle bound, the voice drive, the CPU twin);
// `passes::echo` draws it.
pub mod echo;
pub mod edr;
#[cfg(feature = "effect")]
pub mod effect;
// Auto exposure's rules (a clipped luminance histogram, fast and slow EV, the highlight shoulder, the mip pyramid's CPU
// twin; after kajiya, MIT/Apache-2.0); `passes::spd` and `passes::exposure` draw them.
pub mod exposure;
// Img-fx's loader that becomes the picture: a pixel mosaic recoloured from the picture, resolving into it (feature
// `generating`).
#[cfg(feature = "generating")]
pub mod generating;
// The hue-preserving resolve of additive strand sums (after gpui-maps' arc glow).
pub mod glow;
pub mod hadal;
pub mod light;
// A chart's rows laid flat to the same rows as a relief (the ridgeline's landscape on the CPU), a pure function
// of progress, with the hidden lines cut, a range ring's light and iso lines at a few heights.
pub mod lift;
#[cfg(test)]
mod lift_tests;
pub mod lut;
pub mod mood;
#[cfg(test)]
mod mood_tests;
// The thinking lattice's rules (the model's work over time as plain numbers) and the lattice as round dots for a host
// that paints GPUI quads.
pub mod lattice;
// Liquid metal (after metal-fx, MIT; Paper Shaders' liquidMetal, Apache-2.0): the material, its presets, the pointer's
// dent and the hotspot glow, with the shader the components' painter draws.
pub mod metal;
// The datamosh hand-over's rules (block motion onto a held picture, healed block by block).
pub mod mosh;
// The chart painter's modes, moved down from the components' `look` module as `PaintMode`.
pub mod paint;
pub mod palette;
pub mod palette_roles;
#[cfg(all(feature = "passes", target_os = "macos"))]
pub mod passes;
pub mod registry;
pub mod ridgeline;
// The relief material (after bot-avatars' plastic.ts, MIT): an outline inflated to a pillow height field, its normals
// and occlusion, drawn through a 64 x 64 matcap (plastic, or Opal's sheen).
pub mod relief;
// Rough.js 4.6.4's seeded hand-drawn geometry (after sketch-main's MIT port).
pub mod rough;
// The sketch look, rough's geometry painted with GPUI paths (a card, plot bars).
pub mod sketch;
// A headline cut into offset slices and healed by the mosh's rules.
pub mod slice_cut;
pub mod wgsl;
