//! The lookup table's indexing, its two samplings and the `.cube` reader's refusals.

use super::*;

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|c| (a[c] - b[c]).abs() < 1e-5)
}

#[test]
fn the_identity_returns_every_grid_point_and_blends_between_them() {
    let lut = Lut::identity(17);
    assert_eq!(lut.table().len(), 17 * 17 * 17);
    for rgb in [[0.0, 0.0, 0.0], [1.0, 0.5, 0.25], [0.1875, 0.75, 1.0]] {
        assert!(close(lut.sample(rgb, Sampling::Trilinear), rgb), "{rgb:?}");
    }
    // Off the grid, trilinear is exact for the identity; nearest lands on the nearest grid point.
    let off = [0.3, 0.61, 0.07];
    assert!(close(lut.sample(off, Sampling::Trilinear), off));
    let near = lut.sample(off, Sampling::Nearest);
    for c in 0..3 {
        assert!((near[c] - off[c]).abs() <= 0.5 / 16.0 + 1e-6, "{near:?}");
        assert!(
            ((near[c] * 16.0).round() - near[c] * 16.0).abs() < 1e-4,
            "on the grid"
        );
    }
}

#[test]
fn red_runs_fastest_and_sources_out_of_range_clamp() {
    let lut = Lut::from_fn(3, |[r, g, b]| [r, g * 10.0, b * 100.0]);
    assert_eq!(lut.table()[1], [0.5, 0.0, 0.0]);
    assert_eq!(lut.table()[3], [0.0, 5.0, 0.0]);
    assert_eq!(lut.table()[9], [0.0, 0.0, 50.0]);
    assert_eq!(
        lut.sample([-1.0, 2.0, f32::NAN], Sampling::Nearest),
        [0.0, 10.0, 0.0]
    );
    assert_eq!(
        lut.sample([1.0, 1.0, 1.0], Sampling::Trilinear),
        [1.0, 10.0, 100.0]
    );
}

#[test]
fn a_cube_round_trips_through_its_text() {
    let lut = Lut::from_fn(5, |[r, g, b]| [r * 0.9 + 0.05, g * g, 1.0 - b]);
    let text = lut.to_cube("round \"trip\"");
    assert!(
        text.starts_with("TITLE \"round 'trip'\"\nLUT_3D_SIZE 5\n"),
        "{text}"
    );
    let back = Lut::parse_cube(&text).expect("its own text reads back");
    assert_eq!(back.side(), 5);
    for (a, b) in back.table().iter().zip(lut.table()) {
        assert!(close(*a, *b), "{a:?} {b:?}");
    }
}

#[test]
fn the_reader_takes_comments_keywords_and_the_default_domain() {
    let mut text = String::from(
        "# a grade\nTITLE \"x\"\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1.0 1.0 1.0\nLUT_3D_SIZE 2\n",
    );
    text.push_str("LUT_3D_INPUT_RANGE 0 1\n");
    for i in 0..8 {
        text.push_str(&format!("{} 0.5 1.25 # row {i}\n", i as f32 / 8.0));
    }
    let lut = Lut::parse_cube(&text).expect("read");
    assert_eq!(
        lut.at(1, 1, 1),
        [7.0 / 8.0, 0.5, 1.25],
        "an extended value is kept"
    );
}

#[test]
fn the_reader_refuses_what_it_cannot_honor() {
    let rows = |n: usize| "0 0 0\n".repeat(n);
    assert_eq!(Lut::parse_cube(&rows(8)), Err(CubeError::NoSize));
    assert_eq!(
        Lut::parse_cube("LUT_1D_SIZE 16\n"),
        Err(CubeError::OneDimensional)
    );
    assert_eq!(
        Lut::parse_cube("LUT_3D_SIZE 1\n0 0 0\n"),
        Err(CubeError::Side(1))
    );
    assert_eq!(
        Lut::parse_cube("LUT_3D_SIZE 66\n"),
        Err(CubeError::Side(66))
    );
    assert_eq!(
        Lut::parse_cube(&format!("DOMAIN_MAX 2 2 2\nLUT_3D_SIZE 2\n{}", rows(8))),
        Err(CubeError::Domain(1))
    );
    assert_eq!(
        Lut::parse_cube(&format!("LUT_3D_SIZE 2\n{}0 nan 0\n", rows(7))),
        Err(CubeError::Line(9))
    );
    assert_eq!(
        Lut::parse_cube(&format!("LUT_3D_SIZE 2\n{}0 1\n", rows(7))),
        Err(CubeError::Line(9))
    );
    assert_eq!(
        Lut::parse_cube(&format!("LUT_3D_SIZE 2\n{}", rows(9))),
        Err(CubeError::Count { want: 8, got: 9 })
    );
    assert_eq!(CubeError::Side(1).to_string(), "side 1 outside 2..=65");
}
