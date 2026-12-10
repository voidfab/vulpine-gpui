//! What [`super::Live2d`] draws, whatever reads it: a model's parameters, its meshes (UVs, triangles, a texture page,
//! a blend mode, clip masks), its texture pages, and a pose (each mesh's points, opacity and colours, and the order the
//! meshes draw in) at a set of parameter values. [`super::moc::MocModel`] reads a Live2D model through A.R.I.A's MIT
//! model core; [`super::fixture`] builds the CC0 test model from puppet2d's fox. On the CPU and pure.

/// A parameter: a named axis the model is posed on.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub id: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    /// The model's meshes or deformers are keyed on it (an unbound one moves nothing: a model may turn its head on
    /// `ParamAngleXAug`, which its physics file fills from `ParamAngleX`).
    pub bound: bool,
}

/// How a mesh's colour meets what is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Additive,
    Multiplicative,
}

/// A mesh as it never changes: its texture page, the page coordinates of its points (0..1, top left), its triangles,
/// its blend, and the meshes whose texture alpha clips it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawable {
    pub page: u32,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<u16>,
    pub blend: BlendMode,
    /// The meshes that clip it (their alpha, over one another), none for an unclipped mesh.
    pub masks: Vec<u32>,
    /// Drawn where its masks are not.
    pub inverted: bool,
    /// Drawn from both sides (the moc3's constant flag bit 2); a one-sided mesh whose triangles face away (wound
    /// clockwise on screen, y up) is culled, as Live2D's renderers cull it.
    pub double_sided: bool,
}

/// A texture page: premultiplied RGBA8, `width` x `height`.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Page {
    /// A page from straight (not premultiplied) RGBA8, as a PNG decodes.
    pub fn from_straight(width: u32, height: u32, mut rgba: Vec<u8>) -> Page {
        for px in rgba.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * a + 127) / 255) as u8;
            }
        }
        Page {
            width,
            height,
            rgba,
        }
    }

    /// A page of one colour (straight RGBA).
    pub fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Page {
        Page::from_straight(width, height, rgba.repeat((width * height) as usize))
    }

    /// The page halved until its longer edge is at most `edge`.
    pub fn fit(self, edge: u32) -> Page {
        let mut page = self;
        while page.width.max(page.height) > edge.max(1) {
            page = page.halved();
        }
        page
    }

    /// The page and every smaller level down to 1 x 1, largest first: the mip chain the GPU samples.
    pub fn mips(&self) -> Vec<Page> {
        let mut chain = vec![self.clone()];
        while let Some(last) = chain.last() {
            if last.width == 1 && last.height == 1 {
                break;
            }
            let next = last.halved();
            chain.push(next);
        }
        chain
    }

    /// Half the size each way (at least 1), each texel the mean of the up to four under it (premultiplied, so a
    /// transparent texel darkens nothing).
    pub fn halved(&self) -> Page {
        let (w, h) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 4];
                let mut n = 0;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = (x * 2 + dx, y * 2 + dy);
                    if sx < self.width && sy < self.height {
                        let at = ((sy * self.width + sx) * 4) as usize;
                        for (acc, &v) in sum.iter_mut().zip(&self.rgba[at..at + 4]) {
                            *acc += u32::from(v);
                        }
                        n += 1;
                    }
                }
                let at = ((y * w + x) * 4) as usize;
                for (out, acc) in rgba[at..at + 4].iter_mut().zip(sum) {
                    *out = ((acc + n / 2) / n) as u8;
                }
            }
        }
        Page {
            width: w,
            height: h,
            rgba,
        }
    }

    /// The alpha at `uv` (nearest texel; 0..1, top left).
    pub fn alpha(&self, uv: [f32; 2]) -> f32 {
        let x = (uv[0].clamp(0.0, 1.0) * (self.width.max(1) - 1) as f32).round() as u32;
        let y = (uv[1].clamp(0.0, 1.0) * (self.height.max(1) - 1) as f32).round() as u32;
        f32::from(self.rgba[((y * self.width + x) * 4 + 3) as usize]) / 255.0
    }
}

/// A mesh at a pose: its points in model units, its opacity, and its multiply and screen colours (RGB).
#[derive(Clone, Debug, PartialEq)]
pub struct MeshPose {
    pub points: Vec<[f32; 2]>,
    pub opacity: f32,
    pub multiply: [f32; 3],
    pub screen: [f32; 3],
}

/// The model at one set of values: each mesh's pose (`None`: its chain is switched off and it is not drawn, nor
/// used as a mask), and each mesh's place in the draw order (0 draws first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    pub meshes: Vec<Option<MeshPose>>,
    pub ranks: Vec<i32>,
}

impl Pose {
    /// The live meshes in the order they draw.
    pub fn draw_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.meshes.len())
            .filter(|&i| self.meshes[i].is_some())
            .collect();
        order.sort_by_key(|&i| (self.ranks.get(i).copied().unwrap_or(i32::MAX), i));
        order
    }
}

/// One parameter that follows another: when `from` moves, `to` is set to the same place in its own range (each side
/// of its default scaled apart). A model may fill its head turn this way through its physics file; [`super::moc`]
/// reads such pairs from it (a steady-state stand-in, not a physics simulation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follow {
    pub from: usize,
    pub to: usize,
}

/// Where `value` of `from` falls in `to`'s range: the same share of the way from the default to the end it heads for.
pub fn follow_value(from: &Param, to: &Param, value: f32) -> f32 {
    let share = if value >= from.default {
        let span = from.max - from.default;
        if span > 0.0 {
            (value - from.default) / span
        } else {
            0.0
        }
    } else {
        let span = from.default - from.min;
        if span > 0.0 {
            (value - from.default) / span
        } else {
            0.0
        }
    };
    let out = if share >= 0.0 {
        to.default + share * (to.max - to.default)
    } else {
        to.default + share * (to.default - to.min)
    };
    out.clamp(to.min.min(to.max), to.max.max(to.min))
}

/// A model the scene can draw.
pub trait Model: Send {
    /// Its parameters, in the order a pose's values come.
    fn params(&self) -> &[Param];
    /// Its meshes, in the model's own order (the order a pose's meshes come).
    fn meshes(&self) -> &[Drawable];
    /// Its texture pages, as decoded.
    fn pages(&self) -> &[Page];
    /// The parameters that follow others (none by default).
    fn follows(&self) -> &[Follow] {
        &[]
    }
    /// Model units grow downward (a moc3 as A.R.I.A reads it), so the scene turns them up on screen.
    fn y_down(&self) -> bool {
        false
    }
    /// The model at `values` (one per parameter).
    fn pose(&mut self, values: &[f32]) -> Result<Pose, String>;

    /// Its parts' names, in the order [`Model::pose_with_parts`] takes their opacities (none by default).
    fn parts(&self) -> &[String] {
        &[]
    }

    /// Each part's opacity when nothing sets it (1 for every part by default).
    fn part_defaults(&self) -> Vec<f32> {
        vec![1.0; self.parts().len()]
    }

    /// The model at `values` with each part at its opacity in `parts` (pose3 and a motion's part curves set them); a
    /// model without parts ignores them.
    fn pose_with_parts(&mut self, values: &[f32], parts: &[f32]) -> Result<Pose, String> {
        let _ = parts;
        self.pose(values)
    }

    /// What the model's files add beyond the mesh (physics, its idle motion, its expressions, pose3, the blink and
    /// lip-sync groups, hit areas), handed over once: the scene takes it when it opens (none by default).
    fn extras(&mut self) -> super::extras::Extras {
        super::extras::Extras::default()
    }

    /// The parameter named `id`.
    fn param(&self, id: &str) -> Option<usize> {
        self.params().iter().position(|p| p.id == id)
    }

    /// Every parameter at its default.
    fn defaults(&self) -> Vec<f32> {
        self.params().iter().map(|p| p.default).collect()
    }
}

/// The values with every [`Follow`] applied. A follower whose source sits at its default leaves its target as the
/// picks, the idle motion or a direct set left it (the CC0 fox's `look_x` at rest no longer pins `angle_x`, so a gaze
/// or a set on `angle_x` itself shows).
pub fn with_follows(params: &[Param], follows: &[Follow], values: &mut [f32]) {
    for f in follows {
        if let (Some(from), Some(to)) = (params.get(f.from), params.get(f.to))
            && let Some(&v) = values.get(f.from)
            && f.to < values.len()
            && (v - from.default).abs() > f32::EPSILON
        {
            values[f.to] = follow_value(from, to, v);
        }
    }
}

/// The share of a mask's alpha a masked mesh is drawn with at one spot: the masks' alpha laid over one another.
pub fn mask_coverage(alphas: &[f32], inverted: bool) -> f32 {
    let c = alphas.iter().fold(0.0f32, |acc, &a| a + acc * (1.0 - a));
    if inverted {
        1.0 - c
    } else {
        c
    }
}

/// The box (min, max, model units) the posed model covers where it is not transparent: every live, visible mesh's
/// triangles rasterized coarsely (`grid` cells across the meshes' own bounds) with their page's alpha and their masks.
/// A model's atlas margins, its FX quads and its masked-off parts do not widen it, as their points would.
pub fn opaque_bounds(model: &dyn Model, pose: &Pose, grid: usize) -> Option<([f32; 2], [f32; 2])> {
    let meshes = model.meshes();
    let pages = model.pages();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for m in pose.meshes.iter().flatten() {
        for p in &m.points {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let grid = grid.max(8);
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-6);
    let cell = span / grid as f32;
    let cols = ((hi[0] - lo[0]) / cell).ceil() as usize + 1;
    let rows = ((hi[1] - lo[1]) / cell).ceil() as usize + 1;
    let to_grid = |p: [f32; 2]| [(p[0] - lo[0]) / cell, (p[1] - lo[1]) / cell];
    // each masked mesh's coverage, cell by cell
    let raster_alpha = |i: usize, out: &mut [f32]| {
        let (Some(pose), Some(mesh)) = (&pose.meshes[i], meshes.get(i)) else {
            return;
        };
        let Some(page) = pages.get(mesh.page as usize) else {
            return;
        };
        for_each_cell(cols, rows, &to_grid, &pose.points, mesh, |at, uv| {
            let a = page.alpha(uv);
            out[at] = a + out[at] * (1.0 - a);
        });
    };
    let mut seen = vec![0.0f32; cols * rows];
    for i in pose.draw_order() {
        let (Some(p), Some(mesh)) = (&pose.meshes[i], meshes.get(i)) else {
            continue;
        };
        if p.opacity <= 0.01 {
            continue;
        }
        let mut alpha = vec![0.0f32; cols * rows];
        raster_alpha(i, &mut alpha);
        if !mesh.masks.is_empty() {
            let mut cover = vec![0.0f32; cols * rows];
            for &m in &mesh.masks {
                raster_alpha(m as usize, &mut cover);
            }
            for (a, c) in alpha.iter_mut().zip(&cover) {
                *a *= if mesh.inverted { 1.0 - c } else { *c };
            }
        }
        for (s, a) in seen.iter_mut().zip(&alpha) {
            *s = s.max(a * p.opacity);
        }
    }
    let (mut blo, mut bhi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for y in 0..rows {
        for x in 0..cols {
            if seen[y * cols + x] > 0.1 {
                let p = [lo[0] + x as f32 * cell, lo[1] + y as f32 * cell];
                blo = [blo[0].min(p[0]), blo[1].min(p[1])];
                bhi = [bhi[0].max(p[0] + cell), bhi[1].max(p[1] + cell)];
            }
        }
    }
    (blo[0] <= bhi[0]).then_some((blo, bhi))
}

/// Calls `f(cell, uv)` for each grid cell whose middle lies in one of the mesh's triangles.
fn for_each_cell(
    cols: usize,
    rows: usize,
    to_grid: &dyn Fn([f32; 2]) -> [f32; 2],
    points: &[[f32; 2]],
    mesh: &Drawable,
    mut f: impl FnMut(usize, [f32; 2]),
) {
    let edge = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    for t in mesh.triangles.as_chunks::<3>().0 {
        let ids = [usize::from(t[0]), usize::from(t[1]), usize::from(t[2])];
        if ids
            .iter()
            .any(|&i| i >= points.len() || i >= mesh.uvs.len())
        {
            continue;
        }
        let [a, b, c] = ids.map(|i| to_grid(points[i]));
        let area = edge(a, b, c);
        if area.abs() < 1e-12 {
            continue;
        }
        let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
        let x1 = (a[0].max(b[0]).max(c[0]).ceil() as usize).min(cols - 1);
        let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
        let y1 = (a[1].max(b[1]).max(c[1]).ceil() as usize).min(rows - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                let w = [
                    edge(b, c, p) / area,
                    edge(c, a, p) / area,
                    edge(a, b, p) / area,
                ];
                if w.iter().all(|&w| w >= 0.0) {
                    let [ua, ub, uc] = ids.map(|i| mesh.uvs[i]);
                    let uv = [
                        ua[0] * w[0] + ub[0] * w[1] + uc[0] * w[2],
                        ua[1] * w[0] + ub[1] * w[1] + uc[1] * w[2],
                    ];
                    f(y * cols + x, uv);
                }
            }
        }
    }
}
