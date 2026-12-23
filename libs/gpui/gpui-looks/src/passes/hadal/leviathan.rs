//! The four points on the horizon are knuckles, not mountains. First the
//! far wing unfolds, then the shoulders rise and the head bows towards us.
use super::{grain, letter, mix, noise, ramp, Print, BLACK, COAL, EMBER, GOLD, ICE, SURF};

type Point = [f32; 2];
const VERDIGRIS: [u8; 3] = [36, 116, 109];
// Upper bound on the depth pass's first y at BODY, including both wakes.
const SUBMERGED: f32 = 0.82;

fn bezier([a, b, c, d]: [Point; 4], t: f32) -> Point {
    let s = 1. - t;
    std::array::from_fn(|k| {
        s * s * s * a[k] + 3. * s * t * (s * b[k] + t * c[k]) + t * t * t * d[k]
    })
}

impl Print<'_> {
    pub(super) fn beast(&mut self) {
        let t = self.tide;
        // A folded wing still has four peaks. Carry the *whole* body
        // underwater behind the breaker; the next breach starts with
        // the inward wake, not at the loop boundary.
        if !(2.25..21.).contains(&t.t) {
            return;
        }
        let depth = 0.36 * ramp(3.36, 2.25, t.t);
        let bow = ramp(13.7, 16.4, t.t) * ramp(20.5, 18., t.t);
        let eye = 0.764 + depth - t.height * (0.508 - 0.036 * bow + 0.008 * (t.t * 1.1).sin());
        let lean = 0.028 * (t.t * 0.51).cos() * (1. - bow);
        for side in [-1., 1.] {
            self.wing(side, depth);
            self.shoulder(side, eye);
        }
        self.mantle(eye, lean);
        self.beard(eye, lean);
        for side in [-1., 1.] {
            self.gaze(side, eye, lean);
            self.feeler(side);
        }
    }

    fn wing(&mut self, side: f32, depth: f32) {
        let t = self.tide;
        let spread = ramp(4.8 - side, 14. - side, t.t) * ramp(21.6, 20., t.t);
        let beat = (t.t * 0.86 + side).sin();
        let span = 0.39 + spread * (0.48 + 0.07 * beat + 0.09 * side);
        for i in 0..self.cols {
            let x = self.x(i) * side;
            let u = (x - 0.09) / span;
            if !(0.0..1.).contains(&u) {
                continue;
            }
            let ridge = 0.54 + side * 0.048 + spread * (0.067 * beat + 0.027);
            let v = if u < ridge {
                u / ridge
            } else {
                (u - ridge) / (1. - ridge)
            };
            let knuckle = 0.268 * scallop(v);
            // Two bony hooks per wing at first, then the outermost finger
            // droops under its own weight. Ragged membrane hangs between.
            let drop = ramp(0.72, 1., u) * (0.29 + 0.078 * side + 0.063 * beat);
            let top = 0.48 + depth + knuckle * (1. + spread * 0.62)
                - 0.04 * u
                - spread * (0.34 + u * 0.158 + 0.054 * side + beat * 0.03 - drop);
            let hem = 0.41 - 0.29 * u + spread * (0.29 - 0.11 * u);
            let bottom = ((top + hem).min(SUBMERGED) / self.dy).ceil() as i32;
            for j in ((top / self.dy) as i32).max(0)..bottom {
                let h = self.y(j) - top;
                let bone = u * 5. + h * (1.4 - u * 2.45) + 2.7 * h * h + beat * h;
                let rib = (bone - bone.round()).abs();
                let tear = noise(x * 37., h * 12.);
                if h > hem - spread * (0.51 * scallop(rib) + tear * 0.096) {
                    continue;
                }
                let edge = ramp(0.04, 0., h);
                let gleam = (0.68 + 0.32 * t.flash)
                    * (edge + ramp(0.12, 0., rib) * 0.45)
                    * (0.32 + tear * 0.68);
                let ink = mix(COAL, ICE, gleam);
                let mark = match (tear * 4.) as u8 {
                    0 => '.',
                    1 => ':',
                    2 if side > 0. => '/',
                    2 => '\\',
                    _ => '~',
                };
                self.put(
                    i,
                    j,
                    letter(mark, ink, mix(BLACK, COAL, tear + gleam * 0.5)),
                );
            }
        }
    }

    fn shoulder(&mut self, side: f32, eye: f32) {
        let t = self.tide;
        let roll = 0.055 * (t.t * 0.82 + side).sin();
        for i in 0..self.cols {
            let x = self.x(i) * side;
            if !(0.0..0.59).contains(&x) {
                continue;
            }
            let u = (x - 0.222) / 0.355;
            let spines = ramp(0.26, 0., u.abs()) * (x * 26.).fract().powi(3);
            let back = eye + 0.018 + 0.053 * side - 0.045 * spines + 0.34 * u.powi(2) + roll * u;
            for j in (back / self.dy) as i32..(SUBMERGED / self.dy).ceil() as i32 {
                let h = self.y(j) - back;
                let scales = if h < 0.18 {
                    noise(x * 49., h * 36.)
                } else {
                    0.
                };
                let rim = ramp(0.042, 0., h) * (0.72 + 0.28 * t.flash);
                let muscle = ramp(0.09, 0., (h - 0.082).abs()) * scales;
                self.put(
                    i,
                    j,
                    letter(
                        if scales < 0.47 { '%' } else { '&' },
                        mix(COAL, ICE, rim + muscle * 0.28),
                        mix(BLACK, VERDIGRIS, rim * scales * 0.45),
                    ),
                );
            }
        }
    }

    fn mantle(&mut self, eye: f32, lean: f32) {
        let t = self.tide;
        for j in 0..self.rows {
            let h = self.y(j) - eye;
            if !(-0.253..0.21).contains(&h) {
                continue;
            }
            let radius = (1. - ((h + 0.03) / 0.224).powi(2)).max(0.).sqrt()
                * (0.209 - 0.064 * ramp(-0.082, 0.078, h));
            let bend = lean + 1.6 * h * h;
            for i in 0..self.cols {
                let x = self.x(i) - bend;
                let u = x / radius.max(0.001);
                if u.abs() > 1. {
                    continue;
                }
                let depth = (1. - u * u).sqrt();
                let bone = 0.5 + 0.5 * (u * 23. + 2.4 * (h * 18.).sin()).cos();
                let brow = ramp(0.042, 0., (h + 0.018 + x.abs() * 0.42).abs());
                let edge = 1. - depth + ramp(-0.18, -0.255, h);
                let pits = noise(x * 66., h * 40.);
                let raking = (0.46 - u * 0.37 + t.flash * 0.29) * (0.33 + 0.67 * bone);
                let lit = (edge + 0.15 + 0.34 * pits) * raking + brow * 0.48;
                let mark = if bone < 0.27 {
                    '#'
                } else if x < 0. {
                    '('
                } else {
                    ')'
                };
                self.put(
                    i,
                    j,
                    letter(mark, mix(COAL, ICE, lit), mix(BLACK, VERDIGRIS, lit * 0.54)),
                );
            }
        }
    }

    fn beard(&mut self, eye: f32, lean: f32) {
        // Sweep the far coils first. Their endpoints turn back up towards
        // the jaw while the heavy central pair drag through the water.
        let time = self.tide.t;
        for k in (0..6).rev() {
            for side in [-1., 1.] {
                let n = k as f32;
                let sway = (time * 1.29 + n * 1.9 + side * 1.3).sin();
                let curl = (time * 1.8 - n * 1.7 + side).cos();
                let root = 0.018 + n * 0.024;
                let hook = ramp(1., 5., n);
                self.tendril(
                    [
                        [lean + side * root, eye + 0.064 - 0.011 * n],
                        [
                            lean + side * (root + 0.203 * sway),
                            eye + 0.121 + 0.1 * hook,
                        ],
                        [
                            side * (0.065 + 0.072 * n - 0.151 * sway),
                            eye + 0.441 - 0.022 * n,
                        ],
                        [
                            side * (-0.02 + 0.058 * n + 0.147 * curl),
                            eye + 0.417 - 0.052 * n + 0.08 * curl,
                        ],
                    ],
                    0.016 + 0.046 * grain(k, side as i32),
                    side,
                );
            }
        }
    }

    fn gaze(&mut self, side: f32, eye: f32, lean: f32) {
        let t = self.tide;
        let stare = t.eye
            * if side < 0. {
                1.
            } else {
                ramp(15.99, 16.68, t.t)
            };
        for j in 0..self.rows {
            let h = self.y(j) - eye;
            if h.abs() > 0.103 {
                continue;
            }
            for i in 0..self.cols {
                let dx = (self.x(i) - lean) * side - 0.087 - 0.006 * side;
                let y = h + dx * (0.168 + 0.097 * side) + 0.016 * side;
                let socket = dx.hypot(y * 1.75);
                if socket > 0.076 {
                    continue;
                }
                let almond = 1. - (dx / 0.05).abs();
                let open = ramp(
                    0.5 * self.dy,
                    -0.5 * self.dy,
                    y.abs() - (0.028 - 0.007 * side) * almond * stare,
                );
                let glow = ramp(0.076, 0., socket);
                let pupil = (dx + 0.005).abs() < self.dx * 0.57 && y.abs() < 0.024;
                let ink = if pupil { '|' } else { '@' };
                let dye = if pupil {
                    BLACK
                } else {
                    mix(EMBER, GOLD, almond * 0.74)
                };
                let heat = open * stare;
                let color = mix(mix(BLACK, EMBER, glow * stare * 0.46), dye, heat);
                self.put(
                    i,
                    j,
                    letter(ink, mix(COAL, GOLD, heat + glow * stare * 0.23), color),
                );
            }
        }
    }

    fn feeler(&mut self, side: f32) {
        let t = self.tide;
        let growth = ramp(7.6 + 1.8 * side, 13.6 + 1.8 * side, t.t) * ramp(21.55, 20.6, t.t);
        if growth == 0. {
            return;
        }
        let bend = 0.11 * (t.t + side).sin();
        let tip = 0.99 - growth * (0.55 + bend - 0.127 * side);
        self.tendril(
            [
                [t.arm(0.41, side) * side, 0.77],
                [(0.97 + bend) * side, tip - 0.11],
                [(0.44 - bend) * side, tip - 0.33],
                [(0.49 + bend) * side, tip + 0.012],
            ],
            0.081 + side * 0.031,
            side,
        );
    }

    pub(super) fn outstretched(&mut self) {
        let t = self.tide;
        let base = t.reach();
        let tip = 1.29 - 0.72 * t.grip();
        let wave = (1.64 * t.t).sin();
        self.ribbon(
            [
                [base, 1.04],
                [base - 0.29, tip - 0.186 + 0.09 * wave],
                [base + 0.462, tip + 0.36],
                [base + 0.338 + 0.12 * wave, tip - 0.06 * wave],
            ],
            0.181,
            -1.,
            1.,
        );
    }

    fn tendril(&mut self, points: [Point; 4], width: f32, sign: f32) {
        self.ribbon(points, width, sign, SUBMERGED);
    }

    fn ribbon(&mut self, points: [Point; 4], width: f32, sign: f32, bottom: f32) {
        let mut prev = points[0];
        // A short coil covers a fraction of the large arm's arc. Sample
        // against its longest control edge rather than the whole picture.
        let longest = points
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .fold(0., f32::max);
        let steps = (3. * longest / self.dx).ceil() as i32;
        for k in 1..=steps {
            let u = k as f32 / steps as f32;
            let p = bezier(points, u);
            let (vx, vy) = (prev[0] - p[0], prev[1] - p[1]);
            prev = p;
            let r = width * (1. - u) + self.dx * 0.47;
            if p[1] - r > bottom {
                continue;
            }
            let inv = sign / vx.hypot(vy).max(0.00001);
            let samples = (r / self.dx * 1.6).ceil() as i32;
            let swivel = (u * 7. + sign + self.tide.t * 0.92).sin();
            let cup = (u * (7. + u * 8.)).fract() - 0.5;
            for m in -samples..=samples {
                let a = m as f32 / samples as f32;
                let x = p[0] + a * r * vy * inv;
                let y = p[1] - a * r * vx * inv;
                let i = (x / self.dx + self.cols as f32 * 0.5).floor() as i32;
                let j = (y / self.dy).floor() as i32;
                let hollow = (a + 0.64 + swivel * 0.37).hypot(cup * 0.88);
                let nub = hollow < 0.22;
                let ch = if nub && hollow < 0.13 {
                    'o'
                } else if a.abs() > 0.76 {
                    '+'
                } else {
                    ':'
                };
                let light = if nub {
                    0.24 + 1.94 * hollow
                } else {
                    (a * 0.5 + 0.5).powi(3) * (0.86 + 0.14 * swivel)
                };
                let cold = mix(COAL, ICE, light * (0.84 + 0.16 * self.tide.flash));
                let ink = mix(
                    cold,
                    EMBER,
                    self.tide.eye * light * ramp(0.15, 0., (x.abs() - 0.084).abs()) * 0.52,
                );
                self.put(i, j, letter(ch, ink, mix(BLACK, VERDIGRIS, light * 0.66)));
                if width > 0.05 && m == samples && u > 0.38 && grain(k, 73) < 0.19 {
                    let fall = (self.tide.t * 1.38 + u * 5.).fract();
                    for n in 0..3 {
                        let drop = j + (fall * fall * 0.29 / self.dy) as i32 - n;
                        if drop > j {
                            self.put(
                                i,
                                drop,
                                letter(['!', 'i', ':'][n as usize], mix(SURF, ICE, fall), COAL),
                            );
                        }
                    }
                }
            }
        }
    }
}

fn scallop(distance: f32) -> f32 {
    (distance * (1. - distance)).sqrt()
}
