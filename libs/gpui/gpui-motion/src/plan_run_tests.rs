//! A live plan's numbers: a card that opens is drawn whole and still; a step that starts sweeps and keeps asking while
//! it works; a sub-step unfolds, then turns to its past tense; a step that finishes pops its check and folds its
//! sub-steps away; Reduce Motion lands every change at once and asks nothing; at rest nothing moves.

use super::*;

fn step(key: &str, mark: Standing, lines: &[(&str, bool)]) -> StepIn {
    StepIn {
        key: key.to_string(),
        mark,
        lines: lines
            .iter()
            .map(|(k, finished)| ((*k).to_string(), *finished))
            .collect(),
    }
}

#[test]
fn a_card_that_opens_is_drawn_whole_and_its_settled_steps_ask_nothing() {
    let mut memory = Memory::default();
    let plan = [
        step("collect", Standing::Done, &[("q", true)]),
        step("send", Standing::Asks, &[]),
    ];
    let out = memory.observe(&plan, 10.0, false);
    assert_eq!(
        out.steps[0].pop, 1.0,
        "a step already done when the card opens does not pop"
    );
    assert_eq!(
        out.steps[0].lines_open, 0.0,
        "a done step's sub-steps are folded"
    );
    assert!(!out.moving, "nothing works and nothing changed: 0 frames");
    let again = memory.observe(&plan, 11.0, false);
    assert!(!again.moving);
}

#[test]
fn a_working_step_sweeps_and_keeps_asking_while_it_works() {
    let mut memory = Memory::default();
    let plan = [step("collect", Standing::Working, &[("q", false)])];
    let out = memory.observe(&plan, 0.0, false);
    assert!(
        out.moving,
        "a step under way is a visible change: its wedge sweeps"
    );
    assert_eq!(out.steps[0].lines_open, 1.0);
    assert_eq!(
        out.steps[0].lines[0].open, 1.0,
        "a sub-step there when the card opens is open"
    );
    let still = memory.observe(&plan, 0.5, true);
    assert!(
        !still.moving,
        "Reduce Motion: the wedge holds, nothing asked"
    );
}

#[test]
fn a_new_sub_step_unfolds_then_turns_to_its_past_tense() {
    let mut memory = Memory::default();
    memory.observe(&[step("collect", Standing::Working, &[])], 0.0, false);
    let born = memory.observe(
        &[step("collect", Standing::Working, &[("q", false)])],
        1.0,
        false,
    );
    assert_eq!(
        born.steps[0].lines[0].open, 0.0,
        "a sub-step that just arrived starts shut"
    );
    let mid = memory.observe(
        &[step("collect", Standing::Working, &[("q", false)])],
        1.0 + UNFOLD_SECS / 2.0,
        false,
    );
    let open = mid.steps[0].lines[0].open;
    assert!(open > 0.3 && open < 1.0, "half way it is opening: {open}");
    let opened = memory.observe(
        &[step("collect", Standing::Working, &[("q", false)])],
        1.0 + UNFOLD_SECS,
        false,
    );
    assert_eq!(opened.steps[0].lines[0].open, 1.0);
    assert_eq!(
        opened.steps[0].lines[0].tense, 0.0,
        "still doing: present tense"
    );
    let t0 = 3.0;
    let turned = memory.observe(
        &[step("collect", Standing::Working, &[("q", true)])],
        t0,
        false,
    );
    assert_eq!(
        turned.steps[0].lines[0].tense, 0.0,
        "the turn starts where it was"
    );
    let half = memory.observe(
        &[step("collect", Standing::Working, &[("q", true)])],
        t0 + TENSE_SECS / 2.0,
        false,
    );
    let tense = half.steps[0].lines[0].tense;
    assert!(
        tense > 0.2 && tense < 0.9,
        "crossfading to the past tense: {tense}"
    );
    let done = memory.observe(
        &[step("collect", Standing::Working, &[("q", true)])],
        t0 + TENSE_SECS,
        false,
    );
    assert_eq!(done.steps[0].lines[0].tense, 1.0);
}

#[test]
fn a_step_that_finishes_pops_its_check_and_folds_its_sub_steps_away() {
    let mut memory = Memory::default();
    let working = [step(
        "collect",
        Standing::Working,
        &[("q", true), ("n", true)],
    )];
    memory.observe(&working, 0.0, false);
    let finished = [step("collect", Standing::Done, &[("q", true), ("n", true)])];
    let at = 2.0;
    let first = memory.observe(&finished, at, false);
    assert!(
        first.steps[0].pop < 0.7,
        "the check starts small: {}",
        first.steps[0].pop
    );
    assert_eq!(first.steps[0].lines_open, 1.0, "the fold starts open");
    assert!(first.moving);
    let peak = (0..=20)
        .map(|i| {
            memory
                .observe(&finished, at + POP_SECS * f64::from(i) / 20.0, false)
                .steps[0]
                .pop
        })
        .fold(0.0_f32, f32::max);
    assert!(
        peak > 1.02,
        "it overshoots a little before it lands: {peak}"
    );
    let mid = memory.observe(&finished, at + FOLD_SECS / 2.0, false);
    let open = mid.steps[0].lines_open;
    assert!(open > 0.0 && open < 1.0, "folding: {open}");
    let end = memory.observe(&finished, at + POP_SECS.max(FOLD_SECS) + 0.01, false);
    assert_eq!(end.steps[0].pop, 1.0);
    assert_eq!(end.steps[0].lines_open, 0.0);
    assert!(!end.moving, "landed: 0 frames");
}

#[test]
fn reduce_motion_lands_every_change_at_once() {
    let mut memory = Memory::default();
    memory.observe(&[step("collect", Standing::Working, &[])], 0.0, true);
    let born = memory.observe(
        &[step("collect", Standing::Working, &[("q", false)])],
        1.0,
        true,
    );
    assert_eq!(born.steps[0].lines[0].open, 1.0);
    let turned = memory.observe(
        &[step("collect", Standing::Working, &[("q", true)])],
        1.1,
        true,
    );
    assert_eq!(turned.steps[0].lines[0].tense, 1.0);
    let done = memory.observe(
        &[step("collect", Standing::Done, &[("q", true)])],
        1.2,
        true,
    );
    assert_eq!(done.steps[0].pop, 1.0);
    assert_eq!(done.steps[0].lines_open, 0.0);
    assert!(!done.moving);
}

#[test]
fn a_stuck_step_keeps_its_sub_steps_open_and_asks_nothing() {
    let mut memory = Memory::default();
    memory.observe(
        &[step("draft", Standing::Working, &[("p", false)])],
        0.0,
        false,
    );
    memory.observe(
        &[step("draft", Standing::Working, &[("p", false)])],
        1.0,
        false,
    );
    let stuck = memory.observe(
        &[step("draft", Standing::Stuck, &[("p", false)])],
        2.0,
        false,
    );
    assert_eq!(
        stuck.steps[0].lines_open, 1.0,
        "the sub-steps say where it stopped"
    );
    assert!(!stuck.moving, "nothing sweeps on a stuck step");
}

#[test]
fn the_wedge_and_the_shimmer_are_pure_functions_of_the_clock() {
    assert_eq!(sweep(0.0), 0.0);
    let quarter = sweep(SWEEP_SECS / 4.0);
    assert!((quarter - 0.25).abs() < 1e-4, "{quarter}");
    assert!(sweep(SWEEP_SECS * 0.999) < 1.0);
    assert_eq!(sweep(f64::NAN), 0.0);
    let (a, b) = (shimmer(0.0), shimmer(SHIMMER_SECS / 2.0));
    assert!(a < 0.0 && b > 0.0 && b < 1.0, "{a} {b}");
    assert_eq!(shimmer(f64::INFINITY), -1.0, "not a number: off the words");
}

#[test]
fn a_step_that_leaves_the_plan_is_forgotten() {
    let mut memory = Memory::default();
    memory.observe(
        &[
            step("a", Standing::Done, &[("x", true)]),
            step("b", Standing::Waiting, &[]),
        ],
        0.0,
        false,
    );
    memory.observe(&[step("b", Standing::Waiting, &[])], 1.0, false);
    assert_eq!(memory.remembered(), (1, 0));
}
