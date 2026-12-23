//! The same motion at two frame rates, compared at equal times: a view whose movers read one capped clock draws the
//! same frame at 30 and at 120 fps at every moment the two share, so a gate plays it at both and compares the frames
//! there pixel by pixel.
//!
//! [`moment`] is a frame's time in whole nanoseconds (frame `4k` at 120 fps is frame `k` at 30 fps exactly, so the two
//! runs reach the same moments with no float drift); [`Headless::play_at`] plays a view for a length at one rate and
//! keeps the frames on a slower rate's grid; [`compare`] finds the worst of two such runs.

use std::time::Duration;

use gpui::AnyWindowHandle;
use image::RgbaImage;

use super::{GateResult, Headless};

/// The time of frame `k` at `fps`, in whole nanoseconds.
pub fn moment(k: u64, fps: u64) -> u64 {
    k * 1_000_000_000 / fps.max(1)
}

/// How two frames differ: the largest channel difference, and how many pixels differ at all.
pub fn differ(a: &RgbaImage, b: &RgbaImage) -> GateResult<(u8, usize)> {
    if a.dimensions() != b.dimensions() {
        return Err(format!(
            "a {}x{} frame beside a {}x{} one",
            a.width(),
            a.height(),
            b.width(),
            b.height()
        ));
    }
    let mut most = 0u8;
    let mut pixels = 0usize;
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        let d =
            pa.0.iter()
                .zip(pb.0)
                .map(|(x, y)| x.abs_diff(y))
                .max()
                .unwrap_or(0);
        if d > 0 {
            pixels += 1;
            most = most.max(d);
        }
    }
    Ok((most, pixels))
}

/// The worst of two runs' frames compared at equal times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateGap {
    /// Frames compared.
    pub frames: usize,
    /// The frame with the largest channel difference (the most pixels among equals).
    pub worst_frame: usize,
    /// The largest channel difference in that frame (0 to 255).
    pub max_channel: u8,
    /// How many of that frame's pixels differ at all.
    pub pixels: usize,
}

impl RateGap {
    /// Whether the two runs drew the same frames: no channel apart anywhere.
    pub fn none(&self) -> bool {
        self.max_channel == 0 && self.pixels == 0
    }

    /// One JSON line a gate prints as its receipt, named `gate`.
    pub fn json(&self, gate: &str) -> String {
        format!(
            r#"{{"gate":"{gate}","frames":{},"worst_frame":{},"max_channel":{},"pixels":{}}}"#,
            self.frames, self.worst_frame, self.max_channel, self.pixels
        )
    }
}

/// Compares `slow` with `fast` frame by frame (the same moments, the same sizes).
pub fn compare(slow: &[RgbaImage], fast: &[RgbaImage]) -> GateResult<RateGap> {
    if slow.len() != fast.len() {
        return Err(format!(
            "{} frames beside {}: not the same moments",
            slow.len(),
            fast.len()
        ));
    }
    let mut gap = RateGap {
        frames: slow.len(),
        worst_frame: 0,
        max_channel: 0,
        pixels: 0,
    };
    for (i, (a, b)) in slow.iter().zip(fast).enumerate() {
        let (channel, pixels) = differ(a, b).map_err(|e| format!("frame {i}: {e}"))?;
        if (channel, pixels) > (gap.max_channel, gap.pixels) {
            (gap.worst_frame, gap.max_channel, gap.pixels) = (i, channel, pixels);
        }
    }
    Ok(gap)
}

impl Headless {
    /// Plays `window` for `length` at `fps`: before each frame `step` moves the view on by that frame's `dt` (its
    /// moment is `k`), then the window is drawn; the frame at 0 and every frame on the `keep_fps` grid is captured.
    /// `keep_fps` divides `fps` (30 of 120).
    pub fn play_at(
        &mut self,
        window: AnyWindowHandle,
        fps: u64,
        keep_fps: u64,
        length: Duration,
        step: impl FnMut(&mut Headless, Duration, u64),
    ) -> GateResult<Vec<RgbaImage>> {
        let mut step = step;
        if keep_fps == 0 || !fps.is_multiple_of(keep_fps) {
            return Err(format!("keep {keep_fps} fps of {fps}: not a divisor"));
        }
        let every = fps / keep_fps;
        self.draw(window)?;
        let mut kept = vec![self.capture(window)?];
        let frames = (length.as_nanos() * u128::from(fps) / 1_000_000_000) as u64;
        for k in 1..=frames {
            let dt = Duration::from_nanos(moment(k, fps) - moment(k - 1, fps));
            step(self, dt, k);
            self.draw(window)?;
            if k % every == 0 {
                kept.push(self.capture(window)?);
            }
        }
        Ok(kept)
    }
}

#[cfg(test)]
#[path = "rates_tests.rs"]
mod tests;
