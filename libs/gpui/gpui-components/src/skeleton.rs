//! A placeholder that breathes while its content is on its way, and the swap to the content.
//!
//! - [`pulse`]: one shared clock for every skeleton in a window, its opacity between [`PULSE_LOW`] and
//!   [`PULSE_HIGH`] stepped [`PULSE_HZ`] times a second, so skeletons breathe together and a window with ten of them
//!   asks ten frames a second, not ten times that.
//! - [`Awaiting`]: the skeleton until the content arrives, then a [`CROSSFADE_MS`] crossfade while the height eases
//!   from the skeleton's to the content's measured height; after it, nothing more is asked (0 frames at rest).
//!   Reduce Motion swaps at once.
//! - [`skeleton`] and [`awaiting`]: the two as elements, with the host's own tones.
//!
//! The path row beside it is [`crate::cut::path_line`]. Written fresh after gpui-design-system's skeleton
//! (AGPL-3.0: the technique only, no code is taken).

use gpui::{
    div, px, AnyElement, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Rgba,
    Stateful, Styled,
};

/// The skeleton's dimmest and brightest opacity.
pub const PULSE_LOW: f32 = 0.35;
pub const PULSE_HIGH: f32 = 0.85;
/// The pulse steps this many times a second.
pub const PULSE_HZ: f64 = 10.0;
/// One breath, ms.
pub const PULSE_PERIOD_MS: f64 = 1200.0;
/// The swap to the content, ms.
pub const CROSSFADE_MS: f64 = 200.0;
/// A frame during the swap, ms (60 Hz).
pub const SWAP_FRAME_MS: f64 = 1000.0 / 60.0;

const STEP_MS: f64 = 1000.0 / PULSE_HZ;

/// The pulse's opacity at `now_ms` on the shared clock: a cosine breath, held for each [`PULSE_HZ`] step.
pub fn pulse(now_ms: f64) -> f32 {
    let stepped = (now_ms / STEP_MS).floor() * STEP_MS;
    let phase = (stepped % PULSE_PERIOD_MS) / PULSE_PERIOD_MS;
    let wave = 0.5 - 0.5 * (phase * std::f64::consts::TAU).cos();
    PULSE_LOW + (PULSE_HIGH - PULSE_LOW) * wave as f32
}

/// Ms until the pulse's next step.
pub fn pulse_next(now_ms: f64) -> f64 {
    STEP_MS - now_ms.rem_euclid(STEP_MS)
}

/// One draw of an [`Awaiting`]: how opaque the skeleton and the content are, and the box's height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AwaitFrame {
    pub skeleton: f32,
    pub content: f32,
    pub height: f32,
}

/// A skeleton waiting for its content, then the swap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Awaiting {
    skeleton_h: f32,
    arrived: Option<(f64, f32)>,
    reduced: bool,
}

impl Awaiting {
    /// A skeleton `skeleton_h` points tall.
    pub fn new(skeleton_h: f32) -> Awaiting {
        Awaiting {
            skeleton_h,
            arrived: None,
            reduced: false,
        }
    }

    /// Reduce Motion: the swap lands at once.
    pub fn reduced(mut self, on: bool) -> Awaiting {
        self.reduced = on;
        self
    }

    /// The content arrived at `now_ms`, measured `content_h` points tall (a second arrival changes nothing).
    pub fn arrive(&mut self, now_ms: f64, content_h: f32) {
        self.arrived.get_or_insert((now_ms, content_h));
    }

    /// Whether the content is still on its way.
    pub fn pending(&self) -> bool {
        self.arrived.is_none()
    }

    fn swapped(&self, now_ms: f64) -> f32 {
        match self.arrived {
            None => 0.0,
            Some(_) if self.reduced => 1.0,
            Some((at, _)) => ((now_ms - at) / CROSSFADE_MS).clamp(0.0, 1.0) as f32,
        }
    }

    /// What to draw at `now_ms`.
    pub fn frame(&self, now_ms: f64) -> AwaitFrame {
        let t = self.swapped(now_ms);
        let eased = t * t * (3.0 - 2.0 * t);
        let to = self.arrived.map_or(self.skeleton_h, |(_, h)| h);
        AwaitFrame {
            skeleton: if self.pending() {
                pulse(now_ms)
            } else {
                1.0 - eased
            },
            content: eased,
            height: self.skeleton_h + (to - self.skeleton_h) * eased,
        }
    }

    /// Ms until the next frame: the pulse's step while pending, one a refresh during the swap, none once swapped.
    pub fn next_frame(&self, now_ms: f64) -> Option<f64> {
        if self.pending() {
            return Some(pulse_next(now_ms));
        }
        (self.swapped(now_ms) < 1.0).then_some(SWAP_FRAME_MS)
    }
}

/// A skeleton bar `w` by `h` points in `tone`, at the shared clock's opacity for `now_ms`.
pub fn skeleton(
    id: impl Into<ElementId>,
    w: f32,
    h: f32,
    tone: Rgba,
    now_ms: f64,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(w))
        .h(px(h))
        .rounded(px(h.min(8.0) / 2.0))
        .bg(tone)
        .opacity(pulse(now_ms))
}

/// The box an [`Awaiting`] draws at `now_ms`: the skeleton under the content, crossfading, the height easing.
pub fn awaiting(
    state: &Awaiting,
    now_ms: f64,
    skeleton: impl IntoElement,
    content: Option<AnyElement>,
) -> Div {
    let f = state.frame(now_ms);
    let mut boxed = div().relative().overflow_hidden().h(px(f.height));
    if f.skeleton > 0.0 {
        boxed = boxed.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .opacity(f.skeleton)
                .child(skeleton),
        );
    }
    if let Some(content) = content.filter(|_| f.content > 0.0) {
        boxed = boxed.child(div().opacity(f.content).child(content));
    }
    boxed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_ask::frames_over;

    #[test]
    fn skeletons_breathe_together_on_one_clock() {
        assert_eq!(pulse(1234.0), pulse(1299.0), "one step of 100 ms");
        let levels: Vec<f32> = (0..12).map(|i| pulse(i as f64 * 100.0)).collect();
        let lo = levels.iter().cloned().fold(f32::MAX, f32::min);
        let hi = levels.iter().cloned().fold(f32::MIN, f32::max);
        assert!((lo - PULSE_LOW).abs() < 1e-4, "{lo}");
        assert!((hi - PULSE_HIGH).abs() < 1e-4, "{hi}");
    }

    #[test]
    fn awaiting_asks_ten_frames_a_second_while_pending_and_none_once_replaced() {
        let mut a = Awaiting::new(48.0);
        let pending = frames_over(0.0, 1000.1, |now| a.next_frame(now));
        assert_eq!(pending, 10, "10 a second while pending");
        a.arrive(1000.0, 120.0);
        let swap = frames_over(1000.0, 5000.0, |now| a.next_frame(now));
        assert!(
            (11..=13).contains(&swap),
            "the 200 ms swap at 60 Hz: {swap}"
        );
        assert_eq!(
            frames_over(1200.0, 5000.0, |now| a.next_frame(now)),
            0,
            "0 once replaced"
        );
        let mid = a.frame(1100.0);
        assert!((mid.content - 0.5).abs() < 1e-6 && (mid.skeleton - 0.5).abs() < 1e-6);
        assert!((mid.height - 84.0).abs() < 1e-3, "halfway from 48 to 120");
        assert_eq!(
            a.frame(1300.0),
            AwaitFrame {
                skeleton: 0.0,
                content: 1.0,
                height: 120.0
            }
        );
    }

    #[test]
    fn reduce_motion_swaps_at_once() {
        let mut a = Awaiting::new(48.0).reduced(true);
        a.arrive(10.0, 90.0);
        assert_eq!(a.frame(10.0).content, 1.0);
        assert_eq!(a.next_frame(10.0), None);
    }
}
