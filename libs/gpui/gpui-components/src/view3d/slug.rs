//! Glyph outlines for the sharp labels: Eric Lengyel's Slug method, as cidre's `mtl-slug` example (MIT, Yury Korolev; a
//! port of metal-by-example's MetalSlug) lays it out, with storage buffers for its curves and bands. No atlas and no
//! raster: each pixel of a glyph's quad solves the glyph's own quadratic curves for its coverage, so a label stays
//! sharp at any size and under any perspective ([`super::sharp_labels`] draws them).
//!
//! - **Outlines.** CoreText shapes a label's words (the system UI font, as [`super::labels::rasterize`]), and each
//!   glyph's outline comes from its run's font at 1 pt (`CTFontCreatePathForGlyph`): em units, y up. Lines become
//!   flat quadratics, cubics are split into two quadratics (SF's outlines are quadratic already).
//! - **Bands.** A glyph's box is cut into 8 horizontal and 8 vertical bands; each lists the curves that reach it,
//!   the horizontal ones sorted by their right end (so a pixel's ray stops at the first curve wholly left of it),
//!   the vertical ones by their top. A glyph is built once per font and glyph id and kept for the pass's life.

use std::cell::RefCell;
use std::collections::HashMap;

use core_foundation::attributed_string::CFMutableAttributedString;
use core_foundation::base::{CFRange, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::CFString;
use core_graphics::geometry::{CGPoint, CG_AFFINE_TRANSFORM_IDENTITY};
use core_graphics::path::{CGPath, CGPathElementType};
use core_text::font::{kCTFontEmphasizedSystemFontType, kCTFontSystemFontType, CTFont, CTFontRef};
use core_text::line::CTLine;
use core_text::string_attributes::{
    kCTFontAttributeName, kCTForegroundColorFromContextAttributeName,
};

/// Bands per glyph, each way (cidre's and MetalSlug's 8).
pub const BANDS: usize = 8;
/// A band reaches this far past its edges, em (curves on a band's border belong to both).
const BAND_EPSILON: f32 = 1.0 / 1024.0;

/// One quadratic Bezier, em units (y up).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad {
    pub p0: [f32; 2],
    pub p1: [f32; 2],
    pub p2: [f32; 2],
}

impl Quad {
    fn line(a: [f32; 2], b: [f32; 2]) -> Quad {
        Quad {
            p0: a,
            p1: [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5],
            p2: b,
        }
    }
    fn min(self, axis: usize) -> f32 {
        self.p0[axis].min(self.p1[axis]).min(self.p2[axis])
    }
    fn max(self, axis: usize) -> f32 {
        self.p0[axis].max(self.p1[axis]).max(self.p2[axis])
    }
    /// A straight line along `axis` (a horizontal curve never crosses a horizontal ray).
    fn straight_along(self, axis: usize) -> bool {
        let other = 1 - axis;
        (self.p0[other] - self.p2[other]).abs() < 1.0e-5
            && (self.p1[other] - (self.p0[other] + self.p2[other]) * 0.5).abs() < 1.0e-5
    }
}

fn lerp(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// A cubic split at its middle into two quadratics (cidre's `cubic_to_quadratic`).
fn cubic(p0: [f32; 2], c1: [f32; 2], c2: [f32; 2], p3: [f32; 2]) -> [Quad; 2] {
    let (m01, m12, m23) = (lerp(p0, c1, 0.5), lerp(c1, c2, 0.5), lerp(c2, p3, 0.5));
    let (m012, m123) = (lerp(m01, m12, 0.5), lerp(m12, m23, 0.5));
    let mid = lerp(m012, m123, 0.5);
    [
        Quad {
            p0,
            p1: m012,
            p2: mid,
        },
        Quad {
            p0: mid,
            p1: m123,
            p2: p3,
        },
    ]
}

fn point(p: &CGPoint) -> [f32; 2] {
    [p.x as f32, p.y as f32]
}

/// A path's outline as quadratics, each subpath closed.
pub fn quads(path: &CGPath) -> Vec<Quad> {
    struct State {
        start: [f32; 2],
        at: [f32; 2],
        out: Vec<Quad>,
    }
    let state = RefCell::new(State {
        start: [0.0; 2],
        at: [0.0; 2],
        out: Vec::new(),
    });
    let close = |s: &mut State| {
        let (a, b) = (s.at, s.start);
        if (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) > 1.0e-10 {
            s.out.push(Quad::line(a, b));
        }
        s.at = s.start;
    };
    let visit = |element: core_graphics::path::CGPathElementRef<'_>| {
        let mut s = state.borrow_mut();
        let pts = element.points();
        match element.element_type {
            CGPathElementType::MoveToPoint => {
                close(&mut s);
                s.start = point(&pts[0]);
                s.at = s.start;
            }
            CGPathElementType::AddLineToPoint => {
                let b = point(&pts[0]);
                let a = s.at;
                s.out.push(Quad::line(a, b));
                s.at = b;
            }
            CGPathElementType::AddQuadCurveToPoint => {
                let (c, b) = (point(&pts[0]), point(&pts[1]));
                let a = s.at;
                s.out.push(Quad {
                    p0: a,
                    p1: c,
                    p2: b,
                });
                s.at = b;
            }
            CGPathElementType::AddCurveToPoint => {
                let (c1, c2, b) = (point(&pts[0]), point(&pts[1]), point(&pts[2]));
                let a = s.at;
                s.out.extend(cubic(a, c1, c2, b));
                s.at = b;
            }
            CGPathElementType::CloseSubpath => close(&mut s),
        }
    };
    path.apply(&visit);
    let mut s = state.into_inner();
    close(&mut s);
    s.out
}

/// Where a glyph's curves and bands sit in the pass's buffers, and its box (em, y up).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlyphInfo {
    pub bbox: [f32; 4],
    /// The glyph's first band header in the band buffer.
    pub band_start: u32,
    /// `BANDS - 1` for the vertical bands in the low half, the horizontal in the high.
    pub band_max: u32,
    /// em to band index: (scale x, scale y, offset x, offset y).
    pub band_transform: [f32; 4],
    pub curves: u32,
}

/// Every glyph's curves and bands, laid out as the shader reads them: curves as two `vec4f` each (p0, p1 | p2, 0),
/// bands as `u32` (per glyph: a (count, offset) header for each band, horizontal first, then the curve lists).
#[derive(Default)]
pub struct Outlines {
    pub curves: Vec<[f32; 4]>,
    pub bands: Vec<u32>,
    glyphs: HashMap<(String, u16), GlyphInfo>,
    /// Bumped whenever curves or bands grow (the pass re-uploads).
    pub generation: u64,
}

impl Outlines {
    pub fn glyph_count(&self) -> usize {
        self.glyphs.len()
    }

    /// The glyph `glyph` of `font` (any size: its outline is taken at 1 pt), built the first time it is asked for.
    /// `None` for a glyph with no outline (a space).
    pub fn glyph(&mut self, font_name: &str, font: &CTFont, glyph: u16) -> Option<GlyphInfo> {
        let key = (font_name.to_string(), glyph);
        if let Some(info) = self.glyphs.get(&key) {
            return (info.curves > 0).then_some(*info);
        }
        let unit = font.clone_with_font_size(1.0);
        let curves = unit
            .create_path_for_glyph(glyph, &CG_AFFINE_TRANSFORM_IDENTITY)
            .map(|p| quads(&p))
            .unwrap_or_default();
        let info = self.add(&curves);
        self.glyphs.insert(key, info);
        (info.curves > 0).then_some(info)
    }

    /// Lays `curves` (one glyph, em) into the buffers.
    pub fn add(&mut self, curves: &[Quad]) -> GlyphInfo {
        if curves.is_empty() {
            return GlyphInfo::default();
        }
        let mut bbox = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for c in curves {
            bbox[0] = bbox[0].min(c.min(0));
            bbox[1] = bbox[1].min(c.min(1));
            bbox[2] = bbox[2].max(c.max(0));
            bbox[3] = bbox[3].max(c.max(1));
        }
        let starts: Vec<u32> = curves
            .iter()
            .map(|c| {
                let at = self.curves.len() as u32;
                self.curves.push([c.p0[0], c.p0[1], c.p1[0], c.p1[1]]);
                self.curves.push([c.p2[0], c.p2[1], 0.0, 0.0]);
                at
            })
            .collect();
        // axis 1: horizontal bands (split in y, rays along x); axis 0: vertical bands (split in x)
        let band_lists = |axis: usize| -> Vec<Vec<usize>> {
            let (lo, hi) = (bbox[axis], bbox[axis + 2]);
            let step = (hi - lo) / BANDS as f32;
            let ray = 1 - axis;
            (0..BANDS)
                .map(|b| {
                    let (b0, b1) = (
                        lo + b as f32 * step - BAND_EPSILON,
                        lo + (b + 1) as f32 * step + BAND_EPSILON,
                    );
                    let mut list: Vec<usize> = (0..curves.len())
                        .filter(|&i| {
                            !curves[i].straight_along(ray)
                                && curves[i].max(axis) >= b0
                                && curves[i].min(axis) <= b1
                        })
                        .collect();
                    list.sort_by(|&l, &r| {
                        curves[r]
                            .max(ray)
                            .partial_cmp(&curves[l].max(ray))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    list
                })
                .collect()
        };
        let horizontal = band_lists(1);
        let vertical = band_lists(0);
        let band_start = self.bands.len() as u32;
        let header = self.bands.len();
        self.bands.resize(header + 4 * BANDS, 0);
        for (i, list) in horizontal.iter().chain(vertical.iter()).enumerate() {
            let offset = self.bands.len() as u32 - band_start;
            self.bands[header + 2 * i] = list.len() as u32;
            self.bands[header + 2 * i + 1] = offset;
            self.bands.extend(list.iter().map(|&c| starts[c]));
        }
        let sx = BANDS as f32 / (bbox[2] - bbox[0]).max(1.0e-6);
        let sy = BANDS as f32 / (bbox[3] - bbox[1]).max(1.0e-6);
        self.generation += 1;
        GlyphInfo {
            bbox,
            band_start,
            band_max: (BANDS as u32 - 1) | ((BANDS as u32 - 1) << 16),
            band_transform: [sx, sy, -bbox[0] * sx, -bbox[1] * sy],
            curves: curves.len() as u32,
        }
    }
}

/// One glyph of a shaped label: its font's name and font, its id, and its pen position (points, from the line's
/// start along its baseline, y up).
pub struct Placed {
    pub font_name: String,
    pub font: CTFont,
    pub glyph: u16,
    pub at: [f32; 2],
    /// The run's size, points (a fallback font's run may differ from the label's size).
    pub size: f32,
}

/// A label's words shaped by CoreText at `size_pt`: its glyphs and its typographic box (width, ascent, descent).
pub struct Shaped {
    pub glyphs: Vec<Placed>,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

/// Shapes `text` at `size_pt` in the system UI font (semibold when `strong`), as [`super::labels::rasterize`] does;
/// `None` for an empty string.
pub fn shape(text: &str, size_pt: f32, strong: bool) -> Option<Shaped> {
    if text.trim().is_empty() || !size_pt.is_finite() || size_pt <= 0.0 {
        return None;
    }
    let kind = if strong {
        kCTFontEmphasizedSystemFontType
    } else {
        kCTFontSystemFontType
    };
    let font = core_text::font::new_ui_font_for_language(kind, f64::from(size_pt), None);
    let string = CFString::new(text);
    let range = CFRange::init(0, string.char_len());
    let mut attributed = CFMutableAttributedString::new();
    attributed.replace_str(&string, CFRange::init(0, 0));
    // SAFETY: CoreText's attribute keys are immutable CFStrings that live for the process.
    unsafe {
        attributed.set_attribute(range, kCTFontAttributeName, &font);
        attributed.set_attribute(
            range,
            kCTForegroundColorFromContextAttributeName,
            &CFBoolean::true_value(),
        );
    }
    let line = CTLine::new_with_attributed_string(attributed.as_concrete_TypeRef());
    let bounds = line.get_typographic_bounds();
    let mut glyphs = Vec::new();
    for run in line.glyph_runs().iter() {
        // SAFETY: kCTFontAttributeName is a CoreText constant; a run's font attribute is a CTFont.
        let run_font = run
            .attributes()
            .and_then(|attrs| unsafe { attrs.find(kCTFontAttributeName) }.map(|v| v.as_CFTypeRef()))
            .map(|r| unsafe { CTFont::wrap_under_get_rule(r as CTFontRef) })
            .unwrap_or_else(|| font.clone());
        let name = run_font.postscript_name();
        let size = run_font.pt_size() as f32;
        for (g, p) in run.glyphs().iter().zip(run.positions().iter()) {
            glyphs.push(Placed {
                font_name: name.clone(),
                font: run_font.clone(),
                glyph: *g,
                at: [p.x as f32, p.y as f32],
                size,
            });
        }
    }
    Some(Shaped {
        glyphs,
        width: bounds.width as f32,
        ascent: bounds.ascent as f32,
        descent: bounds.descent as f32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_is_four_flat_quadratics_in_its_bands() {
        let sq = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let curves: Vec<Quad> = (0..4).map(|i| Quad::line(sq[i], sq[(i + 1) % 4])).collect();
        let mut o = Outlines::default();
        let info = o.add(&curves);
        assert_eq!(info.curves, 4);
        assert_eq!(info.bbox, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(o.curves.len(), 8);
        // every horizontal band holds the two vertical sides only, the right one first
        for b in 0..BANDS {
            let (count, offset) = (o.bands[2 * b], o.bands[2 * b + 1]);
            assert_eq!(count, 2, "band {b}");
            let first = o.bands[(info.band_start + offset) as usize] as usize;
            assert_eq!(o.curves[first][0], 1.0, "the right side first");
        }
        assert_eq!(info.band_transform, [8.0, 8.0, 0.0, 0.0]);
    }

    #[test]
    fn coretext_gives_outlines_for_ink_and_none_for_a_space() {
        let shaped = shape("Hi there", 24.0, true).expect("shaped");
        assert!(
            shaped.width > 50.0 && shaped.ascent > 15.0,
            "{}",
            shaped.width
        );
        let mut o = Outlines::default();
        let mut inked = 0;
        for g in &shaped.glyphs {
            if let Some(info) = o.glyph(&g.font_name, &g.font, g.glyph) {
                inked += 1;
                assert!(info.bbox[2] > info.bbox[0] && info.bbox[3] > info.bbox[1]);
                assert!(info.bbox[3] < 1.5, "em units: {:?}", info.bbox);
            }
        }
        assert_eq!(inked, 7, "seven inked glyphs, the space none");
        // "e" repeats: built once; the space is kept too, as a glyph with no outline
        assert_eq!(o.glyph_count(), 7);
    }
}
