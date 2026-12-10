//! The built-in fox face's texture page, painted in code at build time: no image file, no artist's model, no Live2D
//! sample. Each part of [`super::vulpi`] owns one cell of the page and is painted there with signed-distance shapes in
//! the part's own model units (so an outline is the same width wherever it is drawn), with anti-aliased edges,
//! gradients and two-tone cel shading, then stored premultiplied, as [`super::model::Page`] holds.
//!
//! The techniques are textbook (Inigo Quilez's 2D distance functions, MIT; cubic Hermite outlines; "over" compositing);
//! the colours are the host's [`FaceColors`]: every tone on the page is one of its ten colours or a mix of them, so a
//! host's palette repaints the whole face.

use super::model::Page;

/// A straight colour, display values.
pub type Rgb = [f32; 3];

/// A colour as display bytes (sRGB-encoded), as a host names it.
pub type Rgb8 = [u8; 3];

/// The face's colours, each a role. The painter has no colour of its own: every tone is one of these or a mix of two,
/// so the face wears whatever character the host hands it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceColors {
    /// The coat (the head, the ears, the shoulders) and its cel shade (the rim, the ear tips, the fur strokes).
    pub coat: Rgb8,
    pub coat_shade: Rgb8,
    /// The accent and its shade: the ears' insides, the brows, the irises.
    pub accent: Rgb8,
    pub accent_shade: Rgb8,
    /// The pale fur and its shade: the mask, the muzzle, the bib, the ear tufts, the eye whites, the teeth and the
    /// highlights.
    pub pale: Rgb8,
    pub pale_shade: Rgb8,
    /// The nose and the pupils.
    pub dark: Rgb8,
    pub dark_shade: Rgb8,
    /// Inside the mouth; the tongue and the blush are it lifted toward the pale.
    pub mouth: Rgb8,
    /// The outlines and the lid lines.
    pub outline: Rgb8,
}

/// A palette as display values, with the two coat tones the art mixes from it: the lit coat (a quarter of the way to
/// the accent) and the deep coat (two fifths of the way to the shade), which the ink edge still reads against.
#[derive(Clone, Copy, Debug)]
pub struct Tones {
    pub coat: Rgb,
    pub coat_light: Rgb,
    pub coat_shade: Rgb,
    pub coat_deep: Rgb,
    pub accent: Rgb,
    pub accent_shade: Rgb,
    pub pale: Rgb,
    pub pale_shade: Rgb,
    pub dark: Rgb,
    pub dark_shade: Rgb,
    pub mouth: Rgb,
    pub outline: Rgb,
}

/// How the face is drawn. Painted is the (smooth curves, soft gradients); faceted is the ask for "a lower poly, more
/// geometric feel": every outline straight between its points, the round parts octagons, and every colour flat over
/// each triangle of one even lattice ([`FACET_EDGE`]), each triangle a plane lit a little apart from its neighbours.
/// Same parts, same parameters, same motion: only the page differs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shading {
    #[default]
    Painted,
    Faceted,
}

impl Shading {
    /// The finish's word, as [`Shading::parse`] reads it.
    pub fn word(self) -> &'static str {
        match self {
            Shading::Painted => "painted",
            Shading::Faceted => "faceted",
        }
    }

    /// The finish by its word (`painted`, `faceted`).
    pub fn parse(word: &str) -> Option<Shading> {
        match word {
            "painted" => Some(Shading::Painted),
            "faceted" => Some(Shading::Faceted),
            _ => None,
        }
    }

    fn faceted(self) -> bool {
        self == Shading::Faceted
    }

    /// A closed outline through Hermite points: 8 steps a span painted, straight between the points faceted.
    pub fn shape(self, points: &[([f32; 2], bool)]) -> Vec<[f32; 2]> {
        match self {
            Shading::Painted => outline(points, 8),
            Shading::Faceted => outline(points, 1),
        }
    }

    pub fn circle(self, p: [f32; 2], c: [f32; 2], r: f32) -> f32 {
        match self {
            Shading::Painted => circle(p, c, r),
            Shading::Faceted => octagon(p, c, [r, r]),
        }
    }

    pub fn ellipse(self, p: [f32; 2], c: [f32; 2], r: [f32; 2]) -> f32 {
        match self {
            Shading::Painted => ellipse(p, c, r),
            Shading::Faceted => octagon(p, c, r),
        }
    }
}

impl FaceColors {
    pub fn tones(&self) -> Tones {
        let f = |c: Rgb8| c.map(|v| f32::from(v) / 255.0);
        Tones {
            coat: f(self.coat),
            coat_light: mix(f(self.coat), f(self.accent), 0.25),
            coat_shade: f(self.coat_shade),
            coat_deep: mix(f(self.coat), f(self.coat_shade), 0.4),
            accent: f(self.accent),
            accent_shade: f(self.accent_shade),
            pale: f(self.pale),
            pale_shade: f(self.pale_shade),
            dark: f(self.dark),
            dark_shade: f(self.dark_shade),
            mouth: f(self.mouth),
            outline: f(self.outline),
        }
    }
}

/// A part's place on the page (pixels: x, y, width, height) and the box of model units it covers (x0, y0, x1, y1;
/// y up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub px: [u32; 4],
    pub rect: [f32; 4],
}

impl Cell {
    /// The page coordinates (0..1, top left) of a model point inside the cell's box.
    pub fn uv(&self, p: [f32; 2], page: u32) -> [f32; 2] {
        let [x0, y0, x1, y1] = self.rect;
        let [cx, cy, w, h] = self.px.map(|v| v as f32);
        let u = (p[0] - x0) / (x1 - x0);
        let v = (y1 - p[1]) / (y1 - y0);
        [(cx + u * w) / page as f32, (cy + v * h) / page as f32]
    }

    /// Model units per texel.
    fn texel(&self) -> f32 {
        (self.rect[2] - self.rect[0]) / self.px[2] as f32
    }
}

/// Lays cells out in rows on a page of edge `page`, each a model-unit box at a density (texels per unit), 6 texels
/// apart.
pub fn pack(page: u32, parts: &[([f32; 4], f32)]) -> Vec<Cell> {
    const GAP: u32 = 6;
    let (mut x, mut y, mut row) = (GAP, GAP, 0u32);
    parts
        .iter()
        .map(|&(rect, density)| {
            let w = ((rect[2] - rect[0]) * density).ceil() as u32;
            let h = ((rect[3] - rect[1]) * density).ceil() as u32;
            if x + w + GAP > page {
                x = GAP;
                y += row + GAP;
                row = 0;
            }
            let cell = Cell {
                px: [x, y, w, h],
                rect,
            };
            x += w + GAP;
            row = row.max(h);
            cell
        })
        .collect()
}

/// The page while it is painted: premultiplied RGBA, display values.
pub struct Canvas {
    pub edge: u32,
    pub finish: Shading,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    pub fn new(edge: u32, finish: Shading) -> Canvas {
        Canvas {
            edge,
            finish,
            px: vec![[0.0; 4]; (edge * edge) as usize],
        }
    }

    /// Paints over `cell` where `sdf` (model units, negative inside) holds, in `color` at `alpha` (both may vary over
    /// the point), edges anti-aliased over one texel; `bounds` (model units) limits the texels visited.
    pub fn fill(
        &mut self,
        cell: &Cell,
        bounds: Option<[f32; 4]>,
        sdf: impl Fn([f32; 2]) -> f32,
        color: impl Fn([f32; 2]) -> Rgb,
        alpha: impl Fn([f32; 2]) -> f32,
    ) {
        let [cx, cy, w, h] = cell.px;
        let [x0, y0, x1, y1] = cell.rect;
        let t = cell.texel();
        let faceted = self.finish.faceted();
        let (mut i0, mut i1, mut j0, mut j1) = (0, w, 0, h);
        if let Some([bx0, by0, bx1, by1]) = bounds {
            let col = |x: f32| (((x - x0) / (x1 - x0)) * w as f32).clamp(0.0, w as f32);
            let row = |y: f32| (((y1 - y) / (y1 - y0)) * h as f32).clamp(0.0, h as f32);
            i0 = col(bx0 - 2.0 * t).floor() as u32;
            i1 = col(bx1 + 2.0 * t).ceil() as u32;
            j0 = row(by1 + 2.0 * t).floor() as u32;
            j1 = row(by0 - 2.0 * t).ceil() as u32;
        }
        for j in j0..j1 {
            for i in i0..i1 {
                let p = [
                    x0 + (i as f32 + 0.5) / w as f32 * (x1 - x0),
                    y1 - (j as f32 + 0.5) / h as f32 * (y1 - y0),
                ];
                let d = sdf(p);
                let cover = (0.5 - d / t).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                // faceted: the edge and the coverage stay where the shape is (a fade stays a fade); the colour is
                // the plane's (its triangle's centre), only ever darkened
                let (q, light) = if faceted { facet(p) } else { (p, 1.0) };
                let a = (cover * alpha(p)).clamp(0.0, 1.0);
                if a <= 0.0 {
                    continue;
                }
                let c = color(q).map(|v| v * light);
                let at = ((cy + j) * self.edge + cx + i) as usize;
                let dst = &mut self.px[at];
                for (d, c) in dst.iter_mut().zip(c) {
                    *d = c * a + *d * (1.0 - a);
                }
                dst[3] = a + dst[3] * (1.0 - a);
            }
        }
    }

    /// The whole cell in one colour (`color` over the point), opaque: a mesh whose shape is its own outline.
    pub fn flood(&mut self, cell: &Cell, color: impl Fn([f32; 2]) -> Rgb) {
        self.fill(cell, None, |_| -1.0, color, |_| 1.0);
    }

    /// The page, premultiplied RGBA8.
    pub fn page(&self) -> Page {
        let rgba = self
            .px
            .iter()
            .flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
            .collect();
        Page {
            width: self.edge,
            height: self.edge,
            rgba,
        }
    }
}

/// The faceted finish's plane edge, model units: the head's width over 14, the same on every part (review: a lattice
/// per cell speckled the small parts and broke at the neck).
pub const FACET_EDGE: f32 = 2.6 / 14.0;

/// The centre of the lattice triangle holding `p` (one even triangle lattice in model units, anchored at the origin,
/// so the head and the shoulders, drawn in one frame, share it) and that plane's light, 0.88 to 1 from the triangle's
/// place, so neighbouring planes read apart. Only a darkening scale of the colour: every tone stays the palette's,
/// shaded, and never brighter than it.
fn facet(p: [f32; 2]) -> ([f32; 2], f32) {
    let s = FACET_EDGE;
    let h = s * 0.866_025_4;
    let v = p[1] / h;
    let u = p[0] / s - v * 0.5;
    let (i, j) = (u.floor(), v.floor());
    let upper = (u - i) + (v - j) >= 1.0;
    let third = if upper { 2.0 / 3.0 } else { 1.0 / 3.0 };
    let (cu, cv) = (i + third, j + third);
    let q = [(cu + cv * 0.5) * s, cv * h];
    let k = (i as i32 as u32).wrapping_mul(73_856_093)
        ^ (j as i32 as u32).wrapping_mul(19_349_663)
        ^ u32::from(upper).wrapping_mul(83_492_791);
    (q, 0.88 + 0.12 * ((k % 1009) as f32 / 1008.0))
}

/// A distance sampled once per texel of a cell, so a shape filled, outlined and shaded several times is measured once.
pub struct Field {
    cell: Cell,
    d: Vec<f32>,
}

impl Field {
    /// Measured on up to eight threads, a band of rows each (the face is painted on the scene's producer thread,
    /// so the portrait shows sooner).
    pub fn new(cell: &Cell, sdf: impl Fn([f32; 2]) -> f32 + Sync) -> Field {
        let [_, _, w, h] = cell.px;
        let [x0, y0, x1, y1] = cell.rect;
        let mut d = vec![0.0f32; (w * h) as usize];
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let band = (h as usize).div_ceil(threads).max(1) * w as usize;
        std::thread::scope(|scope| {
            for (k, rows) in d.chunks_mut(band).enumerate() {
                let sdf = &sdf;
                scope.spawn(move || {
                    for (n, out) in rows.iter_mut().enumerate() {
                        let at = k * band + n;
                        let (i, j) = (at as u32 % w, at as u32 / w);
                        *out = sdf([
                            x0 + (i as f32 + 0.5) / w as f32 * (x1 - x0),
                            y1 - (j as f32 + 0.5) / h as f32 * (y1 - y0),
                        ]);
                    }
                });
            }
        });
        Field { cell: *cell, d }
    }

    /// The distance at a texel's centre (the nearest texel to `p`).
    pub fn at(&self, p: [f32; 2]) -> f32 {
        let [_, _, w, h] = self.cell.px;
        let [x0, y0, x1, y1] = self.cell.rect;
        let i = (((p[0] - x0) / (x1 - x0)) * w as f32)
            .floor()
            .clamp(0.0, w as f32 - 1.0) as u32;
        let j = (((y1 - p[1]) / (y1 - y0)) * h as f32)
            .floor()
            .clamp(0.0, h as f32 - 1.0) as u32;
        self.d[(j * w + i) as usize]
    }
}

// --- distance functions (model units, negative inside) ---

pub fn circle(p: [f32; 2], c: [f32; 2], r: f32) -> f32 {
    (p[0] - c[0]).hypot(p[1] - c[1]) - r
}

/// An ellipse's distance, close enough near its edge for anti-aliasing (the gradient-normalised implicit form).
pub fn ellipse(p: [f32; 2], c: [f32; 2], r: [f32; 2]) -> f32 {
    let (x, y) = ((p[0] - c[0]) / r[0], (p[1] - c[1]) / r[1]);
    let g = ((x / r[0]).powi(2) + (y / r[1]).powi(2)).sqrt().max(1e-6);
    (x * x + y * y - 1.0) / (2.0 * g)
}

/// An octagon inscribed in the ellipse at `c` with radii `r` (the faceted finish's round part).
pub fn octagon(p: [f32; 2], c: [f32; 2], r: [f32; 2]) -> f32 {
    let v: [[f32; 2]; 8] = std::array::from_fn(|k| {
        let a = std::f32::consts::TAU * (k as f32 + 0.5) / 8.0;
        [c[0] + r[0] * a.cos(), c[1] + r[1] * a.sin()]
    });
    polygon(p, &v)
}

/// The distance to segment ab.
pub fn segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (pa, ba) = ([p[0] - a[0], p[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
    let h = ((pa[0] * ba[0] + pa[1] * ba[1]) / (ba[0] * ba[0] + ba[1] * ba[1]).max(1e-12))
        .clamp(0.0, 1.0);
    (pa[0] - ba[0] * h).hypot(pa[1] - ba[1] * h)
}

/// The signed distance to a closed polygon (Quilez's sdPolygon).
pub fn polygon(p: [f32; 2], v: &[[f32; 2]]) -> f32 {
    let n = v.len();
    let mut d = (p[0] - v[0][0]).powi(2) + (p[1] - v[0][1]).powi(2);
    let mut s = 1.0f32;
    let mut j = n - 1;
    for i in 0..n {
        let e = [v[j][0] - v[i][0], v[j][1] - v[i][1]];
        let w = [p[0] - v[i][0], p[1] - v[i][1]];
        let h =
            ((w[0] * e[0] + w[1] * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-12)).clamp(0.0, 1.0);
        let b = [w[0] - e[0] * h, w[1] - e[1] * h];
        d = d.min(b[0] * b[0] + b[1] * b[1]);
        let c = [p[1] >= v[i][1], p[1] < v[j][1], e[0] * w[1] > e[1] * w[0]];
        if c.iter().all(|&x| x) || c.iter().all(|&x| !x) {
            s = -s;
        }
        j = i;
    }
    s * d.sqrt()
}

/// The distance to an open polyline.
pub fn polyline(p: [f32; 2], v: &[[f32; 2]]) -> f32 {
    v.windows(2)
        .map(|w| segment(p, w[0], w[1]))
        .fold(f32::MAX, f32::min)
}

/// A closed outline through `points` (each a point and whether it is sharp): cubic Hermite between them, the tangent
/// at a smooth point Catmull-Rom's, at a sharp one nothing, so a fur tuft's tip stays a tip; `steps` points a span.
pub fn outline(points: &[([f32; 2], bool)], steps: usize) -> Vec<[f32; 2]> {
    let n = points.len();
    let at = |i: usize| points[i % n].0;
    let tangent = |i: usize| {
        if points[i % n].1 {
            [0.0, 0.0]
        } else {
            let (a, b) = (at(i + n - 1), at(i + 1));
            [(b[0] - a[0]) * 0.5, (b[1] - a[1]) * 0.5]
        }
    };
    let mut out = Vec::with_capacity(n * steps);
    for i in 0..n {
        let (p0, p1, m0, m1) = (at(i), at(i + 1), tangent(i), tangent(i + 1));
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let (t2, t3) = (t * t, t * t * t);
            let h = [
                2.0 * t3 - 3.0 * t2 + 1.0,
                t3 - 2.0 * t2 + t,
                -2.0 * t3 + 3.0 * t2,
                t3 - t2,
            ];
            out.push([
                h[0] * p0[0] + h[1] * m0[0] + h[2] * p1[0] + h[3] * m1[0],
                h[0] * p0[1] + h[1] * m0[1] + h[2] * p1[1] + h[3] * m1[1],
            ]);
        }
    }
    out
}

/// A shape's left half (x <= 0, from the top middle down to the bottom middle) closed by its mirror.
pub fn mirrored(left: &[([f32; 2], bool)]) -> Vec<([f32; 2], bool)> {
    let mut all = left.to_vec();
    all.extend(
        left.iter()
            .rev()
            .filter(|(p, _)| p[0].abs() > 1e-6)
            .map(|&(p, s)| ([-p[0], p[1]], s)),
    );
    all
}

/// A polygon's box (x0, y0, x1, y1).
pub fn bounds(v: &[[f32; 2]]) -> [f32; 4] {
    v.iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        })
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
