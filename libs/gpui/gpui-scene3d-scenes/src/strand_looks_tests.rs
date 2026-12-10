//! The strand looks' numbers: the Vulpi Mark's fields, the coat's roots, what the ear derives from a level, the release
//! to rest and the ladder's tiers. No GPU here: the scene itself is held by tests/strand_looks/gate.rs (the budgets,
//! the rest rule, the still, the silhouette at the fox window's stage).

use super::strand_looks::ear::{Ear, HIST, ONSETS};
use super::strand_looks::form::{self, ROOT_FLOATS};
use super::strand_looks::*;

#[test]
fn the_mark_is_a_head_with_two_ears_a_visor_and_nothing_between_the_ears() {
    assert!(form::head([0.0, 0.0]) < 0.0, "the face");
    assert!(form::head([0.66, 0.80]) < 0.0, "an ear's tip");
    assert!(form::head([-0.66, 0.80]) < 0.0, "the mark is mirrored");
    assert!(
        form::head([0.0, 0.60]) > 0.0,
        "above the crown, between the ears"
    );
    assert!(form::head([0.97, 0.5]) > 0.0, "beside an ear");
    assert!(form::visor([0.0, -0.6]) < 0.0 && form::head([0.0, -0.6]) < 0.0);
    assert!(form::ear([0.6, 0.4]) < 0.0 && form::ear([0.0, 0.0]) > 0.0);
    let (visor, ear, face, out) = (
        form::tone([0.0, -0.6]),
        form::tone([0.6, 0.4]),
        form::tone([0.0, 0.05]),
        form::tone([0.0, 0.6]),
    );
    assert!(visor > ear && ear > face && face > 0.2 && out == 0.0);
    assert_eq!(form::height([0.0, 0.6]), 0.0);
    assert!(
        form::height([0.0, -0.5]) > form::height([0.6, -0.2]),
        "the snout stands proud"
    );
}

#[test]
fn half_floats_round_trip_the_fields_range() {
    assert_eq!(form::half(0.0), 0);
    assert_eq!(form::half(1.0), 0x3c00);
    assert_eq!(form::half(-2.0), 0xc000);
    assert_eq!(form::half(0.5), 0x3800);
    let [a, b] = form::textures();
    assert_eq!(a.len(), form::SIDE * form::SIDE * 8);
    assert_eq!(b.len(), a.len());
}

#[test]
fn the_roots_cover_the_head_evenly_in_any_shorter_run() {
    let roots = form::roots(4000);
    assert_eq!(roots.len(), 4000 * ROOT_FLOATS);
    let rows: Vec<&[f32]> = roots.chunks(ROOT_FLOATS).collect();
    for r in &rows {
        assert!(form::head([r[0], r[1]]) < 0.0, "a root outside the head");
        let lay = (r[2] * r[2] + r[3] * r[3]).sqrt();
        assert!(
            (lay - 1.0).abs() < 1e-3,
            "a lay that is not a direction: {lay}"
        );
    }
    for run in [300, 1000, 4000] {
        let left = rows[..run].iter().filter(|r| r[0] < 0.0).count() as f32 / run as f32;
        let top = rows[..run].iter().filter(|r| r[1] > -0.2).count() as f32 / run as f32;
        assert!(
            (left - 0.5).abs() < 0.06,
            "the first {run}: {left} on the left"
        );
        assert!(
            (0.3..0.7).contains(&top),
            "the first {run}: {top} above the middle"
        );
    }
    let guards = rows.iter().filter(|r| r[11] > 0.5).count() as f32 / 4000.0;
    assert!(
        (0.07..0.16).contains(&guards),
        "one hair in nine is a guard hair: {guards}"
    );
    // the same roots every time: a rung draws a prefix of the richest's
    assert_eq!(form::roots(100), roots[..100 * ROOT_FLOATS]);
}

fn syllables(ear: &mut Ear, seconds: f32, amp: f32) {
    for k in 0..(seconds * 60.0) as usize {
        let t = k as f32 / 60.0;
        ear.step(amp * (0.5 - 0.5 * (std::f32::consts::TAU * 4.6 * t).cos()));
    }
}

#[test]
fn the_ear_hears_onsets_and_a_loud_word_but_not_a_loud_track() {
    let mut ear = Ear::default();
    for _ in 0..120 {
        ear.step(0.0);
    }
    assert!(
        ear.block(1.0).iter().skip(ONSETS * 4).all(|v| *v == 0.0),
        "silence is flat"
    );
    assert_eq!(ear.block(1.0).len(), (ONSETS + HIST) * 4);
    syllables(&mut ear, 1.5, 0.5);
    let onsets = ear.onsets.iter().filter(|o| o[1] > 0.0).count();
    assert_eq!(
        onsets, ONSETS,
        "every syllable's rise is an onset (the newest kept)"
    );
    assert!(ear.onsets[0][0] < 0.25, "the newest onset is recent");
    assert!(
        ear.loud < 0.2,
        "ordinary syllables are not loud: {}",
        ear.loud
    );
    for _ in 0..8 {
        ear.step(1.0);
    }
    assert!(
        ear.loud > 0.8,
        "a word well above the rest is loud: {}",
        ear.loud
    );
    // a track that sits at 1.0 (the Glyph player's level through speech) stops being loud: loud is relative
    for _ in 0..180 {
        ear.step(1.0);
    }
    assert!(
        ear.loud < 0.2,
        "a held level is the new ordinary: {}",
        ear.loud
    );
    assert!(ear.spring > 0.9 && ear.slow > 0.9);
}

#[test]
fn the_ear_holds_a_level_to_zero_to_one_and_hears_a_non_number_as_silence() {
    let mut wild = Ear::default();
    let mut tame = Ear::default();
    for k in 0..90 {
        let (a, b) = match k % 3 {
            0 => (f32::NAN, 0.0),
            1 => (-1.0, 0.0),
            _ => (5.0, 1.0),
        };
        wild.step(a);
        tame.step(b);
    }
    wild.step(f32::INFINITY);
    tame.step(0.0);
    let (wild, tame) = (wild.block(1.0), tame.block(1.0));
    assert!(
        wild.iter().all(|v| v.is_finite()),
        "nothing in the history is not a number"
    );
    assert_eq!(wild, tame, "NaN and -1 are silence, 5 is 1");
    assert!(
        wild[ONSETS * 4..]
            .iter()
            .step_by(4)
            .all(|level| (0.0..=1.0).contains(level)),
        "the level stays in 0..1"
    );
}

#[test]
fn the_sprung_follower_overshoots_and_settles_inside_the_rest_time() {
    let mut ear = Ear::default();
    let mut peak = 0.0f32;
    for _ in 0..60 {
        ear.step(1.0);
        peak = peak.max(ear.spring);
    }
    assert!(peak > 1.1, "it overshoots: {peak}");
    for _ in 0..(AFTER_S * 60.0) as usize {
        ear.step(0.0);
    }
    assert!(
        ear.spring.abs() < 0.03,
        "settled by the rest: {}",
        ear.spring
    );
}

#[test]
fn the_voice_is_released_to_nothing_by_the_rest() {
    assert_eq!(release(0.0), 1.0);
    assert_eq!(
        release(AFTER_S * 0.5),
        1.0,
        "whole while the wave still travels"
    );
    assert_eq!(release(AFTER_S), 0.0);
    let mut last = 1.0;
    for k in 0..=24 {
        let r = release(AFTER_S * f64::from(k) / 24.0);
        assert!(r <= last, "it only falls");
        last = r;
    }
    let mut ear = Ear::default();
    syllables(&mut ear, 1.0, 0.8);
    assert!(ear
        .block(0.0)
        .iter()
        .skip(1)
        .step_by(4)
        .take(ONSETS)
        .all(|v| *v == 0.0));
    assert!(
        ear.block(0.0)[ONSETS * 4..].iter().all(|v| *v == 0.0),
        "the picture at rest"
    );
}

#[test]
fn a_voice_that_returns_during_the_settle_eases_in_and_the_release_is_never_delayed() {
    // settling at a third of the voice, the voice returns: a frame later the share has moved a frame's worth
    let frame = 1.0 / 60.0;
    let next = eased(0.3, 1.0, frame);
    assert!(next > 0.3 && next < 0.5, "no jump to 1: {next}");
    let mut share = 0.3;
    let mut frames = 0;
    while share < 1.0 {
        let before = share;
        share = eased(share, 1.0, frame);
        assert!(share - before <= (frame / RETURN_S) as f32 + 1e-6);
        frames += 1;
    }
    assert!(
        (4..=6).contains(&frames),
        "back to whole in about {RETURN_S} s: {frames} frames"
    );
    // the release is followed at once, and a long gap between frames never overshoots
    assert_eq!(eased(1.0, 0.4, frame), 0.4);
    assert_eq!(eased(0.0, 1.0, 5.0), 1.0);
    assert_eq!(eased(0.6, 0.6, frame), 0.6);
}

#[test]
fn every_rung_down_draws_fewer_strands_and_the_styles_have_their_words() {
    for style in Fiber::ALL {
        assert_eq!(Fiber::parse(style.word()), Some(style));
        for rung in 1..RUNGS.len() {
            let (a, b) = (tier(style, rung - 1), tier(style, rung));
            assert!(b.strands < a.strands && b.segments <= a.segments && b.scale <= a.scale);
            assert!(b.width >= a.width, "a thinner rung draws wider strokes");
        }
        assert!(shader_for(style).contains("fn vs_main"));
    }
    assert_eq!(Fiber::parse("filaments"), None);
    assert_eq!(tier(Fiber::Pelt, 0).strands, MAX_HAIRS);
    let full = tier(Fiber::Carrier, 0);
    assert_eq!(
        full.strands_at(248),
        27,
        "the fox window's stage wants fewer traces"
    );
    assert_eq!(full.strands_at(1300), 46);
    assert_eq!(full.verts(Fiber::Carrier), 4 * 160 + 6);
    assert_eq!(tier(Fiber::Pelt, 0).verts(Fiber::Pelt), 12);
    assert!(tone_shader().contains("fn glow_hue") && tone_shader().contains("fn fs_tone"));
}
