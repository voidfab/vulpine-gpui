use super::*;

fn tone(hz: f32, count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| 0.6 * (std::f32::consts::TAU * hz * i as f32 / 48000.).sin())
        .collect()
}

#[test]
fn spectrum_no_viewer_no_push_and_reopening_discards_the_old_turn() {
    let (mut output, mut input) = spectrum_tap(8);
    assert_eq!(input.poll_ms(), 1000);
    assert_eq!(output.push(&[0.7; 10]), 0);
    let first = input.watch();
    let second = input.watch();
    assert_eq!(input.poll_ms(), 33);
    assert_eq!(output.push(&[0.6; 10]), 8);
    drop(first);
    assert_eq!(input.drain(&mut [0.; 4]), 4);
    assert_eq!(output.push(&[0.5; 4]), 4);
    drop(second);
    assert_eq!(output.push(&[0.9; 100]), 0);
    let _next = input.watch();
    let mut block = [0.; 8];
    assert_eq!(input.drain(&mut block), 0);
    assert_eq!(output.push(&[0.1, 0.2]), 2);
    assert_eq!(input.drain(&mut block), 2);
    assert_eq!(&block[..2], &[0.1, 0.2]);
}

#[test]
fn spectrum_peak_tracks_1khz_and_smoothing_uses_the_audio_clock() {
    let clip = tone(1000., 48000);
    let mut analyzer = Analyzer::new(48000);
    let curve = analyzer.push(&clip);
    let at = curve
        .db
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .unwrap()
        .0;
    assert!((analyzer.hz(at) - 1000.).abs() < 22.);
    assert!(curve.db[at] > -9. && curve.db[at] < -3.);
    for chunk in [1, 127, 800, 1024, 2048, 6400] {
        let mut other = Analyzer::new(48000);
        for samples in clip.chunks(chunk) {
            other.push(samples);
        }
        assert_eq!(curve.db, other.push(&[]).db);
    }
}

#[test]
fn spectrum_clock_parks_coasts_and_releases_a_clipped_peak() {
    let (mut output, input) = spectrum_tap(TAP_CAPACITY);
    let mut monitor = Monitor::new(input, 48000);
    assert!(monitor.tick(0).is_none());
    let viewer = monitor.watch();
    let tone = tone(1000., 8192);
    output.push(&tone);
    output.push(&[1.25]);
    let first = monitor.tick(10).unwrap();
    assert!(first.clipping);
    assert!((first.peak_db - 20. * 1.25_f32.log10()).abs() < 0.001);
    assert!(monitor.tick(42).is_none());
    let coast = monitor.tick(43).unwrap();
    assert_eq!(first.db, coast.db);
    let fading = monitor.tick(400).unwrap();
    assert!(fading.clipping);
    assert!(fading.db.iter().zip(&coast.db).any(|(a, b)| a < b));
    assert!(!monitor.tick(1010).unwrap().clipping);
    drop(viewer);
    assert!(monitor.tick(1100).is_none());
    assert_eq!(monitor.poll_ms(), 1000);
    let _next = monitor.watch();
    assert!(monitor.tick(1101).is_none(), "no stale spectrum");
}

#[test]
fn spectrum_coast_depends_on_the_gap_not_the_number_of_draws() {
    let play = |ticks: &[u64]| {
        let (mut tx, rx) = spectrum_tap(TAP_CAPACITY);
        let mut monitor = Monitor::new(rx, 48000);
        let _view = monitor.watch();
        tx.push(&tone(1000., 16384));
        let mut curve = monitor.tick(0).unwrap();
        for &t in ticks {
            curve = monitor.tick(t).unwrap();
        }
        assert!(monitor.tick(5000).unwrap().db.iter().all(|x| *x == FLOOR));
        assert!(monitor.tick(5100).is_none());
        curve
    };
    let dense = play(&[33, 66, 99, 300, 350, 400, 500, 600]);
    let sparse = play(&[600]);
    for (a, b) in dense.db.iter().zip(sparse.db) {
        assert!((a - b).abs() < 0.0001);
    }
}

#[test]
fn spectrum_ignores_bad_samples_and_does_not_invent_ultrasonic_levels() {
    let mut a = Analyzer::new(24000);
    let mut clip = tone(2000., 32768);
    clip[0] = f32::NAN;
    clip[1] = f32::INFINITY;
    clip[2] = 1.12;
    let curve = a.push(&clip);
    assert!(!curve.clipping);
    for (i, db) in curve.db.iter().enumerate() {
        assert!(db.is_finite());
        if a.hz(i) > 12000. {
            assert_eq!(*db, FLOOR);
        }
    }
}
