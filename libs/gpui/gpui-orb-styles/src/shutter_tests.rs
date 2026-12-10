//! The hex iris shutter's timeline: ring by ring, rest, Reduce Motion, and its fragment through naga.

use super::*;
use crate::IRIS;

const RES: [f32; 2] = [256.0, 256.0];

/// One mic-off treatment for every style, the Iris included: the blades fill the orb's clip (the frame's inscribed
/// circle), with no bezel band and no per-style ring (the Iris layout lay inside its ring at 50.4 / 74 and left the
/// ring showing).
#[test]
fn every_style_shares_the_shutter_that_fills_the_clip() {
    for style in crate::STYLES {
        let l = ShutterLayout::for_style(style);
        assert_eq!(l, ShutterLayout::CLIP, "{}", style.id);
    }
    let c = ShutterLayout::CLIP;
    assert_eq!(c.outer, c.radius, "no bezel band");
    assert!(c.radius > 0.98 && c.radius <= 1.0, "the clip's edge");
    assert!(IRIS.id == "iris");
}

#[test]
fn opening_goes_ring_by_ring_from_the_centre_and_closing_from_the_outside() {
    let rings = 6;
    for p in [0.2f32, 0.4, 0.6] {
        let gone: Vec<f32> = (0..=rings).map(|k| ring_gone(k, rings, p, false)).collect();
        assert!(
            gone.windows(2).all(|w| w[0] >= w[1]),
            "opening {p}: {gone:?}"
        );
        let shut: Vec<f32> = (0..=rings).map(|k| ring_gone(k, rings, p, true)).collect();
        assert!(
            shut.windows(2).all(|w| w[0] >= w[1]),
            "closing {p}: {shut:?}"
        );
    }
    assert!(
        (0..=rings).all(|k| ring_gone(k, rings, 1.0, false) == 1.0),
        "all gone when open"
    );
    assert!(
        (0..=rings).all(|k| ring_gone(k, rings, 1.0, true) == 0.0),
        "all shut when closed"
    );
    assert!((0..=rings).all(|k| ring_gone(k, rings, 0.0, false) == 0.0));
}

#[test]
fn a_wake_plays_then_rests_open_and_draws_nothing() {
    let mut s = HexShutter::for_style(IRIS, false);
    let shut = s.frame(0.0, RES);
    assert!(
        shut.settled && shut.draw,
        "asleep: one still frame of closed blades"
    );
    assert!(s.set_awake(true, 1.0, false), "a wake starts a play");
    assert!(!s.set_awake(true, 1.05, false), "already waking");
    let mid = s.frame(1.0 + OPEN_S * 0.4, RES);
    assert!(!mid.settled && mid.draw);
    let [progress, closing, bezel, light] = mid.uniforms.motion();
    assert!(
        progress > 0.4 && progress < 0.6 && closing == 0.0,
        "{progress}"
    );
    assert_eq!(bezel, 1.0, "the bezel stays while the rings open");
    assert!(light > 0.8, "the bezel lights: {light}");
    let reflex = s.frame(1.0 + s.reflex_delay(), RES);
    assert_eq!(
        reflex.uniforms.motion()[0],
        1.0,
        "the last ring is open at the reflex"
    );
    let rest = s.frame(1.0 + OPEN_S, RES);
    assert!(rest.settled && !rest.draw, "open at rest: no pass");
    assert_eq!(rest.uniforms.motion()[2], 0.0, "the bezel has faded");
}

#[test]
fn a_sleep_closes_and_rests_shut_with_a_dim_bezel() {
    let mut s = HexShutter::for_style(IRIS, true);
    assert!(!s.frame(0.0, RES).draw);
    assert!(!s.set_awake(false, 2.0, false), "a sleep starts no reflex");
    let start = s.frame(2.0 + CLOSE_S * 0.1, RES);
    assert!(start.draw && !start.settled);
    assert!(
        start.uniforms.motion()[2] > 0.0 && start.uniforms.motion()[2] < 1.0,
        "the bezel fades in first"
    );
    let rest = s.frame(2.0 + CLOSE_S, RES);
    assert!(rest.settled && rest.draw);
    let [progress, closing, bezel, light] = rest.uniforms.motion();
    assert_eq!((progress, closing, bezel), (1.0, 1.0, 1.0));
    assert!((light - 0.15).abs() < 1e-6);
}

#[test]
fn reduce_motion_lands_a_wake_and_a_sleep_at_once() {
    let mut s = HexShutter::for_style(IRIS, false);
    assert!(
        !s.set_awake(true, 1.0, true),
        "no reflex under Reduce Motion"
    );
    let f = s.frame(1.0, RES);
    assert!(f.settled && !f.draw);
    s.set_awake(false, 2.0, true);
    let f = s.frame(2.0, RES);
    assert!(f.settled && f.draw);
}

#[test]
fn the_layout_covers_the_lens() {
    for style in crate::STYLES {
        let l = ShutterLayout::for_style(style);
        assert!(
            l.radius > 0.3 && l.outer >= l.radius && l.outer <= 1.0,
            "{}: {l:?}",
            style.id
        );
        // The cells on the last ring reach past the circle, so no gap shows at its edge.
        assert!(
            1.5 * l.cell() * l.rings_max() as f32 >= l.radius,
            "{}",
            style.id
        );
        assert!(l.rings_max() <= 12, "{}", style.id);
    }
}

#[test]
fn the_fragment_is_valid_wgsl_and_translates_to_metal() {
    let module = naga::front::wgsl::parse_str(SHUTTER_WGSL).expect("the shutter parses");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .expect("the shutter validates");
    naga::back::msl::write_string(
        &module,
        &info,
        &naga::back::msl::Options::default(),
        &naga::back::msl::PipelineOptions::default(),
    )
    .expect("the shutter translates to Metal");
    assert_eq!(SHUTTER_FLOATS * 4, 96, "ShutterUniforms is 96 bytes");
}

/// The seam a shut blade leaves is the 6 % of its cell where that is two pixels or more (a large stage), and two pixels
/// where it is not (the 260 px stage, the 128 px card); the fragment computes the same share and draws the seam in the
/// same warm grey.
#[test]
fn the_seams_are_two_pixels_or_more_and_the_fragment_mirrors_them() {
    let cell = ShutterLayout::CLIP.cell();
    let gap_px = |side: f32| 3f32.sqrt() * cell * seam_share(cell, 2.0 / side) * side / 2.0;
    for side in [96.0, 128.0, 260.0, 512.0, 1024.0] {
        assert!(
            gap_px(side) >= SEAM_PX - 1e-3,
            "{side} px: {}",
            gap_px(side)
        );
    }
    assert_eq!(
        seam_share(cell, 2.0 / 4096.0),
        0.06,
        "a large stage keeps the first seam share"
    );
    assert!((gap_px(260.0) - SEAM_PX).abs() < 1e-3);
    assert!(SHUTTER_WGSL.contains("return max(0.06, 2.0 * px / (SQ3 * size));"));
    let [r, g, b] = SEAM_LIGHT;
    assert!(
        SHUTTER_WGSL.contains(&format!("vec3f({r}, {g}, {b})")),
        "the fragment's seam colour is SEAM_LIGHT"
    );
}

/// The shut blades wear no asleep look. Slot 15 of the block, where the grey dither was mixed in, carries no look of
/// its own: for an orb style (the round stage's squareness) it is 0 shut, opening, open and closing. That the blades
/// draw plain is `shutter_look_tests`, on the GPU.
#[test]
fn the_blades_carry_no_asleep_look_in_the_block() {
    let mut s = HexShutter::for_style(IRIS, false);
    assert_eq!(s.frame(0.0, RES).uniforms.0[15], 0.0, "shut");
    s.set_awake(true, 1.0, false);
    assert_eq!(
        s.frame(1.0 + OPEN_S * 0.4, RES).uniforms.0[15],
        0.0,
        "opening"
    );
    assert_eq!(s.frame(1.0 + OPEN_S, RES).uniforms.0[15], 0.0, "open");
    s.set_awake(false, 2.0, false);
    assert_eq!(
        s.frame(2.0 + CLOSE_S * 0.6, RES).uniforms.0[15],
        0.0,
        "closing"
    );
}

/// A sleep turned back by a wake part way (the mic off, then on again) opens from where the blades are, not from shut:
/// the rings at the mirrored place, the light blended, and the pupil's reflex shortened to the rings left.
#[test]
fn a_play_turned_back_continues_from_where_it_is() {
    let shut = |f: &ShutterFrame| {
        let [progress, closing, _, _] = f.uniforms.motion();
        if closing > 0.5 {
            progress
        } else {
            1.0 - progress
        }
    };
    let mut s = HexShutter::for_style(IRIS, true);
    s.set_awake(false, 1.0, false);
    let before = s.frame(1.0 + CLOSE_S * 0.6, RES);
    assert!(
        s.set_awake(true, 1.0 + CLOSE_S * 0.6, false),
        "a wake starts a play"
    );
    let after = s.frame(1.0 + CLOSE_S * 0.6, RES);
    assert!(
        (shut(&before) - shut(&after)).abs() < 1e-4,
        "{} -> {}",
        shut(&before),
        shut(&after)
    );
    assert!(
        (before.uniforms.motion()[3] - after.uniforms.motion()[3]).abs() < 1e-4,
        "the light blends"
    );
    assert!(
        s.reflex_delay() < OPEN_S * RINGS_END * 0.6,
        "{}",
        s.reflex_delay()
    );
    // Every 120 Hz step from there on is small, and it comes to rest open.
    let mut last = shut(&after);
    let mut k = 1;
    loop {
        let f = s.frame(1.0 + CLOSE_S * 0.6 + f64::from(k) / 120.0, RES);
        assert!((shut(&f) - last).abs() < 0.05, "step {k}");
        last = shut(&f);
        if f.settled {
            assert!(!f.draw && last == 0.0);
            break;
        }
        k += 1;
        assert!(k < 240);
    }
    // An opening turned back as the bezel fades closes from there too.
    let mut s = HexShutter::for_style(crate::CLASSIC, false);
    s.set_awake(true, 0.0, false);
    let before = s.frame(OPEN_S * 0.9, RES);
    s.set_awake(false, OPEN_S * 0.9, false);
    let after = s.frame(OPEN_S * 0.9, RES);
    assert!((shut(&before) - shut(&after)).abs() < 1e-4);
    assert!(
        (before.uniforms.motion()[2] - after.uniforms.motion()[2]).abs() < 1e-3,
        "the bezel where it was"
    );
}

/// Signal draws its own sleep (no signal: the still grey dither), so it is the one style that does not sleep behind the
/// shutter; every other style still does.
#[test]
fn every_style_sleeps_behind_the_shutter_but_signal() {
    let own: Vec<&str> = crate::STYLES
        .iter()
        .filter(|s| !sleeps_behind_shutter(s))
        .map(|s| s.id)
        .collect();
    assert_eq!(own, ["signal"]);
}

/// The LED faces' stage is a rounded square. Its layout keeps the round stage's blades (the same cell), reaches into
/// its corners with enough rings, carries its squareness in the block's slot 15 (0 for every orb style, so their pixels
/// stay as they were), and a share of a half or more, or no number at all, is the round stage.
#[test]
fn a_rounded_square_reaches_its_corners_and_the_round_stage_is_unchanged() {
    let led = ShutterLayout::rounded_square(0.24);
    let bar = ShutterLayout::rounded_square(0.07);
    let clip = ShutterLayout::CLIP;
    for l in [led, bar] {
        assert!(!l.round(), "{l:?}");
        assert_eq!(
            (l.radius, l.outer, l.rings),
            (clip.radius, clip.outer, clip.rings)
        );
        assert_eq!(l.cell(), clip.cell(), "the same blades");
        assert!(l.reach() > l.radius && l.reach() < l.radius * std::f32::consts::SQRT_2 + 1e-6);
        assert!(1.5 * l.cell() * l.rings_max() as f32 >= l.reach(), "{l:?}");
        assert!(l.rings_max() <= 12);
        let block = HexShutter::new(l, ShutterColors::lit_by([1.0, 0.0, 0.0]), false)
            .frame(0.0, RES)
            .uniforms;
        assert!((block.0[15] - (l.radius - l.corner)).abs() < 1e-6);
        assert_eq!(block.0[7], l.rings_max() as f32);
    }
    assert!((led.corner - 0.48 * 0.995).abs() < 1e-6, "{}", led.corner);
    assert!(bar.reach() > led.reach(), "a squarer stage reaches further");
    for round in [0.5, 0.8, f32::NAN, f32::INFINITY] {
        assert_eq!(ShutterLayout::rounded_square(round), clip, "{round}");
    }
    assert!(clip.round());
    assert_eq!(clip.reach(), clip.radius);
    assert!(SHUTTER_WGSL.contains("fn sh_clip(p: vec2f) -> f32"));
    assert!(SHUTTER_WGSL.contains("let lens = sh_cover(clip, aa);"));
}

/// A host's own look (an LED face's clip and accent) replaces the style's, and a play in flight goes on.
#[test]
fn a_host_look_keeps_the_play_going() {
    let mut s = HexShutter::for_style(IRIS, true);
    s.set_awake(false, 0.0, false);
    let before = s.frame(CLOSE_S * 0.5, RES).uniforms.motion();
    let led = ShutterLayout::rounded_square(0.24);
    s.set_look(led, ShutterColors::lit_by([1.0, 0.0, 0.0]));
    let after = s.frame(CLOSE_S * 0.5, RES);
    assert_eq!(after.uniforms.motion(), before, "the play goes on");
    assert_eq!(s.layout(), led);
    assert_eq!(
        &after.uniforms.0[20..23],
        &[1.0, 0.0, 0.0],
        "the host's light"
    );
}
