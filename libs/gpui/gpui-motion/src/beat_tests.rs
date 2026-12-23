use super::*;

/// A display frame at `hz`, in whole nanoseconds.
fn frame(hz: u32) -> Duration {
    Duration::from_nanos(1_000_000_000 / u64::from(hz))
}

/// The display frames (1-based) on which the rule draws, over `n` frames at `hz`.
fn draws(hz: u32, n: usize) -> Vec<usize> {
    let mut since = Duration::ZERO;
    let mut out = Vec::new();
    for i in 1..=n {
        since += frame(hz);
        if next_frame(since, frame(hz), PERIOD, 1) == FrameCall::Draw {
            out.push(i);
            since = Duration::ZERO;
        }
    }
    out
}

#[test]
fn the_ring_draws_every_4th_frame_at_120_hz_and_every_2nd_at_60() {
    assert_eq!(draws(120, 16), [4, 8, 12, 16]);
    assert_eq!(draws(60, 8), [2, 4, 6, 8]);
    // 30 a second at either rate: one second of frames draws 30 rings.
    assert_eq!(draws(120, 120).len(), 30);
    assert_eq!(draws(60, 60).len(), 30);
}

#[test]
fn with_no_ring_live_it_rests_at_once() {
    assert_eq!(
        next_frame(PERIOD * 4, frame(120), PERIOD, 0),
        FrameCall::Rest
    );
}

#[test]
fn a_beat_draws_on_display_frames_and_rests_when_the_repaint_drew_no_ring() {
    let t0 = Instant::now();
    let at = |i: u32| t0 + frame(120) * i;
    let beat = Metronome::new();
    beat.drawing(at(0));
    let mut got = Vec::new();
    for i in 1..=8 {
        let next = beat.tick(at(i), 1);
        // Each Draw's repaint paints the ring, but the 8th's: the ring has scrolled away by then.
        if next == FrameCall::Draw && i < 8 {
            beat.drawing(at(i));
        }
        got.push(next);
    }
    use FrameCall::{Draw, Wait};
    assert_eq!(got, [Wait, Wait, Wait, Draw, Wait, Wait, Wait, Draw]);
    // The repaint after the 8th frame's Draw drew no ring: the beat rests and asks nothing.
    assert_eq!(beat.tick(at(9), 1), FrameCall::Rest);
    assert_eq!(beat.tick(at(10), 1), FrameCall::Rest);
    // Shown again: it waits a frame to learn the display's pace, then keeps its beat.
    beat.drawing(at(11));
    assert_eq!(beat.tick(at(12), 1), FrameCall::Wait);
    assert_eq!(beat.tick(at(13), 0), FrameCall::Rest, "no ring live");
}
