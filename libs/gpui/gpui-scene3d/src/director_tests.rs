//! The director's pure maths: identity at rest, the blend's ends, the kick's decay, the framing.

use super::*;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn wide() -> Pose {
    Pose {
        target: [0.0, 0.6, 0.0],
        azimuth: 0.3,
        elevation: 0.1,
        radius: 6.0,
        roll: 0.0,
        fov: 0.4,
    }
}

fn near() -> Pose {
    Pose {
        target: [0.4, 0.9, 0.0],
        azimuth: -0.6,
        elevation: 0.25,
        radius: 1.5,
        roll: 0.05,
        fov: 0.5,
    }
}

#[test]
fn an_inactive_shake_is_exact_identity() {
    let mut shake = Shake::default();
    assert!(!shake.is_active());
    for _ in 0..10 {
        shake.update(0.016);
        assert_eq!(shake.offset(), ([0.0; 3], 0.0));
    }
    assert_eq!(wide().shaken(shake.offset()), wide());
    // a still director answers nothing once it has settled: the host draws nothing
    let mut director = Director::new(wide());
    assert_eq!(
        director.poll(0.016),
        Some(wide()),
        "the first poll places the camera"
    );
    for _ in 0..5 {
        assert_eq!(director.poll(0.016), None);
    }
    assert!(!director.is_moving());
}

#[test]
fn an_impulse_kicks_and_decays_to_exact_rest() {
    let mut shake = Shake::new(0.0, 1.0, 0.5, 6.0);
    shake.impulse([0.0, 2.0, 0.0], 0.3);
    assert!(shake.is_active());
    let (moved, _) = shake.offset();
    assert!(close(moved[1], 0.3) && close(moved[0], 0.0), "{moved:?}");
    // exp(-6 * 0.25): a quarter second later the kick is 22 % of itself
    shake.update(0.25);
    assert!(
        close(shake.offset().0[1], 0.3 * (-1.5f32).exp()),
        "{:?}",
        shake.offset()
    );
    // it ends: inactive, and exactly zero again
    for _ in 0..200 {
        shake.update(0.05);
    }
    assert!(!shake.is_active());
    assert_eq!(shake.offset(), ([0.0; 3], 0.0));
    // a zero or non-finite kick is no kick
    shake.impulse([0.0; 3], 1.0);
    shake.impulse([1.0, 0.0, 0.0], f32::NAN);
    assert!(!shake.is_active());
    // through the director: the kicked camera draws until the kick is over, then rests
    let mut director = Director::new(wide());
    director.poll(0.0);
    director.shake.impulse([1.0, 0.0, 0.0], 0.2);
    let mut frames = 0;
    while director.poll(1.0 / 60.0).is_some() {
        frames += 1;
        assert!(frames < 600, "the kick never ended");
    }
    assert!(frames > 10, "{frames}");
    assert_eq!(director.shown(), wide());
}

#[test]
fn a_blend_starts_where_the_camera_was_and_ends_on_the_shot() {
    let mut director = Director::new(wide());
    director.poll(0.0);
    director.cut(Shot::hold(near(), f32::INFINITY).blended(1.0, Ease::InOut));
    assert_eq!(
        director.poll(0.0),
        Some(wide()),
        "the blend's first pose is the old camera"
    );
    let half = director.poll(0.5).expect("moving");
    assert!(half.radius < wide().radius && half.radius > near().radius);
    // the radius geometrically: halfway (smoothstep 0.5) is the geometric mean
    assert!(close(half.radius, (6.0f32 * 1.5).sqrt()), "{}", half.radius);
    let end = director.poll(0.5).expect("the last step moves");
    assert_eq!(end, near());
    assert_eq!(director.poll(0.1), None, "held: at rest");
    // a cut lands at once
    director.cut(Shot::hold(wide(), f32::INFINITY));
    assert_eq!(director.poll(0.0), Some(wide()));
}

#[test]
fn the_azimuth_blends_the_short_way_round() {
    let a = Pose {
        azimuth: 3.0,
        ..wide()
    };
    let b = Pose {
        azimuth: -3.0,
        ..wide()
    };
    let mid = a.lerp(&b, 0.5);
    // 3.0 to -3.0 the short way crosses pi, not zero
    assert!(close(mid.azimuth.rem_euclid(TAU), PI), "{}", mid.azimuth);
    assert_eq!(a.lerp(&b, 0.0), a);
    assert!(close(
        a.lerp(&b, 1.0).azimuth.rem_euclid(TAU),
        b.azimuth.rem_euclid(TAU)
    ));
}

#[test]
fn shots_play_in_turn_and_a_hold_waits_on_a_timer() {
    let mut director = Director::new(wide());
    director.cut(Shot::hold(wide(), 2.0));
    director.queue(Shot {
        source: Source::Orbit {
            around: wide(),
            turns: 0.25,
        },
        seconds: 4.0,
        transition: ShotEntry::Cut,
    });
    director.queue(Shot::hold(near(), 3.0).blended(1.0, Ease::Linear));
    director.poll(0.0);
    assert_eq!(director.poll(0.5), None, "the hold is still");
    assert!(!director.is_moving());
    assert!(close(director.next_change_in().unwrap(), 1.5));
    // into the orbit: half a second past the hold, an eighth of the orbit's 4 s
    let orbit = director.poll(2.0).expect("the orbit moves");
    assert!(
        close(orbit.azimuth, wide().azimuth + TAU * 0.25 * 0.5 / 4.0),
        "{}",
        orbit.azimuth
    );
    assert!(director.is_moving());
    assert_eq!(director.next_change_in(), Some(3.5));
    // past the orbit and through the blend to the close-up
    director.poll(3.5);
    let blended = director.poll(1.0).expect("the blend moves");
    assert_eq!(blended, near());
    assert_eq!(director.poll(0.5), None);
    assert_eq!(director.next_change_in(), None, "nothing queued after it");
}

#[test]
fn fly_and_path_reach_their_ends() {
    let mut director = Director::new(wide());
    director.fly_to(near(), 2.0, Ease::Out);
    director.poll(0.0);
    let early = director.poll(0.5).unwrap();
    assert!(early.radius < wide().radius);
    assert_eq!(director.poll(1.5), Some(near()));
    assert_eq!(director.poll(1.0), None);
    let poses = vec![wide(), near(), wide()];
    assert_eq!(path_at(&poses, 0.0), Some(wide()));
    let mid = path_at(&poses, 0.5).unwrap();
    assert!(close(mid.radius, near().radius) && close(mid.azimuth, near().azimuth));
    assert_eq!(mid.target, near().target);
    let end = path_at(&poses, 1.0).unwrap();
    assert!(close(end.radius, wide().radius) && close(end.azimuth, wide().azimuth));
    assert_eq!(path_at(&[], 0.5), None);
}

#[test]
fn an_endless_move_rests_once_it_has_arrived() {
    // A fly, an orbit or a path of no finite length is at its end at once, and then rests
    let mut director = Director::new(wide());
    director.fly_to(near(), f32::INFINITY, Ease::InOut);
    assert_eq!(director.poll(0.0), Some(near()));
    assert!(!director.is_moving(), "arrived: nothing to draw");
    assert_eq!(director.poll(0.5), None);
    director.cut(Shot {
        source: Source::Orbit {
            around: wide(),
            turns: 1.0,
        },
        seconds: f32::INFINITY,
        transition: ShotEntry::Cut,
    });
    director.poll(0.0);
    assert!(!director.is_moving());
    assert_eq!(director.poll(0.5), None);
}

#[test]
fn frame_fits_the_box_at_the_fill_and_the_eye_stands_on_the_orbit() {
    let fov = 30.0_f32.to_radians();
    let bounds = ([-1.0, 0.0, -0.5], [1.0, 1.0, 0.5]);
    let pose = frame(bounds, 0.5, 0.2, 0.7, fov);
    assert_eq!(pose.target, [0.0, 0.5, 0.0]);
    let r = 0.5 * (4.0f32 + 1.0 + 1.0).sqrt();
    // the sphere's angular radius is half the lens's half-angle
    assert!(close((r / pose.radius).asin(), 0.5 * fov * 0.5));
    // a tighter fill comes nearer
    assert!(frame(bounds, 0.9, 0.2, 0.7, fov).radius < pose.radius);
    let eye = pose.eye();
    let d = [
        eye[0] - pose.target[0],
        eye[1] - pose.target[1],
        eye[2] - pose.target[2],
    ];
    assert!(close(length(d), pose.radius));
    assert!(close(d[1] / pose.radius, 0.2f32.sin()));
    // azimuth 0 is on +z, a quarter turn on +x
    let front = Pose {
        azimuth: 0.0,
        elevation: 0.0,
        ..pose
    }
    .eye();
    assert!(close(front[0], 0.0) && front[2] > 0.0);
    let side = Pose {
        azimuth: PI / 2.0,
        elevation: 0.0,
        ..pose
    }
    .eye();
    assert!(side[0] > 0.0 && close(side[2], 0.0));
}

#[test]
fn eases_hold_their_ends() {
    for ease in [Ease::Linear, Ease::InOut, Ease::Out] {
        assert_eq!(ease.at(0.0), 0.0);
        assert_eq!(ease.at(1.0), 1.0);
        assert_eq!(ease.at(f32::NAN), 0.0);
        assert_eq!(ease.at(7.0), 1.0);
    }
    assert!(Ease::Out.at(0.25) > Ease::Linear.at(0.25));
}
