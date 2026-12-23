//! A still frame settles 32 ms after its last change; a 300 ms fade under an unchanged layout settles by the
//! quiet layout at 160 ms (and by the frame rule alone 32 ms after its last frame); a frame or layout that keeps
//! changing never settles; the strided hash sees a sampled pixel and the size.

use image::{Rgba, RgbaImage};

use std::time::Duration;

use super::*;

/// Ticks `n` frames of `frame(i)` / `layout(i)` at 60 Hz; the tick (1-based) each verdict came on.
fn run(
    tracker: &mut SettleTracker,
    n: usize,
    frame: impl Fn(usize) -> u64,
    layout: impl Fn(usize) -> u64,
) -> Option<(usize, Settled)> {
    (1..=n).find_map(|i| tracker.tick(FRAME, frame(i), layout(i)).map(|s| (i, s)))
}

#[test]
fn a_still_frame_settles_once_32_ms_pass_with_no_new_hash() {
    let mut tracker = SettleTracker::new();
    // Tick 1 (16.7 ms) is the first sight; 33.3 ms later, at tick 3, the quiet is past 32 ms.
    assert_eq!(
        run(&mut tracker, 10, |_| 7, |_| 1),
        Some((3, Settled::Still))
    );
    assert!(tracker.elapsed() >= QUIET + FRAME);
}

#[test]
fn a_300_ms_fade_settles_by_its_quiet_layout_or_by_its_last_frame() {
    // The fade draws a new frame every tick for 300 ms (18 ticks), then rests; its layout never changes.
    let fade = |i: usize| if i <= 18 { i as u64 } else { 18 };
    let mut both = SettleTracker::new();
    let (tick, why) = run(&mut both, 60, fade, |_| 1).expect("settles");
    assert_eq!(why, Settled::Layout);
    // 160 ms of quiet layout after the first sight at 16.7 ms: tick 11 (183.3 ms).
    assert_eq!(tick, 11);
    let mut frames = SettleTracker::frames_only();
    assert_eq!(
        run(&mut frames, 60, fade, |_| 1),
        Some((20, Settled::Still))
    );
}

#[test]
fn a_frame_and_a_layout_that_keep_changing_never_settle_and_a_change_restarts_the_quiet() {
    let mut busy = SettleTracker::new();
    let ticks = (CEILING.as_nanos() / FRAME.as_nanos()) as usize;
    assert_eq!(run(&mut busy, ticks, |i| i as u64, |i| i as u64), None);
    // Still for two ticks, a new frame at tick 3: the quiet starts again and ends at tick 5.
    let mut again = SettleTracker::new();
    assert_eq!(
        run(&mut again, 10, |i| u64::from(i >= 3), |_| 1),
        Some((5, Settled::Still))
    );
}

#[test]
fn the_frame_hash_reads_the_size_and_every_sixteenth_pixel() {
    let a = RgbaImage::from_pixel(32, 8, Rgba([1, 2, 3, 255]));
    assert_eq!(frame_hash(&a), frame_hash(&a.clone()));
    let mut sampled = a.clone();
    sampled.put_pixel(16, 0, Rgba([9, 2, 3, 255]));
    assert_ne!(frame_hash(&a), frame_hash(&sampled), "pixel 16 is read");
    let mut skipped = a.clone();
    skipped.put_pixel(1, 0, Rgba([9, 2, 3, 255]));
    assert_eq!(frame_hash(&a), frame_hash(&skipped), "pixel 1 is not");
    let wide = RgbaImage::from_pixel(64, 4, Rgba([1, 2, 3, 255]));
    assert_ne!(
        frame_hash(&a),
        frame_hash(&wide),
        "the same pixels in another size"
    );
    assert_ne!(layout_hash("a", 3), layout_hash("a", 4));
    assert_ne!(layout_hash("a", 3), layout_hash("b", 3));
}

/// The settle rule's three cases, on the tracker's own clock: a tick `ms` after the last.
fn at(tracker: &mut SettleTracker, ms: u64, frame: u64, layout: u64) -> Option<Settled> {
    tracker.tick(Duration::from_millis(ms), frame, layout)
}

#[test]
fn still_pixels_settle_at_32ms_not_before() {
    let mut s = SettleTracker::new();
    assert_eq!(at(&mut s, 0, 1, 2), None);
    assert_eq!(at(&mut s, 31, 1, 2), None);
    assert_eq!(at(&mut s, 1, 1, 2), Some(Settled::Still));
}

#[test]
fn animating_pixels_with_stable_layout_do_not_stall_a_gate() {
    let mut s = SettleTracker::new();
    assert_eq!(at(&mut s, 0, 0, 2), None);
    for i in 1..10 {
        assert_eq!(at(&mut s, 16, i, 2), None);
    }
    assert_eq!(at(&mut s, 16, 10, 2), Some(Settled::Layout));
}

#[test]
fn layout_change_resets_both_clocks() {
    let mut s = SettleTracker::new();
    at(&mut s, 10, 1, 2);
    assert_eq!(at(&mut s, 170, 1, 3), None);
    assert_eq!(at(&mut s, 11, 1, 3), None);
    assert_eq!(at(&mut s, 21, 1, 3), Some(Settled::Still));
}
