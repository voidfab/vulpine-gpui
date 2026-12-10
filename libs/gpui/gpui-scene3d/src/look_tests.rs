//! The PS1 look's snap and rung.

use super::*;

#[test]
fn the_snap_quantizes_clip_space_positions_to_the_grid() {
    let grid = [320.0, 240.0];
    // a point a third of a cell right of a grid line comes back onto it, at any depth
    for w in [0.5_f32, 1.0, 7.0] {
        let cell = 2.0 / 320.0;
        let x = (10.0 * cell + cell / 3.0) * w;
        let y = (-4.0 * (2.0 / 240.0) - 0.2 * (2.0 / 240.0)) * w;
        let snapped = psx_snap([x, y, 0.3 * w, w], grid);
        assert!((snapped[0] / w - 10.0 * cell).abs() < 1e-5, "x {snapped:?}");
        assert!(
            (snapped[1] / w - -4.0 * (2.0 / 240.0)).abs() < 1e-5,
            "y {snapped:?}"
        );
        assert_eq!((snapped[2], snapped[3]), (0.3 * w, w), "depth and w stay");
        // every snapped point sits on the grid, and snapping it again moves nothing
        for (i, s) in [(0usize, 160.0_f32), (1, 120.0)] {
            let cells = snapped[i] / w * s;
            assert!((cells - cells.round()).abs() < 1e-3, "{cells}");
        }
        assert_eq!(psx_snap(snapped, grid), snapped);
    }
}

#[test]
fn a_coarser_grid_moves_points_further_and_no_grid_moves_nothing() {
    let p = [0.123, -0.456, 0.5, 1.0];
    let moved = |g: [f32; 2]| {
        let s = psx_snap(p, g);
        (s[0] - p[0]).abs().max((s[1] - p[1]).abs())
    };
    assert!(moved([80.0, 80.0]) >= moved([160.0, 160.0]));
    assert!(
        moved([160.0, 160.0]) <= 1.0 / 160.0 + 1e-6,
        "within half a cell"
    );
    assert_eq!(psx_snap(p, [0.0, 0.0]), p);
    // behind the eye nothing moves (a w of 0 would divide by zero)
    assert_eq!(
        psx_snap([0.3, 0.2, 0.1, 0.0], [160.0, 160.0]),
        [0.3, 0.2, 0.1, 0.0]
    );
    assert_eq!(
        psx_snap([0.3, 0.2, 0.1, -1.0], [160.0, 160.0]),
        [0.3, 0.2, 0.1, -1.0]
    );
}

#[test]
fn the_grid_follows_the_aspect_and_off_has_no_cells() {
    assert_eq!(Psx::snapped(Some(160.0)).grid(4.0 / 3.0), [213.0, 160.0]);
    assert_eq!(Psx::snapped(Some(80.0)).grid(1.0), [80.0, 80.0]);
    assert_eq!(Psx::snapped(None).grid(1.5), [0.0, 0.0]);
    assert_eq!(Psx::default().grid(f32::NAN), [0.0, 0.0]);
    assert_eq!(SNAPS, [None, Some(160.0), Some(80.0)]);
}

#[test]
fn the_rung_divides_the_drawable_by_a_whole_number_to_240_rows_or_under() {
    let psx = Psx::default();
    assert_eq!(psx.canvas((640, 480)), (320, 240));
    assert_eq!(psx.canvas((1280, 960)), (320, 240));
    // a 2x window 352 px tall: half its size, 176 rows
    assert_eq!(psx.canvas((704, 352)), (352, 176));
    // a tall window: the least divisor that brings it under 240
    assert_eq!(psx.canvas((1920, 1080)), (384, 216));
    // already short: its own canvas
    assert_eq!(psx.canvas((200, 120)), (200, 120));
    assert_eq!(psx.canvas((0, 0)), (1, 1));
    for size in [(333, 777), (1000, 241), (64, 4000)] {
        let (cw, ch) = psx.canvas(size);
        assert!(ch <= 240 && cw >= 1 && ch >= 1, "{size:?}");
        let k = size.1 / ch;
        assert!(
            cw * k <= size.0 && ch * k <= size.1,
            "a whole scale fits {size:?}"
        );
    }
}

#[test]
fn the_wgsl_twin_states_the_same_rule() {
    // the shader's text holds the CPU rule's steps (rounding half up, w kept): the Field's GPU test holds the pixels
    for step in [
        "floor(clip.xy / clip.w * s + vec2f(0.5)) / s",
        "clip.w > 0.0",
        "vec4f(ndc * clip.w, clip.z, clip.w)",
    ] {
        assert!(PSX_SNAP_WGSL.contains(step), "{step}");
    }
}
