//! The stereo bus a song is mixed on: mono parts added at a frame with an equal-power pan.

use std::f32::consts::FRAC_PI_4;

/// Equal-power pan: -1 is left, 0 the middle (both at 1/√2), 1 right.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let p = pan.clamp(-1.0, 1.0);
    if p == -1.0 {
        return (1.0, 0.0);
    }
    let a = (p + 1.0) * FRAC_PI_4;
    (a.cos(), a.sin())
}

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn gain_to_db(gain: f32) -> f32 {
    20.0 * gain.max(1e-12).log10()
}

/// Two channels of equal length at one rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Stereo {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub rate: u32,
}

impl Stereo {
    pub fn new(rate: u32, frames: usize) -> Self {
        Self {
            left: vec![0.0; frames],
            right: vec![0.0; frames],
            rate,
        }
    }

    pub fn frames(&self) -> usize {
        self.left.len()
    }

    fn grow(&mut self, frames: usize) {
        if frames > self.left.len() {
            self.left.resize(frames, 0.0);
            self.right.resize(frames, 0.0);
        }
    }

    /// Adds `mono` from frame `at` at `gain` and `pan`, growing the bus when the part runs past its end.
    pub fn add(&mut self, at: usize, mono: &[f32], gain: f32, pan: f32) {
        self.grow(at + mono.len());
        let (gl, gr) = pan_gains(pan);
        for (i, v) in mono.iter().enumerate() {
            self.left[at + i] += v * gain * gl;
            self.right[at + i] += v * gain * gr;
        }
    }

    /// Adds another bus from frame `at` at `gain`.
    pub fn add_stereo(&mut self, at: usize, other: &Stereo, gain: f32) {
        self.grow(at + other.frames());
        for i in 0..other.frames() {
            self.left[at + i] += other.left[i] * gain;
            self.right[at + i] += other.right[i] * gain;
        }
    }

    pub fn peak(&self) -> f32 {
        self.left
            .iter()
            .chain(&self.right)
            .fold(0.0f32, |m, v| m.max(v.abs()))
    }

    pub fn scale(&mut self, gain: f32) {
        for v in self.left.iter_mut().chain(self.right.iter_mut()) {
            *v *= gain;
        }
    }

    /// The parts one after another with `gap_s` of silence between them (the reel).
    pub fn concat(parts: &[&Stereo], gap_s: f32) -> Stereo {
        let rate = parts.first().map_or(48_000, |p| p.rate);
        let gap = (gap_s * rate as f32).round() as usize;
        let mut out = Stereo::new(rate, 0);
        let mut at = 0;
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                at += gap;
            }
            out.add_stereo(at, p, 1.0);
            at += p.frames();
        }
        out.grow(at);
        out
    }
}
