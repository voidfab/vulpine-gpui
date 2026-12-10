//! The shared puppeting contract, every rule on plain data (no device, no model).
//!
//! Without the contract the behaviour was "every weight drawn as picked" (no
//! override rule: a blink stacked on a smile), "an answer acts at once" (no dwell: a 300 ms reply stream swapped the
//! face every reply) and "no gate" (a reaction under its threshold fired). The three `red_*` tests pin those.

use std::time::Duration;

use serde_json::Value;

use super::director::{
    timing, Director, Family, Uptake, APEX_CAP, BLINK_EVERY_S, DWELL_S, HOLD_S, RENEW_MAX_S,
};
use super::face::{compose, compose_with, overrides, Override, Overrides};
use super::gaze::{Gaze, GazePick, SPLIT};
use super::instinct::{
    face_named, fixture_state, instinct_answer, instinct_request, Clip, Gate, FACES, FOX_CLIPS,
    REACTIONS,
};
use super::retarget::{Quat, Rests};
use super::*;

const DT: f64 = 1.0 / 60.0;

fn weights(pairs: &[(Expression, f32)]) -> Weights {
    let mut w = [0.0; EXPRESSIONS];
    for (e, v) in pairs {
        w[e.index()] = *v;
    }
    w
}

// ---------------------------------------------------------------- the override table

#[test]
fn red_a_smile_and_a_blink_on_one_frame_do_not_stack() {
    // master drew both at 1.0: the smile's closed eyes and the blink pushed the lids past shut
    let face = compose(&weights(&[
        (Expression::Happy, 1.0),
        (Expression::Blink, 1.0),
    ]));
    assert_eq!(
        face.get(Expression::Happy),
        1.0,
        "the emotion is never overridden"
    );
    assert_eq!(
        face.get(Expression::Blink),
        0.0,
        "a full smile blends the blink out"
    );
    let half = compose(&weights(&[
        (Expression::Happy, 0.5),
        (Expression::Blink, 1.0),
    ]));
    assert!(
        (half.get(Expression::Blink) - 0.5).abs() < 1e-6,
        "blend: 1 - 0.5"
    );
}

#[test]
fn surprise_blocks_the_blink_and_no_emotion_touches_the_lips_or_the_look_at() {
    let face = compose(&weights(&[
        (Expression::Surprised, 0.2),
        (Expression::Blink, 1.0),
        (Expression::Aa, 0.8),
    ]));
    assert_eq!(
        face.get(Expression::Blink),
        0.0,
        "block: any weight shuts it"
    );
    assert!(
        (face.get(Expression::Aa) - 0.8).abs() < 1e-6,
        "a surprised fox still talks"
    );
    assert_eq!(face.look_at, 1.0);
    assert_eq!(face.mouth, 1.0);
    // rates add, the multiplier never goes under 0
    let both = compose(&weights(&[
        (Expression::Happy, 0.7),
        (Expression::Sad, 0.6),
        (Expression::Blink, 1.0),
    ]));
    assert_eq!(both.blink, 0.0);
    // nothing on: everything passes
    let plain = compose(&weights(&[(Expression::Blink, 1.0), (Expression::Oh, 0.4)]));
    assert_eq!(plain.get(Expression::Blink), 1.0);
    assert!((plain.get(Expression::Oh) - 0.4).abs() < 1e-6);
}

#[test]
fn a_vrm_s_own_override_words_parse_and_another_table_composes() {
    assert_eq!(Override::parse("block"), Override::Block);
    assert_eq!(Override::parse("blend"), Override::Blend);
    assert_eq!(Override::parse("none"), Override::None);
    assert_eq!(Override::parse("whatever"), Override::None);
    assert_eq!(Override::Block.rate(0.0), 0.0);
    assert_eq!(Override::Block.rate(0.01), 1.0);
    // a model that blocks the mouth with happy (some VRMs do)
    let mouthy = |e: Expression| match e {
        Expression::Happy => Overrides {
            mouth: Override::Block,
            ..overrides(Expression::Blink)
        },
        other => overrides(other),
    };
    let face = compose_with(
        &weights(&[(Expression::Happy, 0.3), (Expression::Aa, 1.0)]),
        mouthy,
    );
    assert_eq!(face.get(Expression::Aa), 0.0);
}

#[test]
fn the_ease_draws_the_composed_face_and_the_eyes_obey_the_look_at() {
    let mut ease = Ease::default();
    for (e, w) in [(Expression::Happy, 1.0), (Expression::Blink, 1.0)] {
        ease.take(
            Command::Pick(Pick {
                expression: e,
                weight: w,
                hold: None,
            }),
            0.0,
        );
    }
    let mut t = 0.0;
    while t < 1.0 {
        ease.step(t);
        t += DT;
    }
    assert!(
        (ease.drawn(Expression::Blink) - 1.0).abs() < 1e-3,
        "the raw layer keeps the pick"
    );
    let face = ease.face();
    assert!(
        face.get(Expression::Blink) < 1e-3,
        "the composed face does not"
    );
    assert!(face.get(Expression::Happy) > 0.99);
}

// ---------------------------------------------------------------- the gaze split

fn settle(gaze: &mut Gaze, seconds: f64) {
    let mut t = 0.0;
    while t < seconds {
        gaze.step(DT as f32);
        t += DT;
    }
}

#[test]
fn the_split_shares_the_aim_by_bevy_vrm1_s_weights_and_the_eyes_lead() {
    let sum: f32 = SPLIT.weights.iter().sum();
    assert!((sum - 1.0).abs() < 1e-6, "the body's shares sum to 1");
    let mut gaze = Gaze::default();
    gaze.aim(GazePick::Point { x: 0.5, y: 0.0 });
    let (yaw, _) = gaze.target();
    assert!((yaw - 22.5).abs() < 1e-4);
    // the first frame: the body has barely moved, the eyes are already on it (to their reach)
    gaze.step(DT as f32);
    let first = gaze.pose();
    assert!(first.head_total().0 < 5.0, "{first:?}");
    assert!((first.eyes.0 - SPLIT.eyes_max.0).abs() < 1e-4, "{first:?}");
    // settled: the body carries the whole turn by its shares, the eyes are back to center
    settle(&mut gaze, 2.0);
    assert!(!gaze.step(DT as f32), "at rest");
    let pose = gaze.pose();
    for (i, (y, p)) in pose.body.iter().enumerate() {
        assert!((y - 22.5 * SPLIT.weights[i]).abs() < 0.05, "{i}: {y}");
        assert_eq!(*p, 0.0);
    }
    assert!(pose.eyes.0.abs() < 0.1, "{pose:?}");
    assert!((pose.aim().0 - 22.5).abs() < 0.1);
}

#[test]
fn a_far_aim_saturates_each_bone_and_the_eyes_take_the_rest_to_their_reach() {
    let mut gaze = Gaze::default();
    gaze.aim(GazePick::Point { x: 1.0, y: -1.0 });
    // a 45° yaw and a 30° pitch are inside the contract's limits; push past them by hand
    gaze.split.weights = [0.5, 0.5, 0.5, 0.5];
    gaze.split.pitch_max = [0.0, 0.0, 5.0, 5.0];
    settle(&mut gaze, 3.0);
    let pose = gaze.pose();
    for (i, (y, p)) in pose.body.iter().enumerate() {
        assert!(y.abs() <= gaze.split.yaw_max[i] + 1e-4, "{i}: {y}");
        assert!(p.abs() <= gaze.split.pitch_max[i] + 1e-4, "{i}: {p}");
    }
    assert_eq!(pose.body[0].1, 0.0, "the spine only turns");
    assert!((pose.head_total().1 + 10.0).abs() < 0.05, "{pose:?}");
    assert!(
        (pose.eyes.1 + SPLIT.eyes_max.1).abs() < 1e-4,
        "the eyes take the rest, to their reach"
    );
}

#[test]
fn focus_targets_map_to_picks_and_a_bad_point_is_refused() {
    assert_eq!(
        GazePick::from_focus("user", None, None),
        Some(GazePick::User)
    );
    assert_eq!(
        GazePick::from_focus("away", None, None),
        Some(GazePick::Away)
    );
    assert!(GazePick::Up.angles().1 > 0.0 && GazePick::Down.angles().1 < 0.0);
    assert_eq!(
        GazePick::from_focus("point", Some(0.2), Some(-0.3)),
        Some(GazePick::Point { x: 0.2, y: -0.3 })
    );
    assert_eq!(GazePick::from_focus("point", Some(1.5), Some(0.0)), None);
    assert_eq!(GazePick::from_focus("point", Some(0.5), None), None);
    assert_eq!(GazePick::from_focus("left", None, None), None);
}

#[test]
fn a_gaze_command_moves_the_ease_then_it_rests() {
    let mut ease = Ease::default();
    ease.take(Command::Gaze(GazePick::Away), 0.0);
    let (moving, _) = ease.step(0.0);
    assert!(!moving || ease.gaze_pose().eyes.0 > 0.0);
    let mut t = DT;
    let mut moving = true;
    while t < 3.0 && moving {
        moving = ease.step(t).0;
        t += DT;
    }
    assert!(!moving, "the gaze settles");
    assert!((ease.gaze_pose().aim().0 - GazePick::Away.angles().0).abs() < 0.1);
    assert_eq!(
        ease.next_release(),
        None,
        "a settled gaze schedules nothing"
    );
}

// ---------------------------------------------------------------- the clip retarget

fn normalize(local: Quat, global: Quat, pose: Quat) -> Quat {
    (global * local.inverse() * pose * global.inverse()).normalize()
}

#[test]
fn identity_rests_pass_a_pose_through() {
    let pose = Quat::from_axis_angle([0.3, 1.0, 0.2], 0.7);
    assert!(Rests::NORMALIZED.retarget(pose).same_as(pose, 1e-6));
}

#[test]
fn a_clip_retargets_onto_a_rig_modeled_in_another_rest_and_means_the_same_motion() {
    // the source bone rests rotated one way, the destination another (a Meshy fox's bone axes, say)
    let rests = Rests {
        src_local: Quat::from_axis_angle([0.0, 0.0, 1.0], 0.6),
        src_global: Quat::from_axis_angle([1.0, 0.0, 0.0], -0.3)
            * Quat::from_axis_angle([0.0, 0.0, 1.0], 0.6),
        dst_local: Quat::from_axis_angle([1.0, 0.0, 0.0], 0.4),
        dst_global: Quat::from_axis_angle([0.0, 0.0, 1.0], -0.2)
            * Quat::from_axis_angle([1.0, 0.0, 0.0], 0.4),
    };
    let src_pose = Quat::from_axis_angle([0.0, 1.0, 0.0], 0.8) * rests.src_local;
    let dst_pose = rests.retarget(src_pose);
    let src_n = normalize(rests.src_local, rests.src_global, src_pose);
    let dst_n = normalize(rests.dst_local, rests.dst_global, dst_pose);
    assert!(src_n.same_as(dst_n, 1e-5), "{src_n:?} vs {dst_n:?}");
    // the source at rest plays as the destination at rest
    assert!(rests
        .retarget(rests.src_local)
        .same_as(rests.dst_local, 1e-5));
}

// ---------------------------------------------------------------- the director

fn face(name: &str) -> director::FacePick {
    face_named(name).expect("a face").pick(1.0)
}

#[test]
fn red_a_flickering_answer_stream_cannot_swap_the_face_inside_the_dwell() {
    // master: every 0.3 s reply became picks at once (happy, sad, happy, ...): ten swaps in three seconds
    let mut d = Director::seeded(1);
    let names = ["happy", "sad"];
    let mut shown = Vec::new();
    let mut t = 0.0;
    let mut k = 0;
    while t < 3.0 {
        if (t / 0.3_f64).floor() as usize >= k {
            d.offer(face(names[k % 2]), t);
            k += 1;
        }
        d.update(t, false);
        if let Some(name) = d.current()
            && shown.last() != Some(&name)
        {
            shown.push(name);
        }
        t += DT;
    }
    let swaps = shown.len().saturating_sub(1);
    assert!(
        swaps as f64 <= (3.0 / DWELL_S).ceil(),
        "{swaps} swaps: {shown:?}"
    );
    assert!(d.counts.deferred > 0);
}

#[test]
fn a_face_waits_out_the_dwell_an_alert_one_cuts_in_and_a_renewal_extends_the_hold() {
    let mut d = Director::seeded(2);
    assert_eq!(d.offer(face("happy"), 0.0), Uptake::Started);
    assert_eq!(d.offer(face("sad"), 0.5), Uptake::Deferred);
    d.update(1.0, false);
    assert_eq!(d.current(), Some("happy"));
    d.update(DWELL_S + 0.01, false);
    assert_eq!(
        d.current(),
        Some("sad"),
        "the pending face starts when the dwell ends"
    );
    assert_eq!(
        d.offer(face("surprised"), DWELL_S + 0.1),
        Uptake::Started,
        "alert cuts in"
    );
    assert_eq!(d.offer(face("surprised"), 3.0), Uptake::Renewed);
    // renewals hold it, but never past RENEW_MAX_S from its start
    let start = DWELL_S + 0.1;
    let mut t = 3.0;
    while t < start + RENEW_MAX_S + 2.0 {
        if t < start + RENEW_MAX_S - 0.5 {
            assert_eq!(d.offer(face("surprised"), t), Uptake::Renewed);
        }
        d.update(t, false);
        t += 0.5;
    }
    assert_eq!(
        d.current(),
        None,
        "let go after {RENEW_MAX_S} s of renewals and its release"
    );
}

#[test]
fn no_preset_passes_the_apex_cap_and_each_family_rises_at_its_own_onset() {
    for seed in 0..20 {
        let mut d = Director::seeded(seed);
        d.offer(face("joyful"), 0.0);
        let mut t = 0.0;
        while t < HOLD_S + 1.0 {
            let (w, _) = d.update(t, false);
            assert!(
                w[Expression::Happy.index()] <= APEX_CAP + 1e-6,
                "seed {seed} at {t}"
            );
            t += DT;
        }
    }
    assert!(timing(Family::Alert).onset_s < timing(Family::Warm).onset_s);
    assert!(timing(Family::Warm).onset_s < timing(Family::Down).onset_s);
    // an alert face reaches most of its apex sooner than a down one
    let reach = |name: &str, e: Expression| {
        let mut d = Director::seeded(3);
        d.offer(face(name), 0.0);
        let mut t = 0.0;
        loop {
            let (w, _) = d.update(t, false);
            if w[e.index()] >= 0.5 * APEX_CAP * 0.85 {
                return t;
            }
            t += DT;
            assert!(t < 2.0);
        }
    };
    assert!(reach("shocked", Expression::Surprised) < reach("sad", Expression::Sad));
}

#[test]
fn neutral_lets_the_face_go_and_the_blinks_stop_so_the_view_rests() {
    let mut d = Director::seeded(4);
    d.offer(face("happy"), 0.0);
    let mut t = 0.0;
    let mut blinks_while_held = 0;
    while t < 7.0 {
        // renewed every 3 s, so it is held the whole 7 s (the schedule blinks within 6 s)
        if (t % 3.0) < DT {
            d.offer(face("happy"), t);
        }
        let (w, _) = d.update(t, false);
        if w[Expression::Blink.index()] > 0.5 {
            blinks_while_held += 1;
        }
        t += DT;
    }
    assert!(blinks_while_held > 0, "a held face blinks");
    d.offer(face("neutral"), t);
    let mut moving = true;
    let end = t + 2.0;
    while t < end {
        moving = d.update(t, false).1;
        t += DT;
    }
    assert_eq!(d.current(), None);
    assert!(!moving);
    let (w, _) = d.update(t, false);
    assert!(w.iter().all(|v| *v == 0.0), "{w:?}");
    assert_eq!(d.next_event(), None, "nothing scheduled: the view rests");
}

#[test]
fn the_blink_schedule_keeps_its_gaps_and_replays_exactly() {
    let run = |seed| {
        let mut d = Director::seeded(seed);
        let mut starts = Vec::new();
        let mut was = false;
        let mut t = 0.0;
        while t < 40.0 {
            let (w, _) = d.update(t, true);
            let on = w[Expression::Blink.index()] > 0.0;
            if on && !was {
                starts.push(t);
            }
            was = on;
            t += DT;
        }
        starts
    };
    let a = run(9);
    assert_eq!(a, run(9), "seeded: the same stream replays exactly");
    assert!(
        a.len() >= 40.0 as usize / 6 && a.len() <= 40,
        "{} blinks",
        a.len()
    );
    for pair in a.windows(2) {
        let gap = pair[1] - pair[0];
        // a double blink's second lid follows within 0.35 s; otherwise the schedule's 2.4 to 6 s (plus a blink)
        assert!(
            gap < 0.35 || (gap >= BLINK_EVERY_S.0 - DT && gap <= BLINK_EVERY_S.1 + 0.4),
            "gap {gap}"
        );
    }
}

#[test]
fn a_face_command_runs_the_director_inside_the_ease_and_wakes_the_view_at_its_moments() {
    let mut ease = Ease::default();
    ease.take(Command::Face(Mood::Happy.face(1.0)), 0.0);
    let mut t = 0.0;
    let mut peak = 0.0f32;
    while t < 1.0 {
        ease.step(t);
        peak = peak.max(ease.face().get(Expression::Happy));
        t += DT;
    }
    assert!(peak > 0.6 && peak <= APEX_CAP + 1e-6, "{peak}");
    assert!(
        ease.next_release().is_some(),
        "a held face wakes the view at its next moment"
    );
    ease.take(Command::Face(Mood::Neutral.face(1.0)), 1.5);
    let mut moving = true;
    t = 1.5;
    while t < 3.5 {
        moving = ease.step(t).0;
        t += DT;
    }
    assert!(!moving);
    assert_eq!(ease.face().get(Expression::Happy), 0.0);
    assert_eq!(ease.next_release(), None);
}

// ---------------------------------------------------------------- the question set and the gate

const FIXTURE: &str = include_str!("../../tests/fixtures/avatar-instinct.v1.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).expect("the fixture parses")
}

#[test]
fn the_fixture_request_is_the_one_the_module_builds() {
    let built = serde_json::to_value(instinct_request(fixture_state(), &FOX_CLIPS)).unwrap();
    assert_eq!(fixture()["request"], built);
    let parsed: DecisionRequest = serde_json::from_value(fixture()["request"].clone()).unwrap();
    assert_eq!(parsed.questions.len(), 5);
    assert_eq!(FACES.len(), 22);
    assert_eq!(REACTIONS.len(), 9);
}

fn short_answer(a: &Value) -> DecisionAnswer {
    let pair = |k: &str| {
        let v = &a[k];
        (v[0].as_str().unwrap(), v[1].as_f64().unwrap())
    };
    instinct_answer(
        a["performs"].as_f64().unwrap(),
        pair("what"),
        pair("reaction"),
        pair("face"),
        a["energy"].as_str().unwrap(),
    )
}

#[test]
fn red_the_transcript_replay_through_a_fake_endpoint_gates_every_pick() {
    // master had no gate: the step at t 1.4 (a reaction at 0.7) fired
    let doc = fixture();
    let replay = doc["replay"].as_array().unwrap();
    let mut endpoint = FakeStream::new(replay.iter().map(|s| Some(short_answer(&s["answer"]))));
    let mut gate = Gate::default();
    for step in replay {
        let request = instinct_request(Value::from(step["words"].as_str().unwrap()), &FOX_CLIPS);
        let answer = endpoint.ask(&request).expect("the fake endpoint answers");
        let gated = gate.gate(
            &request,
            &answer,
            &FOX_CLIPS,
            step["last"].as_bool().unwrap(),
            step["t"].as_f64().unwrap(),
        );
        let why = step["why"].as_str().unwrap();
        assert!(gated.abstained.is_empty(), "{why}: {:?}", gated.abstained);
        let expect = &step["expect"];
        assert_eq!(
            gated.face.as_ref().map(|(f, _)| f.name),
            expect["face"].as_str(),
            "{why}"
        );
        assert_eq!(
            gated.reaction.map(|(r, _)| r),
            expect["reaction"].as_str(),
            "{why}"
        );
        assert_eq!(gated.clip.map(|(c, _)| c), expect["clip"].as_str(), "{why}");
        assert_eq!(gated.veto, expect["veto"].as_bool().unwrap(), "{why}");
    }
    assert_eq!(endpoint.asked, replay.len());
    assert_eq!(gate.counts.reactions, 2);
    assert_eq!(gate.counts.reactions_cooling, 1);
    assert!(gate.counts.reactions_under >= 2);
}

#[test]
fn a_refused_answer_abstains_for_its_question_alone() {
    let doc = fixture();
    let refused = &doc["refused"];
    let answer: DecisionAnswer = serde_json::from_value(refused["answer"].clone()).unwrap();
    let request = instinct_request(fixture_state(), &FOX_CLIPS);
    let gated = Gate::default().gate(&request, &answer, &FOX_CLIPS, false, 0.0);
    let abstained: Vec<&str> = gated.abstained.iter().map(|(q, _)| q.as_str()).collect();
    let expected: Vec<&str> = refused["expect"]["abstained"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(abstained, expected);
    assert!(gated.face.is_none() && gated.reaction.is_none() && gated.energy.is_none());
}

#[test]
fn an_action_clip_needs_a_spoken_commitment_a_gesture_does_not() {
    let wave = Clip {
        name: "wave",
        action: false,
        when: "waving hello",
    };
    let dance = Clip {
        name: "dance",
        action: true,
        when: "dancing",
    };
    let clips = [wave, dance];
    let request = instinct_request(fixture_state(), &clips);
    let ask = |what: (&str, f64), performs: f64| {
        let answer = instinct_answer(performs, what, ("none", 1.0), ("neutral", 1.0), "moderate");
        Gate::default()
            .gate(&request, &answer, &clips, false, 0.0)
            .clip
    };
    assert_eq!(ask(("wave", 0.9), 0.05).map(|c| c.0), Some("wave"));
    assert_eq!(ask(("dance", 0.9), 0.3).map(|c| c.0), None);
    assert_eq!(ask(("dance", 0.9), 0.7).map(|c| c.0), Some("dance"));
    assert_eq!(
        ask(("wave", 0.75), 0.9).map(|c| c.0),
        None,
        "a partial gesture needs 0.8"
    );
}

#[test]
fn the_expression_question_reaches_the_director_only_when_sure() {
    let request = expression_request(serde_json::json!({ "utterance": "hi" }));
    let sure = expression_answer(Mood::Happy, &[(Mood::Happy, 0.8), (Mood::Neutral, 0.2)]);
    let (pick, p) = face_from_answer(&request, &sure).unwrap().expect("sure");
    assert_eq!(pick.name, "happy");
    assert!((p - 0.8).abs() < 1e-9);
    let unsure = expression_answer(
        Mood::Happy,
        &[
            (Mood::Happy, 0.5),
            (Mood::Relaxed, 0.3),
            (Mood::Neutral, 0.2),
        ],
    );
    assert_eq!(face_from_answer(&request, &unsure).unwrap(), None);
    let broken = expression_answer(Mood::Happy, &[(Mood::Happy, 0.5)]);
    assert!(matches!(
        face_from_answer(&request, &broken),
        Err(PickError::Refused { .. })
    ));
    // the pick held through the director is capped; the raw picks are not changed
    let full = expression_answer(Mood::Happy, &[(Mood::Happy, 1.0)]);
    let picks = picks_from_answer(&request, &full, Some(Duration::from_millis(1))).unwrap();
    assert!(picks.iter().any(|p| p.weight > APEX_CAP));
}
