//! The wave stage's clock without a window. A change copies the page left on its first frame, draws the page come to
//! under the wave until its time is up, then answers nothing (0 frames at rest); going back is the forward wave run
//! backwards; Reduce Motion is a 0.3 s plain fade.

use super::*;
use vulpine_gpui_motion::wavefront::Way;

const PANE: (f32, f32) = (760.0, 640.0);

fn stage() -> Stage<&'static str> {
    Stage::new(Style::pane(Way::Horizontal))
}

#[test]
fn at_rest_a_stage_asks_for_nothing() {
    let mut s = stage();
    assert!(!s.moving());
    assert!(s.frame(0.0, PANE).is_none());
    assert!(s.frame(5.0, PANE).is_none());
}

#[test]
fn a_change_copies_the_page_left_then_plays_the_wave_and_rests() {
    let mut s = stage();
    s.start("home", "voice", Going::Forward, false);
    let first = s.frame(10.0, PANE).expect("the capture frame");
    assert_eq!(
        first.page, "home",
        "the page left is drawn once more, to be copied"
    );
    assert_eq!(first.shot.mode(), PaintStep::Capture);
    let duration = s.duration(Going::Forward, false);
    let mut seen_wave = false;
    let mut t = 10.0;
    while t < 10.0 + duration - 1.0 / 60.0 {
        t += 1.0 / 60.0;
        let frame = s.frame(t, PANE).expect("a frame while the wave plays");
        assert_eq!(
            frame.page, "voice",
            "from the copy on, the page come to is drawn live"
        );
        assert_eq!(frame.shot.mode(), PaintStep::Wave);
        seen_wave |= frame.front.is_some_and(|f| !f.is_identity());
    }
    assert!(seen_wave, "the wave is seen between the ends");
    assert!(
        s.frame(10.0 + duration + 0.01, PANE).is_none(),
        "over: nothing"
    );
    assert!(!s.moving(), "and no frame is asked at rest");
}

#[test]
fn going_back_is_the_forward_wave_run_backwards() {
    let s = stage();
    let d = s.duration(Going::Back, false);
    assert!(
        d < s.duration(Going::Forward, false),
        "the collapse is quicker"
    );
    assert_eq!(
        s.progress(Going::Back, 0.0),
        1.0,
        "it starts where the forward wave ends"
    );
    assert_eq!(s.progress(Going::Back, d), 0.0, "and ends where it starts");
    let mut last = 1.0;
    for i in 0..=60 {
        let p = s.progress(Going::Back, d * f64::from(i) / 60.0);
        assert!(p <= last + 1e-12, "it never turns round");
        last = p;
    }
    let mut back = stage();
    back.start("voice", "home", Going::Back, false);
    let _ = back.frame(0.0, PANE);
    let frame = back.frame(0.05, PANE).expect("a frame");
    assert_eq!(frame.shot.params.lens[3], 1.0, "the pages swap sides");
}

#[test]
fn reduce_motion_is_a_plain_fade() {
    let mut s = stage();
    s.start("home", "voice", Going::Forward, true);
    assert_eq!(
        s.frame(0.0, PANE).expect("capture").shot.mode(),
        PaintStep::Capture
    );
    let mid = s.frame(0.15, PANE).expect("the fade");
    assert_eq!(mid.shot.mode(), PaintStep::Fade(0.5));
    assert!(mid.sparks.is_empty() && mid.front.is_none());
    assert!(s.frame(0.31, PANE).is_none(), "over in 0.3 s");
}

#[test]
fn a_change_in_flight_is_replaced_by_the_next() {
    let mut s = stage();
    s.start("home", "voice", Going::Forward, false);
    let _ = s.frame(0.0, PANE);
    let _ = s.frame(0.2, PANE);
    s.start("voice", "looks", Going::Forward, false);
    let first = s.frame(0.3, PANE).expect("a new capture");
    assert_eq!(
        (first.page, first.shot.mode()),
        ("voice", PaintStep::Capture)
    );
}

#[test]
fn a_copy_holds_every_mip_level_and_the_shader_names_its_entries() {
    assert_eq!(levels_of((1, 1)), 1);
    assert_eq!(levels_of((1520, 1280)), 11);
    assert_eq!(levels_of((1024, 3)), 11);
    for entry in ["vertex WaveOut wave_vertex", "fragment float4 wave_stage"] {
        assert!(MSL.contains(entry), "{entry}");
    }
    // The shader's numbers are eight float4s, as WaveParams declares them.
    assert_eq!(std::mem::size_of::<Params>(), 8 * 16);
    assert!(MSL.contains("float4 counts;"));
}

/// A change's frames carry its id, so the painter draws a wave only over the page left this very change copied;
/// a change that interrupts another carries the interrupted one, to start from what is on screen.
#[test]
fn a_changes_frames_carry_its_id_and_an_interrupting_change_carries_the_one_it_cut() {
    let mut s = stage();
    s.start("home", "voice", Going::Forward, false);
    let capture = s.frame(0.0, PANE).expect("a capture");
    assert_eq!(
        capture.shot.carried_run(),
        None,
        "a change from rest carries nothing"
    );
    let mid = s.frame(0.3, PANE).expect("the wave");
    assert_eq!(capture.shot.run(), mid.shot.run(), "one change, one id");
    s.start("voice", "looks", Going::Forward, false);
    let next = s.frame(0.3, PANE).expect("the next capture");
    assert_eq!(next.shot.mode(), PaintStep::Capture);
    assert_ne!(
        next.shot.run(),
        capture.shot.run(),
        "a new change, a new id"
    );
    assert_eq!(
        next.shot.carried_run(),
        Some(capture.shot.run()),
        "the cut change's wave is drawn once more under the copy"
    );
    let after = s.frame(0.4, PANE).expect("its wave");
    assert_eq!(after.shot.run(), next.shot.run());
    assert_eq!(after.shot.carried_run(), None);
}

/// The pointer waits while what is seen is not where it is hit: the copy frame and the wave until its front has
/// crossed the pane; then, and through Reduce Motion's fade, it passes to the page come to.
#[test]
fn the_pointer_waits_until_the_front_has_crossed() {
    let mut s = stage();
    s.start("home", "voice", Going::Forward, false);
    assert!(s.frame(0.0, PANE).expect("capture").blocks_input());
    assert!(s.frame(0.25, PANE).expect("launched").blocks_input());
    let d = s.duration(Going::Forward, false);
    let late = s.frame(d - 0.05, PANE).expect("settling");
    assert!(late.front.is_some_and(|f| f.has_cleared));
    assert!(
        !late.blocks_input(),
        "the front has crossed: clicks reach the page"
    );
    let mut f = stage();
    f.start("home", "voice", Going::Forward, true);
    let _ = f.frame(0.0, PANE);
    assert!(!f.frame(0.1, PANE).expect("the fade").blocks_input());
}
