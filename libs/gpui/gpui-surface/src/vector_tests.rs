//! The player's limits, its frames by hash, and its rest.

use super::*;

const TWO_FILL: &[u8] = include_bytes!("../tests/fixtures/two-fill.json");

fn player() -> VectorPlayer {
    VectorPlayer::from_lottie(TWO_FILL, Limits::default()).expect("the fixture reads")
}

#[test]
fn vector_player_limits_refuse_oversize() {
    let one_node = Limits {
        max_nodes: 1,
        ..Limits::default()
    };
    match player().limits(one_node) {
        Err(Error::Limit { what, .. }) => assert_eq!(what, "nodes"),
        other => panic!("a one-node limit refuses the fixture: {other:?}"),
    }
    // the same limit at read time, and a byte cap under the file's size
    assert!(matches!(
        VectorPlayer::from_lottie(TWO_FILL, one_node),
        Err(Error::Limit { what: "nodes", .. })
    ));
    let few_bytes = Limits {
        max_bytes: 64,
        ..Limits::default()
    };
    assert!(matches!(
        VectorPlayer::from_lottie(TWO_FILL, few_bytes),
        Err(Error::Limit { what: "bytes", .. })
    ));
    // a deep nest is refused by depth
    let shallow = Limits {
        max_depth: 1,
        ..Limits::default()
    };
    assert!(matches!(player().limits(shallow), Err(Error::Limit { .. })));
    // and the default limits hold it
    assert!(player().limits(Limits::default()).is_ok());
}

/// The frame at `t` seconds into a looping play, drawn into 64 by 64 pixels, as its hash.
fn hash_at(t: f64) -> u64 {
    let mut p = player().play(LoopMode::Loop);
    p.advance(t);
    draws_hash(&p.draws(64.0, 64.0))
}

#[test]
fn vector_player_frame_hash_at_0_and_half() {
    let (h0, h5) = (hash_at(0.0), hash_at(0.5));
    assert_ne!(h0, h5, "the dot grows between 0 and 0.5 s");
    assert_eq!(h0, hash_at(0.0), "the same time draws the same frame");
    // the loop comes round: 1 s is the timeline's length
    assert_eq!(hash_at(1.0), h0);
    assert_eq!(
        (h0, h5),
        (FRAME_0, FRAME_HALF),
        "pinned frames: {h0:#x} {h5:#x}"
    );
}

// Pinned on an Apple-silicon Mac (aarch64-apple-darwin, the GPUI toolchain 1.98.1): the draw list's numbers are f64 math
// cast to f32, the same on every aarch64 Mac.
const FRAME_0: u64 = 0xabe9_fdc5_4f8b_ff3a;
const FRAME_HALF: u64 = 0xa3ea_e32a_ce08_8259;

#[test]
fn the_fixture_draws_two_fills_in_its_colours() {
    let draws = player().draws(64.0, 64.0);
    assert_eq!(draws.len(), 2, "{draws:?}");
    assert!(draws
        .iter()
        .all(|d| matches!(d.style, DrawStyle::Fill { .. })));
    // Lottie's first layer is on top: the ground draws first, the dot over it
    assert_eq!(draws[0].rgba, [0.95, 0.6, 0.2, 1.0]);
    assert_eq!(draws[1].rgba, [0.2, 0.4, 0.9, 1.0]);
}

#[test]
fn a_still_player_asks_for_nothing_and_shows_its_first_frame() {
    let p = player();
    assert!(!p.needs_frame());
    assert_eq!(p.time(), 0.0);
    let mut p = p;
    p.advance(0.4);
    assert_eq!(p.elapsed(), 0.0, "a still player counts no time");
}

#[test]
fn a_loop_plays_and_reduce_motion_holds_the_first_frame() {
    let mut p = player().play(LoopMode::Loop);
    assert!(p.needs_frame());
    p.advance(0.25);
    assert!((p.time() - 0.25).abs() < 1e-9);
    assert!(!p.needs_frame_reduced(true), "the system's Reduce Motion");
    assert_eq!(p.time_reduced(true), 0.0);
    let held = p.clone().reduce_motion(true);
    assert!(!held.needs_frame());
    assert_eq!(held.time(), 0.0);
    assert_eq!(held.draws(64.0, 64.0), player().draws(64.0, 64.0));
}

#[test]
fn a_once_rests_at_its_end() {
    let mut p = player().play(LoopMode::Once);
    p.advance(0.9);
    assert!(p.needs_frame());
    p.advance(0.2);
    assert!(!p.needs_frame(), "past its length it rests");
    assert!((p.time() - 1.0).abs() < 1e-9);
}

#[test]
fn a_marker_plays_its_own_span() {
    let p = player();
    assert!(p.has_marker("idle") && p.has_marker("speaking"));
    assert!(!p.has_marker("thinking"));
    let mut speaking = p.clone().marker("speaking").play(LoopMode::Loop);
    assert_eq!(speaking.span(), (0.5, 0.5));
    assert_eq!(speaking.time(), 0.5);
    speaking.advance(0.6);
    assert!((speaking.time() - 0.6).abs() < 1e-9, "{}", speaking.time());
    // under Reduce Motion the marker's first frame
    assert_eq!(speaking.time_reduced(true), 0.5);
    // an unknown marker plays the whole timeline
    assert_eq!(p.marker("thinking").span(), (0.0, 1.0));
}

#[test]
fn set_play_restarts_only_on_a_change() {
    let mut p = player();
    assert!(p.set_play(Some("idle"), Some(LoopMode::Loop)));
    p.advance(0.1);
    assert!(
        !p.set_play(Some("idle"), Some(LoopMode::Loop)),
        "the same play keeps its place"
    );
    assert!((p.elapsed() - 0.1).abs() < 1e-9);
    assert!(p.set_play(Some("speaking"), Some(LoopMode::Loop)));
    assert_eq!(p.elapsed(), 0.0);
    assert!(p.set_play(None, None));
    assert!(!p.needs_frame());
}

#[test]
fn ping_pong_comes_back() {
    assert_eq!(span_time(0.0, 1.0, 1.5, LoopMode::PingPong), 0.5);
    assert_eq!(span_time(0.0, 1.0, 0.25, LoopMode::PingPong), 0.25);
    assert_eq!(span_time(2.0, 1.0, 2.25, LoopMode::Loop), 2.25);
    assert_eq!(span_time(2.0, 0.0, 9.0, LoopMode::Loop), 2.0);
    assert_eq!(span_time(0.0, 1.0, f64::NAN, LoopMode::Loop), 0.0);
}

#[test]
fn a_hostile_document_is_refused_before_it_draws() {
    assert!(matches!(
        VectorPlayer::from_lottie(b"{\"layers\": 7}", Limits::default()),
        Err(Error::Invalid(_))
    ));
    assert!(VectorPlayer::from_lottie(b"not json", Limits::default()).is_err());
}

/// A Lottie of one shape layer holding `shapes` (written here so each test names its own hostile part).
fn one_layer(shapes: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "v": "5.7.4", "fr": 30, "ip": 0, "op": 30, "w": 64, "h": 64,
        "layers": [{"ty": 4, "ind": 1, "ip": 0, "op": 30, "st": 0, "ks": {},
            "shapes": [{"ty": "gr", "it": shapes}]}]
    }))
    .expect("json")
}

fn star(points: serde_json::Value) -> Vec<u8> {
    one_layer(serde_json::json!([
        {"ty": "sr", "sy": 1, "d": 1, "p": {"a": 0, "k": [32, 32]}, "or": {"a": 0, "k": 20},
         "ir": {"a": 0, "k": 10}, "os": {"a": 0, "k": 0}, "is": {"a": 0, "k": 0}, "r": {"a": 0, "k": 0},
         "pt": points},
        {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}, "o": {"a": 0, "k": 100}},
        {"ty": "tr"}
    ]))
}

#[test]
fn an_animated_star_of_a_billion_points_is_refused_before_it_draws() {
    let hostile = star(serde_json::json!({"a": 1, "k": [
        {"t": 0, "s": [5], "o": {"x": [0.4], "y": [0]}, "i": {"x": [0.6], "y": [1]}},
        {"t": 30, "s": [1_000_000_000]}
    ]}));
    match VectorPlayer::from_lottie(&hostile, Limits::default()) {
        Err(Error::Limit { what, .. }) => assert_eq!(what, "path points a star draws"),
        other => panic!(
            "refused before a frame: {:?}",
            other.map(|p| p.scene().stats())
        ),
    }
    // an easing that overshoots counts its reach: 5 to 2,000 points easing past 1.5x is over a mark's 50,000
    let overshoot = star(serde_json::json!({"a": 1, "k": [
        {"t": 0, "s": [5], "o": {"x": [0.4], "y": [0]}, "i": {"x": [0.6], "y": [6]}},
        {"t": 30, "s": [2_000]}
    ]}));
    assert!(matches!(
        VectorPlayer::from_lottie(&overshoot, mark_limits()),
        Err(Error::Limit { .. })
    ));
    // a star that moves from 5 to 8 points plays
    let fine = star(serde_json::json!({"a": 1, "k": [{"t": 0, "s": [5]}, {"t": 30, "s": [8]}]}));
    let p = VectorPlayer::from_lottie(&fine, mark_limits()).expect("a small star");
    assert_eq!(p.draws(64.0, 64.0).len(), 1);
}

fn dashed(dash: f64, gap: f64, offset: f64) -> Vec<u8> {
    one_layer(serde_json::json!([
        {"ty": "rc", "p": {"a": 0, "k": [32, 32]}, "s": {"a": 0, "k": [40, 40]}, "r": {"a": 0, "k": 0}},
        {"ty": "st", "c": {"a": 0, "k": [1, 1, 1, 1]}, "o": {"a": 0, "k": 100}, "w": {"a": 0, "k": 2},
         "lc": 1, "lj": 1, "d": [
            {"n": "d", "nm": "dash", "v": {"a": 0, "k": dash}},
            {"n": "g", "nm": "gap", "v": {"a": 0, "k": gap}},
            {"n": "o", "nm": "offset", "v": {"a": 0, "k": offset}}
        ]},
        {"ty": "tr"}
    ]))
}

fn stroke_dash(data: &[u8], size: f32) -> (Vec<f32>, Degrades) {
    let p = VectorPlayer::from_lottie(data, Limits::default()).expect("a dashed square");
    let (list, degrades) = draws_counted(p.scene(), 0.0, size, size);
    let dash = list
        .iter()
        .find_map(|d| match &d.style {
            DrawStyle::Stroke { dash, .. } => Some(dash.clone()),
            DrawStyle::Fill { .. } => None,
        })
        .expect("a stroke");
    (dash, degrades)
}

#[test]
fn a_dash_too_fine_to_tessellate_draws_solid() {
    // a thousandth of a unit: millions of dashes around the square
    let (dash, degrades) = stroke_dash(&dashed(0.001, 0.001, 0.0), 64.0);
    assert!(dash.is_empty(), "solid: {} dashes", dash.len());
    assert_eq!(degrades.dashes, 1);
    // a sane dash squashed by the box into under half a pixel a period draws solid too
    let (dash, degrades) = stroke_dash(&dashed(0.2, 0.2, 0.0), 32.0);
    assert!(dash.is_empty());
    assert_eq!(degrades.dashes, 1);
    // a coarse dash keeps its pattern, and an offset is counted
    let (dash, degrades) = stroke_dash(&dashed(6.0, 3.0, 2.0), 64.0);
    assert_eq!(dash, vec![6.0, 3.0]);
    assert_eq!((degrades.dashes, degrades.dash_offsets), (0, 1));
}

#[test]
fn a_point_past_f32_is_not_drawn() {
    let far = one_layer(serde_json::json!([
        {"ty": "rc", "p": {"a": 0, "k": [1e300, 32]}, "s": {"a": 0, "k": [8, 8]}, "r": {"a": 0, "k": 0}},
        {"ty": "fl", "c": {"a": 0, "k": [1, 1, 1, 1]}, "o": {"a": 0, "k": 100}},
        {"ty": "tr"}
    ]));
    let p = VectorPlayer::from_lottie(&far, Limits::default()).expect("reads");
    let (list, degrades) = draws_counted(p.scene(), 0.0, 64.0, 64.0);
    assert!(list.is_empty());
    assert_eq!(degrades.non_finite, 1);
}

#[test]
fn the_shown_time_sits_on_the_assets_frame_grid() {
    let mut p = player().play(LoopMode::Loop);
    p.advance(0.051);
    // 30 fps: 0.051 s is in frame 1, shown at 1/30 s
    assert!((p.frame_time(false) - 1.0 / 30.0).abs() < 1e-9);
    assert!((p.until_next_frame() - (2.0 / 30.0 - 0.051)).abs() < 1e-9);
    assert_eq!(p.frame_time(true), 0.0);
    assert!((p.time_after(0.25) - 0.25).abs() < 1e-9);
}
