//! Diorama's printed-sticker post: the technique of diorama's `templates/post.js` (MIT, © 2026 Nehal Kanak; read
//! statically and ported to WGSL in `passes::diorama_pass`), as rules with CPU twins. Pure and
//! library-shaped: no window, no device, nothing of vulpine's.
//!
//! Over a scene with a cut-out subject, in order:
//!
//! 1. **Coverage.** A 12-tap golden-angle disc of the subject's alpha (or, for a scene that clears to an opaque
//!    ground, of its distance from that key color: [`Diorama::key`]) softens the silhouette; the subject is
//!    composited onto paper.
//! 2. **Grade.** Saturation x1.07 about the luma, contrast x1.028 about the middle ([`grade`]).
//! 3. **Ink contour.** The largest luma step to the four neighbours, past 0.13..0.34, inks the rim toward a warm
//!    near-black at 62 % ([`INK`]), only where coverage is partial-to-full.
//! 4. **Edge-gated Bayer 8.** An 8x8 ordered offset, scaled by how much the tone is changing there (0.12 % flat,
//!    2 % on an edge) plus a 0.12 % hash sparkle: flat fur stays calm while edges sparkle.
//! 5. **Palette snap.** The nearest of 64 colors by weighted RGB distance (1.0, 1.12, 0.93: [`WEIGHTS`], [`snap`]).
//! 6. **Dissolving rim.** Where coverage falls off, a Bayer 4 threshold turns cells back to paper, so the edge
//!    breaks up like a die-cut sticker rather than fading.
//!
//! At a showcase tile's size that rim and the contour are a pixel or two wide and do not show. [`Diorama::reach`]
//! widens the coverage disc, and [`Diorama::cut`] replaces the source's rim with a die-cut one read from the disc
//! ([`cut`]): a cut line of ink straddling the silhouette, then ink cells outside it that a Bayer 4 threshold dissolves
//! to paper as the disc's coverage falls. Both default to the source's.
//!
//! The cut line is read from a post pixel's eight neighbours, not the wide disc, so a part thinner than the disc (an
//! ear, a lower leg, the tail's tip) keeps its fill and a narrow gap is never filled with fur; the pass reads every
//! threshold and the ink from its uniform ([`crate::passes::diorama_pass::uniforms`]). For a sticker on a window rather
//! than a sheet: [`Backdrop::Clear`] (the paper ends at the die-cut and a soft shadow falls under it), a paper grain
//! ([`Diorama::grain`]) and the sticker moved as paper moves ([`Pose`]).

use crate::color;

/// The snap's per-channel weights (green counts more, blue less: the eye's).
pub const WEIGHTS: [f32; 3] = [1.0, 1.12, 0.93];

/// The ink contour's color (a warm near-black) and its strength.
pub const INK: [f32; 3] = [0.085, 0.082, 0.076];
pub const INK_STRENGTH: f32 = 0.62;

/// The palette's size (the shader's array).
pub const COLORS: usize = 64;

/// The subject's coverage at a post pixel's centre from which it counts as inside the silhouette. A post pixel whose
/// eight neighbours (one post pixel away) fall on both sides of it is the die-cut's cut line.
pub const CUT_INSIDE: f32 = 0.5;
/// Outside the cut line, while the coverage disc's average is at least this, every rim cell is ink.
pub const CUT_SOLID: f32 = 0.30;
/// Below this average the dissolving rim has given way to paper (and, on a clear ground, the sticker ends).
pub const CUT_FLOOR: f32 = 0.03;

/// What the die-cut makes of a post pixel ([`cut`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DieCut {
    /// Inside the cut line: the subject as the post draws it.
    Subject,
    /// The cut line, or a rim cell that has not dissolved.
    Ink,
    /// Dissolved, or past the rim.
    Paper,
}

/// Whether a post pixel is on the cut line: its eight neighbours (one post pixel away) are not all on the side of the
/// silhouette its centre is on, `centre` and `neighbours` the subject's coverage there. The CPU twin of the pass's
/// `straddles`.
pub fn straddles(centre: f32, neighbours: [f32; 8]) -> bool {
    let inside = centre >= CUT_INSIDE;
    neighbours.iter().any(|&n| (n >= CUT_INSIDE) != inside)
}

/// The die-cut at a post pixel from the subject's coverage at its centre `centre`, whether its eight neighbours
/// `straddle` the silhouette (some at or over [`CUT_INSIDE`], some under), the coverage disc's average `disc` (0
/// far outside, about a half on the silhouette) and the pixel's Bayer 4 rank `bayer` (0..1): the cut line where
/// they straddle, whatever the part's thickness; inside it the subject; outside it the share of rim cells kept falls
/// from all at [`CUT_SOLID`] to none at [`CUT_FLOOR`]. Outside is never the subject, so a gap is never fur. The CPU
/// twin of the pass's cut.
pub fn cut(centre: f32, straddle: bool, disc: f32, bayer: f32) -> DieCut {
    if straddle {
        return DieCut::Ink;
    }
    if centre >= CUT_INSIDE {
        return DieCut::Subject;
    }
    let keep = ((disc - CUT_FLOOR) / (CUT_SOLID - CUT_FLOOR)).clamp(0.0, 1.0);
    if bayer < keep {
        DieCut::Ink
    } else {
        DieCut::Paper
    }
}

/// diorama's own 64 colors (`templates/palette.js`, MIT): paper and plaster, concrete and steel, water and tile,
/// skin, hair, accents and metals, tuned for its pool scene. Copied from diorama under its license, which follows:
///
/// MIT License
///
/// Copyright (c) 2026 Nehal Kanak
///
/// Permission is hereby granted, free of charge, to any person obtaining a copy
/// of this software and associated documentation files (the "Software"), to deal
/// in the Software without restriction, including without limitation the rights
/// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
/// copies of the Software, and to permit persons to whom the Software is
/// furnished to do so, subject to the following conditions:
///
/// The above copyright notice and this permission notice shall be included in all
/// copies or substantial portions of the Software.
///
/// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
/// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
/// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
/// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
/// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
/// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
/// SOFTWARE.
const DIORAMA: [u32; COLORS] = [
    0xff_ff_ff, 0xfa_f7_ef, 0xf3_ed_df, 0xea_e2_d3, 0xe1_d7_c5, 0xd6_cb_b8, 0xc9_bd_a9, 0xba_ae_9a,
    0xa8_9c_88, 0x90_85_74, 0x8b_91_95, 0x7b_82_87, 0x6c_73_78, 0x5e_65_6a, 0x51_57_5c, 0x44_4a_4f,
    0x38_3e_43, 0x2c_32_37, 0xd8_f2_ef, 0xbc_e9_e4, 0x9d_dd_db, 0x80_ce_cf, 0x67_bf_c4, 0x54_ae_b6,
    0x42_9d_a7, 0x33_8b_98, 0x28_78_88, 0x20_65_77, 0x1a_53_66, 0x16_44_56, 0x9d_98_8c, 0x1f_5f_6f,
    0x2d_7f_8c, 0x4a_9a_a5, 0xf4_d5_b8, 0xea_c0_9d, 0xdf_ab_82, 0xd0_96_6b, 0xb9_7d_55, 0x9c_64_40,
    0x71_45_2e, 0x2c_23_1e, 0x46_31_28, 0x62_45_2f, 0xa8_7b_4a, 0xd8_b8_78, 0xef_6a_52, 0xd9_50_3c,
    0x91_8c_80, 0x85_7f_74, 0x3a_a3_9a, 0x26_7e_78, 0x6d_68_5f, 0x6f_a0_c9, 0xef_e7_d6, 0x79_74_6a,
    0x61_5d_55, 0xc7_d3_d8, 0xb9_c5_c9, 0x9b_a7_ab, 0x7f_8b_90, 0x60_6b_70, 0x3b_44_49, 0x20_28_2c,
];

/// Which 64 colors the snap lands on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SnapSet {
    /// diorama's own (its pool scene's): the fox's orange is not in it, so the fur goes to skin and brick tones.
    Diorama,
    /// A fox palette made here from OKLCh ramps: paper, fox oranges, cream fur, browns, cool shadows, grass, teal.
    #[default]
    Fox,
}

impl SnapSet {
    pub const ALL: [SnapSet; 2] = [SnapSet::Fox, SnapSet::Diorama];

    pub fn word(self) -> &'static str {
        match self {
            SnapSet::Diorama => "diorama 64",
            SnapSet::Fox => "fox 64",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            SnapSet::Diorama => "diorama",
            SnapSet::Fox => "fox",
        }
    }

    pub fn parse(word: &str) -> Option<SnapSet> {
        SnapSet::ALL.into_iter().find(|p| p.id() == word)
    }

    /// The 64 colors, sRGB-encoded 0..1; the first is the paper.
    pub fn colors(self) -> Vec<[f32; 3]> {
        match self {
            SnapSet::Diorama => DIORAMA
                .iter()
                .map(|c| [16, 8, 0].map(|s| ((c >> s) & 0xff) as f32 / 255.0))
                .collect(),
            SnapSet::Fox => fox(),
        }
    }
}

/// An OKLCh ramp of `n` steps from (l0, c0) to (l1, c1) at hue `h`, clipped to sRGB.
fn ramp(
    n: usize,
    (l0, c0): (f32, f32),
    (l1, c1): (f32, f32),
    h: f32,
) -> impl Iterator<Item = [f32; 3]> {
    (0..n).map(move |i| {
        let t = if n > 1 {
            i as f32 / (n - 1) as f32
        } else {
            0.0
        };
        let v = color::oklch(l0 + (l1 - l0) * t, c0 + (c1 - c0) * t, h, 1.0);
        [v.r, v.g, v.b].map(|x| x.clamp(0.0, 1.0))
    })
}

/// The fox palette: 8 warm papers to ink, 16 fox oranges, 8 cream furs, 8 browns, 8 cool shadows, 8 grasses and 8
/// teals (64; the paper first).
fn fox() -> Vec<[f32; 3]> {
    let mut all: Vec<[f32; 3]> = Vec::with_capacity(COLORS);
    all.extend(ramp(8, (0.985, 0.008), (0.16, 0.012), 85.0));
    all.extend(ramp(8, (0.88, 0.10), (0.64, 0.20), 50.0));
    all.extend(ramp(8, (0.60, 0.18), (0.34, 0.10), 40.0));
    all.extend(ramp(8, (0.96, 0.03), (0.80, 0.05), 80.0));
    all.extend(ramp(8, (0.42, 0.06), (0.12, 0.02), 50.0));
    all.extend(ramp(8, (0.75, 0.03), (0.22, 0.03), 255.0));
    all.extend(ramp(8, (0.82, 0.10), (0.30, 0.07), 135.0));
    all.extend(ramp(8, (0.82, 0.08), (0.30, 0.06), 200.0));
    all
}

/// Rec. 601 luma, as the source shader weighs it.
pub fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// Saturation x1.07 about the luma, then contrast x1.028 about 0.5, clamped.
pub fn grade(c: [f32; 3]) -> [f32; 3] {
    let l = luma(c);
    c.map(|v| (((l + (v - l) * 1.07) - 0.5) * 1.028 + 0.5).clamp(0.0, 1.0))
}

/// The palette entry nearest `c` by [`WEIGHTS`]ed RGB distance (the first on a tie).
pub fn snap(c: [f32; 3], palette: &[[f32; 3]]) -> usize {
    let mut best = (0usize, f32::INFINITY);
    for (i, p) in palette.iter().enumerate() {
        let d: f32 = (0..3).map(|k| ((c[k] - p[k]) * WEIGHTS[k]).powi(2)).sum();
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}

/// What lies around the sticker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Backdrop {
    /// The palette's paper, edge to edge: the sticker on its sheet (the source's).
    #[default]
    Paper,
    /// Nothing: the sticker's paper ends a set distance past the silhouette ([`BORDER_REACH`], a distance field's
    /// antialiased edge; it was where the die-cut rim's disc gave out), and a soft shadow ([`Diorama::shadow`],
    /// [`SHADOW_BLUR_PT`]) falls under it onto whatever the window draws behind.
    Clear,
}

/// The sticker moved as a paper cutout moves, about its foot (the pivot, in points from the view's bottom centre):
/// the picture under it is not redrawn, only where the post reads it from. The default is at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    /// Lifted off the ground, points (its shadow stays where it rests and softens).
    pub lift: f32,
    /// Leaned about its foot, radians (positive: clockwise on screen).
    pub sway: f32,
    /// Squashed (positive: wider and shorter) or stretched (negative), a share (clamped to -0.5..0.5).
    pub squash: f32,
}

impl Pose {
    pub const REST: Pose = Pose {
        lift: 0.0,
        sway: 0.0,
        squash: 0.0,
    };

    /// Every value finite and clamped (lift 0..400 pt, sway within a quarter turn).
    pub fn clamped(self) -> Pose {
        let f = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
        Pose {
            lift: f(self.lift, -400.0, 400.0),
            sway: f(self.sway, -1.5, 1.5),
            squash: f(self.squash, -0.5, 0.5),
        }
    }

    /// Where the post reads the sheet for screen point `p` (any unit, `pivot` in the same), the CPU twin of the
    /// pass's `sheet_at`: the pose undone about the pivot (y grows down).
    pub fn sheet_at(&self, p: [f32; 2], pivot: [f32; 2]) -> [f32; 2] {
        let pose = self.clamped();
        let (mut dx, mut dy) = (p[0] - pivot[0], p[1] - pivot[1] + pose.lift);
        let a = -pose.sway;
        (dx, dy) = (dx * a.cos() - dy * a.sin(), dx * a.sin() + dy * a.cos());
        dx /= 1.0 + pose.squash;
        dy /= (1.0 - pose.squash).max(0.2);
        [pivot[0] + dx, pivot[1] + dy]
    }
}

/// On a clear ground the paper border's width past the silhouette, in post pixels for each unit of reach (the window's
/// sticker, reach 2 at 1 pt pixels: 11 pt at any scale).
pub const BORDER_REACH: f32 = 5.5;

/// The shadow's blur past the sticker's edge, points (so it reads on the card).
pub const SHADOW_BLUR_PT: f32 = 9.0;

/// The post's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Diorama {
    pub palette: SnapSet,
    /// The ordered offset's strength (the source's `uDither`, 1 as shipped; 0 snaps without it).
    pub dither: f32,
    /// For a scene that clears to an opaque ground: that ground (sRGB-encoded), read as no coverage. `None` reads
    /// coverage from alpha alone.
    pub key: Option<[f32; 3]>,
    /// The size of a post pixel in points: the source draws one per CSS pixel (1), a chunkier sticker at 2 or 3.
    pub pixel_pt: f32,
    /// The coverage disc's size over the source's (1: radii of 1 to 3.3 post pixels; clamped to 1..4).
    pub reach: f32,
    /// The die-cut rim ([`cut`]) in place of the source's: an ink cut line and a dissolving rim outside it.
    pub cut: bool,
    /// What lies around the sticker ([`Backdrop`]).
    pub backdrop: Backdrop,
    /// The paper's grain over the sticker, 0 (none, the source's) to about 0.1 (clamped to 0..0.3).
    pub grain: f32,
    /// The shadow's strength under a sticker on a clear ground, 0 (none) to 1 (its alpha at most).
    pub shadow: f32,
}

impl Default for Diorama {
    fn default() -> Self {
        Diorama::new()
    }
}

impl Diorama {
    /// The fox palette, dither as shipped, coverage from alpha, 1 pt pixels.
    pub const fn new() -> Diorama {
        Diorama {
            palette: SnapSet::Fox,
            dither: 1.0,
            key: None,
            pixel_pt: 1.0,
            reach: 1.0,
            cut: false,
            backdrop: Backdrop::Paper,
            grain: 0.0,
            shadow: 0.0,
        }
    }

    /// The sticker as the fox window shows it, on a clear ground: the die-cut at twice the source's reach, a paper
    /// grain and a soft shadow, in `palette`.
    pub const fn window(palette: SnapSet) -> Diorama {
        Diorama {
            palette,
            dither: 1.0,
            key: None,
            pixel_pt: 1.0,
            reach: 2.0,
            cut: true,
            backdrop: Backdrop::Clear,
            grain: 0.07,
            // 0.45 was too faint to see on the window's dark card
            shadow: 0.7,
        }
    }

    pub fn backdrop(self, backdrop: Backdrop) -> Diorama {
        Diorama { backdrop, ..self }
    }

    pub fn grain(self, grain: f32) -> Diorama {
        Diorama { grain, ..self }
    }

    pub fn shadow(self, shadow: f32) -> Diorama {
        Diorama { shadow, ..self }
    }

    /// The grain as the pass uses it (0..=0.3; 0 when not finite).
    pub fn grain_scale(&self) -> f32 {
        if self.grain.is_finite() {
            self.grain.clamp(0.0, 0.3)
        } else {
            0.0
        }
    }

    /// The shadow as the pass uses it (0..=1; 0 when not finite).
    pub fn shadow_scale(&self) -> f32 {
        if self.shadow.is_finite() {
            self.shadow.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn palette(self, palette: SnapSet) -> Diorama {
        Diorama { palette, ..self }
    }

    pub fn dither(self, dither: f32) -> Diorama {
        Diorama { dither, ..self }
    }

    pub fn key(self, key: Option<[f32; 3]>) -> Diorama {
        Diorama { key, ..self }
    }

    pub fn pixel(self, pixel_pt: f32) -> Diorama {
        Diorama { pixel_pt, ..self }
    }

    pub fn reach(self, reach: f32) -> Diorama {
        Diorama { reach, ..self }
    }

    pub fn cut(self, cut: bool) -> Diorama {
        Diorama { cut, ..self }
    }

    /// The disc's scale as the pass uses it (1..=4; 1 when not finite).
    pub fn reach_scale(&self) -> f32 {
        if self.reach.is_finite() {
            self.reach.clamp(1.0, 4.0)
        } else {
            1.0
        }
    }

    /// The post pixel's side in device pixels at `scale` (1..=8 pt, never under one pixel).
    pub fn pixel_px(&self, scale: f32) -> f32 {
        let pt = if self.pixel_pt.is_finite() {
            self.pixel_pt.clamp(1.0, 8.0)
        } else {
            1.0
        };
        let scale = if scale.is_finite() {
            scale.max(0.5)
        } else {
            1.0
        };
        (pt * scale).round().max(1.0)
    }

    /// The paper border's width past the silhouette on a clear ground, device pixels at `scale` ([`BORDER_REACH`] post
    /// pixels a unit of reach: the same width in points at any scale).
    pub fn border_px(&self, scale: f32) -> f32 {
        BORDER_REACH * self.reach_scale() * self.pixel_px(scale)
    }

    /// A fully covered, flat (edge-free) pixel of color `c` with the dither off: graded, then snapped. The CPU twin
    /// of the pass's interior.
    pub fn interior(&self, c: [f32; 3]) -> [f32; 3] {
        let colors = self.palette.colors();
        colors[snap(grade(c), &colors)]
    }
}

#[cfg(test)]
#[path = "diorama_tests.rs"]
mod tests;
