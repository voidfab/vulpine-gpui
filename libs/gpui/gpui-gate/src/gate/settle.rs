//! When a drawn window has settled, so a gate waits for a settled frame instead of a fixed count of
//! draws: settled once [`QUIET`] has passed with no new frame hash, or once the layout has stayed the same for
//! [`LAYOUT_QUIET`] while something keeps drawing (a spinner never stops; its layout does). A wait counts frame ticks at
//! the refresh rate ([`FRAME`]) and gives up at [`CEILING`].
//!
//! After gpui-pilot's `SettleTracker` (Apache-2.0 OR MIT, `crates/gpui-pilot-host/src/settle.rs`; the rule and its two
//! numbers, written fresh over this gate) and guiwright's strided frame hash (a frame "changed" when every 16th pixel's
//! hash did). nsh's scripted steps settle after 100 ms with no batch, capped at 2 s; the ceiling is theirs.
//!
//! The layout rule ends a wait while frames still change, so a fade longer than [`LAYOUT_QUIET`] reads as settled
//! before it ends. A gate that must see a motion's last frame uses [`SettleTracker::frames_only`].

use std::time::Duration;

use gpui::AnyWindowHandle;
use image::RgbaImage;

use super::{GateResult, Headless};

/// No new frame hash for this long: settled.
pub const QUIET: Duration = Duration::from_millis(32);
/// The layout unchanged for this long while frames still change: settled.
pub const LAYOUT_QUIET: Duration = Duration::from_millis(160);
/// A wait gives up here.
pub const CEILING: Duration = Duration::from_secs(2);
/// One tick: a frame at 60 Hz.
pub const FRAME: Duration = Duration::from_nanos(16_666_667);
/// The frame hash reads every this many pixels.
pub const STRIDE: usize = 16;

/// Why a window counts as settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    /// No new frame for [`QUIET`].
    Still,
    /// The layout unchanged for [`LAYOUT_QUIET`] while frames kept changing.
    Layout,
}

/// Ticks in, a verdict out: no clock of its own, so a test drives it with any times.
#[derive(Clone, Debug)]
pub struct SettleTracker {
    now: Duration,
    frame: Option<u64>,
    layout: Option<u64>,
    frame_since: Duration,
    layout_since: Duration,
    layout_rule: bool,
}

impl Default for SettleTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl SettleTracker {
    /// Both rules: a still frame or a quiet layout.
    pub fn new() -> Self {
        SettleTracker {
            now: Duration::ZERO,
            frame: None,
            layout: None,
            frame_since: Duration::ZERO,
            layout_since: Duration::ZERO,
            layout_rule: true,
        }
    }

    /// The frame rule only: a fade or a glide is waited out to its last frame.
    pub fn frames_only() -> Self {
        SettleTracker {
            layout_rule: false,
            ..Self::new()
        }
    }

    /// One tick, `dt` after the last: this frame's hash and its layout's. Some once settled.
    pub fn tick(&mut self, dt: Duration, frame: u64, layout: u64) -> Option<Settled> {
        self.now += dt;
        if self.frame != Some(frame) {
            self.frame = Some(frame);
            self.frame_since = self.now;
        }
        if self.layout != Some(layout) {
            // A new layout restarts both quiets: a frame that looks the same over a moved layout is not at rest.
            self.layout = Some(layout);
            self.layout_since = self.now;
            self.frame_since = self.now;
        }
        if self.now - self.frame_since >= QUIET {
            Some(Settled::Still)
        } else if self.layout_rule && self.now - self.layout_since >= LAYOUT_QUIET {
            Some(Settled::Layout)
        } else {
            None
        }
    }

    /// The time the ticks have covered.
    pub fn elapsed(&self) -> Duration {
        self.now
    }
}

/// A frame's hash: its size and every [`STRIDE`]th pixel (FNV-1a, 64 bits).
pub fn frame_hash(image: &RgbaImage) -> u64 {
    let mut hash = Fnv::new();
    hash.write(&image.width().to_le_bytes());
    hash.write(&image.height().to_le_bytes());
    for pixel in image.as_raw().as_chunks::<4>().0.iter().step_by(STRIDE) {
        hash.write(pixel);
    }
    hash.0
}

/// A layout's hash: the tree's compact lines and the layout's node count.
pub fn layout_hash(tree: &str, nodes: usize) -> u64 {
    let mut hash = Fnv::new();
    hash.write(tree.as_bytes());
    hash.write(&(nodes as u64).to_le_bytes());
    hash.0
}

/// FNV-1a, 64 bits: a stable hash with no dependency (std's `DefaultHasher` may change between releases).
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// What [`Headless::settle`] saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settling {
    pub settled: Settled,
    /// Frames drawn before it settled.
    pub ticks: usize,
    /// The ticks' time.
    pub after: Duration,
}

impl Headless {
    /// Draws `window` a frame at a time (the next-frame callbacks GPUI holds, then a draw, then [`FRAME`] of wall
    /// clock) until it settles by `tracker`'s rules; a failure past [`CEILING`].
    pub fn settle_with(
        &mut self,
        window: AnyWindowHandle,
        tracker: SettleTracker,
    ) -> GateResult<Settling> {
        let mut tracker = tracker;
        let most = (CEILING.as_nanos() / FRAME.as_nanos()) as usize;
        for tick in 1..=most {
            self.cx
                .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
                .map_err(|e| format!("settle: {e}"))?;
            self.draw(window)?;
            let frame = frame_hash(&self.capture(window)?);
            let nodes = self
                .cx
                .update_window(window, |_, window, _| window.layout_node_count())
                .map_err(|e| format!("settle: {e}"))?;
            let layout = layout_hash(&self.tree(window)?.compact(), nodes);
            if let Some(settled) = tracker.tick(FRAME, frame, layout) {
                return Ok(Settling {
                    settled,
                    ticks: tick,
                    after: tracker.elapsed(),
                });
            }
            std::thread::sleep(FRAME);
        }
        Err(format!(
            "settle: still moving after {} ms ({most} frames): its frames and its layout kept changing",
            CEILING.as_millis()
        ))
    }

    /// [`Headless::settle_with`] both rules.
    pub fn settle(&mut self, window: AnyWindowHandle) -> GateResult<Settling> {
        self.settle_with(window, SettleTracker::new())
    }
}

/// A rest gate in one call: draw `window` at `hz` display ticks on the gate's own clock, no wall-clock
/// sleep (the host pins its animation time first), until it settles by both rules; a failure after two seconds of
/// ticks. A readiness check, not a motion clock.
pub fn wait(headless: &mut Headless, window: AnyWindowHandle, hz: u32) -> GateResult<Settled> {
    let hz = hz.clamp(1, 240);
    let dt = Duration::from_secs(1) / hz;
    let mut tracker = SettleTracker::new();
    for _ in 0..=2 * hz {
        headless.draw(window)?;
        let frame = frame_hash(&headless.capture(window)?);
        let tree = headless.tree(window)?.compact();
        let nodes = headless
            .cx
            .update_window(window, |_, window, cx| {
                let nodes = window.layout_node_count();
                window.simulate_next_frame(cx);
                nodes
            })
            .map_err(|e| format!("settle: {e}"))?;
        if let Some(settled) = tracker.tick(dt, frame, layout_hash(&tree, nodes)) {
            return Ok(settled);
        }
    }
    Err("settle: frame and layout still changing after two seconds of display ticks".into())
}

#[cfg(test)]
#[path = "settle_tests.rs"]
mod tests;
