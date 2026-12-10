//! A window's picture of itself, as the orb's `--capture-at` relies on it: an error (never a panic, never a file) for a
//! window that is not there, and the two scales the window server is asked for. The picture of a live window is a
//! host app's live test (it needs a display).

use super::*;

#[test]
fn a_window_that_is_not_there_has_no_picture_and_writes_nothing() {
    // A folder that exists, so a write would land: the test sees whether one was made.
    let dir = std::env::temp_dir().join(format!("window-picture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temp folder");
    let path = dir.join("none.png");
    for scale in [PictureScale::Best, PictureScale::Nominal] {
        let got = window_picture(u32::MAX, scale, &path);
        assert!(got.is_err(), "{scale:?}: a picture of no window");
        assert!(!path.exists(), "{scale:?}: a file for no window");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_scales_ask_the_window_server_for_its_pixels_or_its_points() {
    // kCGWindowImageBestResolution and kCGWindowImageNominalResolution
    assert_eq!(PictureScale::Best.option_bits(), 1 << 3);
    assert_eq!(PictureScale::Nominal.option_bits(), 1 << 4);
}
