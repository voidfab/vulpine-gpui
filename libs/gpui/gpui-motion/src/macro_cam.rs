//! The close look: a camera that leaves the flat view of a page, glides down beside one box on it and lies almost
//! along the page there, a thin band across that box sharp and everything nearer and farther soft, then glides back
//! to the flat view, exactly.
//!
//! - [`MacroCam`]: the shape (how far over the camera leans, its roll, the lens, how large a row may ever be drawn, the
//!   sharp band and how fast it goes soft). A target box goes through [`MacroCam::aim`] to the page point the camera
//!   looks at; at a [`MacroPose`], [`MacroCam::project`] puts a page point on the screen, [`MacroCam::unproject`] is
//!   its inverse (a click on the close view lands on the part under it) and [`MacroCam::homography`] the same map as
//!   one matrix, so a host draws the page as one perspective quad. At progress 0 it is the page itself.
//! - **Focus is a distance along the page**, not a layer: each row takes its blur from how far it is from the focus row
//!   ([`MacroCam::radius`]), linear past the sharp band as a real lens is, as a level into copies softened once
//!   ([`MacroCam::level`], [`defocus`]). [`MacroCam::rows`] is the whole table (blur and shade by row) for a shader.
//! - **The distance follows from the read, not from taste**: the camera comes as close as it can with no row in the
//!   window drawn past [`MacroCam::max_zoom`] times the size it was read at.
//! - [`MacroSpring`]: the glide, the aim, the focus row and a small drift on springs ([`crate::Spring`]). Each settles
//!   exactly, so a host asks no frame at rest, flat or close.
//! - [`defocus`]: the softened copies, blurred as a lens does it: a disc, in linear light, so a small bright mark opens
//!   into a round spot of light instead of fading into gray.
//!
//! Plain numbers and RGBA bytes, no toolkit. Our own design.

use crate::layer_tilt::Homography;
use crate::{Spring, SpringConfig};

/// The copies of the page a host keeps, the sharp one included.
pub const SOFT_LEVELS: usize = 6;
/// The rows [`MacroCam::rows`] covers, in page heights from the page's top: the page, one above it and one below.
pub const ROW_SPAN: (f32, f32) = (-1.0, 2.0);
/// How far over the camera may ever lean.
const MAX_LEAN_DEG: f32 = 72.0;

/// The close look's shape, in the page's own units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MacroCam {
    /// The page's width and height; the window shows exactly this at progress 0.
    pub size: (f32, f32),
    /// How far the camera leans over at full progress, degrees off straight down.
    pub lean_deg: f32,
    /// How far it rolls at full progress, degrees.
    pub roll_deg: f32,
    /// The lens: how far the eye sits from the page in the flat view, in page heights (smaller is a wider lens).
    pub eye: f32,
    /// The most any row in the window is ever magnified.
    pub max_zoom: f32,
    /// How far off the window's middle a target may sit, as a share of the window: a target near a page edge sits
    /// toward that edge, so the page fills more of the window. A sixth is the edge of the middle third.
    pub hold: f32,
    /// The sharp band: rows within this distance of the focus row are not softened at all.
    pub band: f32,
    /// Blur radius gained per unit of distance past the band.
    pub soften: f32,
    /// The blur radius of each copy, page units, the sharp one (0) first, rising.
    pub radii: [f32; SOFT_LEVELS],
    /// How much of its light the far edge loses at full progress.
    pub far_dark: f32,
    /// How far the camera drifts sideways after it arrives, each way, page units (0: no drift).
    pub drift: f32,
}

/// One moment of the camera: how far down it is (0 the flat view, 1 close), the page point in the window's middle when
/// close, the focus row and where the drift is (-1 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MacroPose {
    pub progress: f32,
    pub aim: (f32, f32),
    pub focus: f32,
    pub drift: f32,
}

/// How one row of the page is drawn: its blur as a level into the softened copies, and the share of its light it keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLook {
    pub level: f32,
    pub shade: f32,
}

/// The camera at a pose, worked out once.
#[derive(Clone, Copy)]
struct Eye {
    centre: (f32, f32),
    look: (f32, f32),
    lean: (f32, f32),
    roll: (f32, f32),
    lens: f32,
    distance: f32,
}

impl MacroCam {
    /// A close look at a page of `size`: 58 degrees over with 4 of roll, no row past twice its read size, a sharp band
    /// 44 units either side of the focus row.
    pub fn new(size: (f32, f32)) -> MacroCam {
        MacroCam {
            size,
            lean_deg: 58.0,
            roll_deg: 4.0,
            eye: 1.7,
            max_zoom: 2.0,
            hold: 0.12,
            band: 44.0,
            soften: 0.055,
            radii: [0.0, 1.2, 2.6, 5.5, 10.0, 18.0],
            far_dark: 0.6,
            drift: 14.0,
        }
    }

    fn eye_at(&self, pose: &MacroPose) -> Eye {
        let (w, h) = self.size;
        let p = pose.progress.clamp(0.0, 1.0);
        let centre = (w * 0.5, h * 0.5);
        let lens = self.eye.max(0.5) * h;
        let lean = (self.lean_deg.clamp(0.0, MAX_LEAN_DEG) * p).to_radians();
        let roll = (self.roll_deg * p).to_radians();
        // the distance falls by the same share each moment of the glide, so it never seems to rush at the page
        let near = self.close_distance();
        let aim = (
            pose.aim.0 + pose.drift.clamp(-1.0, 1.0) * self.drift,
            pose.aim.1,
        );
        Eye {
            centre,
            look: (
                centre.0 + (aim.0 - centre.0) * p,
                centre.1 + (aim.1 - centre.1) * p,
            ),
            lean: lean.sin_cos(),
            roll: roll.sin_cos(),
            lens,
            distance: if p <= 0.0 {
                lens
            } else {
                lens * (near / lens).powf(p)
            },
        }
    }

    /// The eye's distance at full progress: as near as it can be with the window's nearest corner at
    /// [`MacroCam::max_zoom`] (a hair under, for the arithmetic).
    fn close_distance(&self) -> f32 {
        let (w, h) = self.size;
        let lens = self.eye.max(0.5) * h;
        let roll = self.roll_deg.to_radians();
        let reach = h * 0.5 * roll.cos() + w * 0.5 * roll.sin().abs();
        let lean = self.lean_deg.clamp(0.0, MAX_LEAN_DEG).to_radians();
        lens * (1.0 + reach / lens * lean.tan()) / (self.max_zoom.max(1.0) * 0.995)
    }

    /// The page point the camera looks at for a target box (`x, y, w, h`): the target's center lands inside the middle
    /// third of the window, off its middle by up to [`MacroCam::hold`] toward the page edge it is near.
    pub fn aim(&self, target: [f32; 4]) -> (f32, f32) {
        let (w, h) = self.size;
        let at = (target[0] + target[2] * 0.5, target[1] + target[3] * 0.5);
        let side = |v: f32, len: f32| (v / len * 2.0 - 1.0).clamp(-1.0, 1.0) * self.hold;
        let screen = (w * (0.5 + side(at.0, w)), h * (0.5 + side(at.1, h)));
        // how far that window point is from the looked-at point does not depend on where the camera looks
        let level = MacroPose {
            progress: 1.0,
            aim: (0.0, 0.0),
            focus: 0.0,
            drift: 0.0,
        };
        let off = self.unproject(&level, screen).unwrap_or((0.0, 0.0));
        (at.0 - off.0, at.1 - off.1)
    }

    /// Where page point `at` lands on the screen at `pose` (page units, the flat page's frame).
    pub fn project(&self, pose: &MacroPose, at: (f32, f32)) -> (f32, f32) {
        let e = self.eye_at(pose);
        let (x, y) = (at.0 - e.look.0, (at.1 - e.look.1) * e.lean.1);
        let depth = e.distance - (at.1 - e.look.1) * e.lean.0;
        let k = e.lens / depth;
        (
            e.centre.0 + (e.roll.1 * x - e.roll.0 * y) * k,
            e.centre.1 + (e.roll.0 * x + e.roll.1 * y) * k,
        )
    }

    /// The page point under screen point `at` at `pose`; None past the page's horizon.
    pub fn unproject(&self, pose: &MacroPose, at: (f32, f32)) -> Option<(f32, f32)> {
        let e = self.eye_at(pose);
        let (a, b) = (at.0 - e.centre.0, at.1 - e.centre.1);
        let (x, y) = (e.roll.1 * a + e.roll.0 * b, -e.roll.0 * a + e.roll.1 * b);
        // y = lens c v / (distance - v s): the row, then the depth, then the column
        let den = e.lens * e.lean.1 + y * e.lean.0;
        if den <= e.lens * 1e-3 {
            return None;
        }
        let v = y * e.distance / den;
        let depth = e.distance - v * e.lean.0;
        Some((e.look.0 + x * depth / e.lens, e.look.1 + v))
    }

    /// The page (its own units) to the screen at `pose` as one matrix: the same map as [`MacroCam::project`].
    pub fn homography(&self, pose: &MacroPose) -> Homography {
        let e = self.eye_at(pose);
        let (s, c) = e.lean;
        let (rs, rc) = e.roll;
        let f = e.lens;
        // the depth is d0 - s v; each row is linear in (u, v, 1)
        let d0 = e.distance + s * e.look.1;
        let row = |centre: f32, a: f32, b: f32| {
            [
                f * a,
                f * b - centre * s,
                centre * d0 - f * (a * e.look.0 + b * e.look.1),
            ]
        };
        let [a, b, k] = row(e.centre.0, rc, -rs * c);
        let [d, g, m] = row(e.centre.1, rs, rc * c);
        Homography([a, b, k, d, g, m, 0.0, -s, d0])
    }

    /// How much larger than flat page row `row` is drawn at `pose`, along the row.
    pub fn zoom(&self, pose: &MacroPose, row: f32) -> f32 {
        let e = self.eye_at(pose);
        e.lens / (e.distance - (row - e.look.1) * e.lean.0).max(1e-3)
    }

    /// Row `row`'s blur radius at `pose`, page units: 0 inside the sharp band, then linear in its distance from the
    /// focus row, the same nearer and farther, up to the softest copy's; 0 everywhere while flat.
    pub fn radius(&self, pose: &MacroPose, row: f32) -> f32 {
        let off = ((row - pose.focus).abs() - self.band).max(0.0);
        (off * self.soften * pose.progress.clamp(0.0, 1.0)).min(self.radii[SOFT_LEVELS - 1])
    }

    /// Row `row`'s blur at `pose` as a level into the softened copies: a whole level is that copy, between two a mix.
    pub fn level(&self, pose: &MacroPose, row: f32) -> f32 {
        let r = self.radius(pose, row);
        for i in 1..SOFT_LEVELS {
            let (lo, hi) = (self.radii[i - 1], self.radii[i]);
            if r <= hi {
                return (i - 1) as f32 + (r - lo) / (hi - lo).max(1e-6);
            }
        }
        (SOFT_LEVELS - 1) as f32
    }

    /// The share of its light row `row` keeps at `pose`: all of it from the focus row to the near edge, less and less
    /// toward the far one.
    pub fn shade(&self, pose: &MacroPose, row: f32) -> f32 {
        let far = ((pose.focus - self.band - row) / (self.size.1 * 0.8)).clamp(0.0, 1.0);
        1.0 - self.far_dark * pose.progress.clamp(0.0, 1.0) * far * far * (3.0 - 2.0 * far)
    }

    /// The look of `n` rows evenly across [`ROW_SPAN`], first and last included: a shader reads between them.
    pub fn rows(&self, pose: &MacroPose, n: usize) -> Vec<RowLook> {
        let n = n.max(2);
        let h = self.size.1;
        (0..n)
            .map(|i| {
                let t = i as f32 / (n - 1) as f32;
                let row = (ROW_SPAN.0 + (ROW_SPAN.1 - ROW_SPAN.0) * t) * h;
                RowLook {
                    level: self.level(pose, row),
                    shade: self.shade(pose, row),
                }
            })
            .collect()
    }
}

/// The camera's moving parts on springs: the glide, the page point it looks at, the focus row and the drift.
#[derive(Clone, Copy, Debug)]
pub struct MacroSpring {
    down: Spring,
    aim: [Spring; 2],
    focus: Spring,
    drift: Spring,
}

impl MacroSpring {
    fn glide_config() -> SpringConfig {
        SpringConfig::from_response(1.05, 1.0).with_rest(2e-4, 2e-3)
    }

    fn aim_config() -> SpringConfig {
        SpringConfig::from_response(0.95, 1.0).with_rest(0.05, 0.4)
    }

    fn drift_config() -> SpringConfig {
        SpringConfig::from_response(3.2, 1.0).with_rest(8e-3, 1.5e-2)
    }

    /// The flat view, still.
    pub fn new(cam: &MacroCam, now: f64) -> MacroSpring {
        let still = |v: f32, c| Spring::new(v as f64, v as f64, 0.0, c, now);
        let (w, h) = cam.size;
        MacroSpring {
            down: still(0.0, Self::glide_config()),
            aim: [
                still(w * 0.5, Self::aim_config()),
                still(h * 0.5, Self::aim_config()),
            ],
            focus: still(h * 0.5, Self::aim_config()),
            drift: still(0.0, Self::drift_config()),
        }
    }

    /// Glide down beside `target` (`x, y, w, h`) with row `focus` sharp; from another target, straight across to it.
    pub fn go(&mut self, cam: &MacroCam, target: [f32; 4], focus: f32, now: f64) {
        let aim = cam.aim(target);
        let side = if self.drift.target() > 0.0 { -1.0 } else { 1.0 };
        if self.is_flat(now) {
            // nothing of these shows in the flat view: they start where they are going
            let still = |v: f32, c| Spring::new(v as f64, v as f64, 0.0, c, now);
            self.aim = [
                still(aim.0, Self::aim_config()),
                still(aim.1, Self::aim_config()),
            ];
            self.focus = still(focus, Self::aim_config());
            self.drift = still(-side, Self::drift_config());
        } else {
            self.aim[0].retarget(aim.0 as f64, now);
            self.aim[1].retarget(aim.1 as f64, now);
            self.focus.retarget(focus as f64, now);
        }
        if cam.drift != 0.0 {
            self.drift.retarget(side as f64, now);
        } else {
            self.drift = Spring::new(0.0, 0.0, 0.0, Self::drift_config(), now);
        }
        self.down.retarget(1.0, now);
    }

    /// Glide back to the flat view.
    pub fn back(&mut self, now: f64) {
        self.down.retarget(0.0, now);
    }

    /// Cut to where everything is going (reduced motion): no glide, no drift.
    pub fn cut(&mut self, now: f64) {
        let [x, y] = &mut self.aim;
        for s in [&mut self.down, x, y, &mut self.focus, &mut self.drift] {
            *s = Spring::new(s.target(), s.target(), 0.0, s.config(), now);
        }
    }

    fn at(s: &Spring, now: f64) -> f32 {
        if s.is_settled(now) {
            s.target() as f32
        } else {
            s.position(now) as f32
        }
    }

    /// The camera at `now`.
    pub fn pose(&self, now: f64) -> MacroPose {
        MacroPose {
            progress: Self::at(&self.down, now).clamp(0.0, 1.0),
            aim: (Self::at(&self.aim[0], now), Self::at(&self.aim[1], now)),
            focus: Self::at(&self.focus, now),
            drift: Self::at(&self.drift, now).clamp(-1.0, 1.0),
        }
    }

    /// Close, or on the way there.
    pub fn is_close(&self) -> bool {
        self.down.target() > 0.5
    }

    /// The flat view, still: the host draws its own page.
    pub fn is_flat(&self, now: f64) -> bool {
        self.down.target() == 0.0 && self.down.is_settled(now)
    }

    /// The glide, the aim or the focus is on its way (the drift is not counted).
    pub fn is_gliding(&self, now: f64) -> bool {
        !self.down.is_settled(now)
            || (self.down.target() > 0.0
                && [&self.aim[0], &self.aim[1], &self.focus]
                    .iter()
                    .any(|s| !s.is_settled(now)))
    }

    /// Something visible moves: the glide, or while close the drift.
    pub fn needs_frame(&self, now: f64) -> bool {
        self.is_gliding(now) || (self.down.target() > 0.0 && !self.drift.is_settled(now))
    }
}

/// One softened copy: RGBA bytes, opaque, at its own size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoftCopy {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// A copy is made at a smaller size while its disc keeps at least this radius there, in pixels.
const DISC_PX: f32 = 2.4;

/// An opaque picture (`w` x `h` RGBA) softened by a disc of each of `radii` (pixels of the picture, rising), in linear
/// light. Radius 0 is the picture itself; a soft copy is made at half its size, or a quarter, or an eighth, as its
/// disc allows, since nothing in it is finer than the disc.
pub fn defocus(rgba: &[u8], w: u32, h: u32, radii: &[f32]) -> Vec<SoftCopy> {
    let mut small: Option<Light> = None;
    let mut shrink = 1u32;
    radii
        .iter()
        .map(|&radius| {
            if radius <= 0.0 {
                return SoftCopy {
                    w,
                    h,
                    px: rgba.to_vec(),
                };
            }
            let mut light = small.take().unwrap_or_else(|| {
                shrink = 2;
                Light::read(rgba, w, h).half()
            });
            while radius / (shrink * 2) as f32 >= DISC_PX && light.w > 8 && light.h > 8 {
                light = light.half();
                shrink *= 2;
            }
            let copy = light.disc(radius / shrink as f32);
            small = Some(light);
            copy
        })
        .collect()
}

/// A picture in linear light (the square of its byte value, near enough to a display's own curve).
struct Light {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}

impl Light {
    fn read(rgba: &[u8], w: u32, h: u32) -> Light {
        let (w, h) = (w as usize, h as usize);
        let square: Vec<f32> = (0..=255u32).map(|v| (v * v) as f32).collect();
        Light {
            w,
            h,
            px: rgba
                .as_chunks::<4>()
                .0
                .iter()
                .take(w * h)
                .map(|p| [0, 1, 2].map(|c| square[p[c] as usize]))
                .collect(),
        }
    }

    /// Half the size, each pixel the mean of four.
    fn half(&self) -> Light {
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            let a = &self.px[(2 * y).min(self.h - 1) * self.w..][..self.w];
            let b = &self.px[(2 * y + 1).min(self.h - 1) * self.w..][..self.w];
            for x in 0..w {
                let (i, j) = ((2 * x).min(self.w - 1), (2 * x + 1).min(self.w - 1));
                px.push([0, 1, 2].map(|c| (a[i][c] + a[j][c] + b[i][c] + b[j][c]) * 0.25));
            }
        }
        Light { w, h, px }
    }

    /// The picture under a disc of radius `r` pixels, back in bytes. Each row's running sum gives a span of it at once,
    /// so a pixel costs one lookup a row of the disc.
    fn disc(&self, r: f32) -> SoftCopy {
        let (w, h) = (self.w, self.h);
        let reach = r.ceil() as isize;
        // each row of the disc: how far it runs either side of the middle, whole pixels
        let spans: Vec<(isize, isize)> = (-reach..=reach)
            .filter_map(|dy| {
                let half = (r + 0.5).powi(2) - (dy * dy) as f32;
                (half >= 0.0).then(|| (dy, half.sqrt().floor() as isize))
            })
            .collect();
        let count: isize = spans.iter().map(|(_, s)| 2 * s + 1).sum();
        // each row's running sums, its edge pixels repeated past both ends
        let pad = reach as usize + 1;
        let stride = w + 2 * pad + 1;
        let mut sums = vec![[0.0f64; 3]; stride * h];
        for y in 0..h {
            let row = &self.px[y * w..(y + 1) * w];
            let out = &mut sums[y * stride..(y + 1) * stride];
            for i in 0..w + 2 * pad {
                let p = row[i.saturating_sub(pad).min(w - 1)];
                out[i + 1] = [0, 1, 2].map(|c| out[i][c] + p[c] as f64);
            }
        }
        let norm = 1.0 / count as f64;
        let mut px = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0.0f64; 3];
                for &(dy, s) in &spans {
                    let row = (y as isize + dy).clamp(0, h as isize - 1) as usize * stride;
                    let mid = (x + pad) as isize;
                    let hi = &sums[row + (mid + s + 1) as usize];
                    let lo = &sums[row + (mid - s) as usize];
                    for c in 0..3 {
                        acc[c] += hi[c] - lo[c];
                    }
                }
                for v in acc {
                    px.push((v * norm).max(0.0).sqrt().round().min(255.0) as u8);
                }
                px.push(255);
            }
        }
        SoftCopy {
            w: w as u32,
            h: h as u32,
            px,
        }
    }
}

#[cfg(test)]
#[path = "macro_cam_tests.rs"]
mod tests;
