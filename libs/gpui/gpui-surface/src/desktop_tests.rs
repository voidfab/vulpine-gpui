use super::desktop::*;

#[test]
fn desktop_spends_nothing_under_cover_or_at_rest() {
    for bits in 0..64 {
        let state = DesktopExposure {
            covered: bits & 1 != 0,
            locked: bits & 2 != 0,
            fullscreen: bits & 4 != 0,
            battery: bits & 8 != 0,
            idle: bits & 16 != 0,
            reduce_motion: bits & 32 != 0,
        };
        assert_eq!(state.suspend(), bits != 0);
    }
}

#[test]
fn desktop_never_competes_with_finder() {
    // CGWindowLevelForKey: desktop picture, then wallpaper, then Finder.
    assert!(std::hint::black_box(PIN_LEVEL) > -2_147_483_623);
    assert_eq!(PIN_LEVEL + 1, -2_147_483_603);
}
