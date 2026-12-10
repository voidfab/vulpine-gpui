//! Auto exposure's rules on the CPU: the eye converges to its target within its bound and then asks for nothing, the
//! clipped mean leaves the outliers out, the shoulder holds highlights, the pyramid's layout and twin.

use super::*;

const DT: f32 = 1.0 / 60.0;

/// Frames at 60 Hz until the eye settles (at most `cap`).
fn frames_to_settle(eye: &mut Eye, x: &Exposure, cap: u32) -> u32 {
    for n in 1..=cap {
        eye.step(x, DT, false);
        if eye.settled(x) {
            return n;
        }
    }
    cap + 1
}

#[test]
fn the_eye_converges_within_its_bound_and_then_asks_for_nothing() {
    let x = Exposure::SCENE;
    let mut eye = Eye::new();
    assert!(
        !eye.settled(&x),
        "nothing measured: the pass still measures"
    );
    // a night: the mean two and a half stops under the key
    eye.measured(x.key_log2 - 2.5);
    let target = eye.target(&x).expect("measured");
    assert!((target - 2.5).abs() < 1e-6);
    let bound = x.settle_bound_s(target);
    assert!(
        bound <= 5.0,
        "a 2.5 EV change settles inside five seconds: {bound}"
    );
    let n = frames_to_settle(&mut eye, &x, 10_000);
    assert!(
        n as f32 <= (bound * 60.0).ceil() + 1.0,
        "settled in {n} frames, bound {bound} s"
    );
    assert_eq!(eye.ev(), target, "settled means at the target, exactly");
    // then it holds: the same exposure, frame after frame, and nothing asked
    for _ in 0..600 {
        assert_eq!(eye.step(&x, DT, false), target);
        assert!(eye.settled(&x));
    }
}

#[test]
fn the_eye_moves_smoothly_and_never_overshoots() {
    let x = Exposure::SCENE;
    let mut eye = Eye::new();
    eye.measured(x.key_log2 - 2.0);
    let mut last = eye.ev();
    for _ in 0..30 {
        let ev = eye.step(&x, DT, false);
        assert!(
            ev >= last && ev <= 2.0,
            "monotone toward 2 EV: {last} then {ev}"
        );
        assert!(
            ev - last < 0.1,
            "no frame jumps a tenth of a stop: {last} then {ev}"
        );
        last = ev;
    }
    assert!(
        last > 0.3 && last < 1.9,
        "half a second in, well on the way: {last}"
    );
}

#[test]
fn bright_then_dark_then_bright_each_settles() {
    let x = Exposure::SCENE;
    let mut eye = Eye::new();
    for mean in [x.key_log2 + 1.0, x.key_log2 - 2.0, x.key_log2 + 0.5] {
        eye.measured(mean);
        let n = frames_to_settle(&mut eye, &x, 10_000);
        assert!(n <= 400, "{mean}: {n} frames");
        assert_eq!(eye.ev(), x.target(mean));
    }
}

#[test]
fn a_brighter_picture_is_stopped_down_faster_than_a_darker_one_is_opened_up() {
    let x = Exposure::SCENE;
    let (mut up, mut down) = (Eye::new(), Eye::new());
    up.measured(x.key_log2);
    down.measured(x.key_log2 - 2.0);
    up.step(&x, DT, true);
    down.step(&x, DT, true);
    // the night opens up by two stops; the day after the night stops down by two
    up.measured(x.key_log2 - 2.0);
    down.measured(x.key_log2);
    let opened = frames_to_settle(&mut up, &x, 10_000);
    let stopped = frames_to_settle(&mut down, &x, 10_000);
    assert!(
        stopped * 3 < opened * 2,
        "stopping down {stopped} frames, opening up {opened}"
    );
    assert_eq!((up.ev(), down.ev()), (2.0, 0.0));
}

#[test]
fn reduce_motion_goes_straight_to_the_target() {
    let x = Exposure::SCENE;
    let mut eye = Eye::new();
    eye.measured(x.key_log2 - 1.5);
    assert_eq!(eye.step(&x, DT, true), 1.5);
    assert!(eye.settled(&x));
}

#[test]
fn a_frame_gap_is_held_to_the_longest_step() {
    let x = Exposure::SCENE;
    let (mut a, mut b) = (Eye::new(), Eye::new());
    a.measured(x.key_log2 - 3.0);
    b.measured(x.key_log2 - 3.0);
    a.step(&x, 5.0, false);
    b.step(&x, MAX_DT, false);
    assert_eq!(a, b, "a stall does not leap");
}

#[test]
fn the_target_goes_a_share_of_the_way_within_its_range() {
    let x = Exposure {
        strength: 0.5,
        down: 1.0,
        up: 1.5,
        ..Exposure::SCENE
    };
    assert_eq!(x.target(x.key_log2), 0.0);
    assert!((x.target(x.key_log2 - 2.0) - 1.0).abs() < 1e-6);
    assert_eq!(
        x.target(x.key_log2 - 8.0),
        1.5,
        "held to the most it brightens"
    );
    assert_eq!(x.target(x.key_log2 + 8.0), -1.0, "and the most it darkens");
    assert_eq!(x.target(f32::NAN), 0.0);
}

#[test]
fn the_clipped_mean_leaves_the_outliers_out() {
    let mut bins = vec![0u32; BINS];
    bins[64] = 800;
    bins[0] = 100;
    bins[BINS - 1] = 100;
    let mid = MIN_LOG2 + (64.5 / BINS as f32) * (MAX_LOG2 - MIN_LOG2);
    let mean = clipped_mean_log2(&bins, 0.1, 0.1).expect("a mean");
    assert!((mean - mid).abs() < 1e-5, "{mean} vs {mid}");
    let raw = clipped_mean_log2(&bins, 0.0, 0.0).expect("a mean");
    assert!(
        (raw - mid).abs() < 0.05,
        "symmetric outliers, unclipped: {raw}"
    );
    // a bright outlier alone pulls an unclipped mean up, and a clipped one not at all
    bins[0] = 0;
    bins[64] = 900;
    let pulled = clipped_mean_log2(&bins, 0.0, 0.0).expect("a mean");
    let clipped = clipped_mean_log2(&bins, 0.1, 0.1).expect("a mean");
    assert!(pulled > mid + 0.5, "{pulled} vs {mid}");
    assert!((clipped - mid).abs() < 1e-5);
    assert_eq!(clipped_mean_log2(&[0; BINS], 0.1, 0.1), None);
}

#[test]
fn bins_cover_the_range() {
    assert_eq!(bin(MIN_LOG2 - 10.0), 0);
    assert_eq!(bin(MAX_LOG2 + 10.0), BINS - 1);
    assert_eq!(bin(f32::NEG_INFINITY), 0);
    assert_eq!(bin((MIN_LOG2 + MAX_LOG2) * 0.5), BINS / 2);
    assert_eq!(weight(0, 0, 5, 5, false), 256);
    assert!(weight(2, 2, 5, 5, true) > weight(0, 0, 5, 5, true));
}

#[test]
fn the_transfer_round_trips_and_keeps_its_sign() {
    for c in [-1.2f32, -0.5, 0.0, 0.01, 0.04, 0.2, 0.5, 0.9, 1.0, 1.3] {
        assert!((encode(decode(c)) - c).abs() < 1e-5, "{c}");
    }
    assert!(decode(-0.5) < 0.0);
}

#[test]
fn exposure_scales_and_the_shoulder_holds_highlights() {
    let px = [0.4, 0.5, 0.6];
    let same = expose(px, 1.0, 0.8, false);
    for (a, b) in same.iter().zip(px) {
        assert!((a - b).abs() < 1e-5, "gain 1 is the picture");
    }
    // darkening is a plain scale in linear light
    let dark = expose(px, 0.5, 0.8, false);
    let ratio = luminance(dark.map(decode)) / luminance(px.map(decode));
    assert!((ratio - 0.5).abs() < 1e-4);
    // brightening: luminance keeps its order and a lifted highlight stays at or under white
    let mut last = 0.0;
    for i in 0..=100 {
        let v = i as f32 / 100.0;
        let out = luminance(expose([v; 3], 4.0, 0.8, false).map(decode));
        assert!(out >= last - 1e-6, "monotone at {v}");
        assert!(out <= 1.0 + 1e-5, "under white at {v}: {out}");
        last = out;
    }
    // a dark pixel is lifted by the full gain; the hue of a coloured one is kept
    let lifted = expose([0.1, 0.05, 0.02], 2.0, 0.8, true);
    assert!((lifted[0] - 0.2).abs() < 1e-6 && (lifted[2] - 0.04).abs() < 1e-6);
    let hot = expose([0.9, 0.6, 0.3], 3.0, 0.8, true);
    assert!(
        (hot[0] / hot[2] - 3.0).abs() < 1e-4,
        "hue kept under the shoulder"
    );
}

#[test]
fn the_layout_tiles_the_picture() {
    let l = Layout::new((836, 528)).expect("a layout");
    assert_eq!(l.levels, 10);
    assert_eq!(l.groups, (14, 9));
    assert_eq!(l.mip(1), (0, 418, 264));
    assert_eq!(l.mip(6), (l.mip(6).0, 14, 9), "level 6 is one value a tile");
    assert_eq!((l.mip(10).1, l.mip(10).2), (1, 1));
    assert_eq!(l.hist_level, 3);
    assert_eq!((l.mip(3).1, l.mip(3).2), (105, 66));
    let one = Layout::new((1, 1)).expect("a layout");
    assert_eq!((one.levels, one.floats), (1, 1));
    assert!(Layout::new((0, 4)).is_none());
    assert!(Layout::new((MAX_SIDE + 1, 4)).is_none());
}

#[test]
fn the_pyramid_twin_averages_down_to_the_mean() {
    // a flat picture is flat at every level
    let l = Layout::new((300, 130)).expect("a layout");
    let flat = pyramid(&l, &vec![-3.0; 300 * 130]);
    assert!(flat.iter().all(|&v| (v + 3.0).abs() < 1e-6));
    // a 128 x 128 picture, left half -4 and right half -2: every tile is whole, so the top is the exact mean
    let l = Layout::new((128, 128)).expect("a layout");
    let half: Vec<f32> = (0..128 * 128)
        .map(|i| if i % 128 < 64 { -4.0 } else { -2.0 })
        .collect();
    let p = pyramid(&l, &half);
    assert!((l.top(&p) + 3.0).abs() < 1e-6);
    let (off, w, _) = l.mip(6);
    assert_eq!(w, 2);
    assert_eq!(&p[off as usize..off as usize + 2], &[-4.0, -2.0]);
}

#[test]
fn the_kernels_parse_and_validate() {
    for (name, src) in [
        ("spd", crate::wgsl::SPD),
        ("exposure", crate::wgsl::EXPOSURE),
    ] {
        let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{name}: {e}"));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
    // the shaders' constants are the rules'
    for src in [crate::wgsl::SPD, crate::wgsl::EXPOSURE] {
        assert!(src.contains(&format!("const MIN_LOG2: f32 = {MIN_LOG2:.1};")));
    }
    assert!(crate::wgsl::EXPOSURE.contains(&format!("const MAX_LOG2: f32 = {MAX_LOG2:.1};")));
    assert!(crate::wgsl::EXPOSURE.contains(&format!("const BINS: u32 = {BINS}u;")));
}

/// A deterministic log2 luminance per pixel, -8 to 0.
fn values(n: usize, seed: u32) -> Vec<f32> {
    (0..n as u32)
        .map(|i| {
            let mut x = i.wrapping_mul(2_654_435_761) ^ seed.wrapping_mul(40_503);
            x ^= x >> 15;
            x = x.wrapping_mul(2_246_822_519);
            -8.0 * (x >> 8) as f32 / (1u32 << 24) as f32
        })
        .collect()
}

/// A picture whose sides are not whole tiles is averaged over its real pixels only. Every level's cell is the
/// mean of the pixels it covers, and the top is the picture's mean (an edge pixel replicated across a partial tile
/// would weigh it more).
#[test]
fn partial_tiles_weigh_by_their_real_pixels() {
    for (n, size) in [(65u32, 1u32), (418, 264), (100, 70), (130, 3)]
        .into_iter()
        .enumerate()
    {
        let (w, h) = size;
        let lum = values((w * h) as usize, n as u32);
        let l = Layout::new(size).expect("a layout");
        let p = pyramid(&l, &lum);
        let exact = lum.iter().map(|&v| f64::from(v)).sum::<f64>() / f64::from(w * h);
        assert!(
            (f64::from(l.top(&p)) - exact).abs() < 1e-4,
            "{size:?}: top {} mean {exact}",
            l.top(&p)
        );
        // level 1's last cell across covers the last one or two columns of the first two rows
        let (off, mw, _) = l.mip(1);
        let x0 = 2 * (mw - 1);
        let cols: Vec<u32> = (x0..(x0 + 2).min(w)).collect();
        let rows: Vec<u32> = (0..2.min(h)).collect();
        let mut sum = 0.0f64;
        for &y in &rows {
            for &x in &cols {
                sum += f64::from(lum[(y * w + x) as usize]);
            }
        }
        let cell = sum / (cols.len() * rows.len()) as f64;
        let got = f64::from(p[(off + mw - 1) as usize]);
        assert!(
            (got - cell).abs() < 1e-5,
            "{size:?}: edge cell {got} vs {cell}"
        );
    }
}

/// A NaN (or infinite) pixel is left out of the measure: its log2 luminance is NaN, the pyramid averages the
/// other pixels, every level stays finite, and a histogram cell that is not finite is not counted.
#[test]
fn a_nan_pixel_is_left_out() {
    assert!(log_lum([f32::NAN, 0.5, 0.5], false).is_nan());
    assert!(log_lum([f32::INFINITY, 0.5, 0.5], true).is_nan());
    let size = (130u32, 70u32);
    let mut lum = values((size.0 * size.1) as usize, 9);
    let l = Layout::new(size).expect("a layout");
    let clean = pyramid(&l, &lum);
    let others =
        lum.iter().skip(1).map(|&v| f64::from(v)).sum::<f64>() / f64::from(size.0 * size.1 - 1);
    lum[0] = f32::NAN;
    let p = pyramid(&l, &lum);
    assert!(p.iter().all(|v| v.is_finite()), "every level finite");
    assert!(
        (f64::from(l.top(&p)) - others).abs() < 1e-4,
        "{} vs {others}",
        l.top(&p)
    );
    assert_ne!(l.top(&p), l.top(&clean));
    let mut bad = p.clone();
    let (off, _, _) = l.mip(l.hist_level);
    bad[off as usize] = f32::NAN;
    let counted: u32 = histogram(&l, &bad, false).iter().sum();
    let all: u32 = histogram(&l, &p, false).iter().sum();
    assert_eq!(counted, all - 256, "the NaN cell is not counted");
}

/// A reader that never answers (a GPU that does not finish) is waited on once; after that no frame waits and
/// the pass may rest at once, until a measure comes back.
#[test]
fn a_reader_that_never_answers_is_waited_on_once() {
    let x = Exposure::SCENE;
    let mut eye = Eye::new();
    let mut patience = Patience::default();
    let (mut waits, mut rested_at) = (0, None);
    for frame in 0..20 {
        let fresh = eye.mean().is_none();
        // the silent reader: every slot is still in flight, no wait is answered
        let in_flight = true;
        if patience.should_wait(fresh, false, frame < 3) {
            waits += 1;
            patience.waited(false);
        }
        eye.step(&x, DT, fresh);
        if rested_at.is_none() && patience.may_rest(eye.settled(&x), in_flight) {
            rested_at = Some(frame);
        }
    }
    assert_eq!(waits, 1, "one wait, then none");
    assert_eq!(rested_at, Some(0), "it rests on the exposure it has");
    assert!(patience.stalled());
    // a measure comes back: the pass waits again when it would rest, and rests only settled
    patience.answered();
    assert!(!patience.stalled());
    assert!(patience.should_wait(false, true, true));
    assert!(!patience.may_rest(false, false));
    assert!(patience.may_rest(true, false));
}
