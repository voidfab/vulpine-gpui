use super::grid::{
    agree, ramp_grid, ramp_levels, read_grid, step_of_level, whole_cells, RampSteps,
};
use super::{dot, step_of, GlyphStyle, Ink};

fn look() -> GlyphStyle {
    GlyphStyle::new(Ink::Phosphor)
}

/// A drawable of `size` with `steps` (row after row over the whole cells) drawn as the pass draws them without a
/// backdrop: a lit dot alpha 0.9 (a scanline row), an unlit one the glow's 0.12 at most.
fn paint(size: (u32, u32), steps: &[u8]) -> Vec<u8> {
    let look = look();
    let (cols, _) = whole_cells(size, &look, 1.0);
    let (cw, ch) = (10.0f32, 12.0f32);
    let mut rgba = vec![0u8; (size.0 * size.1 * 4) as usize];
    for y in 0..size.1 {
        for x in 0..size.0 {
            let (col, row) = ((x as f32 / cw) as u32, (y as f32 / ch) as u32);
            let Some(&step) = steps
                .get((row * cols + col) as usize)
                .filter(|_| col < cols)
            else {
                continue;
            };
            let gx = (((x as f32 + 0.5) - col as f32 * cw) / cw * 5.0) as u32;
            let gy = (((y as f32 + 0.5) - row as f32 * ch) / ch * 6.0) as u32;
            let a = if dot(step as usize, gx, gy) { 230 } else { 30 };
            let at = ((y * size.0 + x) * 4) as usize;
            rgba[at..at + 4].copy_from_slice(&[a / 5, a, a / 3, a]);
        }
    }
    rgba
}

#[test]
fn a_drawn_frame_reads_back_as_the_steps_it_was_drawn_with() {
    // 4 x 2 whole cells; the 5 px strip on the right and the 6 px strip below cut cells that do not count
    let size = (45, 30);
    assert_eq!(whole_cells(size, &look(), 1.0), (4, 2));
    let steps = [0, 1, 2, 3, 6, 7, 8, 9];
    let grid = read_grid(&paint(size, &steps), size, &look(), 1.0);
    assert_eq!(grid.cols, 4);
    assert_eq!(grid.rows, 2);
    assert_eq!(
        grid.steps,
        steps.iter().map(|s| Some(*s)).collect::<Vec<_>>()
    );
    assert_eq!(grid.text(), " .:-\n%#*@\n");
    assert_eq!(grid.distinct(), 8);
}

#[test]
fn dots_that_are_no_ramp_glyph_read_as_none() {
    let size = (10, 12);
    let mut rgba = paint(size, &[9]);
    // one dot of @ (column 0, row 1: pixels 0..2 x 2..4) unlit
    for (x, y) in [(0u32, 2u32), (1, 2), (0, 3), (1, 3)] {
        rgba[((y * size.0 + x) * 4 + 3) as usize] = 0;
    }
    let grid = read_grid(&rgba, size, &look(), 1.0);
    assert_eq!(grid.steps, vec![None]);
    assert_eq!(grid.text(), "?\n");
}

#[test]
fn a_flat_source_steps_every_cell_as_the_shader_rule_does() {
    for color in [
        [0u8, 0, 0, 255],
        [128, 128, 128, 255],
        [255, 255, 255, 255],
        [0, 0, 0, 0],
        [40, 200, 90, 255],
    ] {
        let source: Vec<u8> = std::iter::repeat_n(color, 50 * 30).flatten().collect();
        let grid = ramp_grid(&source, (50, 30), (100, 60), &look(), 1.0);
        let want = step_of(color.map(|c| f32::from(c) / 255.0)) as u8;
        assert_eq!((grid.cols, grid.rows), (10, 5));
        assert!(
            grid.steps.iter().all(|s| *s == Some(want)),
            "{color:?}: want {want}, {}",
            grid.text()
        );
    }
}

#[test]
fn each_cell_reads_its_own_half_of_a_split_source() {
    // left half black, right half white, at half the drawable's size: the taps a quarter cell in never cross
    let (w, h) = (40u32, 12u32);
    let source: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            if i % w < w / 2 {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        })
        .collect();
    let grid = ramp_grid(&source, (w, h), (80, 24), &look(), 1.0);
    assert_eq!(grid.text(), "::::@@@@\n::::@@@@\n");
}

#[test]
fn agreement_forgives_one_step_only_at_a_boundary() {
    let grid = |steps: &[Option<u8>]| RampSteps {
        cols: steps.len() as u32,
        rows: 1,
        steps: steps.to_vec(),
    };
    // 0.45 is step 4, 0.05 from either boundary; 0.6003 is step 5 a hair under the 5 | 6 boundary (6 / 9.99 = 0.6006)
    let levels = [0.45, 0.6003, 0.45, 0.45];
    assert_eq!(step_of_level(0.45), 4);
    assert_eq!(step_of_level(0.6003), 5);
    let a = agree(&levels, &grid(&[Some(4), Some(6), Some(5), None]), 0.002);
    assert_eq!(a.exact, 1);
    assert_eq!(a.on_edge, 1);
    assert_eq!(a.wrong, vec![(2, 0, 4, Some(5)), (3, 0, 4, None)]);
}

#[test]
fn the_levels_are_one_per_whole_cell() {
    let source = vec![255u8; 4 * 4 * 4];
    assert_eq!(
        ramp_levels(&source, (4, 4), (95, 61), &look(), 1.0).len(),
        9 * 5
    );
}

#[test]
fn a_grid_with_no_columns_agrees_with_nothing_and_does_not_panic() {
    let drawn = RampSteps {
        cols: 0,
        rows: 1,
        steps: vec![None],
    };
    assert_eq!(agree(&[0.5], &drawn, 0.0).wrong.len(), 1);
    let nothing = read_grid(&[], (0, 0), &look(), 0.0);
    assert_eq!((nothing.cols, nothing.rows), (0, 0));
}
