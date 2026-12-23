//! A two-row koi raster and signed wave field in the same text atlas. A
//! single post lights both. The scene owns no timer: a still pond, even
//! with fish, parks until another splash or a change of light.

use super::cells::{Cell, CellGrid, Cells, Face, GridStyle};
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::mood::{ring_band, WaterGrade};
use vulpine_gpui_motion::{
    swim::{PondPigment, Swimmer},
    wave::{bucket, Pond},
};

mod grade;
use grade::Grade;

type Ink = [u8; 3];

#[derive(Clone, Copy)]
pub struct Inks {
    pub ground: Ink,
    pub crest: Ink,
    pub trough: Ink,
    pub pearl: Ink,
    pub vermilion: Ink,
    pub tangerine: Ink,
    pub pad: Ink,
    pub pollen: Ink,
}

fn mix(a: Ink, b: Ink, t: f32) -> Ink {
    std::array::from_fn(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t).round() as u8)
}

impl Inks {
    fn mark(self, m: PondPigment) -> Ink {
        match m {
            PondPigment::Pearl => self.pearl,
            PondPigment::Vermilion => self.vermilion,
            PondPigment::Tangerine => self.tangerine,
            PondPigment::Eye => self.pollen,
            PondPigment::Ink => mix(self.trough, self.pearl, 0.38),
            PondPigment::Fin => mix(self.crest, self.pearl, 0.65),
            PondPigment::Pad => self.pad,
            PondPigment::Petal => mix(self.vermilion, self.pearl, 0.58),
            PondPigment::Pollen => self.pollen,
        }
    }

    fn cell(self, mark: Option<(char, PondPigment)>, h: f32, gleam: f32) -> Cell {
        if let Some((ch, part)) = mark {
            let ink = self.mark(part);
            let mut cell = Cell::new(ch, ink);
            let density = match (ch, part) {
                (_, PondPigment::Pad) => 0.04,
                ('#', _) => 0.12,
                _ => 0.05,
            };
            cell.fill = Some(mix(self.ground, ink, density));
            return cell;
        }
        let level = bucket(h);
        if level == 0 && gleam < 0.06 {
            return Cell::BLANK;
        }
        let ch = ['·', '·', '~', '~', '≈'][level as usize];
        let light = if h >= 0. { self.crest } else { self.trough };
        let ink = mix(self.ground, light, 0.6 + 0.10 * f32::from(level));
        let mut cell = Cell::new(ch, mix(ink, self.pearl, gleam));
        if level > 1 || gleam > 0.12 {
            cell.fill = Some(mix(
                self.ground,
                light,
                0.036 * f32::from(level) + 0.19 * gleam,
            ));
        }
        cell
    }
}

struct Water {
    pond: Pond,
    pair: Swimmer,
    marks: Vec<u8>,
    ripple: [f32; 2],
    age: f32,
}

impl Water {
    fn new(cols: usize, rows: usize) -> Self {
        let mut pond = Pond::new(cols, rows);
        let mut pair = Swimmer::long_finned(12345);
        // Stage the two fish inside the frame, including on the first
        // reduced-motion draw. Never run a hidden warm-up animation.
        for _ in 0..56 {
            pair.step(99., &mut pond);
        }
        Self {
            pond,
            pair,
            marks: vec![0; cols * rows * 2],
            ripple: [0.; 2],
            age: 1.,
        }
    }

    fn cast(&mut self, at: [f64; 2], drag: bool, still: bool) {
        if !drag {
            self.ripple = at.map(|v| v as f32);
            self.age = 0.;
        }
        self.pond.splash(at[0], at[1], if drag { 2.2 } else { 6. });
        if still {
            // A single impression of the rings; no continuing clock.
            for _ in 0..10 {
                self.pond.step(33.);
            }
            self.age = 0.33;
        }
    }

    fn write(&mut self, cells: &mut Cells, inks: Inks, time: f32) {
        let [cols, rows] = self.pond.size();
        self.pair.raster(&mut self.marks, cols, rows);
        for (i, &h) in self.pond.field().iter().enumerate() {
            let (x, y) = (i % cols, i / cols);
            let top = i + y * cols;
            let mark = PondPigment::glyph(self.marks[top], self.marks[top + cols]);
            let gleam = if self.age < 1. {
                let dx = x as f32 - self.ripple[0];
                let dy = (y as f32 - self.ripple[1]) * 2.;
                ring_band((dx * dx + dy * dy).sqrt() / 28., self.age, 26.)
            } else {
                0.
            };
            cells.set(x as u16, y as u16, inks.cell(mark, h, gleam));
        }
        // Short, separated lines of reflected sky. The current follows
        // the active water clock, never a timer of its own. Skip the ink
        // of the fish and their wakes rather than adding a tint over it.
        for y in 0..rows {
            let drift = y as f32 * 2.39;
            let peak = (0.5 + 0.45 * (drift + 0.13 * time).sin()) * cols as f32;
            let radius = 5. + 4. * (drift * 3.1).cos();
            let centre = peak as usize;
            for x in centre.saturating_sub(10)..(centre + 11).min(cols) {
                let weight = 1. - (x as f32 - peak).abs() / radius;
                let (x, y) = (x as u16, y as u16);
                if weight > 0. && cells.get(x, y) == Some(&Cell::BLANK) {
                    let glyph = if weight > 0.6 { '~' } else { '·' };
                    cells.set(
                        x,
                        y,
                        Cell::new(glyph, mix(inks.ground, inks.crest, weight * 0.32)),
                    );
                }
            }
        }
    }
}

pub struct Koi {
    face: Face,
    grid: CellGrid,
    grade: Grade,
    water: Water,
    inks: Inks,
    reduce: bool,
    swim: bool,
    paused: bool,
    last: Option<f64>,
    time: f32,
    from: WaterGrade,
    to: WaterGrade,
    change: f64,
    pressed: bool,
}

const BUFFER: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
impl Koi {
    /// Keep the text crisp at native resolution. Only the reflected sky
    /// uses large square pixels. Leave room for the tails on a small stage.
    fn layout(face: &Face, f: &Frame<'_>) -> (f32, [usize; 2]) {
        let size = f.size;
        let em = (size.0 as f32 / 82.).clamp(5.5 * f.scale.max(1.), 10. * f.scale.max(1.));
        let (w, h) = face.metrics(em).cell;
        (
            em,
            [
                (size.0 / w).clamp(3, 2048) as usize,
                (size.1 / h).clamp(3, 2048) as usize,
            ],
        )
    }

    pub fn new(f: &Frame<'_>, face: Face, inks: Inks, reduce: bool) -> Self {
        let (em, [cols, rows]) = Self::layout(&face, f);
        let grid = CellGrid::new(
            f.gpu,
            BUFFER,
            face.clone(),
            Cells::new(cols as u16, rows as u16),
            GridStyle {
                font_pt: em,
                ground: inks.ground,
                ..GridStyle::default()
            },
        )
        .with_slots(128);
        let mut scene = Self {
            face,
            grid,
            grade: Grade::new(f.gpu, f.format, f.size),
            water: Water::new(cols, rows),
            inks,
            reduce,
            swim: false,
            paused: false,
            last: None,
            time: 0.,
            from: WaterGrade::CLEAR,
            to: WaterGrade::CLEAR,
            change: f.now,
            pressed: false,
        };
        scene.splash();
        scene
    }

    pub fn splash(&mut self) {
        self.paused = false;
        let [w, h] = self.water.pond.size();
        self.water.cast(
            [(w - 1) as f64 * 0.5, (h - 1) as f64 * 0.5],
            false,
            self.reduce,
        );
    }

    /// Input in drawable pixels. Ignore a captured drag outside the bank.
    pub fn press(&mut self, at: [f32; 2], size: (u32, u32), drag: bool) {
        if drag && !self.pressed {
            return;
        }
        self.pressed = true;
        let [cols, rows] = self.water.pond.size();
        let (w, h) = self.face.metrics(self.grid.style().font_pt).cell;
        let pos = |px: f32, extent: u32, small: u32, n: usize, stride: u32| {
            let pad = small.saturating_sub(n as u32 * stride) / 2;
            f64::from((px * small as f32 / extent.max(1) as f32 - pad as f32) / stride as f32) - 0.5
        };
        let p = [
            pos(at[0], size.0, self.grade.size.0, cols, w),
            pos(at[1], size.1, self.grade.size.1, rows, h),
        ];
        if !(0.0..cols as f64).contains(&p[0]) || !(0.0..rows as f64).contains(&p[1]) {
            self.water.pond.set_pointer(None);
            return;
        }
        self.paused = false;
        self.water.pond.set_pointer(Some(p));
        self.water.cast(p, drag, self.reduce);
    }

    pub fn release(&mut self) {
        self.pressed = false;
        self.water.pond.set_pointer(None);
    }

    pub fn swimming(&mut self, on: bool) {
        self.swim = on && !self.reduce;
        self.paused = !on;
        self.last = None;
    }

    pub fn inks(&mut self, inks: Inks) {
        self.inks = inks;
        self.grid.set_style(GridStyle {
            ground: inks.ground,
            ..self.grid.style()
        });
    }

    fn light(&self, now: f64) -> WaterGrade {
        let t = ((now - self.change) / 1.2).clamp(0., 1.) as f32;
        self.from.lerp(self.to, t * t * (3. - 2. * t))
    }

    pub fn mood(&mut self, mood: WaterGrade, now: f64) {
        self.from = if self.reduce { mood } else { self.light(now) };
        self.to = mood;
        self.change = now;
    }
}

impl Scene3d for Koi {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let (em, dims) = Self::layout(&self.face, f);
        if f.size != self.grade.size {
            self.grade.resize(f.gpu, f.size);
        }
        self.grid.set_style(GridStyle {
            font_pt: em,
            ..self.grid.style()
        });
        if dims != self.water.pond.size() {
            self.water = Water::new(dims[0], dims[1]);
            self.grid
                .set_cells(Cells::new(dims[0] as u16, dims[1] as u16));
        }
        let dt = (f.now - self.last.replace(f.now).unwrap_or(f.now)).clamp(0., 0.1);
        let mut moving = false;
        if !self.reduce && !self.paused {
            let water = &mut self.water;
            moving = if self.swim {
                water.pair.step(dt * 1000., &mut water.pond)
            } else if water.age < 1. || water.pond.moving() {
                water.pond.step(dt * 1000.)
            } else {
                false
            };
            water.age = (water.age + dt as f32).min(1.);
            moving |= water.age < 1.;
            self.time += dt as f32;
        }
        self.water
            .write(self.grid.cells_mut(), self.inks, self.time);
        let mood = self.light(f.now);
        self.grade.paint(f, &mut self.grid, mood, self.time);
        if moving || mood != self.to {
            Wake::At(f.now + 0.033)
        } else {
            self.last = None;
            Wake::Idle
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        self.grade = Grade::new(gpu, format, self.grade.size);
        self.grid.rebuild(gpu, BUFFER)
    }
}
