//! A storm printed in moving type. Each column of the ocean is projected
//! twice, behind and in front of the beast. All positions are functions of
//! score time, including the rain (no simulation to catch up after a seek).

use super::cells::{Cell, CellGrid, Cells, Face, GridStyle};
use super::{wgpu, Frame, Gpu, Scene3d};
use crate::hadal::{ramp, StormTide, BODY, NEAR};

mod leviathan;
mod mist;

type Ink = [u8; 3];
const BLACK: Ink = [2, 4, 12];
const COAL: Ink = [8, 24, 42];
const SURF: Ink = [65, 184, 188];
const ICE: Ink = [201, 255, 240];
const EMBER: Ink = [255, 89, 34];
const GOLD: Ink = [255, 225, 145];

fn mix(a: Ink, b: Ink, t: f32) -> Ink {
    let u = t.clamp(0., 1.);
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * u).round() as u8)
}

fn letter(ch: char, ink: Ink, ground: Ink) -> Cell {
    Cell {
        fill: Some(ground),
        ..Cell::new(ch, ink)
    }
}

fn grain(i: i32, j: i32) -> f32 {
    let mut n = (i as u32).wrapping_mul(0x9e37_79b9) ^ (j as u32).wrapping_mul(0x85eb_ca6b);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
    (n ^ (n >> 15)) as f32 / u32::MAX as f32
}

fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let u = x - i as f32;
    let v = y - j as f32;
    let row = |r| grain(i, r) * (1. - u) + grain(i + 1, r) * u;
    row(j) * (1. - v) + row(j + 1) * v
}

/// The drawing is independent of the player's pause and loop policy.
pub struct Hadal {
    grid: CellGrid,
    face: Face,
    mist: mist::Mist,
}

impl Hadal {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, face: Face) -> Self {
        let grid = CellGrid::new(
            gpu,
            mist::FORMAT,
            face.clone(),
            Cells::new(1, 1),
            GridStyle {
                ground: BLACK,
                ..GridStyle::default()
            },
        )
        .with_slots(128);
        Self {
            grid,
            face,
            mist: mist::Mist::new(gpu, format),
        }
    }

    pub fn paint(&mut self, f: &mut Frame<'_>, seconds: f64, rise: bool) {
        let (w, h) = f.size;
        let em = (w as f32 / 120.).max(h as f32 / 74.).max(6. * f.scale);
        let (cw, ch) = self.face.metrics(em).cell;
        let cols = (w / cw).clamp(1, 256) as u16;
        let rows = (h / ch).clamp(1, 100) as u16;
        if (cols, rows) != (self.grid.cells().cols(), self.grid.cells().rows()) {
            self.grid.set_cells(Cells::new(cols, rows));
        }
        self.grid.set_style(GridStyle {
            font_pt: em,
            ..self.grid.style()
        });
        let aspect = (w as f32 / h.max(1) as f32).clamp(1.24, 2.4);
        Print::new(self.grid.cells_mut(), aspect, seconds).draw(rise);
        self.mist
            .draw(f, &mut self.grid, StormTide::at(seconds), rise);
    }

    pub fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        self.mist = mist::Mist::new(gpu, format);
        self.grid.rebuild(gpu, mist::FORMAT)
    }
}

struct Print<'a> {
    cells: &'a mut Cells,
    tide: StormTide,
    cols: i32,
    rows: i32,
    dx: f32,
    dy: f32,
    buoy: f32,
    lamp: f32,
}

impl<'a> Print<'a> {
    fn new(cells: &'a mut Cells, aspect: f32, seconds: f64) -> Self {
        let cols = i32::from(cells.cols());
        let rows = i32::from(cells.rows());
        let tide = StormTide::at(seconds);
        let pulse = (tide.t + 0.5) % 4.;
        let lamp = ramp(0.28, 0., (pulse - 0.6).abs()).max(ramp(0.28, 0., (pulse - 1.24).abs()));
        Self {
            cells,
            tide,
            cols,
            rows,
            dx: aspect / cols as f32,
            dy: 1. / rows as f32,
            buoy: -0.295 * aspect.min(1.8),
            lamp,
        }
    }

    fn x(&self, i: i32) -> f32 {
        (i as f32 + 0.5 - self.cols as f32 * 0.5) * self.dx
    }
    fn y(&self, j: i32) -> f32 {
        (j as f32 + 0.5) * self.dy
    }
    fn put(&mut self, i: i32, j: i32, cell: Cell) {
        if (0..self.cols).contains(&i) && (0..self.rows).contains(&j) {
            self.cells.set(i as u16, j as u16, cell);
        }
    }

    fn draw(&mut self, rise: bool) {
        self.sky(rise);
        self.waves(0., BODY, rise);
        if rise {
            self.beast();
        }
        self.waves(BODY, NEAR, rise);
        if rise && self.tide.grip() > 0. {
            self.outstretched();
        }
        self.waves(NEAR, 0.78, rise);
        self.beacon(rise);
        self.waves(0.78, 1., rise);
    }

    fn sky(&mut self, rise: bool) {
        let time = self.tide.t;
        let phase = time / crate::hadal::PERIOD as f32 * std::f32::consts::TAU;
        let eclipse = if rise {
            ramp(4., 13.8, time) * ramp(20.7, 19., time)
        } else {
            0.
        };
        let strike = if time < 6. || (12.0..16.).contains(&time) {
            -0.4
        } else {
            0.46
        };
        for j in 0..self.rows {
            let y = self.y(j);
            let bolt = strike + 0.1 * (noise(7., 16. * y) - 0.5) + 0.067 * y;
            for i in 0..self.cols {
                let x = self.x(i);
                let fog = noise(4. * x + phase.sin(), 13. * y + phase.cos())
                    + 0.46 * noise(14. * x - 2. * phase.cos(), y * 40.);
                let flank = ramp(1.12, 0., x.abs());
                let mut light = (0.26 + y * 1.65) * flank * (1.38 - 0.70 * fog);
                // The clouds part around a black sun, then the wings pass
                // across it. Occlusion belongs to the type, not a lens flare.
                let radius = (x + 0.315).hypot(y - 0.16);
                let ring = radius - 0.123 * eclipse;
                let corona = ramp(0.17, 0., ring.abs()) * eclipse;
                light += (corona * 0.93 + eclipse * 0.24) * (1.32 - 0.55 * fog);
                light *= 1. - eclipse * ramp(0., -0.022, ring);
                let flare = self.tide.flash * ramp(0.65, 0., (x - bolt).abs());
                let ink = mix([38, 64, 93], ICE, light * 0.68 + flare);
                let bg = mix(
                    mix(BLACK, [24, 95, 112], light),
                    [133, 185, 210],
                    flare * 0.67,
                );
                let r = grain(i, j);
                let mut cell = letter(
                    if light > 0.96 && r > 0.46 {
                        '='
                    } else if r > fog {
                        ':'
                    } else {
                        '.'
                    },
                    mix(bg, ink, (1.05 - fog).max(0.09) * 0.66),
                    bg,
                );
                if ring.abs() < self.dy * 0.53 && eclipse > 0. && fog < 1.05 {
                    cell = letter(
                        if x < -0.315 { '(' } else { ')' },
                        mix(bg, ICE, eclipse),
                        mix(bg, SURF, 0.47 * eclipse),
                    );
                }
                // A shower crossing the same projected column on each descent.
                let path = i + j;
                let drop =
                    (y + grain(path, 15) - (18. + (path % 4) as f32) * time / 24.).rem_euclid(1.);
                if drop < 0.105 {
                    cell = letter('/', mix(bg, ink, 0.18 + drop * 5.), bg);
                }
                let fork = bolt + 0.32 * (y - 0.17) + 0.05 * (noise(y * 46., 3.) - 0.5);
                if flare > 0.
                    && ((x - bolt).abs() < self.dx * 0.7
                        || ((x - fork).abs() < self.dx * 0.48 && (0.17..0.43).contains(&y)))
                    && y < 0.55
                {
                    cell = letter(
                        if x > bolt { '/' } else { '\\' },
                        mix(bg, ICE, flare),
                        mix(bg, ICE, flare * 0.6),
                    );
                }
                self.put(i, j, cell);
            }
        }
    }

    // Sweep every ridge far to near. Only paint to its successor's
    // projected height: a folding crest overwrites the valley behind it.
    fn waves(&mut self, start: f32, end: f32, rise: bool) {
        let t = self.tide;
        let wind = (t.t * std::f32::consts::TAU / crate::hadal::PERIOD as f32).cos();
        let steps = ((end - start) * 100.).round() as i32;
        for i in 0..self.cols {
            let x = self.x(i);
            let mut prev = t.surface(x, start, rise);
            let mut slope = 0.;
            for k in 1..=steps {
                let z = start + k as f32 * 0.01;
                let next = t.surface(x, z, rise);
                let first = (prev / self.dy).round() as i32;
                let last = (next / self.dy).round() as i32;
                let crest = slope <= 0. && next > prev;
                for j in first.max(0)..last.min(self.rows) {
                    let y = self.y(j);
                    let n = grain(i, (z * 100.).round() as i32);
                    let foam = ramp(0.026, 0., slope) * ramp(0.052, 0., y - prev);
                    let lit = noise(x * 8. + wind, z * 24.);
                    let exposed = ramp(0.86, 0.18, t.breaker);
                    let shadow = if rise {
                        ramp(0.64, 0.24, x.abs()) * t.height * (1. - z * 0.56) * exposed
                    } else {
                        0.
                    };
                    let path =
                        ramp(0.04 + 0.17 * z, 0., (x - 0.32 - (n - 0.5) * 0.11).abs()) * exposed;
                    let edge = if crest { (next - prev) * 8. } else { 0. };
                    let bubbles = if z > 0.8 && t.breaker > 0. {
                        let drift = x * 30. + (y * 11. + t.t * 5.).sin();
                        noise(drift, y * 25. + t.t * 13.).powi(4) * t.breaker
                    } else {
                        0.
                    };
                    let gleam = (0.09 + n * 0.48) * (1. - z * 0.78)
                        + bubbles
                        + (0.06 + 0.32 * t.flash + 0.62 * lit) * foam
                        + path * (0.18 + foam * 0.41)
                        + edge.min(1.1)
                        - shadow * 0.51;
                    let reflection = ramp(0.065, 0., (x - self.buoy + (n - 0.5) * 0.083).abs())
                        * ramp(0.72, 0.85, z)
                        * (0.32 + self.lamp * 0.68)
                        * exposed;
                    let bg = mix(BLACK, [16, 82, 103], gleam * 0.64);
                    let ink = mix(mix(COAL, SURF, gleam), ICE, (gleam - 0.72) * 2.2);
                    let ch = match (gleam * 8. + n) as usize {
                        0..=1 => '.',
                        2 => ',',
                        3 => '-',
                        4 => '~',
                        5 => '=',
                        6 => '+',
                        7 => '*',
                        _ => '#',
                    };
                    let fire = if rise {
                        t.eye
                            * ramp(
                                0.035 + z * 0.1,
                                0.,
                                ((x + (n - 0.5) * 0.12).abs() - 0.082).abs(),
                            )
                            * (0.2 + foam * n)
                            * (1. - z)
                    } else {
                        0.
                    };
                    let warmth = reflection.max(fire);
                    self.put(
                        i,
                        j,
                        letter(ch, mix(ink, GOLD, warmth), mix(bg, EMBER, warmth * 0.55)),
                    );
                }
                slope = next - prev;
                prev = next;
            }
        }
    }

    fn beacon(&mut self, rise: bool) {
        let i = (self.buoy / self.dx + self.cols as f32 * 0.5) as i32;
        let j = (self.tide.surface(self.buoy, 0.78, rise) / self.dy).round() as i32 - 1;
        for (dy, ch) in [(0, 'V'), (-1, '|'), (-2, '+')] {
            self.put(
                i,
                j + dy,
                letter(
                    ch,
                    GOLD,
                    if dy == -2 {
                        mix(EMBER, GOLD, self.lamp)
                    } else {
                        BLACK
                    },
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plate(t: f64, rise: bool) -> Cells {
        let mut cells = Cells::new(200, 54);
        Print::new(&mut cells, 16. / 9., t).draw(rise);
        cells
    }

    #[test]
    fn hadal_horizon_water_cuts_the_lamp_and_the_creatures_shadow() {
        let crest = plate(21.4, true);
        assert!(
            crest.as_slice().iter().all(|c| {
                let [r, g, _] = c.fill.unwrap();
                r <= g
            }),
            "the reflection of a hidden lamp shines through the breaker"
        );
        assert!(
            crest == plate(21.4, false),
            "the beast shows through the wall of water"
        );
    }

    #[test]
    fn hadal_horizon_seeking_has_no_memory() {
        let mut cells = plate(17., true);
        Print::new(&mut cells, 16. / 9., crate::hadal::PERIOD).draw(true);
        assert!(cells == plate(0., true));
    }
}
