//! The PS1 look's numbers (the technique of bevy_psx's `psx_material.wgsl`, re-derived: no code of it is here): what a
//! renderer needs to draw a 3D model the way a 1994 console did.
//!
//! - **Vertex snap** ([`psx_snap`], its WGSL twin [`PSX_SNAP_WGSL`]): each vertex's clip-space position is moved to the
//!   nearest point of a coarse screen grid ([`Psx::grid`], `snap` cells down the view and as many across as the
//!   aspect gives), so edges step and wobble as the model turns, the console's integer rasteriser.
//! - **The rung** ([`Psx::canvas`]): the picture is drawn into a canvas at most [`Psx::rows`] tall (240: 320 x 240 on a
//!   4:3 view), a whole fraction of the drawable, and brought up by nearest texel, so every texel is a whole square.
//! - **Palette dither** ([`Psx::dither`]): the canvas is ordered-dithered into a small palette (the renderer's own).
//!
//! Plain numbers: no GPU, no window, no renderer type. A renderer adds [`PSX_SNAP_WGSL`] to its shader and calls
//! `psx_snap(clip, grid)` on each vertex position it outputs; the canvas and the dither are its post passes.

/// The PS1 look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Psx {
    /// The snap grid's cells down the view (`None`: no snap).
    pub snap: Option<f32>,
    /// The canvas's most rows.
    pub rows: u32,
    /// Whether the canvas is dithered into a palette.
    pub dither: bool,
}

/// The snap grids the look offers, finest first: off, 160 and 80 cells down the view.
pub const SNAPS: [Option<f32>; 3] = [None, Some(160.0), Some(80.0)];

impl Default for Psx {
    fn default() -> Self {
        Psx {
            snap: Some(160.0),
            rows: 240,
            dither: true,
        }
    }
}

impl Psx {
    /// The look snapped to `cells` down the view (`None`: no snap), the default rung and dither.
    pub fn snapped(snap: Option<f32>) -> Psx {
        Psx {
            snap,
            ..Psx::default()
        }
    }

    /// The snap grid for a view of `aspect` (width over height): `[across, down]`, `[0, 0]` when the look does not
    /// snap (what [`psx_snap`] leaves alone).
    pub fn grid(&self, aspect: f32) -> [f32; 2] {
        match self.snap {
            Some(down) if down > 0.0 && aspect.is_finite() && aspect > 0.0 => {
                [(down * aspect).round().max(1.0), down]
            }
            _ => [0.0, 0.0],
        }
    }

    /// The canvas for a drawable of `size` pixels: the drawable divided by the least whole number that brings its
    /// height to [`Psx::rows`] or under, so the canvas comes back up at a whole scale and fills the drawable (a
    /// drawable already that short is its own canvas).
    pub fn canvas(&self, size: (u32, u32)) -> (u32, u32) {
        let (w, h) = (size.0.max(1), size.1.max(1));
        let k = h.div_ceil(self.rows.max(1)).max(1);
        ((w / k).max(1), (h / k).max(1))
    }
}

/// One coordinate rounded half up (WGSL's `floor(x + 0.5)`, so the two halves agree on a tie).
fn round_half_up(x: f32) -> f32 {
    (x + 0.5).floor()
}

/// A clip-space position (`[x, y, z, w]`) moved to the nearest point of a `grid` of cells across and down the view.
/// A position behind the eye (`w <= 0`) and a grid with no cells are left as they are; z and w are never moved.
pub fn psx_snap(clip: [f32; 4], grid: [f32; 2]) -> [f32; 4] {
    let [x, y, z, w] = clip;
    if !(w > 0.0 && grid[0] > 0.0 && grid[1] > 0.0) {
        return clip;
    }
    let (sx, sy) = (grid[0] * 0.5, grid[1] * 0.5);
    let ndc = [
        round_half_up(x / w * sx) / sx,
        round_half_up(y / w * sy) / sy,
    ];
    [ndc[0] * w, ndc[1] * w, z, w]
}

/// [`psx_snap`] in WGSL, line for line: a renderer adds this to its shader.
pub const PSX_SNAP_WGSL: &str = "fn psx_snap(clip: vec4f, grid: vec2f) -> vec4f {
    if (!(clip.w > 0.0 && grid.x > 0.0 && grid.y > 0.0)) {
        return clip;
    }
    let s = grid * 0.5;
    let ndc = floor(clip.xy / clip.w * s + vec2f(0.5)) / s;
    return vec4f(ndc * clip.w, clip.z, clip.w);
}
";

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
