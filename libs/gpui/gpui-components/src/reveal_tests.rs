use super::*;
use crate::frame_ask::frames_over;

fn ctx(height: f32, pieces: usize) -> RevealContext {
    RevealContext {
        height,
        pieces,
        ..RevealContext::default()
    }
}

// skullet's `smart`, five fixtures.
#[test]
fn smart_reveals_small_or_few_together_and_the_rest_in_order() {
    assert_eq!(
        plan(&ctx(60.0, 8)),
        RevealPlan::Together {
            delay_ms: 0.0,
            dur_ms: FADE_MS
        },
        "under 72 points"
    );
    assert_eq!(
        plan(&ctx(300.0, 3)),
        RevealPlan::Together {
            delay_ms: 0.0,
            dur_ms: FADE_MS
        },
        "three pieces"
    );
    let RevealPlan::Sequence(starts) = plan(&ctx(300.0, 4)) else {
        panic!("four pieces, 300 points: a sequence");
    };
    assert_eq!(starts, vec![Some(0.0), Some(40.0), Some(80.0), Some(120.0)]);
    let RevealPlan::Sequence(long) = plan(&ctx(700.0, 20)) else {
        panic!("a long list: a sequence");
    };
    assert_eq!(long.len(), 20);
    assert_eq!(long[STAGED_MAX - 1], Some(440.0));
    assert!(
        long[STAGED_MAX..].iter().all(Option::is_none),
        "past 12 land plain"
    );
    assert_eq!(
        plan(&ctx(1300.0, 40)),
        RevealPlan::Crossfade { dur_ms: FADE_MS },
        "over 1.5 screens"
    );
}

#[test]
fn a_skeleton_under_150_ms_is_held_back() {
    assert!(!shows_skeleton(149.0));
    assert!(shows_skeleton(150.0));
    let quick = RevealContext {
        waited_ms: 100.0,
        ..RevealContext::default()
    };
    assert_eq!(plan(&quick), RevealPlan::Instant);
    let slow = RevealContext {
        waited_ms: 600.0,
        ..RevealContext::default()
    };
    assert!(matches!(plan(&slow), RevealPlan::Sequence(_)));
}

#[test]
fn a_refetch_fades_in_120_ms() {
    let c = RevealContext {
        refetch: true,
        ..RevealContext::default()
    };
    assert_eq!(
        plan(&c),
        RevealPlan::Together {
            delay_ms: 0.0,
            dur_ms: 120.0
        }
    );
}

#[test]
fn input_in_the_last_400_ms_means_no_staged_reveal() {
    let typed = |ago| RevealContext {
        input_ago_ms: Some(ago),
        ..RevealContext::default()
    };
    assert!(matches!(plan(&typed(399.0)), RevealPlan::Together { .. }));
    assert!(matches!(plan(&typed(400.0)), RevealPlan::Sequence(_)));
}

#[test]
fn reveals_within_150_ms_share_one_order() {
    assert_eq!(
        group(&[0.0, 90.0, 150.0, 151.0, 260.0, 900.0]),
        vec![0, 0, 0, 1, 1, 2]
    );
    assert_eq!(
        group(&[300.0, 0.0, 100.0]),
        vec![1, 0, 0],
        "by time, not by place"
    );
    assert!(group(&[]).is_empty());
}

#[test]
fn over_one_and_a_half_screens_crossfades() {
    let at = |height| ctx(height, 20);
    assert!(
        matches!(plan(&at(1200.0)), RevealPlan::Sequence(_)),
        "exactly 1.5"
    );
    assert!(matches!(plan(&at(1201.0)), RevealPlan::Crossfade { .. }));
}

#[test]
fn a_wipe_that_drops_frames_is_stalled() {
    assert!(!stalled(&[16.7, 16.7, 33.0, 50.0]));
    assert!(stalled(&[16.7, 51.0]));
}

#[test]
fn reduce_motion_lands_everything_at_once() {
    let c = RevealContext {
        reduced: true,
        ..RevealContext::default()
    };
    assert_eq!(plan(&c), RevealPlan::Instant);
}

#[test]
fn the_shimmer_keeps_its_speed_at_every_width() {
    let s = Shimmer::default();
    assert_eq!(s.band_px(400.0), 100.0);
    assert_eq!(s.band_px(4000.0), BAND_MAX_PX, "capped");
    // The band moves the same points per ms at 640, 1280 and 2560 points.
    for width in [640.0, 1280.0, 2560.0] {
        let a = s.centre(100.0, width);
        let b = s.centre(200.0, width);
        assert!(((b - a) - s.speed() * 100.0).abs() < 1e-3, "{width}");
    }
    assert!(s.period_for(2560.0) > s.period_for(1280.0));
    assert!((s.period_for(REFERENCE_PX) - s.period_ms).abs() < 1e-6);
}

#[test]
fn the_band_peaks_at_085_and_slants() {
    let s = Shimmer::default();
    let width = 1280.0;
    let t = 700.0;
    let centre = s.centre(t, width);
    assert!((s.level(centre, 0.0, t, width) - PEAK).abs() < 1e-5);
    assert_eq!(s.level(centre + s.band_px(width), 0.0, t, width), 0.0);
    // Down the slant the band sits further left: the same level is met at a smaller x.
    let dy = 40.0;
    let dx = dy * SLANT_DEG.to_radians().tan();
    assert!((s.level(centre - dx, dy, t, width) - PEAK).abs() < 1e-4);
    let stops = s.stops(t, width);
    assert_eq!(stops.len(), 12);
    assert!(stops.iter().all(|(_, l)| (0.0..=PEAK).contains(l)));
}

#[test]
fn the_shimmer_asks_frames_only_while_loading() {
    let s = Shimmer::default();
    let loading = frames_over(0.0, 1000.0, |_| s.next_frame(true));
    assert!((29..=30).contains(&loading), "{loading}");
    assert_eq!(frames_over(0.0, 1000.0, |_| s.next_frame(false)), 0);
}
