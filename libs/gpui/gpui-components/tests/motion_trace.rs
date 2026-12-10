//! The kit's motion trace writer (src/motion_trace.rs) against its own fixture (tests/fixtures/motion-native.jsonl).
//!
//! Moved this to the app edge so the kit read nothing outside its folder; brings it back with the fixture beside it.
//! That the fixture, the schema and the time scale range are the visual gate's (Vigil's reader) is a check of the host
//! project's tree, not of the kit.

use vulpine_gpui_components::motion_trace::{frame_ms, MotionTrace, Traced};

/// The fixture's bytes: a card that appears at full opacity in one frame of a 0.5x trace, drawn twice in its first
/// slot.
#[test]
fn the_writer_writes_the_fixture_the_gate_reads() {
    let mut trace = MotionTrace::new(Vec::new(), "kit-gallery card", 0.5).unwrap();
    let card = |o: f32| Traced::new("card", [10.0, 20.0, 100.0, 40.0], o);
    let step = frame_ms(0.5);
    for k in 0..6u32 {
        let t = f64::from(k) * step + 1.0;
        trace.frame(t).unwrap();
        if k == 0 {
            // a first draw in the slot the second replaces
            trace.element(t, card(0.5)).unwrap();
            trace.frame(t + 0.5).unwrap();
        }
        trace
            .element(t, card(if k >= 3 { 1.0 } else { 0.0 }))
            .unwrap();
        if k == 2 {
            let mut label = Traced::new("label", [4.0, 4.0, 60.0, 12.0], 0.0);
            label.parent = Some("card".into());
            label.anim = true;
            trace.element(t, label).unwrap();
        }
    }
    let bytes = trace.finish().unwrap();
    let want = include_str!("fixtures/motion-native.jsonl");
    assert_eq!(String::from_utf8(bytes).unwrap(), want);
}
