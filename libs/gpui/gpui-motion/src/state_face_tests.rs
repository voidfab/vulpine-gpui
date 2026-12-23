use super::*;

fn mirrored(cells: &[(u8, u8)]) -> Vec<(u8, u8)> {
    let mut m: Vec<_> = cells
        .iter()
        .map(|&(c, r)| (GRID.0 as u8 - 1 - c, r))
        .collect();
    m.sort_by_key(|&(c, r)| (r, c));
    m
}

#[test]
fn every_face_sits_on_the_grid_and_the_eyes_are_a_pair() {
    for face in [
        DotFace::Prompt,
        DotFace::Eyes,
        DotFace::Happy,
        DotFace::Cross,
    ] {
        let cells = glyph(face);
        assert!(!cells.is_empty(), "{face:?} has dots");
        assert!(
            cells
                .iter()
                .all(|&(c, r)| (c as usize) < GRID.0 && (r as usize) < GRID.1),
            "{face:?} stays on the grid"
        );
    }
    // Eyes, happy squints and crosses are two of a kind, side by side: the face is the same mirrored.
    for face in [DotFace::Eyes, DotFace::Happy, DotFace::Cross] {
        let mut cells = glyph(face);
        cells.sort_by_key(|&(c, r)| (r, c));
        assert_eq!(mirrored(&cells), cells, "{face:?} is a pair");
    }
    assert_eq!(glyph(DotFace::Eyes).len(), 2 * 6 * 7, "two 6 by 7 eyes");
    // The prompt is not a pair; its cursor sits to its right on the bottom rows.
    assert_ne!(mirrored(&glyph(DotFace::Prompt)), glyph(DotFace::Prompt));
    let prompt_right = glyph(DotFace::Prompt).iter().map(|c| c.0).max().unwrap();
    assert!(cursor().iter().all(|&(c, r)| c > prompt_right && r >= 6));
}

#[test]
fn odd_rows_sit_half_a_cell_over() {
    let (x0, y0) = cell_centre(3, 2);
    let (x1, y1) = cell_centre(3, 3);
    assert!((x1 - x0 - 0.5).abs() < 1e-6, "a honeycomb");
    assert!((y1 - y0 - 1.0).abs() < 1e-6);
}

#[test]
fn each_state_has_its_face_and_the_ones_that_want_you_wear_a_ring() {
    assert_eq!(TileState::Rest.face(), DotFace::Prompt);
    assert_eq!(TileState::AsksYou.face(), DotFace::Prompt);
    assert_eq!(TileState::Working.face(), DotFace::Eyes);
    assert_eq!(TileState::Done.face(), DotFace::Happy);
    assert_eq!(TileState::Stuck.face(), DotFace::Cross);
    let ringed: Vec<_> = TileState::ALL.into_iter().filter(|s| s.ringed()).collect();
    assert_eq!(ringed, [TileState::Done, TileState::AsksYou]);
    let words: std::collections::HashSet<_> = TileState::ALL.map(TileState::word).into();
    assert_eq!(words.len(), 8, "a word each");
}

#[test]
fn a_working_face_scans_and_wraps_and_its_light_runs_round() {
    let a = pose(TileState::Working, 0.2, false);
    let b = pose(TileState::Working, 0.2 + SCAN_SECS / 4.0, false);
    assert!(a.moving && b.moving);
    assert!(
        (b.shift - a.shift - scan_span() / 4.0).abs() < 1e-3,
        "a steady scan"
    );
    let wrapped = pose(TileState::Working, 0.2 + SCAN_SECS, false);
    assert!((wrapped.shift - a.shift).abs() < 1e-3, "one scan wraps");
    let (r0, r1) = (a.runner.unwrap(), b.runner.unwrap());
    assert!(r1 > r0 && r1 < 1.0, "the light moves on: {r0} {r1}");
}

#[test]
fn moves_stop_a_fleet_left_open_rests() {
    for state in TileState::ALL {
        let late = pose(state, YOUNG_SECS + 0.5, false);
        assert!(!late.moving, "{state:?} rests once old");
        assert_eq!(late, settled(state), "{state:?} holds its settled pose");
        let still = pose(state, 0.1, true);
        assert_eq!(still, settled(state), "{state:?} under Reduce Motion");
        assert!(!still.moving);
    }
    // States with no loop rest once their entrance is over.
    for (state, over) in [
        (TileState::Done, CELEBRATE_SECS),
        (TileState::Tidying, BLINK_ONCE_SECS),
        (TileState::Leaving, NARROW_SECS),
        (TileState::Stuck, SHAKE_SECS),
        (TileState::Rest, 0.0),
        (TileState::Ready, 0.0),
    ] {
        assert!(!pose(state, over + 0.01, false).moving, "{state:?}");
    }
    assert_eq!(settled(TileState::Working).runner, Some(RUNNER_AT_REST));
    assert_eq!(settled(TileState::Working).shift, 0.0, "eyes home");
}

#[test]
fn a_done_face_squints_happy_as_a_sheen_laps_and_dots_burst() {
    let start = pose(TileState::Done, 0.05, false);
    assert_eq!(start.face, DotFace::Eyes, "the eyes first");
    assert!(start.sheen.is_some() && start.burst.is_none());
    let mid = pose(TileState::Done, 0.5, false);
    assert_eq!(mid.face, DotFace::Happy);
    let (s, b) = (mid.sheen.unwrap(), mid.burst.unwrap());
    assert!(s > 0.5 && s < 1.0 && b > 0.3 && b < 0.5, "{s} {b}");
    let late = pose(TileState::Done, 1.1, false);
    assert!(late.sheen.is_none() && late.burst.is_none() && late.moving);
}

#[test]
fn an_asking_face_blinks_a_tidying_one_blinks_once_a_leaving_one_narrows_a_stuck_one_shakes() {
    assert!(pose(TileState::AsksYou, 0.2, false).cursor);
    assert!(!pose(TileState::AsksYou, 0.8, false).cursor);
    assert!(pose(TileState::AsksYou, 1.2, false).cursor);
    assert!(
        settled(TileState::AsksYou).cursor,
        "a settled cursor is lit"
    );
    assert_eq!(pose(TileState::Tidying, 0.1, false).face, DotFace::Eyes);
    assert_eq!(pose(TileState::Tidying, 0.5, false).face, DotFace::Happy);
    assert_eq!(settled(TileState::Tidying).face, DotFace::Eyes);
    let narrowing = pose(TileState::Leaving, NARROW_SECS / 2.0, false).squint;
    assert!(narrowing < 1.0 && narrowing > SQUINT, "{narrowing}");
    assert_eq!(settled(TileState::Leaving).squint, SQUINT);
    let shakes: Vec<f32> = (1..10)
        .map(|i| pose(TileState::Stuck, i as f64 * 0.04, false).shift)
        .collect();
    assert!(shakes.iter().any(|s| *s > 0.2) && shakes.iter().any(|s| *s < -0.2));
    assert!(shakes.iter().all(|s| s.abs() <= SHAKE_CELLS));
}

#[test]
fn the_first_look_is_not_an_entrance_and_a_change_starts_one() {
    let mut clock = FaceClock::default();
    let first = clock.observe(TileState::Done, 100.0);
    assert!(first > YOUNG_SECS, "a tile that opens is settled: {first}");
    assert!(!pose(TileState::Done, first, false).moving);
    assert!(
        clock.observe(TileState::Done, 101.0) > first,
        "the same state ages"
    );
    assert_eq!(clock.observe(TileState::Working, 102.0), 0.0, "a change");
    assert!((clock.observe(TileState::Working, 102.5) - 0.5).abs() < 1e-9);
}

#[test]
fn looping_is_the_loop_alone() {
    assert_eq!(looping(TileState::Done, 0.1), settled(TileState::Done));
    assert!(looping(TileState::Working, 500.0).moving, "no young limit");
    assert_eq!(
        looping(TileState::Working, 0.3).shift,
        pose(TileState::Working, 0.3, false).shift
    );
}
