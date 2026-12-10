//! The decision model's expression picks and the lip shapes on the VRM's presets.
//!
//! The question, the guard, the fake stream and the lip track run anywhere (no GPU, no model). `VRM_SECOND` names a
//! second model to load (any VRM 0.x or 1.0 on this machine); unset, that test passes without reading one.

use std::sync::atomic::Ordering::Relaxed;

use serde_json::json;

use super::tests::{asset, open, run, DT};
use super::*;
use crate::avatar::{
    DecisionAnswer, DecisionAnswerValue, DecisionQuestionType, DecisionRequest, Ease,
};
use vulpine_gpui_surface::offscreen::Offscreen;

fn weight_of(picks: &[Pick], e: Expression) -> Option<f32> {
    picks.iter().find(|p| p.expression == e).map(|p| p.weight)
}

#[test]
fn the_expression_question_is_a_decision_v1_choice_over_the_emotion_presets() {
    let q = expression_question();
    assert_eq!(q.kind, DecisionQuestionType::Choice);
    let options: Vec<String> = q
        .criteria
        .as_ref()
        .and_then(|c| c.as_object())
        .expect("a choice carries its criteria")
        .keys()
        .cloned()
        .collect();
    let mut want: Vec<String> = Mood::ALL.iter().map(|m| m.word().to_string()).collect();
    want.sort();
    let mut got = options.clone();
    got.sort();
    assert_eq!(
        got, want,
        "the options are the criteria keys and nothing else"
    );
    assert!(
        options.iter().any(|o| o == "neutral"),
        "the no-match option"
    );
    for m in Mood::ALL {
        assert_eq!(Mood::parse(m.word()), Some(m));
        // every emotion but neutral is a VRM preset the scene draws
        assert_eq!(m.expression().is_some(), m != Mood::Neutral);
    }
    let request = expression_request(json!({ "utterance": "We won!" }));
    assert_eq!(request.questions.len(), 1);
    // the wire round-trips
    let wire = serde_json::to_string(&request).unwrap();
    assert_eq!(
        serde_json::from_str::<DecisionRequest>(&wire).unwrap(),
        request
    );
}

#[test]
fn a_guarded_answer_s_probabilities_become_preset_weights_under_a_floor() {
    let request = expression_request(json!({}));
    let reply = expression_answer(
        Mood::Angry,
        &[(Mood::Angry, 0.7), (Mood::Sad, 0.2), (Mood::Neutral, 0.1)],
    );
    let picks = picks_from_answer(&request, &reply, None).unwrap();
    assert_eq!(
        picks.len(),
        5,
        "one pick a preset, so the last face eases out"
    );
    assert!((weight_of(&picks, Expression::Angry).unwrap() - 0.7).abs() < 1e-6);
    assert!((weight_of(&picks, Expression::Sad).unwrap() - 0.2).abs() < 1e-6);
    assert_eq!(weight_of(&picks, Expression::Happy), Some(0.0));
    assert!(
        picks.iter().all(|p| p.hold.is_none()),
        "held until the next answer"
    );
    // a runner-up under the floor is drawn at 0
    let reply = expression_answer(
        Mood::Happy,
        &[
            (Mood::Happy, 0.8),
            (Mood::Relaxed, 0.12),
            (Mood::Neutral, 0.08),
        ],
    );
    let picks = picks_from_answer(&request, &reply, None).unwrap();
    assert_eq!(weight_of(&picks, Expression::Relaxed), Some(0.0));
    // neutral moves no preset
    let reply = expression_answer(Mood::Neutral, &[(Mood::Neutral, 1.0)]);
    let picks = picks_from_answer(&request, &reply, None).unwrap();
    assert!(picks.iter().all(|p| p.weight == 0.0), "{picks:?}");
    // a choice with no probabilities (the guard allows one) is drawn at 1
    let reply = expression_answer(Mood::Surprised, &[]);
    let picks = picks_from_answer(&request, &reply, None).unwrap();
    assert_eq!(weight_of(&picks, Expression::Surprised), Some(1.0));
}

#[test]
fn a_reply_the_guard_refuses_becomes_no_pick() {
    let request = expression_request(json!({}));
    let refused = |reply: &DecisionAnswer| match picks_from_answer(&request, reply, None) {
        Err(PickError::Refused { reason, .. }) => reason,
        other => panic!("{other:?}"),
    };
    let off_menu = expression_answer(Mood::Happy, &[(Mood::Happy, 1.0)]);
    let mut smug = off_menu.clone();
    if let Some(DecisionAnswerValue::Choice { choice, .. }) = smug.answers.get_mut(QUESTION) {
        *choice = "smug".into();
    }
    assert_eq!(refused(&smug), "choice_not_in_criteria");
    let short = expression_answer(Mood::Happy, &[(Mood::Happy, 0.6), (Mood::Sad, 0.2)]);
    assert_eq!(refused(&short), "probabilities_do_not_sum");
    let argmax = expression_answer(Mood::Happy, &[(Mood::Happy, 0.3), (Mood::Sad, 0.7)]);
    assert_eq!(refused(&argmax), "argmax_is_not_choice");
    let mut extra = off_menu.clone();
    extra
        .answers
        .insert("gesture".into(), DecisionAnswerValue::Noul { noul: 0.5 });
    assert_eq!(refused(&extra), "answer_for_unasked_question");
    let mut typed = off_menu;
    typed
        .answers
        .insert(QUESTION.into(), DecisionAnswerValue::Noul { noul: 0.9 });
    assert_eq!(refused(&typed), "answer_type_mismatch");
}

#[test]
fn the_fake_stream_answers_in_order_and_abstains_when_it_runs_out() {
    let mut stream = FakeStream::new([
        Some(expression_answer(Mood::Happy, &[(Mood::Happy, 1.0)])),
        None,
    ]);
    let (reply, picks) = decide(&mut stream, json!({})).unwrap().unwrap();
    assert_eq!(reply.model, "fake");
    assert_eq!(weight_of(&picks, Expression::Happy), Some(1.0));
    assert!(decide(&mut stream, json!({})).is_none(), "an abstain");
    assert!(decide(&mut stream, json!({})).is_none(), "ran out");
    assert_eq!(stream.asked, 3);
    // the showcase's run: every reply passes the guard, and it loops
    let mut demo = FakeStream::demo();
    let mut moods = Vec::new();
    for _ in 0..7 {
        let (reply, _) = decide(&mut demo, json!({})).unwrap().unwrap();
        if let Some(DecisionAnswerValue::Choice { choice, .. }) = reply.answers.get(QUESTION) {
            moods.push(choice.clone());
        }
    }
    assert_eq!(moods.first(), moods.last(), "{moods:?}");
    assert_eq!(moods.len(), 7);
}

#[test]
fn a_lip_track_eases_between_its_cues_and_ends_closed() {
    let aa = [1.0, 0.0, 0.0, 0.0, 0.0];
    let ou = [0.0, 0.0, 0.8, 0.0, 0.0];
    let track = LipTrack::new([(100, ou), (0, aa)]);
    // sorted, and closed with a rest cue one ease after the last
    assert_eq!(track.cues().len(), 3);
    assert_eq!(track.cues()[2], (170, [0.0; 5]));
    assert_eq!(track.at(-1.0), [0.0; 5]);
    assert_eq!(track.at(LIP_EASE_MS), aa);
    let mid = track.at(100.0 + LIP_EASE_MS / 2.0);
    assert!(
        (mid[0] - 0.5).abs() < 1e-3 && (mid[2] - 0.4).abs() < 1e-3,
        "{mid:?}"
    );
    assert_eq!(track.at(1e9), [0.0; 5]);
    assert_eq!(track.settled_at(), 170.0 + LIP_EASE_MS);
    // weights are clamped and a NaN is 0
    let wild = LipTrack::new([(0, [2.0, f32::NAN, -1.0, 0.5, 0.0])]);
    assert_eq!(wild.cues()[0].1, [1.0, 0.0, 0.0, 0.5, 0.0]);
    assert_eq!(LipTrack::default().settled_at(), 0.0);
}

#[test]
fn a_lip_track_plays_through_the_ease_then_lets_go() {
    let mut ease = Ease::default();
    let track = LipTrack::new([(0, [0.0, 0.9, 0.0, 0.0, 0.0]), (200, [0.0; 5])]);
    ease.take(
        Command::Pick(Pick {
            expression: Expression::Aa,
            weight: 0.3,
            hold: None,
        }),
        1.0,
    );
    ease.take(Command::Speak(track), 1.0);
    let mut t = 1.0;
    let mut ih_max = 0.0f32;
    let mut frames = 0;
    while ease.step(t).0 {
        ih_max = ih_max.max(ease.drawn(Expression::Ih));
        // a vowel is drawn at the larger of its pick and the lips
        assert!(ease.drawn(Expression::Aa) >= ease.now[Expression::Aa.index()]);
        t += DT;
        frames += 1;
        assert!(frames < 120, "the lips never settled");
    }
    assert!(ih_max > 0.85, "{ih_max}");
    assert!(!ease.speaking());
    assert_eq!(ease.lips, [0.0; 5]);
    assert!(
        (ease.drawn(Expression::Aa) - 0.3).abs() < 1e-3,
        "the pick stays"
    );
    assert_eq!(ease.drawn(Expression::Ih), 0.0);
}

/// The largest change between two morph weight sets.
fn moved(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f32, f32::max)
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn a_decided_mood_moves_its_preset_s_morph_and_the_face_rests() {
    let path = asset(std::env::var_os("VRM_HAPPY"), "283_CoolTiger.vrm");
    let model = VrmModel::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    // the Cool Tiger is VRM 0.x: joy, fun, angry, sorrow, a/i/u/e/o and blink, no surprised
    for want in [
        "happy", "angry", "sad", "relaxed", "aa", "ih", "ou", "ee", "oh",
    ] {
        assert!(
            model.info.presets.contains(&want),
            "{want}: {:?}",
            model.info
        );
    }
    assert_eq!(model.info.missing, vec!["surprised"], "{:?}", model.info);
    let (gpu, mut scene, tx, probe) = open(&path);
    let off = Offscreen::new(&gpu, (320, 200));
    let mut t = 0.0;
    off.draw(&gpu, &mut scene, t, 1.0);
    let neutral: Vec<f32> = scene.weights().to_vec();
    // each emotion's preset, decided at full confidence, moves a morph, and the face rests on it
    let mut faces = Vec::new();
    let mut stream = FakeStream::new(
        [Mood::Happy, Mood::Angry, Mood::Sad, Mood::Relaxed]
            .map(|m| Some(expression_answer(m, &[(m, 1.0)]))),
    );
    for mood in [Mood::Happy, Mood::Angry, Mood::Sad, Mood::Relaxed] {
        let (_, picks) = decide(&mut stream, json!({})).unwrap().unwrap();
        for pick in picks {
            tx.send(Command::Pick(pick)).unwrap();
        }
        t += DT;
        let (n, wake) = run(&gpu, &off, &mut scene, &mut t, 200);
        assert!(
            matches!(wake, Wake::Idle),
            "{mood:?}: {wake:?} after {n} frames"
        );
        // the decided preset at 1, every other emotion eased out
        let w = scene.expression_weights();
        for other in Mood::ALL.iter().filter_map(|m| m.expression()) {
            let want = if Some(other) == mood.expression() {
                1.0
            } else {
                0.0
            };
            assert_eq!(w[other.index()], want, "{mood:?}: {other:?} in {w:?}");
        }
        let face = scene.weights().to_vec();
        let m = moved(&face, &neutral);
        assert!(
            m > 0.5,
            "{}: a decided {mood:?} moved no morph (largest change {m}); notes {:?}",
            path.display(),
            probe.notes.lock().unwrap()
        );
        assert!(matches!(
            scene.route(mood.expression().unwrap()),
            Route::Preset(_)
        ));
        faces.push(face);
    }
    // different faces, except where the file's presets are the same shape: the Cool Tiger's `joy` and `fun` (happy
    // and relaxed) both bind its morph 8 at 100, so those two faces are the same
    for i in 0..faces.len() {
        for j in i + 1..faces.len() {
            if (i, j) == (0, 3) {
                assert!(
                    moved(&faces[i], &faces[j]) < 1e-3,
                    "joy and fun are one shape"
                );
                continue;
            }
            assert!(
                moved(&faces[i], &faces[j]) > 0.1,
                "faces {i} and {j} are the same"
            );
        }
    }
    // an unsure answer draws a fainter face: probabilities are the weights
    let reply = expression_answer(
        Mood::Angry,
        &[(Mood::Angry, 0.6), (Mood::Sad, 0.25), (Mood::Neutral, 0.15)],
    );
    let picks = picks_from_answer(&expression_request(json!({})), &reply, None).unwrap();
    for pick in picks {
        tx.send(Command::Pick(pick)).unwrap();
    }
    t += DT;
    let (_, wake) = run(&gpu, &off, &mut scene, &mut t, 200);
    assert!(matches!(wake, Wake::Idle), "{wake:?}");
    let w = scene.expression_weights();
    assert!((w[Expression::Angry.index()] - 0.6).abs() < 2e-3, "{w:?}");
    assert!((w[Expression::Sad.index()] - 0.25).abs() < 2e-3, "{w:?}");
    // neutral: the face eases back to where it started and rests; a redraw at rest rests
    let reply = expression_answer(Mood::Neutral, &[(Mood::Neutral, 1.0)]);
    for pick in picks_from_answer(&expression_request(json!({})), &reply, None).unwrap() {
        tx.send(Command::Pick(pick)).unwrap();
    }
    t += DT;
    let (_, wake) = run(&gpu, &off, &mut scene, &mut t, 200);
    assert!(matches!(wake, Wake::Idle), "{wake:?}");
    assert!(moved(scene.weights(), &neutral) < 2e-3);
    assert!(matches!(
        off.draw(&gpu, &mut scene, t + 5.0, 1.0),
        Wake::Idle
    ));
    assert_eq!(
        probe.errors.load(Relaxed),
        0,
        "{:?}",
        probe.notes.lock().unwrap()
    );
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn a_viseme_track_moves_the_mouth_then_the_scene_rests() {
    let path = asset(std::env::var_os("VRM_HAPPY"), "283_CoolTiger.vrm");
    let (gpu, mut scene, tx, probe) = open(&path);
    let off = Offscreen::new(&gpu, (320, 200));
    let mut t = 0.0;
    off.draw(&gpu, &mut scene, t, 1.0);
    let neutral: Vec<f32> = scene.weights().to_vec();
    // one vowel a 120 ms cue, then the rest: aa, ih, ou, ee, oh
    let cue = |v: usize| {
        let mut lips = [0.0; 5];
        lips[v] = 1.0;
        (v as u64 * 120, lips)
    };
    let track = LipTrack::new((0..5).map(cue).chain([(600, [0.0; 5])]));
    let settled = track.settled_at();
    tx.send(Command::Speak(track)).unwrap();
    // each vowel, read where its cue has eased in, moves the mouth, each its own way
    let mut mouths: Vec<Vec<f32>> = Vec::new();
    let start = t + DT;
    let mut frames = 0;
    let mut sampled = 0;
    let rest = loop {
        t += DT;
        let wake = off.draw(&gpu, &mut scene, t, 1.0);
        frames += 1;
        let ms = (t - start) * 1000.0;
        if sampled < 5 && ms >= sampled as f64 * 120.0 + 90.0 {
            let lips = scene.lips();
            assert!(
                lips[sampled] > 0.9,
                "vowel {sampled} at {ms:.0} ms: {lips:?}"
            );
            mouths.push(scene.weights().to_vec());
            sampled += 1;
        }
        if !matches!(wake, Wake::Frame) || frames > 200 {
            break wake;
        }
    };
    assert_eq!(sampled, 5, "every vowel was read");
    for (v, mouth) in mouths.iter().enumerate() {
        let m = moved(mouth, &neutral);
        assert!(m > 0.5, "vowel {v} moved no morph (largest change {m})");
    }
    for i in 0..mouths.len() {
        for j in i + 1..mouths.len() {
            assert!(
                moved(&mouths[i], &mouths[j]) > 0.1,
                "vowels {i} and {j} look the same"
            );
        }
    }
    // the track settles, the mouth is closed again and the scene rests: 0 frames asked after it
    assert!(matches!(rest, Wake::Idle), "{rest:?} after {frames} frames");
    let spoke_ms = (t - start) * 1000.0;
    assert!(
        spoke_ms <= settled + 2.0 * DT * 1000.0,
        "{spoke_ms:.0} ms, settled at {settled}"
    );
    assert_eq!(scene.lips(), [0.0; 5]);
    assert!(moved(scene.weights(), &neutral) < 1e-6);
    assert_eq!(probe.lip_milli.load(Relaxed), 0);
    assert!(matches!(
        off.draw(&gpu, &mut scene, t + 5.0, 1.0),
        Wake::Idle
    ));
    assert_eq!(
        probe.errors.load(Relaxed),
        0,
        "{:?}",
        probe.notes.lock().unwrap()
    );
}

/// A second model, by path in `VRM_SECOND` (loaded locally, never copied anywhere): it loads, or is refused with a
/// reason, and the routes say which presets it reaches. Unset: nothing is read.
#[test]
#[ignore = "reads a VRM named by VRM_SECOND, local only: run by name with --ignored"]
fn a_second_model_loads_or_is_refused_with_a_reason() {
    let Some(path) = std::env::var_os("VRM_SECOND").map(std::path::PathBuf::from) else {
        return;
    };
    match VrmModel::load(&path) {
        Ok(model) => {
            let i = &model.info;
            println!(
                "VRM_SECOND loaded: VRM {}, {} meshes, {} MToon, {} expressions, presets {:?}, missing {:?}",
                i.version,
                i.meshes,
                i.mtoon_materials,
                i.expressions.len(),
                i.presets,
                i.missing
            );
            let (gpu, mut scene, tx, probe) = open(&path);
            let off = Offscreen::new(&gpu, (320, 200));
            let mut t = 0.0;
            off.draw(&gpu, &mut scene, t, 1.0);
            let (_, picks) = decide(&mut FakeStream::demo(), json!({})).unwrap().unwrap();
            for pick in picks {
                tx.send(Command::Pick(pick)).unwrap();
            }
            t += DT;
            let (n, wake) = run(&gpu, &off, &mut scene, &mut t, 200);
            println!(
                "VRM_SECOND happy: rest {wake:?} after {n} frames, largest morph {}, errors {}",
                probe.weight_milli.load(Relaxed) as f64 / 1e3,
                probe.errors.load(Relaxed)
            );
            assert!(matches!(wake, Wake::Idle));
        }
        Err(e) => println!("VRM_SECOND refused: {e}"),
    }
}
