use super::*;

fn boot() -> Boot {
    Boot::new(
        vec![
            PartSpec {
                delay: 0.0,
                rate: 2.0,
                stutter: 0,
            },
            PartSpec {
                delay: 0.6,
                rate: 0.7,
                stutter: 2,
            },
            PartSpec {
                delay: 1.4,
                rate: 1.0,
                stutter: 0,
            },
        ],
        42,
    )
}

#[test]
fn every_part_is_dark_before_it_starts() {
    let b = boot();
    assert_eq!(b.part(0, 0.5), PartFrame::OFF);
    assert_eq!(b.part(2, PARTS_FROM + 1.3), PartFrame::OFF);
}

#[test]
fn every_part_is_exactly_on_once_the_boot_is_done() {
    let b = boot();
    let done = b.done_at();
    for i in 0..3 {
        assert_eq!(b.part(i, done), PartFrame::ON);
        assert_eq!(b.part(i, done + 100.0), PartFrame::ON);
    }
    assert!(!b.needs_frame(done));
    assert!(b.needs_frame(done - 0.01));
}

#[test]
fn a_stuttering_part_dies_and_retries_before_it_catches() {
    let b = boot();
    let start = PARTS_FROM + 0.6;
    let try_secs = (FAIL_SECS + DARK_SECS) / 0.7;
    let mid_fail = b.part(1, start + FAIL_SECS / 0.7 * 0.8);
    assert!(mid_fail.outline > 0.0 && mid_fail.outline < 0.7);
    let dark = b.part(1, start + try_secs - 0.01);
    assert_eq!(dark, PartFrame::OFF, "dark between tries");
    let caught = b.part(1, start + 2.0 * try_secs + TRACE_SECS / 0.7 + 0.01);
    assert_eq!(caught.outline, 1.0);
    assert!(caught.glow > 1.0, "ignites with a flash");
}

#[test]
fn a_trace_draws_forward_and_the_contents_follow_ignition() {
    let b = boot();
    let at = |s: f32| b.part(0, PARTS_FROM + s);
    let mut last = 0.0;
    for k in 1..10 {
        let f = at(k as f32 * 0.025);
        assert!(f.outline >= last, "the outline never runs back");
        assert_eq!(f.content, 0.0, "no contents before ignition");
        last = f.outline;
    }
    let lit = at(TRACE_SECS / 2.0 + 0.2);
    assert!(lit.content > 0.0 && lit.fill > 0.0);
}

#[test]
fn the_tube_opens_from_a_dot_and_sweeps_once() {
    let b = boot();
    let dot = b.tube(0.0).open;
    assert!(dot.0 < 0.01 && dot.1 < 0.01);
    let line = b.tube(0.36).open;
    assert!(line.0 > 0.9 && line.1 < 0.05, "a line: {line:?}");
    assert_eq!(b.tube(WARM_SECS).open, (1.0, 1.0));
    assert!(b.tube(b.parts_done_at() + 0.2).sweep.is_some());
    assert!(b.tube(b.done_at()).sweep.is_none());
    assert_eq!(b.tube(b.done_at()).grid, 0.0);
}

#[test]
fn staggered_parts_spread_in_order_with_some_stutter() {
    let b = Boot::staggered(40, 3.0, 9);
    let delays: Vec<f32> = b.parts().iter().map(|p| p.delay).collect();
    assert!(delays[0] < delays[39]);
    assert!(b.parts().iter().any(|p| p.stutter > 0));
    assert!(b.parts().iter().all(|p| (0.6..=2.0).contains(&p.rate)));
    assert!(b.done_at() < 8.0, "the boot ends in {}", b.done_at());
}
