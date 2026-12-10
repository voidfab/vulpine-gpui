//! The ASCII face's design. The ramp is ordered by each glyph's dots; the eyes are the reveal's lead and are lit whole
//! before any other cell, in the bytes the shader reads; the face is a fox (two ears, two eyes, a muzzle, a nose and a
//! mouth) and mirror-symmetric but for the forehead's line; the shader's table is the one this module writes.

use super::*;

#[test]
fn every_glyph_is_five_dots_by_seven() {
    for (c, art) in GLYPHS {
        let rows: Vec<&str> = art.split(' ').collect();
        assert_eq!(rows.len(), 7, "{c:?}");
        assert!(
            rows.iter()
                .all(|r| r.len() == 5 && r.bytes().all(|b| b == b'#' || b == b'.')),
            "{c:?}"
        );
    }
    let mut seen: Vec<char> = GLYPHS.iter().map(|(c, _)| *c).collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), GLYPHS.len(), "a glyph is drawn twice");
}

#[test]
fn a_brighter_cell_always_wears_a_heavier_character() {
    let dots: Vec<u32> = RAMP.iter().map(|c| coverage(*c)).collect();
    assert_eq!(dots[0], 0, "the ramp starts blank");
    for pair in dots.windows(2) {
        assert!(pair[0] < pair[1], "the ramp by dots: {RAMP:?} {dots:?}");
    }
    for c in RAMP.iter().chain(EDGE_GLYPHS.iter()) {
        assert!(glyph_index(*c).is_some(), "{c:?} is drawn");
    }
}

#[test]
fn the_face_is_a_fox() {
    let cells = cells();
    let count = |role: CellRole| cells.iter().filter(|c| c.role == role).count();
    let face = preview();
    for role in [
        CellRole::Head,
        CellRole::Ear,
        CellRole::Muzzle,
        CellRole::Edge,
        CellRole::Line,
        CellRole::Nose,
        CellRole::Mouth,
    ] {
        assert!(count(role) > 0, "no {role:?}:\n{face}");
    }
    let left = cells
        .iter()
        .filter(|c| c.role == CellRole::Eye && c.hint == 0)
        .count();
    let right = cells
        .iter()
        .filter(|c| c.role == CellRole::Eye && c.hint == 1)
        .count();
    assert!(
        left >= 3 && left == right,
        "two eyes alike ({left}, {right}):\n{face}"
    );
    // Each eye has a middle cell (its pupil at rest).
    for e in [0, 1] {
        assert!(
            cells
                .iter()
                .any(|c| c.role == CellRole::Eye && c.hint == e && c.aux.abs_diff(128) <= 2),
            "eye {e} has a middle:\n{face}"
        );
    }
    // The ears are up top, the mouth below the nose, the eyes between.
    let rows = |role: CellRole| -> Vec<usize> {
        (0..cells.len())
            .filter(|i| cells[*i].role == role)
            .map(|i| i / usize::from(COLS))
            .collect()
    };
    let top = |r: Vec<usize>| r.into_iter().min().unwrap_or(0);
    assert!(top(rows(CellRole::Ear)) < top(rows(CellRole::Eye)));
    assert!(top(rows(CellRole::Eye)) < top(rows(CellRole::Nose)));
    assert!(top(rows(CellRole::Nose)) < top(rows(CellRole::Mouth)));
}

#[test]
fn the_face_is_mirror_symmetric_but_for_its_line() {
    let cells = cells();
    let cols = usize::from(COLS);
    let face = preview();
    let mut odd = 0;
    for y in 0..usize::from(ROWS) {
        for x in 0..cols {
            let (a, b) = (
                cells[y * cols + x].role,
                cells[y * cols + cols - 1 - x].role,
            );
            let line = |r: CellRole| r == CellRole::Line;
            if a != b && !line(a) && !line(b) {
                odd += 1;
            }
        }
    }
    assert!(odd <= 4, "{odd} cells break the mirror:\n{face}");
}

#[test]
fn the_eyes_are_lit_before_any_other_cell_in_the_shaders_bytes() {
    let cells = cells();
    let eyes: Vec<&Cell> = cells.iter().filter(|c| c.role == CellRole::Eye).collect();
    let rest: Vec<&Cell> = cells.iter().filter(|c| c.role != CellRole::Eye).collect();
    for k in 0..=4000 {
        let t = k as f32 / 4000.0;
        let begun = rest.iter().any(|c| alpha(c.place, t) > 0.0);
        if begun {
            assert!(
                eyes.iter().all(|c| alpha(c.place, t) == 1.0),
                "t {t}: a cell began before the eyes were lit"
            );
        }
    }
    // And the rest come in rings: the last cell lit is far from the eyes, a cell beside them early.
    let first = rest.iter().map(|c| c.place).min().unwrap_or(0);
    let last = rest.iter().map(|c| c.place).max().unwrap_or(0);
    assert!(first <= 64 && last == 255, "{first} {last}");
}

#[test]
fn the_shaders_table_is_the_one_this_module_writes() {
    let checked_in = include_str!("ascii_grid.wgsl");
    assert!(
        checked_in == wgsl(),
        "src/faces/ascii_grid.wgsl is stale: write it again with \
         `cargo run --example ascii_grid > src/faces/ascii_grid.wgsl` (from libs/gpui/gpui-orb-styles)\n{}",
        preview()
    );
}
