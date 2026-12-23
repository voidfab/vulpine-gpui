//! A frosted label over a host-owned image. No sampling the window or a
//! screen: the very same texels feed the meter, the ground and the lens.

use crate::program_frame::{Program, Programmed};
use std::sync::Arc;
use vulpine_gpui_surface::glass::{
    adapt::{pick_ink, trimmed_sample, ContrastInk, SampleRgb},
    bevel::{snell_profile, wants_dispersion},
    spiral_taps, Frost,
};

pub use crate::program_frame::ProgramContent;

#[derive(Clone, Debug, PartialEq)]
pub struct Bevel {
    pub width: f32,
    pub glow: f32,
    profile: Arc<[f32; 513]>,
}

impl Bevel {
    pub fn new(width: f32, ior: f32) -> Self {
        Self {
            width,
            glow: 1.,
            profile: Arc::new(snell_profile(0.75, ior)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneFinish {
    Glass,
    Satin,
    Chrome,
}

/// A centered pill. The caller keeps the last `ink` while the image moves.
#[derive(Clone, Debug, PartialEq)]
pub struct RefractingPane {
    pixels: Arc<[SampleRgb]>,
    grid: [usize; 2],
    pub size: [f32; 2],
    pub frost: Frost,
    pub ink: ContrastInk,
    pub bevel: Bevel,
    pub finish: PaneFinish,
    /// Position of the studio light during a single pass, 0..1.
    pub sweep: f32,
    average: SampleRgb,
    saturation: f32,
}

impl RefractingPane {
    /// `region` is the pill's extent in normalized backdrop coordinates.
    pub fn new(
        pixels: Arc<[SampleRgb]>,
        grid: [usize; 2],
        size: [f32; 2],
        region: [f32; 2],
        frost: Frost,
        bevel: Bevel,
        previous: Option<ContrastInk>,
    ) -> Option<Self> {
        let [w, h] = grid;
        if w == 0 || h == 0 || w.checked_mul(h)? != pixels.len() {
            return None;
        }
        let center = |n: usize, i: usize, count: usize, span: f32| {
            let u = (i as f32 + 0.5) / count as f32 - 0.5;
            (((0.5 + u * span.clamp(0., 1.)) * n as f32) as usize).min(n - 1)
        };
        let patch = trimmed_sample(&std::array::from_fn(|i| {
            pixels[center(h, i / 5, 3, region[1]) * w + center(w, i % 5, 5, region[0])]
        }));
        let ink = pick_ink(patch.lum, previous, 0.5, 0.05);
        Some(Self {
            pixels,
            grid,
            size,
            ink,
            bevel,
            frost: frost.for_ink(patch, ink),
            average: patch.color,
            saturation: patch.saturation(),
            finish: PaneFinish::Glass,
            sweep: 0.5,
        })
    }
}

static PROGRAM: Program = Program {
    label: "frost-lens",
    wgsl: include_str!("frost_lens.wgsl"),
    vertex: "triangle",
    fragment: "frost",
};

impl Programmed for RefractingPane {
    fn program(&self) -> &'static Program {
        &PROGRAM
    }

    fn uniforms(&self, size: [u32; 2], scale: f32) -> Vec<f32> {
        let [w, h] = self.grid;
        let [r, g, b] = self.average;
        let width = self.bevel.width.max(0.);
        let blur = f32::from(self.frost.radius);
        let split = if wants_dispersion(0.15, width, blur * 0.15) {
            0.15
        } else {
            0.
        };
        let mut values = vec![
            size[0] as f32 / scale,
            size[1] as f32 / scale,
            scale,
            self.frost.grain,
            self.size[0],
            self.size[1],
            width,
            split,
            w as f32,
            h as f32,
            blur,
            self.bevel.glow.clamp(0., 1.),
            r,
            g,
            b,
            self.saturation,
            self.frost.tint.l,
            self.frost.tint.a,
            match self.finish {
                PaneFinish::Glass => 0.,
                PaneFinish::Satin => 1.,
                PaneFinish::Chrome => 2.,
            },
            self.sweep.clamp(0., 1.),
        ];
        for [x, y] in spiral_taps(1., 0.) {
            values.extend([x, y, (-1.8 * (x * x + y * y)).exp(), 0.]);
        }
        values
    }

    fn data(&self) -> Vec<f32> {
        let mut data = Vec::with_capacity(513 + self.pixels.len() * 3);
        data.extend_from_slice(self.bevel.profile.as_slice());
        data.extend_from_slice(self.pixels.as_flattened());
        data
    }

    fn clear(&self) -> [f32; 4] {
        [0., 0., 0., 1.]
    }
}
