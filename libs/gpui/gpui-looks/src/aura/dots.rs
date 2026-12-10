//! The listening glow through a dot screen: [`dots`] samples the glow ([`Aura`]) at the centres of a square lattice and
//! draws a round dot in each lit cell, its size and light the glow's own light there (a halftone: a brighter cell draws
//! a bigger dot) and its colour the glow's, so the heap rises, widens, runs through the palette's colours and gathers
//! into the thinking beam exactly as the glow does. A few sparks ride over a lit column's top when the host gives a
//! seed (a moving glow), and none without one (a still glow, Reduce Motion).
//!
//! Re-derived from a private reference film of a voice composer whose listening state is a heap of coloured dots at its
//! foot; no code, numbers or pictures from it. The sparks' hash, lowbias32, is public domain.
//!
//! Plain numbers in, plain dots out: a host paints each [`Dot`] as a filled circle (`vulpine_gpui_components::aura` draws them
//! as GPUI quads). No vulpine type.

use super::Aura;

/// The finest pitch a screen is drawn at, px: finer, a dot would be a quad a pixel.
pub const MIN_PITCH: f32 = 2.0;
/// The most cells a screen samples over one box (a coarser pitch past it).
pub const MAX_CELLS: usize = 16_384;

/// How the glow is screened into dots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Halftone {
    /// The lattice's pitch, px: dot centre to dot centre, across and up. Drawn at least [`MIN_PITCH`], and coarser over a
    /// box that would hold more than [`MAX_CELLS`] cells ([`Halftone::pitch_for`]).
    pub pitch: f32,
    /// The biggest dot's diameter, a share of the pitch, at most [`Halftone::MAX_FILL`] (so dots never touch).
    pub fill: f32,
    /// The light (after [`Halftone::gain`]) under which a cell draws no dot.
    pub floor: f32,
    /// How much a dot lifts the glow's light: the glow is a soft wash, a dot screen wants it bright.
    pub gain: f32,
    /// How many cells above a lit column's top a spark may light (0: no sparks).
    pub sparks: u8,
    /// How far in from the box's left and right sides no dot sits, px: the glow lights the sides' rims, which a dot
    /// screen draws as two walls of dots.
    pub inset: f32,
    /// How much a dot is lit like an LED, 0..1: its colour taken to full brightness and its saturation pushed (0: the
    /// glow's own colour, a pastel on the dark).
    pub vivid: f32,
    /// Square cells (a pixel screen) in place of round dots.
    pub square: bool,
    /// How much a cell's light decides whether it is lit at all, 0..1 (an ordered scatter by its light, dealt anew with
    /// each seed): 0 lights every cell over the floor; 1 lights a dim cell rarely and a bright one nearly always, so
    /// the heap's edge breaks into a scatter.
    pub dither: f32,
}

impl Halftone {
    /// A screen of round LEDs, the glow's own colours, a little spray over the heap (the first look).
    pub const LED: Halftone = Halftone {
        pitch: 5.0,
        fill: 0.84,
        floor: 0.06,
        gain: 1.8,
        sparks: 3,
        inset: 0.0,
        vivid: 0.0,
        square: false,
        dither: 0.0,
    };

    /// The reference film's look: a fine screen of small square cells lit like LEDs, kept off the box's side rims, the
    /// heap's edge broken into a scatter by its light (picked from the tuning sheet, `aura_dots_gate`'s
    /// `dots_tuning_sheet`).
    pub const PIXELS: Halftone = Halftone {
        pitch: 3.0,
        fill: 0.84,
        floor: 0.3,
        gain: 1.0,
        sparks: 3,
        inset: 12.0,
        vivid: 1.0,
        square: true,
        dither: 0.8,
    };

    /// The biggest dot's radius, px.
    pub fn max_radius(&self) -> f32 {
        0.5 * self.pitch * self.fill.clamp(0.0, Self::MAX_FILL)
    }

    /// A cell's light from the glow's alpha at its centre: lifted by the gain, at most 1.
    pub fn light(&self, alpha: f32) -> f32 {
        (alpha.max(0.0) * self.gain).min(1.0)
    }

    /// The dot a cell of `light` draws, px: none under the floor, then from a third of the biggest dot (still a dot you
    /// can see) to the biggest at full light, its area growing with the light.
    pub fn radius(&self, light: f32) -> f32 {
        if light < self.floor || light <= 0.0 {
            return 0.0;
        }
        let over = ((light - self.floor) / (1.0 - self.floor).max(1e-4)).clamp(0.0, 1.0);
        self.max_radius() * (Self::SMALLEST + (1.0 - Self::SMALLEST) * over.sqrt())
    }

    /// The smallest dot, a share of the biggest.
    pub const SMALLEST: f32 = 0.3;
    /// The biggest fill: a gap between neighbours always shows.
    pub const MAX_FILL: f32 = 0.95;

    /// The pitch the screen is drawn at over a box `width` x `height` px: its own, at least [`MIN_PITCH`] (a pitch that
    /// is no number too), and coarser where the box would hold more than [`MAX_CELLS`] cells.
    pub fn pitch_for(&self, width: f32, height: f32) -> f32 {
        let own = if self.pitch >= MIN_PITCH {
            self.pitch
        } else {
            MIN_PITCH
        };
        let capped = (width.max(0.0) * height.max(0.0) / MAX_CELLS as f32).sqrt();
        own.max(capped)
    }

    /// How far a fully vivid dot's colour is pushed from its grey (1: twice as far).
    pub const PUSH: f32 = 0.8;

    /// Whether the cell in `column`, `row` (up from the foot) is lit at `light` under the screen's scatter: always
    /// without one; with one, a cell keeps its dot with a chance that rises from `1 - dither` at the floor to 1 at full
    /// light, dealt by `seed` (a still glow deals with seed 0, so it never moves).
    pub fn keeps(&self, column: usize, row: usize, light: f32, seed: Option<u32>) -> bool {
        let dither = self.dither.clamp(0.0, 1.0);
        if dither <= 0.0 {
            return true;
        }
        let over = ((light - self.floor) / (1.0 - self.floor).max(1e-4)).clamp(0.0, 1.0);
        let keep = 1.0 - dither * (1.0 - over);
        chance(column, row, seed.unwrap_or(0) ^ SCATTER) < keep
    }
}

impl Default for Halftone {
    fn default() -> Halftone {
        Halftone::LED
    }
}

/// One dot: its centre (px in the box), its radius (px) and its colour, straight (not premultiplied) sRGB and alpha,
/// each 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub center: [f32; 2],
    pub radius: f32,
    pub color: [f32; 4],
    /// A square cell (its radius is half its side) rather than a round dot.
    pub square: bool,
}

/// The lattice's column centres across a box `width` wide, centred in it.
pub fn columns(width: f32, pitch: f32) -> impl Iterator<Item = f32> {
    let n = if pitch > 0.0 {
        (width / pitch).floor().max(0.0) as usize
    } else {
        0
    };
    let left = (width - n as f32 * pitch) / 2.0 + pitch / 2.0;
    (0..n).map(move |i| left + i as f32 * pitch)
}

/// Row `k`'s centre, counted up from the box's foot (`height` tall).
pub fn row_y(height: f32, pitch: f32, k: usize) -> f32 {
    height - pitch / 2.0 - k as f32 * pitch
}

/// A colour from the glow's premultiplied one, at the cell's light: the hue straight, the alpha from the light (a lit
/// LED is never a ghost), and `vivid` of the way to an LED's colour: full brightness, the saturation pushed.
fn straight(c: [f32; 4], light: f32, vivid: f32) -> [f32; 4] {
    let a = c[3].max(1e-6);
    let rgb = [0, 1, 2].map(|i| (c[i] / a).clamp(0.0, 1.0));
    let vivid = vivid.clamp(0.0, 1.0);
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    let lit = if peak > 0.0 && vivid > 0.0 {
        // to full brightness, then away from its grey (never past the channel range: the push keeps the hue)
        let full = rgb.map(|v| v / peak);
        let grey = (full[0] + full[1] + full[2]) / 3.0;
        let push = 1.0 + Halftone::PUSH * vivid;
        let pushed = full.map(|v| (grey + (v - grey) * push).clamp(0.0, 1.0));
        let top = pushed[0].max(pushed[1]).max(pushed[2]).max(1e-6);
        let led = pushed.map(|v| v / top);
        [0, 1, 2].map(|i| rgb[i] + (led[i] - rgb[i]) * vivid)
    } else {
        rgb
    };
    [
        lit[0],
        lit[1],
        lit[2],
        (0.45 + 0.55 * light).clamp(0.0, 1.0),
    ]
}

/// Salts the scatter's deal apart from the sparks' (one seed drives both).
const SCATTER: u32 = 0x5ca7_7e12;

/// lowbias32 (Chris Wellons, public domain): a well-mixed 32-bit hash.
fn lowbias32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// 0..1 for a spark's cell at a seed.
fn chance(column: usize, row: usize, seed: u32) -> f32 {
    let h = lowbias32(
        (column as u32)
            .wrapping_mul(0x9e37_79b9)
            .wrapping_add((row as u32).wrapping_mul(0x85eb_ca6b))
            ^ lowbias32(seed),
    );
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// The glow screened into dots: one per lit lattice cell inside the glow's reach and span, then (with a `seed`) the
/// sparks over each lit column's top, drawn over the heap. A dark glow draws none. The same glow, screen and seed draw
/// the same dots.
pub fn dots(aura: &Aura, screen: &Halftone, seed: Option<u32>) -> Vec<Dot> {
    let mut out = Vec::new();
    dots_into(aura, screen, seed, &mut out);
    out
}

/// [`dots`] into `out`, cleared first, so a host that paints every frame keeps one buffer.
pub fn dots_into(aura: &Aura, screen: &Halftone, seed: Option<u32>, out: &mut Vec<Dot>) {
    out.clear();
    if aura.is_dark() {
        return;
    }
    let [w, h] = aura.params.host;
    let reach = aura.reach();
    if reach <= 0.0 {
        return;
    }
    let screen = Halftone {
        pitch: screen.pitch_for(w, h),
        ..*screen
    };
    let pitch = screen.pitch;
    let [left, right] = aura.span();
    // the rows a dot can sit in: every centre at or under the reach's top, inside the box
    let rows = ((reach / pitch).ceil() as usize).min((h / pitch).floor().max(0.0) as usize);
    // the heap, column by column, up from the foot; a column outside the glow's span or in a side's inset stays dark
    for (i, x) in columns(w, pitch).enumerate() {
        if x < left.max(screen.inset) || x > right.min(w - screen.inset) {
            continue;
        }
        for k in 0..rows {
            let y = row_y(h, pitch, k);
            let c = aura.shade([x, y]);
            let light = screen.light(c[3]);
            let radius = screen.radius(light);
            if radius > 0.0 && screen.keeps(i, k, light, seed) {
                out.push(Dot {
                    center: [x, y],
                    radius,
                    color: straight(c, light, screen.vivid),
                    square: screen.square,
                });
            }
        }
    }
    let Some(seed) = seed else { return };
    if screen.sparks == 0 {
        return;
    }
    // the sparks, over the heap: a few cells above each lit column's top (its last dot)
    let first = columns(w, pitch).next().unwrap_or(0.0);
    let heap = out.len();
    for j in 0..heap {
        let top = out[j];
        if j + 1 < heap && out[j + 1].center[0] == top.center[0] {
            continue;
        }
        let i = ((top.center[0] - first) / pitch).round().max(0.0) as usize;
        let k_top = ((h - pitch / 2.0 - top.center[1]) / pitch).round().max(0.0) as usize;
        let light = screen.light(aura.shade(top.center)[3]);
        for up in 1..=usize::from(screen.sparks) {
            let k = k_top + up;
            let y = row_y(h, pitch, k);
            if y < pitch / 2.0 {
                break;
            }
            // fewer and smaller the further they fly
            let fly = up as f32 / (f32::from(screen.sparks) + 1.0);
            if chance(i, k, seed) < light * 0.55 * (1.0 - fly) {
                let c = top.color;
                out.push(Dot {
                    center: [top.center[0], y],
                    radius: screen.max_radius() * Halftone::SMALLEST * (1.4 - fly),
                    color: [c[0], c[1], c[2], c[3] * (1.0 - fly)],
                    square: screen.square,
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "dots_tests.rs"]
mod tests;
