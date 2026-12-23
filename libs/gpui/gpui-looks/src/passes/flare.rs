//! flare: a ghost-ray lens flare baked to a sprite from a lens prescription, written from standard optics. A ghost is
//! light that two surfaces reflect: forward to the second, back to the first, forward to the sensor.
//!
//! - [`Lens`]: the plain-text `.lens` prescription (a row per surface: radius, thickness, index, Abbe number,
//!   semi-aperture, coating; `stop` in the radius column marks the aperture stop; radius 0 is flat). The `.lens` text
//!   format is FlareSim's (<https://github.com/LocalStarlight/flaresim_nuke>); no code or data is taken from it. Three
//!   prescriptions typed from patents ship with the crate ([`LENSES`]).
//! - [`trace_ghost`]: one ray of one wavelength through one ghost pair: Snell's law at every surface, the two
//!   reflections weighted by Fresnel with a single-layer quarter-wave coating (MgF2 at 550 nm) where the row says
//!   coated, the other surfaces' transmission, the index at the wavelength from the glass's index and Abbe number.
//! - [`bake`]: every ghost pair for one source direction, a pupil grid of rays at three wavelengths, splatted into a
//!   [`FlareSprite`] (RGBA half floats, `px` square over the sensor). On the CPU, once per source position:
//!   [`FlareCache`] bakes again only when the direction, the size or the lens changes, never per frame (0 frames at rest).
//! - [`composite`]: a sprite added over a linear RGBA frame at a point, scaled by a gain.
//! - For a light that moves: [`bake_banded`] (the same bake on eight threads), [`live::Baker`] (the bake off the
//!   caller's thread, the newest ask winning), [`live::Follow`] (coarse while the light moves, fine once it rests),
//!   [`pass::FlarePass`] (the sprite on the GPU, two bakes cross-faded, with the light's own glare), and [`Lens::aim`]
//!   / [`Lens::image_of`] (a point on the picture to a source direction and back).

use std::f32::consts::PI;

/// The prescriptions the crate carries: (id, text). A lens of the Tessar type (4 elements; US patent
/// 1,849,681), of the Sonnar type (6; US 1,998,704) and a fast one of the Nikkor type (7; US 4,621,909). The radii,
/// thicknesses and glasses are the patents'; the semi-apertures, the back focus, the Sonnar's stop and the coating
/// column are our own
/// estimates (`flare/lenses.py` works them out and writes the files).
pub const LENSES: [(&str, &str); 3] = [
    (
        "tessar-100mm-f5.6",
        include_str!("flare/tessar-100mm-f5.6.lens"),
    ),
    (
        "sonnar-100mm-f2",
        include_str!("flare/sonnar-100mm-f2.lens"),
    ),
    (
        "nikkor-50mm-f1.2",
        include_str!("flare/nikkor-50mm-f1.2.lens"),
    ),
];

/// The three wavelengths a bake traces, nanometres, and the channel each lands in (red, green, blue).
pub const WAVELENGTHS: [f32; 3] = [650.0, 540.0, 460.0];
/// The coating's design wavelength (nm) and index (MgF2).
const COATING_DESIGN: f32 = 550.0;
const COATING_INDEX: f32 = 1.38;
/// Fraunhofer d, F and C lines (nm): the Abbe number's definition.
const LINE_D: f32 = 587.56;
const LINE_F: f32 = 486.13;
const LINE_C: f32 = 656.27;

/// One surface of a prescription.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// Radius of curvature, mm (0: flat). Positive: the centre lies behind the vertex (toward the sensor).
    pub radius: f32,
    /// Distance to the next surface (the last row's: to the sensor), mm.
    pub thickness: f32,
    /// Index of the medium after this surface at the d line (1: air).
    pub ior: f32,
    /// Abbe number of that medium (0: no dispersion).
    pub abbe: f32,
    /// Clear semi-aperture, mm.
    pub semi_aperture: f32,
    /// Coated (a quarter-wave anti-reflection layer) or bare.
    pub coated: bool,
    /// The aperture stop.
    pub stop: bool,
}

/// A lens prescription: surfaces front to back.
#[derive(Clone, Debug, PartialEq)]
pub struct Lens {
    pub name: String,
    pub focal_length: f32,
    pub surfaces: Vec<Surface>,
}

/// Why a prescription did not read.
#[derive(Clone, Debug, PartialEq)]
pub enum LensError {
    /// A surface row at this line has the wrong number of columns or a column that is not a number.
    Row(usize),
    /// No surfaces.
    Empty,
}

impl std::fmt::Display for LensError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LensError::Row(line) => write!(
                f,
                "line {line}: a surface row is radius thickness ior abbe semi_ap coating"
            ),
            LensError::Empty => write!(f, "no surfaces"),
        }
    }
}

impl std::error::Error for LensError {}

impl Lens {
    /// Reads the plain-text `.lens` format: `name:` and `focal_length:` lines, then a row per surface after
    /// `surfaces:`; `#` starts a comment.
    pub fn parse(text: &str) -> Result<Lens, LensError> {
        let mut name = String::new();
        let mut focal_length = 0.0;
        let mut surfaces = Vec::new();
        let mut in_surfaces = false;
        for (n, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(v) = line.strip_prefix("name:") {
                name = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("focal_length:") {
                focal_length = v.trim().parse().map_err(|_| LensError::Row(n + 1))?;
            } else if line.starts_with("surfaces:") {
                in_surfaces = true;
            } else if in_surfaces {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() != 6 {
                    return Err(LensError::Row(n + 1));
                }
                let num = |s: &str| s.parse::<f32>().map_err(|_| LensError::Row(n + 1));
                let stop = cols[0].eq_ignore_ascii_case("stop");
                surfaces.push(Surface {
                    radius: if stop { 0.0 } else { num(cols[0])? },
                    thickness: num(cols[1])?,
                    ior: num(cols[2])?,
                    abbe: num(cols[3])?,
                    semi_aperture: num(cols[4])?,
                    coated: num(cols[5])? > 0.0,
                    stop,
                });
            }
        }
        if surfaces.is_empty() {
            return Err(LensError::Empty);
        }
        Ok(Lens {
            name,
            focal_length,
            surfaces,
        })
    }

    /// Each surface's vertex on the axis (mm, the front vertex at 0) and the sensor's.
    pub fn vertices(&self) -> (Vec<f32>, f32) {
        let mut z = 0.0;
        let mut at = Vec::with_capacity(self.surfaces.len());
        for s in &self.surfaces {
            at.push(z);
            z += s.thickness;
        }
        (at, z)
    }

    /// A digest of the prescription (every surface's numbers and flags, and the focal length; not the name): two
    /// lenses with the same rows bake the same flare.
    pub fn digest(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        let mut eat = |bits: u32| {
            for b in bits.to_le_bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        eat(self.focal_length.to_bits());
        for s in &self.surfaces {
            for v in [s.radius, s.thickness, s.ior, s.abbe, s.semi_aperture] {
                eat(v.to_bits());
            }
            eat(u32::from(s.coated) | u32::from(s.stop) << 1);
        }
        h
    }

    /// The ghost pairs: every two surfaces that reflect (the stop does not), front one first.
    pub fn pairs(&self) -> Vec<(usize, usize)> {
        let n = self.surfaces.len();
        let mut out = Vec::new();
        for a in 0..n {
            for b in a + 1..n {
                if !self.surfaces[a].stop && !self.surfaces[b].stop {
                    out.push((a, b));
                }
            }
        }
        out
    }

    /// Where a far source at `src_dir` (its angles off the axis, radians, across and up) is imaged on the sensor, mm
    /// from the axis (x across, y up): the paraxial image, `f · tan θ`. A flare's ghosts lie on the line through this
    /// point and the axis.
    pub fn image_of(&self, src_dir: [f32; 2]) -> [f32; 2] {
        src_dir.map(|angle| self.focal_length * angle.tan())
    }

    /// The source direction whose image lands at `image` (mm from the axis): [`Lens::image_of`] turned round, for a
    /// host that knows where on the picture the light is (a pointer) and wants its flare.
    pub fn aim(&self, image: [f32; 2]) -> [f32; 2] {
        if self.focal_length <= 0.0 {
            return [0.0, 0.0];
        }
        image.map(|mm| (mm / self.focal_length).atan())
    }

    /// The index of the medium after surface `i` at `lambda` nm (before the front surface: air).
    fn index_after(&self, i: Option<usize>, lambda: f32) -> f32 {
        let Some(s) = i.map(|i| self.surfaces[i]) else {
            return 1.0;
        };
        index_at(s.ior, s.abbe, lambda)
    }
}

/// The index at `lambda` nm of a glass of index `nd` and Abbe number `vd`, on Cauchy's two-term curve through the
/// d line with the F to C spread the Abbe number gives.
pub fn index_at(nd: f32, vd: f32, lambda: f32) -> f32 {
    if vd <= 0.0 || nd <= 1.0 {
        return nd;
    }
    let inv2 = |l: f32| 1.0 / (l * l);
    let b = (nd - 1.0) / vd / (inv2(LINE_F) - inv2(LINE_C));
    nd + b * (inv2(lambda) - inv2(LINE_D))
}

type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn normalize(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 {
        scale(a, 1.0 / l)
    } else {
        a
    }
}

/// A ray: where it is and where it goes (unit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: [f32; 3],
    pub dir: [f32; 3],
}

/// The iris at the aperture stop: how many straight blades close it, how far it is open and how it is turned. A flare's
/// ghosts are pictures of this opening, so six blades stopped down throw hexagons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iris {
    /// The blades (under 3: a round opening).
    pub blades: u32,
    /// The opening as a share of the stop's semi-aperture, 0..1 (1: wide open).
    pub open: f32,
    /// The polygon's turn, radians.
    pub turn: f32,
}

impl Iris {
    /// The prescription's own stop: round and wide open.
    pub const ROUND: Iris = Iris {
        blades: 0,
        open: 1.0,
        turn: 0.0,
    };

    /// Whether a ray at (x, y) on a stop of semi-aperture `semi` gets through.
    pub fn passes(&self, x: f32, y: f32, semi: f32) -> bool {
        let reach = semi * self.open.clamp(0.0, 1.0);
        let r = x.hypot(y);
        if self.blades < 3 {
            return r <= reach;
        }
        // a regular polygon inside the round opening: the distance along the nearest blade's normal
        let sector = std::f32::consts::TAU / self.blades as f32;
        let a = (y.atan2(x) - self.turn).rem_euclid(sector) - sector * 0.5;
        r * a.cos() <= reach * (sector * 0.5).cos()
    }
}

/// Where surface `i` meets the ray, inside its clear aperture (the stop's is `iris`), and the surface's normal there
/// (facing the ray).
fn hit_iris(lens: &Lens, at: &[f32], i: usize, ray: &Ray, iris: &Iris) -> Option<(V3, V3)> {
    let s = lens.surfaces[i];
    let z = at[i];
    let (p, n) = if s.radius == 0.0 {
        if ray.dir[2].abs() < 1e-9 {
            return None;
        }
        let t = (z - ray.origin[2]) / ray.dir[2];
        if t <= 1e-5 {
            return None;
        }
        (add(ray.origin, scale(ray.dir, t)), [0.0, 0.0, -1.0])
    } else {
        let c = [0.0, 0.0, z + s.radius];
        let oc = add(ray.origin, scale(c, -1.0));
        let b = dot(oc, ray.dir);
        let disc = b * b - (dot(oc, oc) - s.radius * s.radius);
        if disc < 0.0 {
            return None;
        }
        let root = disc.sqrt();
        // the cap on the vertex's side of the sphere
        let on_cap = |t: f32| {
            let p = add(ray.origin, scale(ray.dir, t));
            t > 1e-5 && (p[2] - c[2]) * s.radius <= 0.0
        };
        let t = [-b - root, -b + root].into_iter().find(|t| on_cap(*t))?;
        let p = add(ray.origin, scale(ray.dir, t));
        (p, scale(add(p, scale(c, -1.0)), 1.0 / s.radius))
    };
    if p[0].hypot(p[1]) > s.semi_aperture {
        return None;
    }
    if s.stop && *iris != Iris::ROUND && !iris.passes(p[0], p[1], s.semi_aperture) {
        return None;
    }
    let n = if dot(n, ray.dir) > 0.0 {
        scale(n, -1.0)
    } else {
        n
    };
    Some((p, n))
}

/// Snell's law: `d` from index `n1` into `n2` across normal `n` (facing `d`); `None` on total internal reflection.
fn refract(d: V3, n: V3, n1: f32, n2: f32) -> Option<V3> {
    let eta = n1 / n2;
    let cos_i = -dot(d, n);
    let k = 1.0 - eta * eta * (1.0 - cos_i * cos_i);
    if k < 0.0 {
        return None;
    }
    Some(normalize(add(
        scale(d, eta),
        scale(n, eta * cos_i - k.sqrt()),
    )))
}

fn reflect(d: V3, n: V3) -> V3 {
    add(d, scale(n, -2.0 * dot(d, n)))
}

/// Unpolarized reflectance from `n1` into `n2` at incidence cosine `cos_i`: bare Fresnel, or with a quarter-wave
/// MgF2 layer designed at 550 nm (normal-incidence amplitudes, the layer's phase at the angle inside it).
pub fn reflectance(n1: f32, n2: f32, cos_i: f32, lambda: f32, coated: bool) -> f32 {
    let cos_i = cos_i.clamp(0.0, 1.0);
    let sin_i = (1.0 - cos_i * cos_i).sqrt();
    if !coated {
        let sin_t = n1 / n2 * sin_i;
        if sin_t >= 1.0 {
            return 1.0;
        }
        let cos_t = (1.0 - sin_t * sin_t).sqrt();
        let rs = (n1 * cos_i - n2 * cos_t) / (n1 * cos_i + n2 * cos_t);
        let rp = (n1 * cos_t - n2 * cos_i) / (n1 * cos_t + n2 * cos_i);
        return 0.5 * (rs * rs + rp * rp);
    }
    let nc = COATING_INDEX;
    let sin_c = n1 / nc * sin_i;
    if sin_c >= 1.0 {
        return 1.0;
    }
    let cos_c = (1.0 - sin_c * sin_c).sqrt();
    let r1 = (n1 - nc) / (n1 + nc);
    let r2 = (nc - n2) / (nc + n2);
    // the round trip's phase in a layer a quarter of the design wavelength thick
    let delta = PI * COATING_DESIGN / lambda * cos_c;
    let (c, s) = (delta.cos(), -delta.sin());
    // the film's amplitude r = (r1 + r2 e^(-iδ)) / (1 + r1 r2 e^(-iδ)), as complex numbers
    let num = (r1 + r2 * c, r2 * s);
    let den = (1.0 + r1 * r2 * c, r1 * r2 * s);
    (num.0 * num.0 + num.1 * num.1) / (den.0 * den.0 + den.1 * den.1)
}

/// Where a ghost ray lands on the sensor (mm) and the share of its light that gets there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GhostHit {
    pub x: f32,
    pub y: f32,
    pub weight: f32,
}

/// One ray of `lambda` nm through the ghost pair `(a, b)`: forward to surface `b`, reflected back to `a`, reflected
/// forward again to the sensor. `None` when a surface's aperture clips it or it is totally internally reflected.
pub fn trace_ghost(lens: &Lens, ray: Ray, pair: (usize, usize), lambda: f32) -> Option<GhostHit> {
    let (at, sensor) = lens.vertices();
    trace_ghost_at(lens, &at, sensor, ray, pair, lambda)
}

/// [`trace_ghost`] with the surfaces' vertices and the sensor's place already worked out (a bake works them out once,
/// not once a ray).
fn trace_ghost_at(
    lens: &Lens,
    at: &[f32],
    sensor: f32,
    ray: Ray,
    pair: (usize, usize),
    lambda: f32,
) -> Option<GhostHit> {
    trace_ghost_iris(lens, at, sensor, ray, pair, lambda, &Iris::ROUND)
}

/// [`trace_ghost_at`] through a named iris.
fn trace_ghost_iris(
    lens: &Lens,
    at: &[f32],
    sensor: f32,
    ray: Ray,
    (a, b): (usize, usize),
    lambda: f32,
    iris: &Iris,
) -> Option<GhostHit> {
    let n = lens.surfaces.len();
    if a >= b || b >= n || at.len() != n {
        return None;
    }
    let mut ray = Ray {
        origin: ray.origin,
        dir: normalize(ray.dir),
    };
    let mut weight = 1.0_f32;
    // through surface i: from the medium on one side to the other's
    let pass = |ray: &mut Ray, i: usize, forward: bool, weight: &mut f32| -> Option<()> {
        let (p, nrm) = hit_iris(lens, at, i, ray, iris)?;
        let before = lens.index_after(i.checked_sub(1), lambda);
        let after = lens.index_after(Some(i), lambda);
        let (n1, n2) = if forward {
            (before, after)
        } else {
            (after, before)
        };
        if n1 != n2 {
            let r = reflectance(n1, n2, -dot(ray.dir, nrm), lambda, lens.surfaces[i].coated);
            *weight *= 1.0 - r;
            ray.dir = refract(ray.dir, nrm, n1, n2)?;
        }
        ray.origin = p;
        Some(())
    };
    let bounce = |ray: &mut Ray, i: usize, forward: bool, weight: &mut f32| -> Option<()> {
        let (p, nrm) = hit_iris(lens, at, i, ray, iris)?;
        let before = lens.index_after(i.checked_sub(1), lambda);
        let after = lens.index_after(Some(i), lambda);
        let (n1, n2) = if forward {
            (before, after)
        } else {
            (after, before)
        };
        *weight *= reflectance(n1, n2, -dot(ray.dir, nrm), lambda, lens.surfaces[i].coated);
        ray.dir = reflect(ray.dir, nrm);
        ray.origin = p;
        Some(())
    };
    for i in 0..b {
        pass(&mut ray, i, true, &mut weight)?;
    }
    bounce(&mut ray, b, true, &mut weight)?;
    for i in (a + 1..b).rev() {
        pass(&mut ray, i, false, &mut weight)?;
    }
    bounce(&mut ray, a, false, &mut weight)?;
    for i in a + 1..n {
        pass(&mut ray, i, true, &mut weight)?;
    }
    if ray.dir[2] <= 0.0 {
        return None;
    }
    let t = (sensor - ray.origin[2]) / ray.dir[2];
    let p = add(ray.origin, scale(ray.dir, t));
    (p[0].is_finite() && p[1].is_finite() && weight.is_finite()).then_some(GhostHit {
        x: p[0],
        y: p[1],
        weight,
    })
}

/// A baked flare: `size` x `size` RGBA half floats (linear light, premultiplied, alpha the luminance), centred on the
/// optical axis, covering the sensor square it was baked over.
#[derive(Clone, Debug, PartialEq)]
pub struct FlareSprite {
    pub size: u32,
    /// Half-float bits, four a pixel, rows top to bottom.
    pub rgba: Vec<u16>,
}

impl FlareSprite {
    /// The pixel at (x, y) as linear floats.
    pub fn at(&self, x: u32, y: u32) -> [f32; 4] {
        let i = ((y * self.size + x) * 4) as usize;
        std::array::from_fn(|k| f16_to_f32(self.rgba[i + k]))
    }

    /// The whole sprite in 8-bit sRGB-ish (`1 - exp(-x · exposure)`, then gamma 2.2) for a still.
    pub fn to_rgba8(&self, exposure: f32) -> Vec<u8> {
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let c = |v: u16| {
                    let x = 1.0 - (-f16_to_f32(v).max(0.0) * exposure).exp();
                    (x.powf(1.0 / 2.2) * 255.0).round() as u8
                };
                [c(p[0]), c(p[1]), c(p[2]), 255]
            })
            .collect()
    }

    /// The sum of the three channels over every pixel (a bake's total light).
    pub fn energy(&self) -> f32 {
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| f16_to_f32(p[0]) + f16_to_f32(p[1]) + f16_to_f32(p[2]))
            .sum()
    }
}

/// How a bake samples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakeOptions {
    /// Pupil samples a side (a square grid, kept inside the front aperture's disc).
    pub pupil: u32,
    /// Half the sensor square the sprite covers, mm.
    pub sensor_half: f32,
    /// Overall gain.
    pub gain: f32,
    /// A box blur's radius (px), run twice over the splats: a ghost is an area the pupil grid samples at points, so
    /// the points are spread back into it (0: the bare splats).
    pub soften: u32,
}

impl Default for BakeOptions {
    /// 64 x 64 pupil samples over a 36 mm square (a full-frame sensor's height), softened by 4 px, at a gain of 10 000 (a
    /// ghost carries a hundredth of a percent of the light: unscaled, half floats would flush it to zero).
    fn default() -> Self {
        BakeOptions {
            pupil: 64,
            sensor_half: 18.0,
            gain: 10_000.0,
            soften: 4,
        }
    }
}

/// Every ghost pair of `lens` for a source at `src_dir` (its angles off the axis, radians, across and up), baked into
/// a `px` square sprite with the default sampling.
pub fn bake(lens: &Lens, src_dir: [f32; 2], px: u32) -> Result<FlareSprite, LensError> {
    bake_with(lens, src_dir, px, BakeOptions::default())
}

/// [`bake`] with its sampling named.
pub fn bake_with(
    lens: &Lens,
    src_dir: [f32; 2],
    px: u32,
    opts: BakeOptions,
) -> Result<FlareSprite, LensError> {
    if lens.surfaces.is_empty() {
        return Err(LensError::Empty);
    }
    let px = px.max(1);
    let mut acc = vec![[0.0_f32; 3]; (px * px) as usize];
    splat_rows(lens, src_dir, px, opts, 0..opts.pupil.max(1), &mut acc);
    Ok(pack(acc, px, opts.soften))
}

/// How many bands [`bake_banded`] cuts the pupil into: a fixed number, so a bake is the same sprite on every machine
/// whatever its core count.
pub const BANDS: u32 = 8;

/// [`bake_with`] on [`BANDS`] threads: the pupil's rows are cut into bands, each splatted on its own thread into its
/// own sums, and the sums added in band order. The same rays as [`bake_with`] and the same light to rounding (the sums
/// are added in another order, so the two sprites agree to a few parts in 10⁴, not bit for bit); the same sprite every
/// run and on every machine. It is what lets a light follow a hand ([`live::Baker`]).
pub fn bake_banded(
    lens: &Lens,
    src_dir: [f32; 2],
    px: u32,
    opts: BakeOptions,
) -> Result<FlareSprite, LensError> {
    if lens.surfaces.is_empty() {
        return Err(LensError::Empty);
    }
    let px = px.max(1);
    let pupil = opts.pupil.max(1);
    let cells = (px * px) as usize;
    let bands: Vec<Vec<[f32; 3]>> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..BANDS)
            .map(|band| {
                let rows = band * pupil / BANDS..(band + 1) * pupil / BANDS;
                scope.spawn(move || {
                    let mut acc = vec![[0.0_f32; 3]; cells];
                    splat_rows(lens, src_dir, px, opts, rows, &mut acc);
                    acc
                })
            })
            .collect();
        hands
            .into_iter()
            .map(|hand| hand.join().unwrap_or_else(|_| vec![[0.0; 3]; cells]))
            .collect()
    });
    let mut acc = vec![[0.0_f32; 3]; cells];
    for band in &bands {
        for (sum, part) in acc.iter_mut().zip(band) {
            for c in 0..3 {
                sum[c] += part[c];
            }
        }
    }
    Ok(pack(acc, px, opts.soften))
}

/// The pupil rows `rows` of a bake splatted into `acc` (`px` square): every ghost pair at three wavelengths for each
/// pupil cell of those rows.
fn splat_rows(
    lens: &Lens,
    src_dir: [f32; 2],
    px: u32,
    opts: BakeOptions,
    rows: std::ops::Range<u32>,
    acc: &mut [[f32; 3]],
) {
    let Some(first) = lens.surfaces.first() else {
        return;
    };
    let (at, sensor) = lens.vertices();
    let dir = normalize([src_dir[0].tan(), src_dir[1].tan(), 1.0]);
    let front = first.semi_aperture;
    let pupil = opts.pupil.max(1);
    let pairs = lens.pairs();
    // each ray carries an equal share of the pupil's light
    let share = opts.gain / (pupil * pupil) as f32;
    let to_px = px as f32 / (2.0 * opts.sensor_half);
    for j in rows {
        for i in 0..pupil {
            // stratified: a fixed jitter inside each cell, so a ghost's area reads as grain the soften smooths, not
            // as the grid's dots
            let (ju, jv) = jitter(i, j);
            let u = (i as f32 + ju) / pupil as f32 * 2.0 - 1.0;
            let v = (j as f32 + jv) / pupil as f32 * 2.0 - 1.0;
            if u * u + v * v > 1.0 {
                continue;
            }
            let at_front = [u * front, v * front, 0.0];
            let origin = add(at_front, scale(dir, -5.0 / dir[2]));
            let ray = Ray { origin, dir };
            for &pair in &pairs {
                for (channel, &lambda) in WAVELENGTHS.iter().enumerate() {
                    let Some(h) = trace_ghost_at(lens, &at, sensor, ray, pair, lambda) else {
                        continue;
                    };
                    // the sprite's rows run top to bottom; the sensor's y up
                    let fx = (h.x + opts.sensor_half) * to_px - 0.5;
                    let fy = (opts.sensor_half - h.y) * to_px - 0.5;
                    splat(acc, px, fx, fy, channel, h.weight * share);
                }
            }
        }
    }
}

/// The splats softened and packed into a sprite.
fn pack(mut acc: Vec<[f32; 3]>, px: u32, soften: u32) -> FlareSprite {
    for _ in 0..2 {
        box_blur(&mut acc, px as usize, soften as usize);
    }
    FlareSprite {
        size: px,
        rgba: acc
            .iter()
            .flat_map(|c| {
                let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                [c[0], c[1], c[2], lum].map(f32_to_f16)
            })
            .collect(),
    }
}

/// A fixed jitter in `[0, 1)²` for pupil cell (i, j): an integer hash, the same every bake.
fn jitter(i: u32, j: u32) -> (f32, f32) {
    let mut h = i.wrapping_mul(0x9e37_79b9) ^ j.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    let a = (h & 0xffff) as f32 / 65_536.0;
    let b = (h >> 16) as f32 / 65_536.0;
    (a, b)
}

/// A box blur of `radius` over a square `side` x `side` grid, across then down (edges clamped); energy is kept.
fn box_blur(acc: &mut [[f32; 3]], side: usize, radius: usize) {
    if radius == 0 || side == 0 {
        return;
    }
    let width = (2 * radius + 1) as f32;
    let mut line = vec![[0.0_f32; 3]; side];
    for pass in 0..2 {
        for a in 0..side {
            let at = |b: usize| {
                if pass == 0 {
                    a * side + b
                } else {
                    b * side + a
                }
            };
            for (b, out) in line.iter_mut().enumerate() {
                let mut sum = [0.0_f32; 3];
                for k in b.saturating_sub(radius)..=(b + radius).min(side - 1) {
                    let v = acc[at(k)];
                    for c in 0..3 {
                        sum[c] += v[c];
                    }
                }
                *out = sum.map(|s| s / width);
            }
            for (b, v) in line.iter().enumerate() {
                acc[at(b)] = *v;
            }
        }
    }
}

/// The bilinear 2 x 2 splat: `energy` shared among the four pixels around (fx, fy) by their overlap.
fn splat(acc: &mut [[f32; 3]], px: u32, fx: f32, fy: f32, channel: usize, energy: f32) {
    if !(fx.is_finite() && fy.is_finite()) || energy <= 0.0 {
        return;
    }
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    for (dy, wy) in [(0, 1.0 - ty), (1, ty)] {
        for (dx, wx) in [(0, 1.0 - tx), (1, tx)] {
            let (x, y) = (x0 as i64 + dx, y0 as i64 + dy);
            if x < 0 || y < 0 || x >= i64::from(px) || y >= i64::from(px) {
                continue;
            }
            acc[(y as u32 * px + x as u32) as usize][channel] += energy * wx * wy;
        }
    }
}

/// Adds `sprite` over `target` (linear RGBA floats, `width` x `height`, premultiplied), its centre at `at` (pixels),
/// scaled by `gain`. Additive: a flare is light.
pub fn composite(
    target: &mut [f32],
    width: u32,
    height: u32,
    sprite: &FlareSprite,
    at: [f32; 2],
    gain: f32,
) {
    let half = sprite.size as f32 / 2.0;
    let (x0, y0) = ((at[0] - half).round() as i64, (at[1] - half).round() as i64);
    for sy in 0..sprite.size {
        let ty = y0 + i64::from(sy);
        if ty < 0 || ty >= i64::from(height) {
            continue;
        }
        for sx in 0..sprite.size {
            let tx = x0 + i64::from(sx);
            if tx < 0 || tx >= i64::from(width) {
                continue;
            }
            let s = sprite.at(sx, sy);
            let i = ((ty as u32 * width + tx as u32) * 4) as usize;
            if i + 3 >= target.len() {
                continue;
            }
            for k in 0..3 {
                target[i + k] += s[k] * gain;
            }
            target[i + 3] = (target[i + 3] + s[3] * gain).min(1.0);
        }
    }
}

/// The last bake and what it was baked for: [`FlareCache::sprite`] bakes again only when the lens, the direction or
/// the size changes, so a resting light costs nothing (0 frames at rest).
#[derive(Debug, Default)]
pub struct FlareCache {
    key: Option<(u64, [u32; 2], u32)>,
    sprite: Option<FlareSprite>,
    bakes: usize,
}

impl FlareCache {
    /// The sprite for `lens` lit from `src_dir` at `px`, baked now only if the lens's prescription (not its name),
    /// the direction or the size changed.
    pub fn sprite(
        &mut self,
        lens: &Lens,
        src_dir: [f32; 2],
        px: u32,
    ) -> Result<&FlareSprite, LensError> {
        let key = (lens.digest(), src_dir.map(f32::to_bits), px);
        if self.key.as_ref() != Some(&key) || self.sprite.is_none() {
            self.sprite = Some(bake(lens, src_dir, px)?);
            self.key = Some(key);
            self.bakes += 1;
        }
        self.sprite.as_ref().ok_or(LensError::Empty)
    }

    /// How many bakes it has run.
    pub fn bakes(&self) -> usize {
        self.bakes
    }
}

// A flare that follows a hand: the bake off the caller's thread, the newest ask first, coarse while the light moves and
// fine once it rests.
pub mod live;
// The bake as a mesh: each ghost's pupil grid filled as triangles, so a ghost is a smooth area with an edge and not a
// cloud of points; the iris's blades.
pub mod mesh;
// The sprite on the GPU: two bakes cross-faded and the light's own glare, added over a frame.
pub mod pass;

/// f32 to IEEE half bits, rounded to nearest (overflow to infinity, tiny values to zero or a subnormal).
pub fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if mant != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = (mant | 0x80_0000) >> (1 - e);
        let rounded = (m + 0x1000) >> 13;
        return sign | rounded as u16;
    }
    let rounded = (mant + 0x1000) >> 13;
    if rounded == 0x400 {
        // the mantissa rounded up into the exponent
        return sign | (((e + 1) as u16) << 10);
    }
    sign | ((e as u16) << 10) | rounded as u16
}

/// IEEE half bits to f32.
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = u32::from(h & 0x8000) << 16;
    let exp = u32::from((h >> 10) & 0x1f);
    let mant = u32::from(h & 0x3ff);
    let bits = match (exp, mant) {
        (0, 0) => sign,
        (0, m) => {
            // subnormal: normalize
            let mut e = 127 - 15 + 1;
            let mut m = m;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | (e << 23) | ((m & 0x3ff) << 13)
        }
        (0x1f, m) => sign | 0x7f80_0000 | (m << 13),
        (e, m) => sign | ((e + 127 - 15) << 23) | (m << 13),
    };
    f32::from_bits(bits)
}

#[cfg(test)]
#[path = "flare_tests.rs"]
mod tests;
