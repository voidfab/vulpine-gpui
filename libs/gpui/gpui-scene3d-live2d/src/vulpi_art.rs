//! The built-in fox face's art: each part's box in its own model units and how it is painted on the page
//! ([`super::vulpi_paint`]). The face is designed here, in code: a round head with a forehead tuft and three fur tufts
//! down each cheek ruff, a pale mask from under the eyes to the chin, ears with shaded tips and accent insides with
//! pale tufts, a pale bib, a front muzzle, a glossy nose, big eyes (the accent deepening to the coat) with a dark ring,
//! a pupil and two highlights, inked lids with a lash flick, accent brows, a blush, a mouth with a tongue and two small
//! fangs. Every colour comes from the host's [`FaceColors`]. Outlines are 0.028 units of ink, about 7 texels at the
//! head's density, so they hold at 1x and 2x.
//!
//! Parts drawn twice (the ears, eyes, brows, blush) are painted once, as the right one; [`super::vulpi`] mirrors the
//! left.

use std::sync::{Mutex, PoisonError};

use super::model::Page;
use super::vulpi_paint::{
    bounds, mirrored, mix, pack, polygon, segment, Canvas, Cell, FaceColors, Field, Rgb, Shading,
    Tones,
};
use vulpine_gpui_motion::easing::smoothstep;

/// The page's edge, texels.
pub const PAGE_EDGE: u32 = 1024;
/// The outline's width, model units.
pub const OUT: f32 = 0.028;

/// A painted part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Ear,
    Body,
    Head,
    Blush,
    Brow,
    White,
    Iris,
    Pupil,
    Shine,
    Lower,
    Lid,
    Muzzle,
    Mouth,
    Tongue,
    Teeth,
    Line,
    Nose,
}

impl Art {
    pub const ALL: [Art; 17] = [
        Art::Ear,
        Art::Body,
        Art::Head,
        Art::Blush,
        Art::Brow,
        Art::White,
        Art::Iris,
        Art::Pupil,
        Art::Shine,
        Art::Lower,
        Art::Lid,
        Art::Muzzle,
        Art::Mouth,
        Art::Tongue,
        Art::Teeth,
        Art::Line,
        Art::Nose,
    ];

    /// The part's box in its own units (x0, y0, x1, y1) and its texels per unit.
    pub fn rect(self) -> ([f32; 4], f32) {
        match self {
            Art::Ear => ([-0.38, -0.26, 0.38, 1.0], 300.0),
            Art::Body => ([-1.02, -1.62, 1.02, -0.4], 210.0),
            Art::Head => ([-1.3, -0.92, 1.3, 1.14], 228.0),
            Art::Blush => ([-0.2, -0.1, 0.2, 0.1], 300.0),
            Art::Brow => ([-0.13, -0.05, 0.13, 0.05], 400.0),
            Art::White => ([0.0, 0.0, 0.4, 0.3], 200.0),
            Art::Iris => ([-0.165, -0.165, 0.165, 0.165], 520.0),
            Art::Pupil => ([-0.09, -0.1, 0.09, 0.1], 560.0),
            Art::Shine => ([-0.14, -0.12, 0.14, 0.14], 520.0),
            Art::Lower => ([0.0, 0.0, 0.54, 0.06], 380.0),
            Art::Lid => ([0.0, 0.0, 0.56, 0.15], 400.0),
            Art::Muzzle => ([-0.43, -0.86, 0.43, -0.1], 300.0),
            Art::Mouth => ([0.0, 0.0, 0.4, 0.3], 200.0),
            Art::Tongue => ([-0.12, -0.08, 0.12, 0.08], 400.0),
            Art::Teeth => ([-0.12, -0.05, 0.12, 0.0], 400.0),
            Art::Line => ([0.0, 0.0, 0.4, 0.05], 420.0),
            Art::Nose => ([-0.14, -0.1, 0.14, 0.08], 500.0),
        }
    }
}

/// The page and every part's cell (in [`Art::ALL`] order), painted in `palette` with `finish`.
pub struct Atlas {
    pub palette: FaceColors,
    pub finish: Shading,
    pub page: Page,
    pub cells: Vec<Cell>,
}

impl std::fmt::Debug for Atlas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Atlas")
            .field("palette", &self.palette)
            .field("finish", &self.finish)
            .field("cells", &self.cells.len())
            .finish_non_exhaustive()
    }
}

impl Atlas {
    pub fn cell(&self, art: Art) -> &Cell {
        &self.cells[art as usize]
    }
}

/// The atlas in `palette` with `finish`, painted once per process for each pair (about a tenth of a second in a
/// release build) and kept for the process, so a reopened portrait shows at once. A host hands one palette and one
/// finish at a time, so a page or two is held (4 MiB each); a host that made a new palette per face would hold a page
/// for each.
pub fn atlas(palette: &FaceColors, finish: Shading) -> &'static Atlas {
    static ATLASES: Mutex<Vec<&'static Atlas>> = Mutex::new(Vec::new());
    let find = |held: &[&'static Atlas]| {
        held.iter()
            .copied()
            .find(|a| a.palette == *palette && a.finish == finish)
    };
    if let Some(a) = find(&ATLASES.lock().unwrap_or_else(PoisonError::into_inner)) {
        return a;
    }
    // painted without the lock (review: a face in another palette never waits on this one); a second painter of the
    // same pair finds the first's page when it comes back, and its own is dropped
    let painted = paint(palette, finish);
    let mut held = ATLASES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(a) = find(&held) {
        return a;
    }
    let a: &'static Atlas = Box::leak(Box::new(painted));
    held.push(a);
    a
}

fn paint(palette: &FaceColors, finish: Shading) -> Atlas {
    let k = &palette.tones();
    // tallest first, so the rows pack tight
    let mut order: Vec<Art> = Art::ALL.to_vec();
    order.sort_by(|a, b| {
        let h = |x: &Art| {
            let (r, d) = x.rect();
            (r[3] - r[1]) * d
        };
        h(b).total_cmp(&h(a))
    });
    let packed = pack(
        PAGE_EDGE,
        &order.iter().map(|a| a.rect()).collect::<Vec<_>>(),
    );
    let mut cells = vec![packed[0]; Art::ALL.len()];
    for (art, cell) in order.iter().zip(packed) {
        cells[*art as usize] = cell;
    }
    let mut c = Canvas::new(PAGE_EDGE, finish);
    let at = |a: Art| cells[a as usize];
    head(&mut c, &at(Art::Head), k);
    ear(&mut c, &at(Art::Ear), k);
    body(&mut c, &at(Art::Body), k);
    muzzle(&mut c, &at(Art::Muzzle), k);
    nose(&mut c, &at(Art::Nose), k);
    eyes(
        &mut c,
        [
            &at(Art::White),
            &at(Art::Iris),
            &at(Art::Pupil),
            &at(Art::Shine),
        ],
        k,
    );
    lids(&mut c, &at(Art::Lid), &at(Art::Lower), k);
    face_bits(&mut c, &at(Art::Brow), &at(Art::Blush), k);
    mouth(
        &mut c,
        [
            &at(Art::Mouth),
            &at(Art::Tongue),
            &at(Art::Teeth),
            &at(Art::Line),
        ],
        k,
    );
    Atlas {
        palette: *palette,
        finish,
        page: c.page(),
        cells,
    }
}

const fn s(x: f32, y: f32) -> ([f32; 2], bool) {
    ([x, y], false)
}

const fn tip(x: f32, y: f32) -> ([f32; 2], bool) {
    ([x, y], true)
}

/// A stroke along `centre` (x ascending), `width(x)` wide: a polygon.
fn stroke(centre: &[[f32; 2]], width: impl Fn(f32) -> f32) -> Vec<[f32; 2]> {
    let mut top: Vec<[f32; 2]> = centre
        .iter()
        .map(|p| [p[0], p[1] + width(p[0]) / 2.0])
        .collect();
    let bottom = centre
        .iter()
        .rev()
        .map(|p| [p[0], p[1] - width(p[0]) / 2.0]);
    top.extend(bottom);
    top
}

fn always(_: [f32; 2]) -> f32 {
    1.0
}

// --- the head ---

/// The head's silhouette, the forehead tuft joined in.
pub fn head_outline(f: Shading) -> (Vec<[f32; 2]>, Vec<[f32; 2]>) {
    let left = [
        s(0.0, 1.0),
        s(-0.40, 0.95),
        s(-0.74, 0.77),
        s(-0.93, 0.45),
        s(-0.99, 0.12),
        s(-1.05, -0.07),
        tip(-1.26, -0.22),
        s(-1.03, -0.29),
        tip(-1.15, -0.45),
        s(-0.89, -0.50),
        tip(-0.93, -0.63),
        s(-0.66, -0.66),
        s(-0.40, -0.75),
        s(0.0, -0.83),
    ];
    let tuft = [
        s(-0.16, 0.93),
        tip(-0.04, 1.12),
        s(0.03, 1.01),
        tip(0.13, 1.09),
        s(0.19, 0.92),
        s(0.0, 0.86),
    ];
    (f.shape(&mirrored(&left)), f.shape(&tuft))
}

fn head(c: &mut Canvas, cell: &Cell, k: &Tones) {
    let f = c.finish;
    let (sil, tuft) = head_outline(f);
    let d = Field::new(cell, |p| polygon(p, &sil).min(polygon(p, &tuft)));
    // the pale mask under the eyes, the coat running down the bridge of the nose in a point
    let mask_left = [
        tip(0.0, -0.2),
        s(-0.06, -0.1),
        s(-0.14, -0.04),
        s(-0.27, -0.045),
        s(-0.50, -0.07),
        s(-0.73, -0.01),
        s(-0.93, 0.03),
        s(-1.4, -0.1),
        s(-1.4, -1.0),
        s(0.0, -1.0),
    ];
    let mask = f.shape(&mirrored(&mask_left));
    let b = Some(cell.rect);
    c.fill(cell, b, |p| d.at(p), |_| k.outline, always);
    c.fill(
        cell,
        b,
        |p| d.at(p) + OUT,
        |p| {
            // lit from the upper left: the lit coat on the brow, the rim in a cel shade
            let lit = 1.0 - smoothstep(0.0, 0.85, (p[0] + 0.15).hypot(p[1] - 0.55));
            let base = mix(k.coat, k.coat_light, lit * 0.9);
            let rim = smoothstep(-0.13, -0.095, d.at(p) + OUT)
                * (0.55 + 0.45 * smoothstep(-0.6, 0.9, p[0]));
            mix(base, k.coat_deep, rim)
        },
        always,
    );
    // a soft shine on the crown, lit from the upper left
    c.fill(
        cell,
        Some([-0.85, 0.35, 0.6, 1.1]),
        |p| {
            f.circle(p, [-0.12, 0.2], 0.72)
                .max(-f.circle(p, [-0.05, 0.08], 0.7))
        },
        |_| mix(k.pale, k.accent, 0.35),
        |p| 0.32 * smoothstep(0.0, -OUT, d.at(p) + OUT) * smoothstep(0.55, -0.6, p[0]),
    );
    // the pale mask, under the eyes to the chin and out to the ruff
    c.fill(
        cell,
        Some([-1.3, -0.92, 1.3, 0.12]),
        |p| polygon(p, &mask).max(d.at(p) + OUT),
        |p| {
            let chin = smoothstep(-0.42, -0.78, p[1]);
            let rim = smoothstep(-0.12, -0.08, d.at(p) + OUT) * 0.5;
            mix(k.pale, k.pale_shade, (chin * 0.75).max(rim))
        },
        always,
    );
    // fur: three strokes on the brow and two in each ruff
    let fur: [([f32; 2], [f32; 2], Rgb, f32); 7] = [
        ([-0.05, 0.80], [-0.025, 0.71], k.coat_shade, 0.4),
        ([0.05, 0.81], [0.045, 0.72], k.coat_shade, 0.4),
        ([-0.14, 0.77], [-0.10, 0.70], k.coat_shade, 0.3),
        ([-0.98, -0.18], [-0.84, -0.20], k.pale_shade, 0.9),
        ([-0.93, -0.40], [-0.80, -0.38], k.pale_shade, 0.9),
        ([0.98, -0.18], [0.84, -0.20], k.pale_shade, 0.9),
        ([0.93, -0.40], [0.80, -0.38], k.pale_shade, 0.9),
    ];
    for (a, z, color, alpha) in fur {
        c.fill(
            cell,
            Some([
                a[0].min(z[0]),
                a[1].min(z[1]),
                a[0].max(z[0]),
                a[1].max(z[1]),
            ]),
            |p| segment(p, a, z) - 0.011,
            |_| color,
            |p| alpha * smoothstep(0.0, -OUT, d.at(p) + OUT),
        );
    }
}

// --- an ear (the right one, its base at the origin, pointing up) ---

fn ear(c: &mut Canvas, cell: &Cell, k: &Tones) {
    let f = c.finish;
    let outer = f.shape(&[
        s(-0.35, -0.22),
        s(-0.31, 0.18),
        s(-0.17, 0.58),
        tip(-0.01, 0.95),
        s(0.12, 0.70),
        s(0.28, 0.28),
        s(0.35, -0.22),
        s(0.0, -0.26),
    ]);
    let d = Field::new(cell, |p| polygon(p, &outer));
    let inner = f.shape(&[
        s(-0.21, -0.14),
        s(-0.16, 0.28),
        tip(-0.03, 0.70),
        s(0.08, 0.42),
        s(0.19, -0.14),
        s(0.0, -0.2),
    ]);
    let tufts = f.shape(&[
        s(-0.24, -0.16),
        tip(-0.18, 0.15),
        s(-0.10, 0.03),
        tip(-0.06, 0.30),
        s(0.0, 0.07),
        tip(0.07, 0.25),
        s(0.11, 0.03),
        tip(0.18, 0.13),
        s(0.22, -0.16),
        s(0.0, -0.22),
    ]);
    let b = Some(cell.rect);
    c.fill(cell, b, |p| d.at(p), |_| k.outline, always);
    c.fill(
        cell,
        b,
        |p| d.at(p) + OUT,
        |p| {
            let base = mix(k.coat_light, k.coat, smoothstep(-0.1, 0.5, p[1]));
            // the deep-coat tip (the ink edge still reads against it), its edge ragged like fur
            let edge = 0.60 + 0.03 * (p[0] * 47.0).sin();
            mix(
                base,
                k.coat_deep,
                smoothstep(edge - 0.015, edge + 0.015, p[1]),
            )
        },
        always,
    );
    c.fill(
        cell,
        Some(bounds(&inner)),
        |p| polygon(p, &inner),
        |p| mix(k.accent, k.accent_shade, smoothstep(-0.1, 0.55, p[1])),
        |p| smoothstep(0.75, 0.45, p[1]),
    );
    c.fill(
        cell,
        Some(bounds(&tufts)),
        |p| polygon(p, &tufts),
        |p| mix(k.pale, k.pale_shade, 0.3 * smoothstep(-0.1, 0.25, p[1])),
        |_| 0.97,
    );
}

// --- the bib and shoulders ---

fn body(c: &mut Canvas, cell: &Cell, k: &Tones) {
    let f = c.finish;
    let neck = f.shape(&mirrored(&[
        s(0.0, -0.42),
        s(-0.44, -0.47),
        s(-0.64, -0.76),
        s(-0.84, -1.16),
        s(-1.0, -1.62),
        s(0.0, -1.66),
    ]));
    let bib = f.shape(&mirrored(&[
        s(0.0, -0.52),
        s(-0.40, -0.60),
        s(-0.54, -0.84),
        tip(-0.64, -1.02),
        s(-0.49, -1.04),
        tip(-0.57, -1.23),
        s(-0.39, -1.20),
        tip(-0.36, -1.41),
        s(-0.19, -1.30),
        tip(0.0, -1.47),
    ]));
    let fade = |p: [f32; 2]| smoothstep(-1.6, -1.28, p[1]);
    let dn = Field::new(cell, |p| polygon(p, &neck));
    let db = Field::new(cell, |p| polygon(p, &bib));
    let b = Some(cell.rect);
    c.fill(cell, b, |p| dn.at(p), |_| k.outline, fade);
    c.fill(
        cell,
        b,
        |p| dn.at(p) + OUT,
        |p| mix(k.coat, k.coat_deep, smoothstep(0.3, 0.95, p[0].abs())),
        fade,
    );
    // the head's soft shadow on the neck and the bib
    c.fill(
        cell,
        b,
        |p| dn.at(p),
        |_| k.coat_shade,
        |p| 0.35 * fade(p) * smoothstep(0.0, -0.25, f.ellipse(p, [0.0, -0.5], [0.8, 0.26])),
    );
    c.fill(cell, b, |p| db.at(p), |_| k.outline, fade);
    c.fill(
        cell,
        b,
        |p| db.at(p) + OUT,
        |p| {
            // the chin's shadow on the bib
            let under = smoothstep(-0.95, -0.6, p[1]) * smoothstep(0.55, 0.0, p[0].abs());
            mix(k.pale, k.pale_shade, under * 0.8)
        },
        fade,
    );
}

// --- the muzzle and nose ---

fn muzzle(c: &mut Canvas, cell: &Cell, k: &Tones) {
    let f = c.finish;
    let outline_ = f.shape(&mirrored(&[
        s(0.0, -0.13),
        s(-0.17, -0.17),
        s(-0.31, -0.30),
        s(-0.39, -0.47),
        s(-0.33, -0.65),
        s(-0.18, -0.77),
        s(0.0, -0.81),
    ]));
    let d = Field::new(cell, |p| polygon(p, &outline_));
    let b = Some(cell.rect);
    // ink only round the chin; the top melts into the pale mask
    c.fill(
        cell,
        b,
        |p| d.at(p),
        |_| mix(k.outline, k.pale_shade, 0.35),
        |p| smoothstep(-0.46, -0.6, p[1]),
    );
    c.fill(
        cell,
        b,
        |p| d.at(p) + 0.02,
        |p| {
            let chin = smoothstep(-0.58, -0.78, p[1]);
            mix(k.pale, k.pale_shade, chin * 0.7)
        },
        |p| smoothstep(-0.22, -0.3, p[1]),
    );
    // the nose's soft shadow, the philtrum, the whisker spots
    c.fill(
        cell,
        Some([-0.16, -0.42, 0.16, -0.3]),
        |p| f.ellipse(p, [0.0, -0.355], [0.13, 0.045]),
        |_| k.pale_shade,
        |p| 0.45 * smoothstep(0.0, -0.04, f.ellipse(p, [0.0, -0.355], [0.13, 0.045])),
    );
    c.fill(
        cell,
        Some([-0.02, -0.48, 0.02, -0.3]),
        |p| segment(p, [0.0, -0.31], [0.0, -0.468]) - 0.0075,
        |_| k.outline,
        always,
    );
    for x in [-1.0f32, 1.0] {
        for (dx, y) in [(0.17, -0.40), (0.225, -0.445), (0.16, -0.47)] {
            c.fill(
                cell,
                Some([x * dx - 0.02, y - 0.02, x * dx + 0.02, y + 0.02]),
                |p| f.circle(p, [x * dx, y], 0.011),
                |_| mix(k.pale_shade, k.coat, 0.45),
                |_| 0.85,
            );
        }
    }
}

fn nose(c: &mut Canvas, cell: &Cell, k: &Tones) {
    let f = c.finish;
    let tri = [[-0.083, 0.024], [0.083, 0.024], [0.0, -0.052]];
    let b = Some(cell.rect);
    c.fill(
        cell,
        b,
        |p| polygon(p, &tri) - 0.028,
        |p| {
            let lit = mix(k.dark, k.pale_shade, 0.3);
            mix(k.dark, lit, smoothstep(-0.06, 0.05, p[1]))
        },
        always,
    );
    c.fill(
        cell,
        b,
        |p| f.ellipse(p, [-0.035, 0.026], [0.036, 0.016]),
        |_| k.pale,
        |_| 0.85,
    );
    c.fill(
        cell,
        b,
        |p| f.circle(p, [0.045, 0.03], 0.009),
        |_| k.pale,
        |_| 0.6,
    );
}

// --- the eyes ---

fn eyes(c: &mut Canvas, [white, iris, pupil, shine]: [&Cell; 4], k: &Tones) {
    let f = c.finish;
    // the white fills its mesh; the lid's shadow darkens its top
    c.flood(white, |p| {
        mix(k.pale, k.pale_shade, smoothstep(0.17, 0.3, p[1]))
    });
    let r = 0.15;
    let b = Some(iris.rect);
    c.fill(
        iris,
        b,
        |p| f.circle(p, [0.0, 0.0], r),
        |_| k.coat_shade,
        always,
    );
    c.fill(
        iris,
        b,
        |p| f.circle(p, [0.0, 0.0], r - 0.016),
        |p| {
            // the accent below deepening to the coat at the top, as the 3D fox's eyes are
            let base = mix(k.accent, k.coat, smoothstep(-0.12, 0.11, p[1]));
            let rim = smoothstep(0.08, 0.13, p[0].hypot(p[1]));
            let fibre = 0.5 + 0.5 * (p[1].atan2(p[0]) * 15.0).sin();
            let lid = smoothstep(0.04, 0.145, p[1]) * 0.6;
            let c = mix(
                base,
                mix(k.coat, k.coat_shade, 0.5),
                rim * 0.65 + fibre * 0.08,
            );
            mix(c, k.coat_shade, lid)
        },
        always,
    );
    c.fill(
        iris,
        b,
        |p| f.ellipse(p, [0.0, -0.077], [0.082, 0.034]),
        |_| mix(k.accent, k.pale, 0.5),
        |_| 0.45,
    );
    c.fill(
        pupil,
        Some(pupil.rect),
        |p| f.ellipse(p, [0.0, 0.0], [0.056, 0.072]),
        |_| k.dark_shade,
        always,
    );
    let b = Some(shine.rect);
    c.fill(
        shine,
        b,
        |p| f.ellipse(p, [-0.05, 0.06], [0.048, 0.037]),
        |_| k.pale,
        |_| 0.96,
    );
    c.fill(
        shine,
        b,
        |p| f.circle(p, [0.06, -0.054], 0.02),
        |_| k.pale,
        |_| 0.9,
    );
    c.fill(
        shine,
        b,
        |p| f.circle(p, [-0.085, -0.014], 0.01),
        |_| k.pale,
        |_| 0.7,
    );
}

/// The upper lid's ink (inner end at x 0, outer at 0.48; its line at y 0.045) with the lash flick, and the lower
/// lid's softer line.
fn lids(c: &mut Canvas, lid: &Cell, lower: &Cell, k: &Tones) {
    let line: Vec<[f32; 2]> = (0..=24)
        .map(|i| {
            let x = 0.015 + 0.5 * i as f32 / 24.0;
            [x, 0.045 + 0.006 * (x / 0.5)]
        })
        .collect();
    let body = stroke(&line, |x| {
        0.014 + 0.036 * smoothstep(0.0, 0.32, x) - 0.01 * smoothstep(0.44, 0.52, x)
    });
    let wing = [[0.42, 0.034], [0.55, 0.128], [0.505, 0.054], [0.49, 0.03]];
    let b = Some(lid.rect);
    c.fill(
        lid,
        b,
        |p| (polygon(p, &body) - 0.004).min(polygon(p, &wing) - 0.002),
        |_| k.outline,
        always,
    );
    let low: Vec<[f32; 2]> = (0..=16)
        .map(|i| [0.02 + 0.5 * i as f32 / 16.0, 0.03])
        .collect();
    let band = stroke(&low, |x| 0.009 + 0.009 * smoothstep(0.1, 0.45, x));
    c.fill(
        lower,
        Some(lower.rect),
        |p| polygon(p, &band) - 0.002,
        |_| mix(k.outline, k.coat, 0.35),
        |p| smoothstep(0.12, 0.34, p[0]),
    );
}

fn face_bits(c: &mut Canvas, brow: &Cell, blush: &Cell, k: &Tones) {
    let f = c.finish;
    // a brow in the accent, thick at its inner end (x < 0) and tapering out
    let shape_ = f.shape(&[
        s(-0.114, 0.0),
        s(-0.098, 0.03),
        s(0.0, 0.034),
        s(0.096, 0.015),
        tip(0.124, 0.0),
        s(0.09, -0.01),
        s(0.0, -0.014),
        s(-0.098, -0.024),
    ]);
    c.fill(
        brow,
        Some(brow.rect),
        |p| polygon(p, &shape_),
        |p| mix(k.accent_shade, k.accent, smoothstep(-0.1, 0.12, p[0])),
        always,
    );
    let b = Some(blush.rect);
    c.fill(
        blush,
        b,
        |p| f.ellipse(p, [0.0, 0.0], [0.17, 0.08]),
        |_| mix(k.mouth, k.pale, 0.45),
        |p| 0.7 * (1.0 - smoothstep(0.2, 1.0, (p[0] / 0.17).hypot(p[1] / 0.08))),
    );
    for x in [-0.07f32, 0.0, 0.07] {
        c.fill(
            blush,
            b,
            |p| segment(p, [x - 0.018, -0.03], [x + 0.018, 0.03]) - 0.006,
            |_| mix(k.mouth, k.pale, 0.25),
            |_| 0.55,
        );
    }
}

fn mouth(c: &mut Canvas, [inside, tongue, teeth, line]: [&Cell; 4], k: &Tones) {
    let f = c.finish;
    c.flood(inside, |p| {
        mix(
            mix(k.mouth, k.pale, 0.2),
            mix(k.mouth, k.dark_shade, 0.4),
            smoothstep(0.0, 0.3, p[1]),
        )
    });
    let b = Some(tongue.rect);
    c.fill(
        tongue,
        b,
        |p| f.ellipse(p, [0.0, -0.01], [0.09, 0.06]),
        |p| {
            mix(
                mix(k.mouth, k.pale, 0.4),
                mix(k.mouth, k.pale, 0.6),
                smoothstep(-0.05, 0.04, p[1]),
            )
        },
        always,
    );
    c.fill(
        tongue,
        b,
        |p| segment(p, [0.0, 0.045], [0.0, 0.005]) - 0.005,
        |_| mix(k.mouth, k.pale, 0.2),
        |_| 0.6,
    );
    for x in [-1.0f32, 1.0] {
        let fang = [[x * 0.088, 0.002], [x * 0.042, 0.002], [x * 0.066, -0.038]];
        c.fill(
            teeth,
            Some(teeth.rect),
            |p| polygon(p, &fang) - 0.003,
            |_| k.pale,
            always,
        );
    }
    let centre: Vec<[f32; 2]> = (0..=20)
        .map(|i| [0.015 + 0.37 * i as f32 / 20.0, 0.025])
        .collect();
    let band = stroke(&centre, |x| {
        let m = 1.0 - ((x - 0.2) / 0.185).abs().min(1.0);
        0.012 + 0.013 * m
    });
    c.fill(
        line,
        Some(line.rect),
        |p| polygon(p, &band) - 0.004,
        |_| k.outline,
        always,
    );
}
