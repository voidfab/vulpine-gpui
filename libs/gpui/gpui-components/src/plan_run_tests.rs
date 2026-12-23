//! The card's layout from a draw's shares: a plan of shut steps is its rows and its padding; open sub-steps add their
//! rows and room; half-open ones half; the marks sit in their rows' middles and the sub-steps' centers inside their
//! block.

use super::*;
use vulpine_gpui_motion::plan_run::{LineOut, StepOut};

fn out(mark: Standing, lines_open: f32, lines: &[f32]) -> StepOut {
    StepOut {
        mark,
        pop: 1.0,
        lines_open,
        lines: lines
            .iter()
            .map(|open| LineOut {
                open: *open,
                tense: 0.0,
            })
            .collect(),
    }
}

#[test]
fn shut_steps_are_their_rows_and_the_padding() {
    let frame = Headway {
        steps: vec![
            out(Standing::Done, 0.0, &[1.0]),
            out(Standing::Waiting, 0.0, &[]),
        ],
        moving: false,
    };
    let (height, placed) = place(&frame);
    assert_eq!(height, 2.0 * PAD.1 + 2.0 * STEP_H);
    assert_eq!(placed[0].mark_y, PAD.1 + STEP_H / 2.0);
    assert_eq!(placed[1].mark_y, PAD.1 + STEP_H * 1.5);
    assert_eq!(placed[0].block.1, 0.0);
}

#[test]
fn open_sub_steps_add_their_rows_and_room_and_half_open_ones_half() {
    let open = Headway {
        steps: vec![
            out(Standing::Working, 1.0, &[1.0, 1.0]),
            out(Standing::Asks, 0.0, &[]),
        ],
        moving: true,
    };
    let (height, placed) = place(&open);
    let block = 2.0 * LINE_H + 2.0 * LINES_PAD;
    assert_eq!(height, 2.0 * PAD.1 + 2.0 * STEP_H + block);
    assert_eq!(placed[0].block, (PAD.1 + STEP_H, block));
    let first = PAD.1 + STEP_H + LINES_PAD + LINE_H / 2.0;
    assert_eq!(placed[0].lines, vec![first, first + LINE_H]);
    assert_eq!(placed[1].mark_y, PAD.1 + STEP_H + block + STEP_H / 2.0);
    let folding = Headway {
        steps: vec![
            out(Standing::Done, 0.5, &[1.0, 1.0]),
            out(Standing::Asks, 0.0, &[]),
        ],
        moving: true,
    };
    let (half, _) = place(&folding);
    assert_eq!(half, 2.0 * PAD.1 + 2.0 * STEP_H + block / 2.0);
    let opening = Headway {
        steps: vec![out(Standing::Working, 1.0, &[1.0, 0.5])],
        moving: true,
    };
    let (h, placed) = place(&opening);
    assert_eq!(h, 2.0 * PAD.1 + STEP_H + 1.5 * LINE_H + 2.0 * LINES_PAD);
    assert!(placed[0].lines[1] < placed[0].block.0 + placed[0].block.1);
}
