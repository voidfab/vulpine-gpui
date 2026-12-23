//! The tilt: a flat page tips back into perspective and its parts part onto three depths (the ground and its grid,
//! the panels, the live marks), the layers off the focus plane go soft, and the page leans a little after the
//! pointer; let go and it lies flat again, exactly.
//!
//! - [`Tilt`]: the shape (how far it tips, about which line, from how far the eye looks, each layer's depth, how
//!   strongly the pointer sways it, how many pre-blurred copies a layer has). [`Tilt::project`] puts a page point of a
//!   layer on the screen at a [`TiltPose`]; [`Tilt::unproject`] is its inverse (a ray from the eye met with the layer's
//!   plane), and [`Tilt::pick`] walks the layers nearest first, so a click on the tipped page lands on the part under
//!   it. At progress 0 every layer is the page itself, so a host draws its own flat page there (crisp type, native
//!   input) and only the tipped page is drawn from layer pictures.
//! - [`Tilt::strips`]: a layer as horizontal strips on screen. Tipping about a horizontal line keeps a row of the page
//!   a row on screen, so a host with only axis-aligned image draws (a sub-rectangle of a picture into a rectangle) can
//!   draw the perspective as a stack of strips, the trapezoid stepped by a pixel or two at most.
//! - [`Tilt::homography`]: the same projection as one 3 x 3 matrix ([`Homography`]): a layer is a plane, so its page
//!   maps to the screen projectively, and a host that draws textured quads on the GPU draws each layer as one quad
//!   ([`Tilt::corners`]) whose fragments look their texel up through [`Homography::inverse`]: exact perspective at the
//!   picture's own resolution, no strips.
//! - [`Tilt::blur`]: each layer's softness as a level into its pre-blurred copies, monotone in the layer's distance
//!   from the focus plane and 0 while flat; [`blur_mix`] names the two copies to draw and the mix between them, so a
//!   focus pull glides rather than steps. No per-pixel blur pass: the copies are made once, off any frame
//!   ([`blur_rgba`]).
//! - [`TiltSpring`]: the lift, the pointer's sway and the focus plane on springs ([`crate::Spring`]), each settling
//!   exactly on its target, so the page asks no frame at rest, flat or tipped.
//! - [`split`] parts a page's picture into its panels and live-mark layers (the ground left out), and [`composite`]
//!   draws the layers back through the tilt on the CPU: the reference a host's flat frame is held against.
//!
//! Plain numbers and RGBA bytes, no toolkit. Our own design.

use crate::{Spring, SpringConfig};

/// The steepest the page ever tips, the pointer's sway included: past it the far type goes too soft to read.
pub const MAX_PITCH_DEG: f32 = 25.0;
/// The layers, farthest first: the ground and its grid, the panels, the live marks.
pub const LAYERS: usize = 3;

/// The tilt's shape, in the page's own units (its width and height in [`Tilt::size`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tilt {
    /// The page's width and height.
    pub size: (f32, f32),
    /// How far the page tips back at full lift, degrees.
    pub pitch_deg: f32,
    /// How much more (or less) it tips with the pointer at the page's bottom (top) edge, degrees.
    pub sway_deg: f32,
    /// How far the nearest layer slides sideways with the pointer at a side edge; nearer layers slide further.
    pub sway_shift: f32,
    /// The line the page tips about, as a share of its height from the top.
    pub pivot: f32,
    /// How far the eye sits from the page, in page heights (smaller is a stronger perspective).
    pub eye: f32,
    /// Each layer's height above the ground at full lift, farthest first (0 is the ground's plane).
    pub depths: [f32; LAYERS],
    /// How many copies of a layer there are, the sharp one included.
    pub blur_levels: usize,
    /// Blur levels per unit of distance from the focus plane.
    pub blur_per_unit: f32,
}

/// One moment of the tilt: how far it is lifted (0 flat, 1 full), where the pointer sways it (each -1 to 1, right and
/// down positive) and the focus plane's height (a depth in [`Tilt::depths`]' units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TiltPose {
    pub progress: f32,
    pub sway: (f32, f32),
    pub focus: f32,
}

/// One horizontal strip of a layer on screen: the rows `v0..v1` of the layer (shares of its height) drawn into the
/// screen rectangle `x, y, w, h` (page units, the flat page's frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerStrip {
    pub v0: f32,
    pub v1: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// What a pointer landed on: the layer, the point on that layer's page and what the host's test found there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerHit<T> {
    pub layer: usize,
    pub at: (f32, f32),
    pub hit: T,
}

impl Tilt {
    /// A tilt for a page of `size`: 16 degrees back about a line just under the middle, three sway degrees, the eye 2.4
    /// page heights away, the layers 0, 70 and 140 units up, and three copies a layer with one level of blur per 70
    /// units off the focus plane.
    pub fn new(size: (f32, f32)) -> Tilt {
        Tilt {
            size,
            pitch_deg: 16.0,
            sway_deg: 3.0,
            sway_shift: 18.0,
            pivot: 0.62,
            eye: 2.4,
            depths: [0.0, 70.0, 140.0],
            blur_levels: 3,
            blur_per_unit: 1.0 / 70.0,
        }
    }

    /// The pitch at `pose`, radians: the lift times the tilt plus the pointer's sway, never past [`MAX_PITCH_DEG`] and
    /// never forward of flat.
    pub fn pitch(&self, pose: &TiltPose) -> f32 {
        let deg = pose.progress.clamp(0.0, 1.0)
            * (self.pitch_deg + pose.sway.1.clamp(-1.0, 1.0) * self.sway_deg);
        deg.clamp(0.0, MAX_PITCH_DEG - 0.01).to_radians()
    }

    fn eye_units(&self) -> f32 {
        self.eye.max(0.5) * self.size.1
    }

    /// The layer's height off the ground now, toward the eye (negative z).
    fn lift_z(&self, pose: &TiltPose, layer: usize) -> f32 {
        -self.depths[layer.min(LAYERS - 1)] * pose.progress.clamp(0.0, 1.0)
    }

    /// The layer's sideways slide now: the nearest layer slides [`Tilt::sway_shift`], the ground not at all.
    fn shift(&self, pose: &TiltPose, layer: usize) -> f32 {
        let far = self.depths.iter().copied().fold(0.0f32, f32::max);
        if far <= 0.0 {
            return 0.0;
        }
        pose.sway.0.clamp(-1.0, 1.0)
            * self.sway_shift
            * (self.depths[layer.min(LAYERS - 1)] / far)
            * pose.progress.clamp(0.0, 1.0)
    }

    /// Where page point `at` of `layer` lands on screen at `pose` (page units, the flat page's frame). Flat (progress
    /// 0) is the identity.
    pub fn project(&self, pose: &TiltPose, layer: usize, at: (f32, f32)) -> (f32, f32) {
        let (w, h) = self.size;
        let (cx, cy) = (w * 0.5, h * self.pivot);
        let (s, c) = self.pitch(pose).sin_cos();
        let zl = self.lift_z(pose, layer);
        let x = at.0 - cx + self.shift(pose, layer);
        let y = at.1 - cy;
        let y2 = c * y + s * zl;
        let z2 = -s * y + c * zl;
        let f = self.eye_units();
        let k = f / (f + z2);
        (cx + x * k, cy + y2 * k)
    }

    /// The page point of `layer` under screen point `at` at `pose`: the eye's ray through `at` met with the layer's
    /// plane. None where the plane is edge-on or behind the eye (never within the tilt's range on the page).
    pub fn unproject(&self, pose: &TiltPose, layer: usize, at: (f32, f32)) -> Option<(f32, f32)> {
        let (w, h) = self.size;
        let (cx, cy) = (w * 0.5, h * self.pivot);
        let (s, c) = self.pitch(pose).sin_cos();
        let zl = self.lift_z(pose, layer);
        let f = self.eye_units();
        let (a, b) = (at.0 - cx, at.1 - cy);
        let den = f * c + b * s;
        if den <= f * 1e-4 {
            return None;
        }
        let y = (b * (f + c * zl) - f * s * zl) / den;
        let z2 = -s * y + c * zl;
        if f + z2 <= f * 1e-4 {
            return None;
        }
        let x = a * (f + z2) / f;
        Some((x + cx - self.shift(pose, layer), y + cy))
    }

    /// The blur level of a layer at height `depth` with the focus plane at `focus`, `progress` into the lift: the
    /// distance between them as it stands now times [`Tilt::blur_per_unit`], up to the last copy. Monotone in the
    /// distance, the same in front of the plane and behind it, 0 on it and 0 while flat.
    pub fn blur_at(&self, progress: f32, depth: f32, focus: f32) -> f32 {
        let top = self.blur_levels.saturating_sub(1) as f32;
        ((depth - focus).abs() * progress.clamp(0.0, 1.0) * self.blur_per_unit).clamp(0.0, top)
    }

    /// `layer`'s blur level at `pose`.
    pub fn blur(&self, pose: &TiltPose, layer: usize) -> f32 {
        self.blur_at(
            pose.progress,
            self.depths[layer.min(LAYERS - 1)],
            pose.focus,
        )
    }

    /// `layer`'s page (its own units) to the screen at `pose` (page units, the flat page's frame) as one matrix: the
    /// same map as [`Tilt::project`].
    pub fn homography(&self, pose: &TiltPose, layer: usize) -> Homography {
        // project(): with x = u - cx + shift and y = v - cy, the screen point is (cx + f x / W, cy + f (c y + s zl) / W)
        // where W = f + c zl - s y; every term is linear in (u, v, 1)
        let (w, h) = self.size;
        let (cx, cy) = (w * 0.5, h * self.pivot);
        let (s, c) = self.pitch(pose).sin_cos();
        let zl = self.lift_z(pose, layer);
        let sh = self.shift(pose, layer);
        let f = self.eye_units();
        let w0 = f + c * zl + s * cy;
        Homography([
            f,
            -s * cx,
            cx * w0 + f * (sh - cx),
            0.0,
            f * c - s * cy,
            cy * w0 + f * (s * zl - c * cy),
            0.0,
            -s,
            w0,
        ])
    }

    /// `layer`'s page corners on screen at `pose`: top left, top right, bottom right, bottom left.
    pub fn corners(&self, pose: &TiltPose, layer: usize) -> [(f32, f32); 4] {
        let (w, h) = self.size;
        [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|p| self.project(pose, layer, p))
    }

    /// `layer` as `n` horizontal strips at `pose`, top first, each the strip's rows drawn into one rectangle (its
    /// mean width), touching the next with no gap.
    pub fn strips(&self, pose: &TiltPose, layer: usize, n: usize) -> Vec<LayerStrip> {
        let (w, h) = self.size;
        let n = n.max(1);
        let edge = |v: f32| {
            let l = self.project(pose, layer, (0.0, v * h));
            let r = self.project(pose, layer, (w, v * h));
            (l.0, r.0, l.1)
        };
        (0..n)
            .map(|i| {
                let v0 = i as f32 / n as f32;
                let v1 = (i + 1) as f32 / n as f32;
                let (l0, r0, y0) = edge(v0);
                let (l1, r1, y1) = edge(v1);
                LayerStrip {
                    v0,
                    v1,
                    x: (l0 + l1) * 0.5,
                    y: y0,
                    w: ((r0 - l0) + (r1 - l1)) * 0.5,
                    h: y1 - y0,
                }
            })
            .collect()
    }

    /// What screen point `at` lands on at `pose`: each layer nearest the eye first, its page point under `at` handed
    /// to `hit` (only points on the page), the first answer kept.
    pub fn pick<T>(
        &self,
        pose: &TiltPose,
        at: (f32, f32),
        mut hit: impl FnMut(usize, (f32, f32)) -> Option<T>,
    ) -> Option<LayerHit<T>> {
        let (w, h) = self.size;
        (0..LAYERS).rev().find_map(|layer| {
            let p = self.unproject(pose, layer, at)?;
            if !(0.0..w).contains(&p.0) || !(0.0..h).contains(&p.1) {
                return None;
            }
            hit(layer, p).map(|hit| LayerHit { layer, at: p, hit })
        })
    }
}

/// A plane-to-plane projective map: `(x, y)` goes to `(m0 x + m1 y + m2, m3 x + m4 y + m5) / (m6 x + m7 y + m8)`.
/// Row-major, as a shader's three rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Homography(pub [f32; 9]);

impl Homography {
    /// The identity.
    pub const IDENTITY: Homography = Homography([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

    /// Where `p` goes; None where the map sends it to infinity.
    pub fn apply(&self, p: (f32, f32)) -> Option<(f32, f32)> {
        let m = &self.0;
        let w = m[6] * p.0 + m[7] * p.1 + m[8];
        if w.abs() <= f32::EPSILON {
            return None;
        }
        Some((
            (m[0] * p.0 + m[1] * p.1 + m[2]) / w,
            (m[3] * p.0 + m[4] * p.1 + m[5]) / w,
        ))
    }

    /// The map back; None when it is singular.
    pub fn inverse(&self) -> Option<Homography> {
        let [a, b, c, d, e, f, g, h, i] = self.0.map(f64::from);
        let co = [
            e * i - f * h,
            c * h - b * i,
            b * f - c * e,
            f * g - d * i,
            a * i - c * g,
            c * d - a * f,
            d * h - e * g,
            b * g - a * h,
            a * e - b * d,
        ];
        let det = a * co[0] + b * co[3] + c * co[6];
        // singular is a determinant lost in its own terms' rounding: a map into small units (px to a share of a
        // picture) has a tiny one and is as good as any
        let terms = a.abs() * ((e * i).abs() + (f * h).abs())
            + b.abs() * ((f * g).abs() + (d * i).abs())
            + c.abs() * ((d * h).abs() + (e * g).abs());
        if !det.is_normal() || det.abs() <= terms * 1e-10 {
            return None;
        }
        Some(Homography(co.map(|v| (v / det) as f32)))
    }

    /// `self` after `first`: a point goes through `first`, then `self`.
    pub fn after(&self, first: &Homography) -> Homography {
        let (a, b) = (&self.0, &first.0);
        Homography(std::array::from_fn(|k| {
            let (r, c) = (k / 3, k % 3);
            (0..3).map(|j| a[r * 3 + j] * b[j * 3 + c]).sum()
        }))
    }

    /// The scale-and-offset map `p * scale + offset`, each axis on its own.
    pub fn affine(scale: (f32, f32), offset: (f32, f32)) -> Homography {
        Homography([
            scale.0, 0.0, offset.0, 0.0, scale.1, offset.1, 0.0, 0.0, 1.0,
        ])
    }
}

/// The two copies a blur `level` draws and how much of the softer one: `(lo, hi, t)`, `t` of `hi` over `lo`.
pub fn blur_mix(level: f32) -> (usize, usize, f32) {
    let level = level.max(0.0);
    let lo = level.floor();
    let t = level - lo;
    let lo = lo as usize;
    (lo, if t > 0.0 { lo + 1 } else { lo }, t)
}

/// The tilt's moving parts on springs: the lift, the pointer's sway and the focus plane. Each settles exactly on its
/// target, so a host asks frames only while one moves ([`TiltSpring::needs_frame`]).
#[derive(Clone, Copy, Debug)]
pub struct TiltSpring {
    lift: Spring,
    sway: [Spring; 2],
    focus: Spring,
    depths: [f32; LAYERS],
}

impl TiltSpring {
    /// The lift's spring: about half a second, a touch under critical, so it lands with a breath of settle.
    pub fn lift_config() -> SpringConfig {
        SpringConfig::from_response(0.55, 0.9).with_rest(1e-3, 1e-2)
    }

    fn sway_config() -> SpringConfig {
        SpringConfig::from_response(0.7, 1.0).with_rest(1e-3, 1e-2)
    }

    fn focus_config() -> SpringConfig {
        SpringConfig::from_response(0.6, 1.0).with_rest(0.05, 0.2)
    }

    /// Flat, still, the focus on the panels.
    pub fn new(tilt: &Tilt, now: f64) -> TiltSpring {
        let still = |v: f64, c| Spring::new(v, v, 0.0, c, now);
        TiltSpring {
            lift: still(0.0, Self::lift_config()),
            sway: [
                still(0.0, Self::sway_config()),
                still(0.0, Self::sway_config()),
            ],
            focus: still(tilt.depths[1] as f64, Self::focus_config()),
            depths: tilt.depths,
        }
    }

    /// Lift the page (`up`) or let it lie flat.
    pub fn lift(&mut self, up: bool, now: f64) {
        self.lift.retarget(if up { 1.0 } else { 0.0 }, now);
    }

    /// The pointer moved: `sway` is where it is on the page, each axis -1 to 1 from the middle.
    pub fn point(&mut self, sway: (f32, f32), now: f64) {
        let (x, y) = (sway.0.clamp(-1.0, 1.0), sway.1.clamp(-1.0, 1.0));
        if self.sway[0].target() as f32 != x {
            self.sway[0].retarget(x as f64, now);
        }
        if self.sway[1].target() as f32 != y {
            self.sway[1].retarget(y as f64, now);
        }
    }

    /// Pull focus to `layer`.
    pub fn focus(&mut self, layer: usize, now: f64) {
        self.focus
            .retarget(self.depths[layer.min(LAYERS - 1)] as f64, now);
    }

    /// The layer the focus is pulling to.
    pub fn focus_layer(&self) -> usize {
        let t = self.focus.target() as f32;
        (0..LAYERS)
            .min_by(|a, b| {
                (self.depths[*a] - t)
                    .abs()
                    .total_cmp(&(self.depths[*b] - t).abs())
            })
            .unwrap_or(1)
    }

    /// The page is lifted or lifting.
    pub fn is_lifted(&self) -> bool {
        self.lift.target() > 0.5
    }

    fn at(s: &Spring, now: f64) -> f32 {
        if s.is_settled(now) {
            s.target() as f32
        } else {
            s.position(now) as f32
        }
    }

    /// The tilt at `now`.
    pub fn pose(&self, now: f64) -> TiltPose {
        TiltPose {
            progress: Self::at(&self.lift, now).clamp(0.0, 1.0),
            sway: (
                Self::at(&self.sway[0], now).clamp(-1.0, 1.0),
                Self::at(&self.sway[1], now).clamp(-1.0, 1.0),
            ),
            focus: Self::at(&self.focus, now),
        }
    }

    /// Something visible moves: the lift, or (while not flat) the sway or the focus.
    pub fn needs_frame(&self, now: f64) -> bool {
        if !self.lift.is_settled(now) {
            return true;
        }
        self.lift.target() > 0.0
            && (!self.sway[0].is_settled(now)
                || !self.sway[1].is_settled(now)
                || !self.focus.is_settled(now))
    }

    /// Flat and still: the host draws its own page.
    pub fn is_flat(&self, now: f64) -> bool {
        self.lift.target() == 0.0 && self.lift.is_settled(now)
    }
}

/// A `w` x `h` RGBA picture of one opaque color.
pub fn solid(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    [rgb[0], rgb[1], rgb[2], 255].repeat((w * h) as usize)
}

fn is_ground(p: &[u8], ground: [u8; 3], tol: u8) -> bool {
    p[0].abs_diff(ground[0]) <= tol
        && p[1].abs_diff(ground[1]) <= tol
        && p[2].abs_diff(ground[2]) <= tol
}

/// How far an ink pixel stands off its box's fill, per channel, to count as a mark: low, so a glyph's faint glow and
/// anti-aliased edge lift with it and leave no ghost of the glyph on the panel beneath.
const INK_OFF: u8 = 6;

/// A box in pixels, `x, y, w, h`.
pub type PxBox = (f32, f32, f32, f32);

/// The pixel range a box covers, clipped to the picture.
fn box_span((bx, by, bw, bh): PxBox, w: u32, h: u32) -> (u32, u32, u32, u32) {
    let x0 = bx.max(0.0).floor() as u32;
    let y0 = by.max(0.0).floor() as u32;
    let x1 = ((bx + bw).ceil().max(0.0) as u32).min(w);
    let y1 = ((by + bh).ceil().max(0.0) as u32).min(h);
    (x0, y0, x1, y1)
}

fn centre_in((bx, by, bw, bh): PxBox, x: u32, y: u32) -> bool {
    let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
    cx >= bx && cx < bx + bw && cy >= by && cy < by + bh
}

/// A box's fill: its commonest color off the ground.
fn box_fill(rgba: &[u8], w: u32, h: u32, b: PxBox, ground: [u8; 3], tol: u8) -> Option<[u8; 4]> {
    let (x0, y0, x1, y1) = box_span(b, w, h);
    let mut counts: std::collections::HashMap<[u8; 4], u32> = std::collections::HashMap::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            let p = &rgba[i..i + 4];
            if centre_in(b, x, y) && !is_ground(p, ground, tol) {
                *counts.entry([p[0], p[1], p[2], p[3]]).or_default() += 1;
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|(c, n)| (*n, *c))
        .map(|(c, _)| c)
}

/// Parts a page picture (`w` x `h` RGBA, straight alpha) into its panels layer and its live-marks layer; the ground
/// (within `tol` of `ground`) is on neither. `marks` are the live marks' boxes in pixels (`x, y, w, h`): in each, the
/// pixels that stand off the box's own fill (its commonest color) are the marks layer's, and the panels layer shows
/// the fill beneath them, so a lifted mark floats over its panel without a hole. Laid back over the ground flat, the
/// two give the picture again exactly.
pub fn split(
    rgba: &[u8],
    w: u32,
    h: u32,
    ground: [u8; 3],
    tol: u8,
    marks: &[PxBox],
) -> (Vec<u8>, Vec<u8>) {
    let n = (w * h) as usize;
    let mut panels = vec![0u8; n * 4];
    let mut lifted = vec![0u8; n * 4];
    for (i, p) in rgba.as_chunks::<4>().0.iter().take(n).enumerate() {
        if !is_ground(p, ground, tol) {
            panels[i * 4..i * 4 + 4].copy_from_slice(p);
        }
    }
    for &b in marks {
        let Some(fill) = box_fill(rgba, w, h, b, ground, tol) else {
            continue;
        };
        let (x0, y0, x1, y1) = box_span(b, w, h);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                let p = &rgba[i..i + 4];
                if !centre_in(b, x, y) || is_ground(p, ground, tol) {
                    continue;
                }
                if (0..3).any(|c| p[c].abs_diff(fill[c]) > INK_OFF) {
                    lifted[i..i + 4].copy_from_slice(p);
                    panels[i..i + 4].copy_from_slice(&fill);
                }
            }
        }
    }
    (panels, lifted)
}

/// A straight-alpha RGBA picture at half its size, each pixel the mean of four by their light (premultiplied), so an edge
/// next to a clear pixel keeps its color.
pub fn half_size(px: &[u8], w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity((hw * hh * 4) as usize);
    for y in 0..hh {
        for x in 0..hw {
            let mut acc = [0.0f32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = ((2 * x + dx).min(w - 1), (2 * y + dy).min(h - 1));
                let i = ((sy * w + sx) * 4) as usize;
                let a = px[i + 3] as f32;
                for c in 0..3 {
                    acc[c] += px[i + c] as f32 * a;
                }
                acc[3] += a;
            }
            let a = acc[3];
            for c in acc.iter().take(3) {
                out.push(if a > 0.0 { (c / a).round() as u8 } else { 0 });
            }
            out.push((a / 4.0).round() as u8);
        }
    }
    (out, hw, hh)
}

/// One box-blur pass along `lines` lines of `len` pixels, `at(line, i)` the index of pixel `i` of `line`, the edge
/// pixel repeated past the ends.
fn box_pass(
    src: &[[f32; 4]],
    dst: &mut [[f32; 4]],
    r: usize,
    len: usize,
    lines: usize,
    at: impl Fn(usize, usize) -> usize,
) {
    let norm = 1.0 / (2 * r + 1) as f32;
    let last = len as isize - 1;
    for line in 0..lines {
        let px = |i: isize| src[at(line, i.clamp(0, last) as usize)];
        let mut sum = [0.0f32; 4];
        for i in -(r as isize)..=(r as isize) {
            let p = px(i);
            for c in 0..4 {
                sum[c] += p[c];
            }
        }
        for i in 0..len {
            let o = &mut dst[at(line, i)];
            for c in 0..4 {
                o[c] = sum[c] * norm;
            }
            let add = px(i as isize + r as isize + 1);
            let sub = px(i as isize - r as isize);
            for c in 0..4 {
                sum[c] += add[c] - sub[c];
            }
        }
    }
}

/// A softened copy of a `w` x `h` RGBA picture (straight alpha): a box blur of `radius` pixels each way, run twice
/// (near a Gaussian) on premultiplied light, so a soft edge keeps its color instead of darkening toward the
/// transparent side. Radius 0 is the picture.
pub fn blur_rgba(rgba: &[u8], w: u32, h: u32, radius: u32) -> Vec<u8> {
    if radius == 0 || w == 0 || h == 0 {
        return rgba.to_vec();
    }
    let (w, h, r) = (w as usize, h as usize, radius as usize);
    let mut a: Vec<[f32; 4]> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .take(w * h)
        .map(|p| {
            let al = p[3] as f32 / 255.0;
            [
                p[0] as f32 * al,
                p[1] as f32 * al,
                p[2] as f32 * al,
                p[3] as f32,
            ]
        })
        .collect();
    let mut b = a.clone();
    for _ in 0..2 {
        box_pass(&a, &mut b, r, w, h, |line, i| line * w + i);
        box_pass(&b, &mut a, r, h, w, |line, i| i * w + line);
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for p in a {
        let al = p[3];
        if al < 0.5 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let un = 255.0 / al;
        out.extend_from_slice(&[
            (p[0] * un).round().clamp(0.0, 255.0) as u8,
            (p[1] * un).round().clamp(0.0, 255.0) as u8,
            (p[2] * un).round().clamp(0.0, 255.0) as u8,
            al.round().clamp(0.0, 255.0) as u8,
        ]);
    }
    out
}

/// The layers (each `w` x `h` RGBA, straight alpha, farthest first) drawn through the tilt at `pose` into a `w` x `h`
/// picture of the page's frame, on black, each pixel the layers' nearest samples blended back to front. The CPU
/// reference: flat, it is the layers laid straight over each other.
pub fn composite(tilt: &Tilt, pose: &TiltPose, layers: [&[u8]; LAYERS], w: u32, h: u32) -> Vec<u8> {
    let (pw, ph) = tilt.size;
    let (sx, sy) = (pw / w as f32, ph / h as f32);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let at = ((x as f32 + 0.5) * sx, (y as f32 + 0.5) * sy);
            let mut acc = [0.0f32; 3];
            for (layer, px) in layers.iter().enumerate() {
                let Some(p) = tilt.unproject(pose, layer, at) else {
                    continue;
                };
                let (ix, iy) = ((p.0 / sx).floor(), (p.1 / sy).floor());
                if ix < 0.0 || iy < 0.0 || ix >= w as f32 || iy >= h as f32 {
                    continue;
                }
                let i = ((iy as u32 * w + ix as u32) * 4) as usize;
                let a = px[i + 3] as f32 / 255.0;
                for c in 0..3 {
                    acc[c] = px[i + c] as f32 * a + acc[c] * (1.0 - a);
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                out[o + c] = acc[c].round().clamp(0.0, 255.0) as u8;
            }
            out[o + 3] = 255;
        }
    }
    out
}

#[cfg(test)]
#[path = "layer_tilt_tests.rs"]
mod tests;
