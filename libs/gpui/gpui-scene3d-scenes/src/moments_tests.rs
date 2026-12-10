use super::*;

fn shape() -> Dynamics {
    Dynamics::default()
}

/// One spoken turn's cues: a wake, a reply that lands and speaks for a second at a steady level, then quiet.
fn turn() -> CueTimeline {
    CueTimeline::new(vec![
        (0.4, Cue::Wake),
        (5.3, Cue::Land),
        (5.3, Cue::Voice(0.8)),
        (6.3, Cue::Voice(0.8)),
        (6.3, Cue::Quiet),
    ])
}

#[test]
fn nothing_glows_before_the_first_cue_or_long_after_the_last() {
    let t = turn();
    assert_eq!(t.levels_at(0.0, shape()), Envelopes::REST);
    assert_eq!(t.levels_at(0.39, shape()), Envelopes::REST);
    let late = t.levels_at(t.settled_at(shape()) + 0.01, shape());
    assert!(late.at_rest(), "{late:?}");
    assert!(late.glow() < REST && late.flare() < REST, "{late:?}");
}

#[test]
fn a_wake_flares_at_once_and_decays() {
    let s = shape();
    let t = turn();
    let at = t.levels_at(0.4, s);
    assert!((at.wake - s.wake_peak).abs() < 1e-6, "{at:?}");
    let later = t.levels_at(0.4 + s.flare_tau as f64, s);
    assert!(
        (later.wake - s.wake_peak * (-1.0f32).exp()).abs() < 1e-3,
        "{later:?}"
    );
    // The wake is the only glow before the reply: the voice is silent while the user speaks and the model thinks.
    assert_eq!(t.levels_at(3.0, s).voice, 0.0);
}

#[test]
fn the_voice_glow_follows_the_level_while_it_speaks_and_releases_after() {
    let s = shape();
    let t = turn();
    // A few attack times into the reply the glow is near the voice's level.
    let speaking = t.levels_at(5.3 + 5.0 * f64::from(s.attack), s);
    assert!((speaking.voice - 0.8).abs() < 0.01, "{speaking:?}");
    // The reply landing flares the land term (the eyes), not the voice.
    let landed = t.levels_at(5.3, s);
    assert!((landed.land - s.land_peak).abs() < 1e-6, "{landed:?}");
    assert!(landed.voice < 1e-6, "{landed:?}");
    // After quiet the voice releases: lower each step, gone by the settle time.
    let (a, b) = (t.levels_at(6.4, s).voice, t.levels_at(6.6, s).voice);
    assert!(a > b && b > 0.0, "{a} {b}");
}

#[test]
fn the_bloom_glow_is_voice_or_wake_and_the_flare_is_wake_or_land() {
    let lv = Envelopes {
        voice: 0.3,
        wake: 0.1,
        land: 0.9,
    };
    assert_eq!(lv.glow(), 0.3);
    assert_eq!(lv.flare(), 0.9);
    assert!(!lv.at_rest());
}

#[test]
fn cues_out_of_order_are_sorted_and_levels_are_clamped() {
    let t = CueTimeline::new(vec![(2.0, Cue::Quiet), (1.0, Cue::Voice(7.0))]);
    assert_eq!(t.end(), 2.0);
    let lv = t.levels_at(1.0 + 10.0 * f64::from(shape().attack), shape());
    assert!(lv.voice <= 1.0 && lv.voice > 0.99, "{lv:?}");
}

#[test]
fn the_control_moves_while_its_replay_plays_and_settles_then_rests() {
    let control = MomentsControl::new(turn(), shape());
    // Not started: at rest, nothing drawn.
    assert!(!control.moving(10.0));
    control.replay();
    // The first draw starts the clock.
    assert_eq!(control.clock(100.0), 0.0);
    assert!(control.moving(100.0));
    assert!(control.moving(100.0 + 5.5));
    let settled = turn().settled_at(shape());
    assert!(!control.moving(100.0 + settled + 0.05));
    // A live cue pushed at the window's clock plays on the same timeline.
    control.cue_now(200.0, Cue::Wake);
    assert!(control.moving(200.0));
    assert!(control.levels(200.0).wake > 0.9);
}

#[test]
fn a_phase_stream_wakes_lands_speaks_and_quiets() {
    let mut follow = Follow::default();
    assert_eq!(follow.step(Phase::Idle, 0.0), vec![]);
    assert_eq!(follow.step(Phase::Listening, 0.0), vec![Cue::Wake]);
    assert_eq!(follow.step(Phase::Thinking, 0.0), vec![]);
    assert_eq!(
        follow.step(Phase::Speaking, 0.2),
        vec![Cue::Land, Cue::Voice(0.2)]
    );
    assert_eq!(follow.step(Phase::Speaking, 0.5), vec![Cue::Voice(0.5)]);
    assert_eq!(follow.step(Phase::Idle, 0.0), vec![Cue::Quiet]);
    // Idle to listening is a new wake.
    assert_eq!(follow.step(Phase::Listening, 0.0), vec![Cue::Wake]);
    assert_eq!(Phase::parse("armed"), Some(Phase::Listening));
    assert_eq!(Phase::parse("dancing"), None);
}
