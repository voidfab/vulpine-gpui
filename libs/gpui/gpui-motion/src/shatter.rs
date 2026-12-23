//! Shatter: a picture that bursts into grains of its own light, swirls once round its middle and lands as the next
//! picture. Plain numbers, no toolkit: a host samples each picture into [`Fleck`]s, either from what it draws
//! ([`sample_inks`], its strokes and fills) or from a frame's pixels ([`sample_rgba`]), and paints the [`Shard`]s
//! [`Shatter::particles`] answers as small quads.
//!
//! - [`Shatter::new`] pairs the two pictures' grains by their angle round the middle, so a grain flies to a place on
//!   the same side and the swirl reads as one vortex, not as noise.
//! - [`Shatter::particles`] is a pure function of progress (0 to 1) and the seed: progress 0 is the first picture's
//!   grains exactly, 1 the second's, so a host swaps the live page out at 0 and back in at 1 with nothing to see. Each
//!   grain sets off a little after its neighbors (a hashed lean), flies out, turns a full circle and gathers; its
//!   color crosses over late in the flight and it glows hottest halfway.
//! - [`sample_rgba_cells`]: a frame's real pixels in square cells, each lit cell one grain of its average light
//!   (a thin stroke or a letter's stem still lights its cell, dimmer), in the picture's own units; over the cap it
//!   keeps the brighter cells, scattered by a hash so no row or column drops out whole.
//! - [`Shatter::particles_departed`]: only the grains that have set off (and those landed), for a host that keeps
//!   the real picture on screen under the grains still waiting.
//! - [`blocks`]: the same grains quantized into square cells of a side, a pixelate hand-over's frame.
//! - A shatter never holds more than the cap a host gives (a large page samples sparser).

use std::f32::consts::{PI, TAU};

use crate::easing::smoothstep;

/// The share of a shatter over which the grains set off one after another.
pub const STAGGER: f32 = 0.22;
/// The most grains a shatter holds by default.
pub const MAX_GRAINS: usize = 9_000;

/// One sample of a picture: where, and its light (straight RGBA, 0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fleck {
    pub x: f32,
    pub y: f32,
    pub rgba: [f32; 4],
}

/// What a host draws, as the sampler reads it: a box stroked round its edge or filled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InkStyle {
    /// The box's outline, this wide.
    Stroke(f32),
    /// The whole box, sampled sparser than a stroke (every `step` × this).
    Fill(f32),
}

/// One thing a host draws: a box, its color and how it is inked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InkBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rgba: [f32; 4],
    pub kind: InkStyle,
}

/// A grain in flight: where, how big (a multiple of the host's grain size) and its light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shard {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub rgba: [f32; 4],
}

/// One pixelate cell: its top-left corner, side and averaged light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub x: f32,
    pub y: f32,
    pub side: f32,
    pub rgba: [f32; 4],
}

/// A small integer hash to 0..1 (the libraries' WGSL hash, in Rust).
pub fn hash01(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Grains along each ink, `step` px apart on strokes (sparser inside fills), at most `cap` (a page with more samples
/// is thinned evenly).
pub fn sample_inks(inks: &[InkBox], step: f32, cap: usize) -> Vec<Fleck> {
    let step = step.max(0.5);
    let mut out = Vec::new();
    for ink in inks {
        if ink.w <= 0.0 || ink.h <= 0.0 || ink.rgba[3] <= 0.0 {
            continue;
        }
        match ink.kind {
            InkStyle::Stroke(width) => {
                let inset = (width * 0.5).min(ink.w * 0.5).min(ink.h * 0.5);
                let (x0, y0) = (ink.x + inset, ink.y + inset);
                let (x1, y1) = (ink.x + ink.w - inset, ink.y + ink.h - inset);
                let mut edge = |ax: f32, ay: f32, bx: f32, by: f32| {
                    let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
                    let n = (len / step).floor().max(1.0) as usize;
                    for i in 0..n {
                        let f = i as f32 / n as f32;
                        out.push(Fleck {
                            x: ax + (bx - ax) * f,
                            y: ay + (by - ay) * f,
                            rgba: ink.rgba,
                        });
                    }
                };
                edge(x0, y0, x1, y0);
                edge(x1, y0, x1, y1);
                edge(x1, y1, x0, y1);
                edge(x0, y1, x0, y0);
            }
            InkStyle::Fill(sparse) => {
                let pitch = step * sparse.max(1.0);
                let cols = (ink.w / pitch).floor().max(1.0) as usize;
                let rows = (ink.h / pitch).floor().max(1.0) as usize;
                for r in 0..rows {
                    for c in 0..cols {
                        out.push(Fleck {
                            x: ink.x + (c as f32 + 0.5) * ink.w / cols as f32,
                            y: ink.y + (r as f32 + 0.5) * ink.h / rows as f32,
                            rgba: ink.rgba,
                        });
                    }
                }
            }
        }
    }
    thin(out, cap)
}

/// Grains from a frame's RGBA8 pixels, one per `step` px on a grid, skipping pixels within a small distance of
/// `ground` (the page's background), at most `cap`.
pub fn sample_rgba(
    pixels: &[u8],
    width: u32,
    height: u32,
    step: u32,
    ground: [u8; 3],
    cap: usize,
) -> Vec<Fleck> {
    let step = step.max(1) as usize;
    let (w, h) = (width as usize, height as usize);
    let mut out = Vec::new();
    if pixels.len() < w * h * 4 {
        return out;
    }
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let i = (y * w + x) * 4;
            let px = &pixels[i..i + 4];
            let off = (0..3)
                .map(|c| (i32::from(px[c]) - i32::from(ground[c])).abs())
                .max()
                .unwrap_or(0);
            if off < 24 || px[3] < 16 {
                continue;
            }
            out.push(Fleck {
                x: x as f32,
                y: y as f32,
                rgba: [
                    f32::from(px[0]) / 255.0,
                    f32::from(px[1]) / 255.0,
                    f32::from(px[2]) / 255.0,
                    f32::from(px[3]) / 255.0,
                ],
            });
        }
    }
    thin(out, cap)
}

/// Where a picture sits in a frame's pixels: its top-left corner and size, pixels, and pixels per picture unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub scale: f32,
}

/// The light within this much of `ground` (largest channel difference, 0 to 255) counts as ground.
const GROUND_NEAR: i32 = 24;

/// Grains from a frame's RGBA8 pixels (`width` x `height`, rows top first) inside `region`, one per square cell of
/// `cell` picture units: a cell's grain sits at its center (in picture units, from the region's corner) with the
/// average light of its pixels off `ground`, lit by the square root of the share they cover, so a thin stroke still
/// shows. At most `cap`: past it the brighter cells are kept, scattered by a hash (no stride, so no stripes).
pub fn sample_rgba_cells(
    pixels: &[u8],
    width: u32,
    height: u32,
    region: Region,
    cell: f32,
    ground: [u8; 3],
    cap: usize,
) -> Vec<Fleck> {
    let (w, h) = (width as usize, height as usize);
    if pixels.len() < w * h * 4 || !(region.scale.is_finite() && region.scale > 0.0 && cell > 0.0) {
        return Vec::new();
    }
    let side = cell * region.scale;
    let cols = (region.w / side).ceil().max(0.0) as usize;
    let rows = (region.h / side).ceil().max(0.0) as usize;
    let mut out = Vec::new();
    for r in 0..rows {
        let y0 = (region.y + r as f32 * side).max(0.0) as usize;
        let y1 = ((region.y + (r + 1) as f32 * side).min(region.y + region.h) as usize).min(h);
        for c in 0..cols {
            let x0 = (region.x + c as f32 * side).max(0.0) as usize;
            let x1 = ((region.x + (c + 1) as f32 * side).min(region.x + region.w) as usize).min(w);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let mut sum = [0u32; 4];
            let mut lit = 0u32;
            for y in y0..y1 {
                let row = &pixels[(y * w + x0) * 4..(y * w + x1) * 4];
                for px in row.as_chunks::<4>().0 {
                    let off = (0..3)
                        .map(|k| (i32::from(px[k]) - i32::from(ground[k])).abs())
                        .max()
                        .unwrap_or(0);
                    if off < GROUND_NEAR || px[3] < 16 {
                        continue;
                    }
                    for (s, v) in sum.iter_mut().zip(px) {
                        *s += u32::from(*v);
                    }
                    lit += 1;
                }
            }
            if lit == 0 {
                continue;
            }
            let total = ((x1 - x0) * (y1 - y0)) as f32;
            let n = lit as f32 * 255.0;
            out.push(Fleck {
                x: (c as f32 + 0.5) * cell,
                y: (r as f32 + 0.5) * cell,
                rgba: [
                    sum[0] as f32 / n,
                    sum[1] as f32 / n,
                    sum[2] as f32 / n,
                    (sum[3] as f32 / n) * (lit as f32 / total).sqrt(),
                ],
            });
        }
    }
    keep_brightest(out, cap)
}

/// The `cap` grains with the most light, each grain's light jittered by a hash of its place so equal grains are
/// kept at random, never by a stride.
fn keep_brightest(mut grains: Vec<Fleck>, cap: usize) -> Vec<Fleck> {
    if grains.len() <= cap || cap == 0 {
        return grains;
    }
    let score = |g: &Fleck| {
        let light = g.rgba[3] * (0.3 + 0.7 * g.rgba[0].max(g.rgba[1]).max(g.rgba[2]));
        light * (0.25 + 0.75 * hash01(g.x.to_bits(), g.y.to_bits()))
    };
    grains.select_nth_unstable_by(cap - 1, |a, b| score(b).total_cmp(&score(a)));
    grains.truncate(cap);
    grains
}

fn thin(grains: Vec<Fleck>, cap: usize) -> Vec<Fleck> {
    if grains.len() <= cap || cap == 0 {
        return grains;
    }
    let n = grains.len();
    (0..cap).map(|i| grains[i * n / cap]).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pair {
    from: Fleck,
    to: Fleck,
    /// Both ends round the middle, worked out once: the start's radius and angle, the end's radius, and the turn
    /// from the start's angle to the end's (the short way round).
    r0: f32,
    a0: f32,
    r1: f32,
    da: f32,
    /// When this grain sets off, a share of [`STAGGER`].
    delay: f32,
    /// How far out it flies at the height of its flight, a share of the picture's radius.
    lift: f32,
}

/// Two pictures' grains, paired for one burst and gather.
#[derive(Clone, Debug, PartialEq)]
pub struct Shatter {
    pairs: Vec<Pair>,
    center: (f32, f32),
    radius: f32,
    /// The swirl's way round: 1 or -1.
    turn: f32,
}

impl Shatter {
    /// Pairs `from` (the picture leaving) with `to` (the one arriving) over a picture of `size`. A side with no grains
    /// borrows the other's, unlit, so a blank page still bursts or gathers.
    pub fn new(from: &[Fleck], to: &[Fleck], size: (f32, f32), seed: u32) -> Shatter {
        let center = (size.0 * 0.5, size.1 * 0.5);
        let radius = 0.5 * (size.0 * size.0 + size.1 * size.1).sqrt();
        let unlit = |g: &Fleck| Fleck {
            rgba: [g.rgba[0], g.rgba[1], g.rgba[2], 0.0],
            ..*g
        };
        let (from, to): (Vec<Fleck>, Vec<Fleck>) = match (from.is_empty(), to.is_empty()) {
            (true, true) => (Vec::new(), Vec::new()),
            (true, false) => (to.iter().map(unlit).collect(), to.to_vec()),
            (false, true) => (from.to_vec(), from.iter().map(unlit).collect()),
            (false, false) => (from.to_vec(), to.to_vec()),
        };
        let by_angle = |grains: &[Fleck]| {
            let mut keyed: Vec<(f32, Fleck)> = grains
                .iter()
                .map(|g| ((g.y - center.1).atan2(g.x - center.0), *g))
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            keyed.into_iter().map(|(_, g)| g).collect::<Vec<_>>()
        };
        let (from, to) = (by_angle(&from), by_angle(&to));
        let n = from.len().max(to.len());
        let polar = |g: &Fleck| {
            let (dx, dy) = (g.x - center.0, g.y - center.1);
            ((dx * dx + dy * dy).sqrt(), dy.atan2(dx))
        };
        let pairs = (0..n)
            .map(|i| {
                let (from, to) = (from[i * from.len() / n], to[i * to.len() / n]);
                let (r0, a0) = polar(&from);
                let (r1, a1) = polar(&to);
                let mut da = a1 - a0;
                while da > PI {
                    da -= TAU;
                }
                while da < -PI {
                    da += TAU;
                }
                Pair {
                    from,
                    to,
                    r0,
                    a0,
                    r1,
                    da,
                    delay: hash01(i as u32, seed) * STAGGER,
                    lift: 0.12 + 0.42 * hash01(i as u32, seed ^ 0x5bd1_e995),
                }
            })
            .collect();
        let turn = if hash01(seed, 7) < 0.5 { 1.0 } else { -1.0 };
        Shatter {
            pairs,
            center,
            radius,
            turn,
        }
    }

    /// How many grains fly.
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Every grain at `progress` (clamped to 0..1), written over `out`.
    pub fn particles(&self, progress: f32, out: &mut Vec<Shard>) {
        out.clear();
        let p = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.extend(self.pairs.iter().map(|pair| self.fly(pair, p)));
    }

    /// The grains that have set off by `progress` (in flight or landed), written over `out`: the ones still waiting
    /// are left out, for a host that keeps the real picture under them until they go.
    pub fn particles_departed(&self, progress: f32, out: &mut Vec<Shard>) {
        out.clear();
        let p = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.extend(
            self.pairs
                .iter()
                .filter(|pair| p > pair.delay)
                .map(|pair| self.fly(pair, p)),
        );
    }

    fn fly(&self, pair: &Pair, p: f32) -> Shard {
        let u = ((p - pair.delay) / (1.0 - STAGGER)).clamp(0.0, 1.0);
        if u <= 0.0 {
            return at_rest(&pair.from);
        }
        if u >= 1.0 {
            return at_rest(&pair.to);
        }
        let (cx, cy) = self.center;
        let (r0, a0, r1, da) = (pair.r0, pair.a0, pair.r1, pair.da);
        // Smootherstep: no speed at either end, so the burst starts and lands without a kick.
        let e = u * u * u * (u * (u * 6.0 - 15.0) + 10.0);
        let heat = (PI * u).sin();
        let a = a0 + (da + self.turn * TAU) * e;
        let r = r0 + (r1 - r0) * e + pair.lift * heat * self.radius;
        let cross = smoothstep(0.35, 0.85, u);
        let mut rgba = [0.0; 4];
        for (c, out) in rgba.iter_mut().enumerate() {
            let mixed = pair.from.rgba[c] + (pair.to.rgba[c] - pair.from.rgba[c]) * cross;
            *out = if c < 3 {
                mixed + (1.0 - mixed) * 0.35 * heat
            } else {
                mixed.max(heat * 0.9 * pair.from.rgba[3].max(pair.to.rgba[3]))
            };
        }
        Shard {
            x: cx + r * a.cos(),
            y: cy + r * a.sin(),
            size: 1.0 + 1.4 * heat,
            rgba,
        }
    }
}

fn at_rest(g: &Fleck) -> Shard {
    Shard {
        x: g.x,
        y: g.y,
        size: 1.0,
        rgba: g.rgba,
    }
}

/// The grains quantized into square cells of `side` px over a picture of `size`: each lit cell's averaged light, its
/// alpha by how many grains fell in it against `full` (the count that fills a cell). Written over `out`.
pub fn blocks(grains: &[Fleck], size: (f32, f32), side: f32, full: f32, out: &mut Vec<Block>) {
    out.clear();
    let side = side.max(1.0);
    let cols = (size.0 / side).ceil().max(1.0) as usize;
    let rows = (size.1 / side).ceil().max(1.0) as usize;
    let mut sums = vec![[0.0f32; 5]; cols * rows];
    for g in grains {
        if !(g.x >= 0.0 && g.y >= 0.0) {
            continue;
        }
        let (c, r) = ((g.x / side) as usize, (g.y / side) as usize);
        if c >= cols || r >= rows {
            continue;
        }
        let cell = &mut sums[r * cols + c];
        for (sum, channel) in cell.iter_mut().zip(&g.rgba[..3]) {
            *sum += channel * g.rgba[3];
        }
        cell[3] += g.rgba[3];
        cell[4] += 1.0;
    }
    let full = full.max(1.0);
    for (i, cell) in sums.iter().enumerate() {
        if cell[3] <= 0.0 {
            continue;
        }
        out.push(Block {
            x: (i % cols) as f32 * side,
            y: (i / cols) as f32 * side,
            side,
            rgba: [
                cell[0] / cell[3],
                cell[1] / cell[3],
                cell[2] / cell[3],
                (cell[3] / full).min(1.0),
            ],
        });
    }
}

#[cfg(test)]
#[path = "shatter_tests.rs"]
mod tests;
