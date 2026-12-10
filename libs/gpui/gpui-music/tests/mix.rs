//! mix: the stereo bus (the WAV writer is vulpine-gpui-audio-io's, tested there).
use vulpine_gpui_music::mix::{pan_gains, Stereo};

#[test]
fn pan_is_equal_power() {
    let (l, r) = pan_gains(0.0);
    assert!((l - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6 && (l - r).abs() < 1e-6);
    assert_eq!(pan_gains(-1.0), (1.0, 0.0));
    let (l, r) = pan_gains(1.0);
    assert!(l.abs() < 1e-6 && (r - 1.0).abs() < 1e-6);
}

#[test]
fn stereo_bus_adds_at_an_offset_and_grows() {
    let mut s = Stereo::new(48_000, 4);
    s.add(2, &[1.0, 1.0, 1.0], 0.5, -1.0);
    assert_eq!(s.frames(), 5);
    assert_eq!(s.left, vec![0.0, 0.0, 0.5, 0.5, 0.5]);
    assert_eq!(s.right, vec![0.0; 5]);
    assert_eq!(s.peak(), 0.5);
    let joined = Stereo::concat(&[&s, &s], 1.0 / 48_000.0 * 3.0);
    assert_eq!(joined.frames(), 5 + 3 + 5);
}
