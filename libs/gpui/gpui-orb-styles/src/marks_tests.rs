//! The marks. The shader is valid WGSL and translates to Metal; a settled idle mark asks for no frame and its slot
//! redraws nothing (the gate row); thinking, speaking and done run; Reduce Motion draws stills and asks nothing; the
//! forms not drawn yet give no uniforms. With `wgpu`: each state's gem and ring at 96 and 24 px are drawn, read and
//! told apart.

use super::*;

const DT: f32 = 1.0 / 60.0;

#[test]
fn the_mark_shader_is_valid_wgsl_and_translates_to_metal() {
    let source = MARK_STYLE.wgsl();
    let module = naga::front::wgsl::parse_str(&source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
    assert!(module.entry_points.iter().any(|e| e.name == MARK_ENTRY));
    assert_eq!(MARK_STYLE.fragment_entry(), MARK_ENTRY);
    naga::back::msl::write_string(
        &module,
        &info,
        &naga::back::msl::Options::default(),
        &naga::back::msl::PipelineOptions::default(),
    )
    .expect("to Metal");
    assert!(crate::find(MARK_STYLE.id).is_none(), "not an orb style");
}

/// The gate row: an idle mark whose weights have settled asks for no frame, and its slot draws its still once.
#[test]
fn a_settled_idle_mark_asks_no_frame_and_draws_its_still_once() {
    let mut driver = MarkDriver::new(Mark::Gem);
    assert!(driver.settled() && !driver.needs_frame(), "born at rest");
    let mut marks = Marks::default();
    let st = driver.state([0.0; 4]);
    let first = marks
        .mark("slot", Mark::Gem, 24.0, 2.0, &st, driver.needs_frame())
        .expect("the gem is drawn");
    assert!(first.redraw, "the first still is drawn");
    for _ in 0..30 {
        driver.step(DT, 0.0);
        let st = driver.state([0.0; 4]);
        let again = marks
            .mark("slot", Mark::Gem, 24.0, 2.0, &st, driver.needs_frame())
            .expect("drawn");
        assert!(!driver.needs_frame());
        assert!(!again.redraw, "a resting mark redraws nothing");
    }
    // a turn wakes it, and once it is idle again and settled it rests
    driver.set(MarkPhase::Thinking);
    assert!(driver.needs_frame());
    for _ in 0..30 {
        driver.step(DT, 0.0);
    }
    assert!(driver.needs_frame(), "thinking moves");
    driver.set(MarkPhase::Idle);
    let mut frames = 0;
    while driver.needs_frame() {
        driver.step(DT, 0.0);
        frames += 1;
        assert!(frames < 240, "never settles");
    }
    assert!(frames < 120, "{frames} frames to settle");
}

/// A mark left in Done rests once its hop and glint are over: no frame, its clocks held, its slot redrawn no more.
#[test]
fn a_mark_left_in_done_comes_to_rest() {
    let mut driver = MarkDriver::new(Mark::Gem);
    driver.set(MarkPhase::Speaking);
    for _ in 0..60 {
        driver.step(DT, 0.6);
    }
    driver.set(MarkPhase::Done);
    let mut frames = 0;
    while driver.needs_frame() {
        driver.step(DT, 0.0);
        frames += 1;
        assert!(frames < 600, "a mark in Done never rests");
    }
    assert!(
        frames >= (1.3 / DT) as usize,
        "rested before the glint ended: {frames} frames"
    );
    let mut marks = Marks::default();
    let st = driver.state([0.0; 4]);
    assert!(
        marks
            .mark("done", Mark::Gem, 24.0, 2.0, &st, driver.needs_frame())
            .expect("drawn")
            .redraw
    );
    for _ in 0..30 {
        driver.step(DT, 0.0);
        let st = driver.state([0.0; 4]);
        let again = marks
            .mark("done", Mark::Gem, 24.0, 2.0, &st, driver.needs_frame())
            .expect("drawn");
        assert!(
            !driver.needs_frame() && !again.redraw,
            "a resting done mark asks nothing"
        );
    }
}

#[test]
fn thinking_and_speaking_run_their_clocks_and_done_hops_once() {
    let mut driver = MarkDriver::new(Mark::Ring);
    driver.set(MarkPhase::Speaking);
    let before = driver.state([0.0; 4]);
    for _ in 0..60 {
        driver.step(DT, 0.8);
    }
    let after = driver.state([0.0; 4]);
    assert!(after.phase > before.phase && after.time > before.time);
    assert!(after.weights[2] > 0.99 && after.voice > 0.7, "{after:?}");
    driver.set(MarkPhase::Done);
    driver.step(DT, 0.0);
    assert!(driver.state([0.0; 4]).done_t < 0.1);
    for _ in 0..120 {
        driver.step(DT, 0.0);
    }
    assert_eq!(driver.state([0.0; 4]).done_t, DONE_OFF, "the glint is over");
}

#[test]
fn reduce_motion_draws_the_states_stills_and_asks_nothing() {
    let mut driver = MarkDriver::new(Mark::Gem);
    driver.set_reduce_motion(true);
    for phase in MarkPhase::ALL {
        driver.set(phase);
        driver.step(DT, 0.5);
        assert!(!driver.needs_frame(), "{phase:?}");
        assert_eq!(driver.state([0.0; 4]), MarkState::still(Mark::Gem, phase));
    }
}

#[test]
fn only_the_ring_and_the_gem_are_drawn_yet() {
    let st = MarkState::still(Mark::Gem, MarkPhase::Idle);
    let drawn: Vec<&str> = Mark::ALL
        .iter()
        .filter(|m| mark(**m, 32.0, 2.0, &st).is_some())
        .map(|m| m.word())
        .collect();
    assert_eq!(drawn, ["ring", "gem"]);
    assert_eq!(Mark::Gem.index(), 2);
    let u = mark(Mark::Gem, 24.0, 2.0, &st).expect("gem");
    assert_eq!(u.param(0), 2.0, "the form");
    assert_eq!(u.param(1), 24.0, "the size in points");
    assert_eq!(u.param(2), 3.0, "three samples a side at 24 points");
}

/// The packed stills are 48 px RGBA PNGs, one per state of the two drawn forms.
#[cfg(feature = "stills")]
#[test]
fn every_drawn_form_has_a_packed_still_per_state() {
    for which in [Mark::Gem, Mark::Ring] {
        for phase in MarkPhase::ALL {
            let png = still_png(which, phase).unwrap_or_else(|| panic!("{which:?} {phase:?}"));
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
            let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
            assert_eq!((side(16), side(20)), (MARK_STILL_SIDE, MARK_STILL_SIDE));
            assert_eq!((png[24], png[25]), (8, 6), "8-bit RGBA");
        }
    }
    assert!(still_png(Mark::Fan, MarkPhase::Idle).is_none());
}

#[cfg(feature = "wgpu")]
mod gpu {
    use super::*;
    use crate::alive_tests::gpu;
    use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};

    fn draw(which: Mark, phase: MarkPhase, size: f32) -> Vec<u8> {
        let gpu = gpu();
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, &MARK_STYLE);
        let st = MarkState::still(which, phase);
        let u = mark(which, size, 2.0, &st).expect("drawn");
        let px = (size * 2.0) as u32;
        picture(&gpu.device, &gpu.queue, &renderer, &u, (px, px))
    }

    fn covered(rgba: &[u8]) -> usize {
        rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 32).count()
    }

    /// Each state's gem and ring at 96 and 24 points: the glass covers a fair share of its slot and no state reads as
    /// another (the mean colour of the covered pixels moves).
    #[test]
    fn each_states_mark_is_drawn_and_reads_apart() {
        for which in [Mark::Gem, Mark::Ring] {
            for size in [96.0_f32, 24.0] {
                let px = (size * 2.0) as usize;
                let pictures: Vec<Vec<u8>> = MarkPhase::ALL
                    .iter()
                    .map(|p| draw(which, *p, size))
                    .collect();
                for (phase, rgba) in MarkPhase::ALL.iter().zip(&pictures) {
                    let share = covered(rgba) as f64 / (px * px) as f64;
                    assert!(
                        (0.05..0.9).contains(&share),
                        "{} {phase:?} at {size}: {share:.3} covered",
                        which.word()
                    );
                }
                let idle = &pictures[0];
                for (phase, rgba) in MarkPhase::ALL.iter().zip(&pictures).skip(1) {
                    let moved = idle
                        .iter()
                        .zip(rgba)
                        .filter(|(a, b)| a.abs_diff(**b) > 8)
                        .count();
                    assert!(
                        moved > px,
                        "{} {phase:?} at {size} reads as idle ({moved} channels moved)",
                        which.word()
                    );
                }
            }
        }
    }
}
