//! The look passes' WGSL, one file each under `src/wgsl/`: the sources the passes compile (`passes::*`, macOS) and the
//! style registry assembles after its prelude ([`crate::registry`]), on every target. Moved out of each pass's raw
//! string byte for byte.

/// The Bayer rank: `bayer(x, y, k)` and `bayer_unit(cell, k)`, the one ordered-dither threshold
/// ([`crate::dither::bayer`] its CPU twin). Binds nothing: a shader that dithers puts it before its source, as the
/// dither, dither sheet, palette and diorama passes below do.
pub const BAYER: &str = include_str!("wgsl/bayer.wgsl");
/// The terminator, after the library's ordered dither.
pub const PLANET: &str = concat!(
    include_str!("wgsl/bayer.wgsl"),
    "\n",
    include_str!("wgsl/planet.wgsl")
);
/// `passes::dither_pass`'s shader, after [`BAYER`].
pub const DITHER: &str = concat!(
    include_str!("wgsl/bayer.wgsl"),
    "\n",
    include_str!("wgsl/dither_pass.wgsl")
);
/// `passes::dither_sheet`'s shader: the dither family side by side and the Atkinson wavefront, after [`BAYER`].
pub const DITHER_SHEET: &str = concat!(
    include_str!("wgsl/bayer.wgsl"),
    "\n",
    include_str!("wgsl/dither_sheet.wgsl")
);
/// `passes::diorama_pass`'s shader: diorama's printed-sticker post (MIT, Nehal Kanak; ported to WGSL), after [`BAYER`].
pub const DIORAMA: &str = concat!(
    include_str!("wgsl/bayer.wgsl"),
    "\n",
    include_str!("wgsl/diorama_pass.wgsl")
);
/// `passes::edr_pass`'s shader.
pub const EDR: &str = include_str!("wgsl/edr_pass.wgsl");
/// `passes::bloom`'s shader.
pub const BLOOM: &str = include_str!("wgsl/bloom.wgsl");
/// `passes::foil`'s shader.
pub const FOIL: &str = include_str!("wgsl/foil.wgsl");
/// The spectral landscape, newest row nearest the viewer.
pub const RIDGELINE: &str = include_str!("wgsl/ridgeline.wgsl");
/// `passes::palette_pass`'s shader, after [`BAYER`].
pub const PALETTE: &str = concat!(
    include_str!("wgsl/bayer.wgsl"),
    "\n",
    include_str!("wgsl/palette_pass.wgsl")
);
/// `passes::dotmatrix`'s shader.
pub const DOT_MATRIX: &str = include_str!("wgsl/dotmatrix.wgsl");
/// `passes::pixel`'s shader.
pub const PIXEL: &str = include_str!("wgsl/pixel.wgsl");
/// `passes::crt_pass`'s shader: the Lottes beam after WickedEngine's crt_screenCS.hlsl (MIT).
pub const CRT: &str = include_str!("wgsl/crt_pass.wgsl");
/// `passes::glyphs`'s shader.
pub const GLYPHS: &str = include_str!("wgsl/glyphs.wgsl");
/// `passes::cells`' shader: real text in a cell grid, one instanced quad a cell (after beamterm's cell.vert /
/// cell.frag, MIT).
pub const CELLS: &str = include_str!("wgsl/cells.wgsl");
/// `passes::echo`'s shader: one-tap video feedback through the soft rail (`crate::echo`'s rules).
pub const ECHO: &str = include_str!("wgsl/echo.wgsl");
/// `passes::ghost`'s shader: phosphor ghosting over the previous-frame buffer (`crate::ghost`'s rule).
pub const GHOST: &str = include_str!("wgsl/ghost.wgsl");
/// `passes::flare::pass`'s shader: two baked flare sprites cross-faded with the light's own glare, added over a frame
/// through one tone curve.
pub const FLARE: &str = include_str!("wgsl/flare.wgsl");
/// `passes::mosh`'s shader: the datamosh hand-over's block matching and decode (`crate::mosh`'s rules, after vfx-js's
/// datamosh effect, MIT, re-derived).
pub const MOSH: &str = include_str!("wgsl/mosh.wgsl");
/// `passes::spd`'s kernel: the luminance mip pyramid in one dispatch (after webgpu-spd and the FidelityFX single pass
/// downsampler, MIT; `crate::exposure::pyramid` its CPU twin).
pub const SPD: &str = include_str!("wgsl/spd.wgsl");
/// `passes::exposure`'s shaders: the histogram of a pyramid level (after kajiya, MIT OR Apache-2.0) and the exposed
/// picture (`crate::exposure::histogram` and `::expose` their CPU twins).
pub const EXPOSURE: &str = include_str!("wgsl/exposure.wgsl");
/// The hue-preserving glow resolve's functions (`glow_hue`, `glow_resolve`; after gpui-maps' arc_glow.wgsl), binding
/// nothing: any shader that sums its own strands puts it before its source.
pub const GLOW_FN: &str = include_str!("wgsl/glow_fn.wgsl");
/// `passes::glow::Strands`' shader: bundles of soft strands summed One/One (the many-line look the resolve is judged on).
pub const GLOW_STRANDS: &str = include_str!("wgsl/glow_strands.wgsl");
/// `passes::glow`'s shader: [`GLOW_FN`] then the full-screen resolve of an accumulate target.
pub const GLOW: &str = concat!(
    include_str!("wgsl/glow_fn.wgsl"),
    "\n",
    include_str!("wgsl/glow_pass.wgsl")
);
