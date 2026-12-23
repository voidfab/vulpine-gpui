use super::*;

#[test]
fn every_state_has_its_own_ink_and_rest_is_the_quiet_one() {
    let ink = StateInk::night();
    let lit: Vec<Rgba> = TileState::ALL
        .into_iter()
        .filter(|s| *s != TileState::Rest)
        .map(|s| ink.of(s))
        .collect();
    let distinct: std::collections::HashSet<_> = lit
        .iter()
        .map(|c| {
            (
                (c.r * 255.0) as u8,
                (c.g * 255.0) as u8,
                (c.b * 255.0) as u8,
            )
        })
        .collect();
    // Done and asking share the green (the ring and the face tell them apart); the rest are their own.
    assert_eq!(distinct.len(), 6, "{distinct:?}");
    let chroma = |c: Rgba| c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
    assert!(
        lit.iter().all(|c| chroma(*c) > chroma(ink.rest) + 0.2),
        "rest is the grey one"
    );
}

#[test]
fn the_face_fits_inside_the_tile_at_both_sizes() {
    for (w, h) in [TILE, SMALL_TILE] {
        let cell = face_cell(w, h);
        assert!(cell * (GRID.0 as f32 + 0.5) <= w - 2.0 * h * SIDE_PAD + 1e-3);
        assert!(cell * GRID.1 as f32 <= h - 2.0 * h * FACE_PAD + 1e-3);
    }
    // A small tile's dot still covers two device pixels at 2x.
    assert!(face_cell(SMALL_TILE.0, SMALL_TILE.1) * DOT_FILL >= 1.0);
}

#[test]
fn a_scan_steps_whole_cells_and_wraps_and_a_squint_drops_the_outer_rows() {
    let at_home = settled(TileState::Working);
    let home = lit_cells(&at_home);
    assert_eq!(home.len(), glyph(DotFace::Eyes).len(), "the eyes, whole");
    let mut moved = at_home;
    moved.shift = 2.4;
    let cells = lit_cells(&moved);
    assert!(cells.iter().all(|&(c, _)| (0..GRID.0 as i32).contains(&c)));
    let left = |cells: &[(i32, u8)]| cells.iter().map(|c| c.0).min().unwrap();
    assert_eq!(left(&cells), left(&home) + 2, "two whole cells over");
    // Half a scan along, the eyes are split across both edges (one copy leaving, the next arriving).
    moved.shift = vulpine_gpui_motion::state_face::scan_span() / 2.0 - 3.0;
    let split = lit_cells(&moved);
    assert!(split.iter().any(|c| c.0 < 4) && split.iter().any(|c| c.0 > 18));
    let narrow = settled(TileState::Leaving);
    let rows: std::collections::BTreeSet<u8> = lit_cells(&narrow).iter().map(|c| c.1).collect();
    assert_eq!(
        rows.into_iter().collect::<Vec<_>>(),
        [3, 4, 5],
        "narrowed eyes"
    );
}

#[test]
fn the_cursor_is_lit_only_while_the_pose_says_so() {
    let mut asking = settled(TileState::AsksYou);
    let with = lit_cells(&asking).len();
    asking.cursor = false;
    assert_eq!(with - lit_cells(&asking).len(), cursor().len());
}

#[test]
fn a_light_runs_round_the_edge_and_comes_home() {
    let rect = (10.0, 20.0, 100.0, 50.0);
    let r = 10.0;
    let start = round_point(rect, r, 0.0);
    assert!((start.0 - 20.0).abs() < 1e-3 && (start.1 - 20.0).abs() < 1e-3);
    let home = round_point(rect, r, 1.0);
    assert!((home.0 - start.0).abs() < 1e-3 && (home.1 - start.1).abs() < 1e-3);
    for i in 0..200 {
        let (x, y) = round_point(rect, r, i as f32 / 200.0);
        assert!((10.0 - 1e-3..=110.0 + 1e-3).contains(&x), "{x}");
        assert!((20.0 - 1e-3..=70.0 + 1e-3).contains(&y), "{y}");
    }
    // Clockwise: a quarter of the way round is on the right-hand side or the bottom.
    let quarter = round_point(rect, r, 0.3);
    assert!(quarter.0 > 60.0, "{quarter:?}");
}
