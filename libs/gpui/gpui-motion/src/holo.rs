//! The holo wash, a card's change of state marked in light. When the card's state changes, a bloom of halftone dots in
//! a spectrum rises from the card's foot and covers it, the content veiled beneath; then the bloom withdraws from the
//! middle to a rim that takes the new state's colour, and the rim fades. At rest nothing is drawn.
//!
//! - [`Holo::frame`]: at a progress (0 to 1) how much of the card's content is veiled.
//! - [`Holo::dots`]: the dots lit at a progress over a box with rounded corners: where each sits, its radius (a
//!   halftone: brighter is larger), where it falls in the host's palette (`hue`, 0 to 1), how much it belongs to the
//!   rim (`rim`: the host mixes in the new state's ink by it) and its light. A dot sits on a square grid of cells
//!   ([`Holo::pitch_for`]); a large box spreads its cells so a frame is never more than [`MAX_DOTS`].
//! - Progress 0 and 1, and anything outside them (or not a number), draw nothing: the identity frames.
//!
//! The reference was a short screen recording of two dark cards changing state (a private reference): a rainbow
//! halftone bloom rose through each card, the new state showed through as it withdrew to a dotted rim, and the rim
//! faded. Re-derived here from watching it; nothing of it is copied. Plain data, no toolkit and no colours of its own:
//! the host draws the dots in its palette (vulpine-gpui-components' `holo`).

use crate::cellfx::mix;
use crate::easing::smoothstep;

/// The most dots a frame paints, whatever the box's size: a dot is one quad (two triangles), so a frame is at most
/// 4,096 quads, 8,192 triangles.
pub const MAX_DOTS: usize = 4096;

/// How long a wash runs, from the change to the rim gone, in seconds.
pub const RUN_SECS: f64 = 1.4;

/// A wash, as shares of its run (0 to 1) and sizes in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Holo {
    /// The share of the run the bloom takes to rise from the card's foot over its top.
    pub rise: f32,
    /// The share of the run over which the bloom withdraws from the middle to the rim.
    pub withdraw: (f32, f32),
    /// The share of the run over which the rim fades out.
    pub fade: (f32, f32),
    /// How much of the content is veiled at the bloom's peak (0 to 1).
    pub veil: f32,
    /// The distance between dot centres, in px (raised for a large box, [`Holo::pitch_for`]).
    pub pitch: f32,
    /// The rim's width, in px.
    pub rim: f32,
    /// How many times the palette repeats between the foot and the far corner.
    pub bands: f32,
    /// Picks the hashes: the same seed lights the same dots each time.
    pub seed: u32,
}

/// What the card shows under the dots at a progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wash {
    /// How much of the content is veiled (0 to 1): the host lays its card's ground over the content at this share.
    pub veil: f32,
}

/// A dot lit at a progress, in px in the card's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bead {
    pub x: f32,
    pub y: f32,
    /// Its radius, in px (at most half the pitch).
    pub radius: f32,
    /// Where it falls in the host's palette, 0 to 1 (the palette's first stop to its last; a band runs there and back,
    /// so no seam).
    pub hue: f32,
    /// How much it belongs to the rim, 0 to 1: the host mixes the new state's ink in by this much.
    pub rim: f32,
    /// Its light, 0 to 1 (the host's colour at this share of its alpha).
    pub alpha: f32,
}

impl Holo {
    /// The reference's wash: the bloom rises over 40 % of the run, withdraws to an 8 px rim between 34 % and 74 %, and
    /// the rim fades over the last fifth; dots every 5 px; the content veiled to 82 % at the peak.
    pub const CARD: Holo = Holo {
        rise: 0.4,
        withdraw: (0.34, 0.74),
        fade: (0.8, 1.0),
        veil: 0.82,
        pitch: 5.0,
        rim: 8.0,
        bands: 1.4,
        seed: 0x1d57_0007,
    };

    /// The card at progress `t`.
    #[must_use]
    pub fn frame(&self, t: f32) -> Wash {
        let Some(t) = live(t) else {
            return Wash { veil: 0.0 };
        };
        let up = smoothstep(0.0, self.rise * 0.7, t);
        let (from, to) = self.withdraw;
        let down = smoothstep(from, from + (to - from) * 0.8, t);
        Wash {
            veil: (self.veil.clamp(0.0, 1.0) * up * (1.0 - down)).clamp(0.0, 1.0),
        }
    }

    /// Whether the run is over at `t` (the card as it was before the change, in its new state).
    #[must_use]
    pub fn at_rest(&self, t: f32) -> bool {
        t >= 1.0
    }

    /// The distance between cells over a `size` box: the pitch, raised so the box has at most [`MAX_DOTS`] cells.
    #[must_use]
    pub fn pitch_for(&self, size: (f32, f32)) -> f32 {
        let mut pitch = self.pitch.max(1.0);
        let Some((w, h)) = usable(size) else {
            return pitch;
        };
        let count = |p: f32| ((w / p).ceil() * (h / p).ceil()) as usize;
        if count(pitch) > MAX_DOTS {
            pitch *= ((w / pitch) * (h / pitch) / MAX_DOTS as f32).sqrt();
            while count(pitch) > MAX_DOTS {
                pitch *= 1.01;
            }
        }
        pitch
    }

    /// How many cells a `size` box has at its pitch (none for a box of no size).
    #[must_use]
    pub fn cells(&self, size: (f32, f32)) -> usize {
        let Some((w, h)) = usable(size) else {
            return 0;
        };
        let pitch = self.pitch_for(size);
        ((w / pitch).ceil() * (h / pitch).ceil()) as usize
    }

    /// The dots lit at progress `t` over a `size` box whose corners are rounded by `corner` px, into `out` (cleared
    /// first; a host keeps one buffer).
    pub fn dots(&self, size: (f32, f32), corner: f32, t: f32, out: &mut Vec<Bead>) {
        out.clear();
        let (Some((w, h)), Some(t)) = (usable(size), live(t)) else {
            return;
        };
        let pitch = self.pitch_for(size);
        let corner = corner.clamp(0.0, 0.5 * w.min(h));
        // The bloom's origin sits just under the card's foot, in the middle; its reach is measured to the top corners.
        let origin = (0.5 * w, 1.08 * h);
        let reach = (origin.0 * origin.0 + origin.1 * origin.1).sqrt().max(1.0);
        let front = smoothstep(0.0, self.rise.max(f32::EPSILON), t) * 1.15;
        let (from, to) = self.withdraw;
        let hollow = smoothstep(from, to.max(from + f32::EPSILON), t);
        let half = 0.5 * w.min(h);
        let rim = (self.rim / half).clamp(0.0, 1.0);
        let wall = 1.05 + (rim - 1.05) * hollow;
        let light = 1.0 - smoothstep(self.fade.0, self.fade.1.max(self.fade.0 + f32::EPSILON), t);
        let (cols, rows) = ((w / pitch).ceil() as u32, (h / pitch).ceil() as u32);
        let inset = corner - 0.5 * pitch;
        for row in 0..rows {
            for col in 0..cols {
                if out.len() >= MAX_DOTS {
                    return;
                }
                let (x, y) = ((col as f32 + 0.5) * pitch, (row as f32 + 0.5) * pitch);
                if x > w || y > h {
                    continue;
                }
                // Inside the rounded corners (with the dot's own half-pitch kept clear of the curve).
                if corner > 0.0 {
                    let cx = x.clamp(corner, w - corner);
                    let cy = y.clamp(corner, h - corner);
                    if ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() > inset.max(0.0) {
                        continue;
                    }
                }
                let hash = |salt: u32| {
                    unit(mix(row.wrapping_mul(0x9e37)
                        ^ col.wrapping_mul(0x85eb_ca6b)
                        ^ self.seed
                        ^ salt.wrapping_mul(0x27d4_eb2d)))
                };
                let d = ((x - origin.0).powi(2) + (y - origin.1).powi(2)).sqrt() / reach;
                // The bloom: brightest at its front, a glow behind it, a soft edge ahead of it.
                let arch = if d <= front {
                    0.3 + 0.7 * (-(front - d) / 0.22).exp()
                } else {
                    1.0 - smoothstep(front, front + 0.03, d)
                };
                // The hollow: what is further in from the card's edge than the wall goes dark; the rim brightens as it
                // narrows. The edge is measured to the rounded box (the rim follows the corners' curve, with no notch
                // where it meets them), and the wall is feathered over a few cells (no hard inner box).
                let qx = (x - 0.5 * w).abs() - (0.5 * w - corner);
                let qy = (y - 0.5 * h).abs() - (0.5 * h - corner);
                let beyond = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt()
                    + qx.max(qy).min(0.0)
                    - corner;
                let edge = (-beyond).max(0.0) / half;
                // Mid-withdraw the wall is ragged (each cell's own share of three cells) and soft (six cells); as the rim
                // settles both shrink, so the rim ends clean.
                let mid = 4.0 * hollow * (1.0 - hollow);
                let wall = wall + (hash(3) - 0.5) * mid * 3.0 * pitch / half;
                if edge >= wall {
                    continue;
                }
                let feather = ((mid * 6.0 + hollow) * pitch / half).min(0.5 * wall);
                let soft = if feather > f32::EPSILON {
                    1.0 - smoothstep(wall - feather, wall, edge)
                } else {
                    1.0
                };
                let lit = (arch.max(0.9 * hollow * (arch > 0.0) as u8 as f32) * soft).min(1.0);
                // A few cells stay dark while the bloom passes: a ragged, living halftone.
                if lit < 0.06 || (hollow < 0.5 && hash(1) < 0.08) {
                    continue;
                }
                let alpha = (lit * light * (0.75 + 0.25 * hash(2))).clamp(0.0, 1.0);
                if alpha < 0.02 {
                    continue;
                }
                let band = (d * self.bands - t * 1.2).rem_euclid(1.0);
                out.push(Bead {
                    x,
                    y,
                    radius: 0.5 * pitch * (0.45 + 0.55 * lit),
                    hue: 1.0 - (2.0 * band - 1.0).abs(),
                    rim: hollow,
                    alpha,
                });
            }
        }
    }
}

/// A progress strictly inside the run, or none (its ends and anything outside draw nothing).
fn live(t: f32) -> Option<f32> {
    (t.is_finite() && t > 0.0 && t < 1.0).then_some(t)
}

fn usable(size: (f32, f32)) -> Option<(f32, f32)> {
    let ok = |v: f32| v.is_finite() && v >= 1.0;
    (ok(size.0) && ok(size.1)).then_some(size)
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
#[path = "holo_tests.rs"]
mod tests;
