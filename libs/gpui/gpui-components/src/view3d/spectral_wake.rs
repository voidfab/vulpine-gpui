//! A time-filtered field behind a spectrum. The host supplies the bins and
//! advances it alongside its meter. No timer, sample history or audio access.
use std::sync::Arc;

use gpui::{Canvas, Window, WindowId};

use super::program_frame::{Program, ProgramContent, Programmed};
use crate::gpu_view::{gpu_view, GpuView};

static PROGRAM: Program = Program {
    label: "spectral_wake",
    wgsl: include_str!("spectral_wake.wgsl"),
    vertex: "vs_wake",
    fragment: "fs_wake",
};

#[derive(Clone, PartialEq)]
struct Picture {
    bins: Vec<[f32; 3]>,
    time: f32,
    // Normalized left, top, width and height of the meter inside its host.
    plot: [f32; 4],
    colors: [[f32; 4]; 3],
}

impl Programmed for Picture {
    fn program(&self) -> &'static Program {
        &PROGRAM
    }

    fn uniforms(&self, size: [u32; 2], _: f32) -> Vec<f32> {
        let mut u = vec![
            size[0] as f32,
            size[1] as f32,
            self.time,
            self.bins.len() as f32,
        ];
        u.extend(self.plot);
        u.extend_from_slice(self.colors.as_flattened());
        u
    }

    fn data(&self) -> Vec<f32> {
        self.bins.as_flattened().to_vec()
    }

    fn clear(&self) -> [f32; 4] {
        [0.; 4]
    }
}

/// Three exposures of the same bins. The fastest responds to consonants;
/// the slower two carry the last vowel into the space between syllables.
#[derive(Default)]
pub struct SpectralWake {
    bins: Vec<[f32; 3]>,
    time: f32,
    view: Option<(WindowId, GpuView<Picture>)>,
}

impl SpectralWake {
    /// Content draws on this window, excluding cached composites.
    pub fn renders(&self) -> u64 {
        self.view
            .as_ref()
            .map_or(0, |(_, view)| view.report().renders)
    }

    /// Drop every trace immediately on a source change or Reduce Motion.
    pub fn clear(&mut self) {
        self.bins.clear();
        self.time = 0.;
    }

    /// Step by elapsed seconds. A one-pole response per exposure is independent
    /// of the display refresh rate for a held reading.
    pub fn advance(&mut self, levels: &[f32], dt: f32) {
        if self.bins.len() != levels.len() {
            self.clear();
            self.bins.resize(levels.len(), [0.; 3]);
        }
        let dt = if dt.is_finite() { dt.max(0.) } else { 0. };
        self.time += dt;
        let weights = [0.034, 0.098, 0.21].map(|tau| 1. - (-dt / tau).exp());
        for (bin, &level) in self.bins.iter_mut().zip(levels) {
            let level = if level.is_finite() {
                level.clamp(0., 1.)
            } else {
                0.
            };
            for (v, k) in bin.iter_mut().zip(weights) {
                *v += (level - *v) * k;
                if *v < 0.001 {
                    *v = 0.;
                }
            }
        }
    }

    /// A transparent underlay. `plot` is the meter's normalized x, y, width
    /// and height inside the canvas. The space below it receives the reflection.
    pub fn layer(
        &mut self,
        window: &mut Window,
        plot: [f32; 4],
        colors: [[f32; 4]; 3],
    ) -> Option<Canvas<()>> {
        if self.bins.is_empty()
            || !plot.iter().all(|v| v.is_finite())
            || plot[2] <= 0.
            || plot[3] <= 0.
            || self.bins.iter().all(|b| *b == [0.; 3])
        {
            return None;
        }
        let id = window.window_handle().window_id();
        if self.view.as_ref().is_none_or(|(owner, _)| *owner != id) {
            let view = GpuView::register(window, ProgramContent::<Picture>::default()).ok()?;
            self.view = Some((id, view));
        }
        let (_, view) = self.view.as_ref()?;
        Some(gpu_view(
            view,
            Arc::new(Picture {
                bins: self.bins.clone(),
                time: self.time,
                plot,
                colors,
            }),
        ))
    }
}
