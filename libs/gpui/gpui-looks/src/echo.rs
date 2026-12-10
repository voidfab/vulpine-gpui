//! Echo's rules: one-tap video feedback, the previous frame zoomed, turned and shifted under the new one, with a soft
//! rail so an overdriven loop settles into structure instead of clipping to white. The CPU half, on every target: the
//! rail, the texel-to-previous-frame map, the hue turn, the loop's settle bound, a voice drive and the loop's CPU twin.
//! The GPU pass that draws it over a surface3d scene is `passes::echo` (macOS).
//!
//! - **The loop.** Each frame is the new frame (the seed, premultiplied) over the previous frame's echo:
//!   `out = seed + (1 - seed.a) * rail(gain * hue(prev(map(x))))`, where `map` is [`Echo::to_previous` (zoom, turn,
//!   shift about the frame's centre) and a tap seen outside the frame counts as transparent (a clamped sampler would
//!   smear the border inward forever).
//! - **The soft rail** ([`rail`]): untouched below `h/2`, then `h - h*h/(4x)`, which meets the line in value and slope at
//!   `h/2` and never reaches `h`. An overdriven loop's every channel stays under the headroom however long it runs.
//! - **Gain about mid-grey.** Past unity the gain pivots on [`Echo::pivot`]: a channel under it falls to black and one
//!   over it climbs into the rail, so an overdriven loop becomes bands and spirals, not a flat field. At or under unity
//!   the gain is a plain fade, so the echo dies out.
//! - **Through the seed**. The loop above hides the echo wherever the seed is opaque, so a subject drawn on its own
//!   opaque ground (a bright wire on a dark disc) can only ever echo its rim: what is inside never leaves.
//!   [`Echo::through`] at 1 lets the echo show wherever the seed is DARK, opaque or not
//!   (`out = seed + (1 - max(seed.rgb)) * echo`), so the wire's trail is seen behind the wire. The dark ground is then
//!   shown and never fed back ([`Echo::feed`]: only what is brighter than [`THROUGH_KNEE`] enters the loop), or its own
//!   faint echo would pile up, pass after pass, into a haze over the whole frame. It is 0 in the two first looks, whose
//!   pixels are unchanged.
//! - **Settling.** [`Echo::advance`] carries a bound on how much the frame can still change ([`Echo::residue`]): a
//!   moved seed or new settings put it at the ceiling, otherwise it shrinks by the loop's contraction (gain times the hue
//!   turn's norm; the rail and the bilinear taps never stretch a difference). [`Echo::settled`] is true once the gain is
//!   under unity and the bound is under [`EPSILON`], so a host stops asking for frames at rest.
//!
//! Technique reference only (no licence on the source; re-derived here from its formulas, nothing copied): the soft-rail
//! amplifier, the gain about mid-grey, the outside-the-frame rule and the affine map with `then` after lightherder's
//! feedback shader.

use std::f32::consts::FRAC_1_SQRT_2;

/// The frame difference under which a loop counts as at rest (half an 8-bit step).
pub const EPSILON: f32 = 1.0 / 512.0;

/// With [`Echo::through`], how bright a seed pixel's brightest channel must be to enter the loop: nothing under the
/// first, all of it over the second, a smooth step between.
pub const THROUGH_KNEE: (f32, f32) = (0.15, 0.4);

/// The uniform block the shader reads, in floats (six `vec4f`).
pub const UNIFORM_FLOATS: usize = 24;

// The shader's block is six vec4s: a change here without the WGSL's `struct U` fails the build.
const _: () = assert!(UNIFORM_FLOATS * 4 == 96);

/// The soft rail at headroom `h`: `x` itself up to `h/2`, then `h - h*h/(4x)` (the same value and slope at `h/2`),
/// always under `h`.
pub fn rail(x: f32, h: f32) -> f32 {
    if x <= 0.5 * h {
        x
    } else {
        h - h * h / (4.0 * x)
    }
}

/// A 2D affine map `p -> m p + t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine2 {
    pub m: [[f32; 2]; 2],
    pub t: [f32; 2],
}

impl Affine2 {
    pub const IDENTITY: Affine2 = Affine2 {
        m: [[1.0, 0.0], [0.0, 1.0]],
        t: [0.0, 0.0],
    };

    pub fn translate(d: [f32; 2]) -> Affine2 {
        Affine2 {
            t: d,
            ..Affine2::IDENTITY
        }
    }

    pub fn scale(s: [f32; 2]) -> Affine2 {
        Affine2 {
            m: [[s[0], 0.0], [0.0, s[1]]],
            t: [0.0, 0.0],
        }
    }

    /// A turn by `a` radians (in a y-down frame a positive turn is clockwise on screen).
    pub fn rotate(a: f32) -> Affine2 {
        let (s, c) = a.sin_cos();
        Affine2 {
            m: [[c, -s], [s, c]],
            t: [0.0, 0.0],
        }
    }

    /// This map, then `next`.
    pub fn then(self, next: Affine2) -> Affine2 {
        let a = next.m;
        let b = self.m;
        Affine2 {
            m: [
                [
                    a[0][0] * b[0][0] + a[0][1] * b[1][0],
                    a[0][0] * b[0][1] + a[0][1] * b[1][1],
                ],
                [
                    a[1][0] * b[0][0] + a[1][1] * b[1][0],
                    a[1][0] * b[0][1] + a[1][1] * b[1][1],
                ],
            ],
            t: next.apply(self.t),
        }
    }

    pub fn apply(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.m[0][0] * p[0] + self.m[0][1] * p[1] + self.t[0],
            self.m[1][0] * p[0] + self.m[1][1] * p[1] + self.t[1],
        ]
    }
}

/// One frame of the loop's settings, and the bound it carries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Echo {
    /// How much bigger the previous frame is drawn this frame (1: the same size; over 1 the echoes grow outward).
    pub zoom: f32,
    /// How far it is turned this frame, radians.
    pub turn: f32,
    /// How far it is moved this frame, in fractions of the frame (x right, y down).
    pub shift: [f32; 2],
    /// How far its hue is turned this frame, radians about the grey axis.
    pub hue: f32,
    /// The loop gain: under 1 the echo fades, over 1 it is overdriven (and pivots on [`Echo::pivot`]).
    pub gain: f32,
    /// The level an overdriven gain pivots on (about mid-grey: linear 0.25 is sRGB's 54 %): under it a channel falls,
    /// over it the channel climbs.
    pub pivot: f32,
    /// The rail's headroom: no echo channel reaches it (1: SDR white).
    pub headroom: f32,
    /// How the seed hides the echo: 0 by its alpha (the echo is behind the picture), 1 by its brightness (the echo
    /// shows through whatever of the picture is dark, opaque or not).
    pub through: f32,
    /// The most the next frame can still differ from the last one drawn (see [`Echo::advance`]).
    pub residue: f32,
}

impl Default for Echo {
    fn default() -> Echo {
        Echo::OFF
    }
}

impl Echo {
    /// No echo: the frame is its seed alone.
    pub const OFF: Echo = Echo {
        zoom: 1.0,
        turn: 0.0,
        shift: [0.0, 0.0],
        hue: 0.0,
        gain: 0.0,
        pivot: 0.25,
        headroom: 1.0,
        through: 0.0,
        residue: 0.0,
    };

    /// Whether the settings (the residue aside) differ.
    pub fn differs(&self, other: &Echo) -> bool {
        Echo {
            residue: 0.0,
            ..*self
        } != Echo {
            residue: 0.0,
            ..*other
        }
    }

    /// The most any channel of a frame can hold: the seed's 1, or the headroom.
    pub fn ceiling(&self) -> f32 {
        self.headroom.max(1.0)
    }

    /// How much one turn of the loop can stretch a difference between two frames: the gain times the hue turn's norm
    /// (the rail's slope is at most 1, the bilinear taps average and the edge mask only darkens). A loose bound: the
    /// hue turn's max-norm is over 1 for any turn (about 1.11 at 0.1 rad), though the turn itself keeps the colour's
    /// length, so a loop with a turning hue counts as at rest later than it is, and one whose gain times that norm is 1
    /// or more never does while its gain holds. The voice drive's gain falls to zero at the end of a reply, so a host
    /// still comes to rest; the bound errs on drawing too long, never on stopping early.
    pub fn contraction(&self) -> f32 {
        self.gain.max(0.0) * row_norm(&self.hue_matrix())
    }

    /// `next`'s settings for one more frame drawn, carrying the bound on its change: the ceiling when the seed moved or
    /// the settings changed, else this frame's bound shrunk by the contraction. At zero gain the frame is its seed, so
    /// an unmoved seed carries nothing.
    pub fn advance(&self, next: Echo, seed_moved: bool) -> Echo {
        let residue = if next.gain <= 0.0 && !seed_moved {
            0.0
        } else if seed_moved || self.differs(&next) {
            next.ceiling()
        } else {
            (next.contraction() * self.residue).min(next.ceiling())
        };
        Echo { residue, ..next }
    }

    /// The loop is at rest: the gain is under unity and the frame changes by less than [`EPSILON`].
    pub fn settled(&self) -> bool {
        self.gain < 1.0 && self.residue < EPSILON
    }

    /// Where a point of this frame (uv, 0..1, y down) was in the previous frame, on a frame of `size` pixels: the
    /// previous frame drawn `zoom` times bigger, turned by `turn` about the centre and moved by `shift`, inverted.
    pub fn to_previous(&self, size: (u32, u32)) -> Affine2 {
        let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
        let centre = [0.5 * w, 0.5 * h];
        let zoom = if self.zoom.abs() < 1e-3 {
            1e-3
        } else {
            self.zoom
        };
        Affine2::scale([w, h])
            .then(Affine2::translate([
                -centre[0] - self.shift[0] * w,
                -centre[1] - self.shift[1] * h,
            ]))
            .then(Affine2::rotate(-self.turn))
            .then(Affine2::scale([1.0 / zoom, 1.0 / zoom]))
            .then(Affine2::translate(centre))
            .then(Affine2::scale([1.0 / w, 1.0 / h]))
    }

    /// The hue turn: a rotation by [`Echo::hue`] about the grey axis (Rodrigues), grey kept.
    pub fn hue_matrix(&self) -> [[f32; 3]; 3] {
        let k = 1.0 / 3f32.sqrt();
        let (s, c) = self.hue.sin_cos();
        let t = 1.0 - c;
        let d = c + t * k * k;
        let o = t * k * k;
        let ks = s * k;
        [
            [d, o - ks, o + ks],
            [o + ks, d, o - ks],
            [o - ks, o + ks, d],
        ]
    }

    /// The overdriven gain's offset: `pivot * (gain - 1)` past unity, none at or under it.
    pub fn offset(&self) -> f32 {
        self.pivot * (self.gain - 1.0).max(0.0)
    }

    /// The part of a seed pixel that enters the loop. All of it, unless the echo shows [`Echo::through`] the seed:
    /// then only what is brighter than [`THROUGH_KNEE`] (a wire, not the dark ground it is drawn on).
    pub fn feed(&self, seed: [f32; 4]) -> [f32; 4] {
        if self.through <= 0.0 {
            return seed;
        }
        let bright = seed[0].max(seed[1]).max(seed[2]);
        let t = ((bright - THROUGH_KNEE.0) / (THROUGH_KNEE.1 - THROUGH_KNEE.0)).clamp(0.0, 1.0);
        let lit = t * t * (3.0 - 2.0 * t);
        let keep = 1.0 + (lit - 1.0) * self.through.min(1.0);
        seed.map(|v| v * keep)
    }

    /// The seed over an echo `e` (both premultiplied): by the seed's alpha, or, as far as [`Echo::through`] says, by
    /// its brightest channel. The shader's last lines.
    pub fn compose(&self, seed: [f32; 4], e: [f32; 4]) -> [f32; 4] {
        let over = seed[3] + (1.0 - seed[3]) * e[3];
        if self.through <= 0.0 {
            return [
                seed[0] + (1.0 - seed[3]) * e[0],
                seed[1] + (1.0 - seed[3]) * e[1],
                seed[2] + (1.0 - seed[3]) * e[2],
                over,
            ];
        }
        let through = self.through.min(1.0);
        let bright = seed[0].max(seed[1]).max(seed[2]);
        let cover = seed[3] + (bright - seed[3]) * through;
        let rgb: [f32; 3] = std::array::from_fn(|c| seed[c] + (1.0 - cover) * e[c]);
        // still premultiplied: the alpha is never under the brightest channel
        let a = over.max(rgb[0].max(rgb[1]).max(rgb[2])).min(1.0);
        [rgb[0], rgb[1], rgb[2], a]
    }

    /// The shader's block for a frame of `size` pixels (`struct U` in echo.wgsl).
    pub fn uniforms(&self, size: (u32, u32)) -> [f32; UNIFORM_FLOATS] {
        let map = self.to_previous(size);
        let hue = self.hue_matrix();
        [
            map.m[0][0],
            map.m[0][1],
            map.m[1][0],
            map.m[1][1],
            map.t[0],
            map.t[1],
            self.gain.max(0.0),
            self.offset(),
            hue[0][0],
            hue[0][1],
            hue[0][2],
            0.0,
            hue[1][0],
            hue[1][1],
            hue[1][2],
            0.0,
            hue[2][0],
            hue[2][1],
            hue[2][2],
            0.0,
            size.0.max(1) as f32,
            size.1.max(1) as f32,
            self.headroom,
            self.through.clamp(0.0, 1.0),
        ]
    }

    /// One pixel of the loop (the shader's `fs_echo`): the seed over the echo of `prev` (the previous frame's tap,
    /// edge mask applied), all premultiplied.
    pub fn pixel(&self, seed: [f32; 4], prev: [f32; 4]) -> [f32; 4] {
        self.compose(seed, self.echo_of(prev, rail))
    }

    /// The echo of one tap under a limiter (the rail, or a test's hard clip).
    pub fn echo_of(&self, prev: [f32; 4], limit: fn(f32, f32) -> f32) -> [f32; 4] {
        let m = self.hue_matrix();
        let g = self.gain.max(0.0);
        let off = self.offset();
        let h = self.headroom;
        let a = (g * prev[3] - off).max(0.0);
        let rgb: [f32; 3] = std::array::from_fn(|r| {
            let turned = (m[r][0] * prev[0] + m[r][1] * prev[1] + m[r][2] * prev[2])
                .clamp(0.0, prev[3].max(0.0));
            limit((g * turned - off).max(0.0), h)
        });
        [rgb[0], rgb[1], rgb[2], limit(a, h).min(1.0)]
    }
}

/// The largest row sum of absolute values (the max-norm's operator norm).
fn row_norm(m: &[[f32; 3]; 3]) -> f32 {
    m.iter()
        .map(|row| row.iter().map(|v| v.abs()).sum::<f32>())
        .fold(0.0, f32::max)
}

/// The tap's edge mask (the shader's `inside`): 1 a texel inside the frame, fading to 0 over the last texel, 0 outside.
pub fn inside(q: [f32; 2], size: (u32, u32)) -> f32 {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let (x, y) = (q[0] * w, q[1] * h);
    let d = x.min(w - x).min(y.min(h - y));
    (d + 0.5).clamp(0.0, 1.0)
}

/// How a host's look moves with a voice: the loop's settings while it is live and how fast it comes and goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EchoLook {
    /// The loop gain while live (a 60 Hz frame's).
    pub gain: f32,
    /// The zoom a frame at rest and what a full voice adds.
    pub zoom: f32,
    pub zoom_voice: f32,
    /// The turn a frame (radians) at rest and what a full voice adds.
    pub turn: f32,
    pub turn_voice: f32,
    pub shift: [f32; 2],
    pub hue: f32,
    pub pivot: f32,
    pub headroom: f32,
    /// How far the echo shows through the seed's dark ([`Echo::through`]).
    pub through: f32,
    /// Seconds to come in and to unwind.
    pub rise: f32,
    pub fall: f32,
}

impl EchoLook {
    /// A gentle spiral: a fading trail that grows outward and turns with the voice.
    pub const GENTLE: EchoLook = EchoLook {
        gain: 0.88,
        zoom: 1.012,
        zoom_voice: 0.02,
        turn: 0.008,
        turn_voice: 0.035,
        shift: [0.0, 0.0],
        hue: 0.0,
        pivot: 0.25,
        headroom: 1.0,
        through: 0.0,
        rise: 0.25,
        fall: 0.9,
    };

    /// Overdriven: the gain past unity, the hue turning; the rail holds it in bands under the headroom.
    pub const OVERDRIVE: EchoLook = EchoLook {
        gain: 1.6,
        zoom: 1.02,
        zoom_voice: 0.02,
        turn: 0.03,
        turn_voice: 0.03,
        shift: [0.0, 0.0],
        hue: 0.3,
        pivot: 0.25,
        headroom: 1.0,
        through: 0.0,
        rise: 0.25,
        fall: 0.9,
    };

    /// Prism: a trail a person sees at once, a spiral of the subject's own lines behind it, their color turning as they
    /// leave. Two things make it, each found on the hypercube orb, a bright wire on an opaque dark disc, where the
    /// gentle look shows only faint rings:
    ///
    /// - it shows **through** the seed's dark, so what is inside the disc can echo at all (behind an opaque seed only
    ///   the rim ever leaves), and the dark disc itself is never fed back;
    /// - the **headroom** is 2, so the rail leaves everything up to SDR white alone and a wire keeps its light for
    ///   a second instead of losing half of it on the first pass (the gentle look's rail bends at 0.5).
    ///
    /// Under unity, so it dies out by itself like the gentle one, and no echo channel passes the seed's own 1.
    pub const PRISM: EchoLook = EchoLook {
        gain: 0.955,
        zoom: 1.02,
        zoom_voice: 0.02,
        turn: 0.015,
        turn_voice: 0.05,
        shift: [0.0, 0.0],
        hue: -0.12,
        pivot: 0.25,
        headroom: 2.0,
        through: 1.0,
        rise: 0.2,
        fall: 1.2,
    };
}

impl Default for EchoLook {
    fn default() -> EchoLook {
        EchoLook::GENTLE
    }
}

/// What drives the loop this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EchoIn {
    /// The voice is live (the host's speaking state).
    pub active: bool,
    /// Its level, 0..1.
    pub level: f32,
    /// Reduce Motion: no echo at all.
    pub reduced_motion: bool,
}

/// The voice drive: an envelope that comes in while the voice is live and unwinds (the turn running back as the gain
/// falls) when it stops, then rests at [`Echo::OFF`]. Frame-rate free: a frame's gain, zoom and turn are scaled by how
/// many 60 Hz frames it stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EchoDrive {
    pub look: EchoLook,
    envelope: f32,
    voice: f32,
    last: Option<f64>,
}

impl EchoDrive {
    pub fn new(look: EchoLook) -> EchoDrive {
        EchoDrive {
            look,
            ..EchoDrive::default()
        }
    }

    /// The envelope, 0 (at rest) to 1 (live).
    pub fn envelope(&self) -> f32 {
        self.envelope
    }

    /// Whether the drive gives [`Echo::OFF`] and will until the voice is live again.
    pub fn at_rest(&self) -> bool {
        self.envelope <= 0.0
    }

    /// This frame's settings at `now` (seconds).
    pub fn step(&mut self, input: &EchoIn, now: f64) -> Echo {
        let dt = self
            .last
            .map_or(1.0 / 60.0, |last| (now - last).clamp(0.0, 0.1)) as f32;
        self.last = Some(now);
        let look = self.look;
        if input.reduced_motion {
            self.envelope = 0.0;
            self.voice = 0.0;
            self.last = None;
            return Echo {
                headroom: look.headroom,
                ..Echo::OFF
            };
        }
        let level = input.level.clamp(0.0, 1.0);
        let tau = if level > self.voice { 0.05 } else { 0.25 };
        self.voice += (level - self.voice) * (1.0 - (-dt / tau).exp());
        self.envelope = if input.active {
            (self.envelope + dt / look.rise.max(1e-3)).min(1.0)
        } else {
            (self.envelope - dt / look.fall.max(1e-3)).max(0.0)
        };
        if self.envelope <= 0.0 {
            // At rest: forget the clock, so the first frame after a long rest steps one frame, not the clamp's 0.1 s.
            self.last = None;
            return Echo {
                headroom: look.headroom,
                ..Echo::OFF
            };
        }
        let e = self.envelope * self.envelope * (3.0 - 2.0 * self.envelope);
        let frames = dt * 60.0;
        // Unwinding: the turn runs back while the gain falls.
        let way = if input.active { 1.0 } else { -FRAC_1_SQRT_2 };
        let voice = if input.active { self.voice } else { 0.0 };
        Echo {
            zoom: 1.0 + (look.zoom - 1.0 + look.zoom_voice * voice) * e * frames,
            turn: way * (look.turn + look.turn_voice * voice) * e * frames,
            shift: look.shift.map(|s| s * e * frames),
            hue: look.hue * e * frames,
            gain: (look.gain * e).max(0.0).powf(frames.max(1e-3)),
            pivot: look.pivot,
            headroom: look.headroom,
            through: look.through,
            residue: 0.0,
        }
    }
}

/// The loop on the CPU (the GPU pass's twin): one RGBA float frame, premultiplied, drawn from a seed each step with the
/// same taps (bilinear, clamped to the edge, masked outside the frame) and the same pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct Twin {
    pub size: (u32, u32),
    /// The loop's frame: what the next step taps.
    pub frame: Vec<[f32; 4]>,
    /// The frame as shown. The loop's frame itself, unless the echo shows through the seed ([`Echo::through`]): then
    /// the seed's dark part is here and not in the loop.
    pub shown: Vec<[f32; 4]>,
}

impl Twin {
    pub fn new(size: (u32, u32)) -> Twin {
        let size = (size.0.max(1), size.1.max(1));
        Twin {
            size,
            frame: vec![[0.0; 4]; (size.0 * size.1) as usize],
            shown: vec![[0.0; 4]; (size.0 * size.1) as usize],
        }
    }

    /// The previous frame's bilinear tap at `q` (uv), the edge mask applied.
    pub fn tap(&self, q: [f32; 2]) -> [f32; 4] {
        let (w, h) = self.size;
        let x = q[0] * w as f32 - 0.5;
        let y = q[1] * h as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |xi: f32, yi: f32| {
            let xi = (xi as i64).clamp(0, i64::from(w) - 1) as u32;
            let yi = (yi as i64).clamp(0, i64::from(h) - 1) as u32;
            self.frame[(yi * w + xi) as usize]
        };
        let (a, b, c, d) = (
            at(x0, y0),
            at(x0 + 1.0, y0),
            at(x0, y0 + 1.0),
            at(x0 + 1.0, y0 + 1.0),
        );
        let m = inside(q, self.size);
        std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * fx;
            let bottom = c[i] + (d[i] - c[i]) * fx;
            (top + (bottom - top) * fy) * m
        })
    }

    /// One frame: `seed` (a frame of the same size) over the echo of the last frame, through `limit`.
    pub fn step_with(&mut self, seed: &[[f32; 4]], echo: &Echo, limit: fn(f32, f32) -> f32) {
        let (w, h) = self.size;
        let map = echo.to_previous(self.size);
        let (next, shown): (Vec<[f32; 4]>, Vec<[f32; 4]>) = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                let uv = [(x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32];
                let e = echo.echo_of(self.tap(map.apply(uv)), limit);
                let s = seed[(y * w + x) as usize];
                (echo.compose(echo.feed(s), e), echo.compose(s, e))
            })
            .unzip();
        self.frame = next;
        self.shown = shown;
    }

    /// One frame through the rail.
    pub fn step(&mut self, seed: &[[f32; 4]], echo: &Echo) {
        self.step_with(seed, echo, rail);
    }
}

#[cfg(test)]
#[path = "echo_tests.rs"]
mod tests;
