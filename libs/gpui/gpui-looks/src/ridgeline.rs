//! A spectral landscape. The front row is the newest sound. [`Ridgeline::push_series`] takes any series instead, and
//! [`crate::lift`] lays the same rows flat or raised on the CPU.
use gpui::Rgba;

pub const ROWS: usize = 48;
pub const BINS: usize = 64;
pub type SpectralRow = [f32; BINS];

/// Fixed-depth history, stepped on spectral arrivals only.
#[derive(Clone, PartialEq)]
pub struct Ridgeline {
    rows: Box<[SpectralRow]>,
    front: usize,
}

/// A single WGSL draw: palette order is highlight, near, far, ground.
/// The pulse is an envelope, not a free-running animation clock.
#[derive(Clone, PartialEq)]
pub struct Print {
    pub history: Ridgeline,
    pub palette: [Rgba; 4],
    pub pulse: f32,
}

fn unit(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0., 1.)
    } else {
        0.
    }
}

impl Default for Ridgeline {
    fn default() -> Self {
        Self::new()
    }
}

impl Ridgeline {
    pub fn new() -> Self {
        Self {
            rows: vec![[0.; BINS]; ROWS].into_boxed_slice(),
            front: 0,
        }
    }

    pub fn push(&mut self, spectrum: &SpectralRow) {
        self.front = (self.front + ROWS - 1) % ROWS;
        self.rows[self.front] = spectrum.map(unit);
    }

    /// A chart's series of any length as the newest row, resampled to [`BINS`] (its ends kept): the landscape of
    /// something other than a spectrum.
    pub fn push_series(&mut self, series: &[f32]) {
        let mut row = [0.; BINS];
        crate::lift::resample_into(series, &mut row);
        self.push(&row);
    }

    pub fn row(&self, age: usize) -> &SpectralRow {
        &self.rows[(self.front + age) % ROWS]
    }

    /// Snapshot for the host's frame. Only the GPU adapter knows its size.
    pub fn paint(&self, pulse: f32, palette: [Rgba; 4]) -> Print {
        Print {
            history: self.clone(),
            palette,
            pulse: unit(pulse),
        }
    }
}

impl Print {
    pub fn samples(&self) -> Vec<f32> {
        (0..ROWS)
            .flat_map(|i| self.history.row(i).iter().copied())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ridgeline_shader_validates() {
        let module = naga::front::wgsl::parse_str(crate::wgsl::RIDGELINE).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
    }

    #[test]
    fn ridgeline_keeps_the_last_48_spectra_newest_first() {
        let mut history = Ridgeline::new();
        assert_eq!(history.row(0), &[0.; 64]);
        for i in 1..=120 {
            history.push(&[i as f32 / 128.; 64]);
        }
        for age in 0..48 {
            assert_eq!(history.row(age), &[(120 - age) as f32 / 128.; 64]);
        }
        let mut edge = [f32::NAN; 64];
        edge[1] = -1.;
        edge[63] = 1.6;
        history.push(&edge);
        assert_eq!(history.row(0)[..63], [0.; 63]);
        assert_eq!(history.row(0)[63], 1.);
    }
}
