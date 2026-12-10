//! The field's rules: the same steps draw the same frames, the two bodies' energy never crosses, the model's work
//! raises the rift and the rails, and a frame is far first and visible.

use super::*;

/// A palette whose every colour is one channel, so a dot's body is read from its colour.
fn marked() -> Pigments {
    Pigments {
        bone: [0.0, 0.0, 0.0],
        ichor: [0.0, 255.0, 0.0],
        vein: [255.0, 0.0, 0.0],
        void: [0.0, 0.0, 255.0],
        ..Pigments::dark()
    }
}

fn opts(t: f32) -> FrameOpts {
    FrameOpts {
        palette: marked(),
        ..FrameOpts::new(Variant::Conduit, Hull::Knot, t)
    }
}

/// `seconds` of steps at 60 a second in `phase` at the levels given.
fn run(field: &mut Field, seconds: f32, phase: Phase, input: f32, output: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        field.step(1.0 / 60.0, phase, input, output, Hull::Knot, None);
    }
}

fn settled(phase: Phase, input: f32, output: f32) -> Vec<Dot> {
    let mut f = Field::new(7);
    run(&mut f, 3.0, phase, input, output);
    f.frame(360.0, &opts(3.0)).to_vec()
}

#[test]
fn the_same_steps_draw_the_same_frames() {
    let a = settled(Phase::Speaking, 0.1, 0.6);
    let b = settled(Phase::Speaking, 0.1, 0.6);
    assert!(!a.is_empty());
    assert_eq!(a, b);
    let mut other = Field::new(8);
    run(&mut other, 3.0, Phase::Speaking, 0.1, 0.6);
    assert_ne!(
        other.frame(360.0, &opts(3.0)),
        &a[..],
        "another seed, other motes"
    );
}

#[test]
fn a_frame_is_far_first_visible_and_inside_its_square() {
    for phase in Phase::ALL {
        let dots = settled(phase, 0.5, 0.5);
        assert!(dots.windows(2).all(|w| w[0].z <= w[1].z), "{phase:?}");
        assert!(dots.iter().all(|d| d.a >= 0.03 && d.r > 0.0), "{phase:?}");
        assert!(
            dots.iter()
                .all(|d| (-40.0..400.0).contains(&d.x) && (-40.0..400.0).contains(&d.y)),
            "{phase:?}"
        );
    }
}

/// The knot's own dots lit by the reply: a blend toward the vein (red, never pure: the motes are pure).
fn reply_glow(dots: &[Dot]) -> usize {
    dots.iter()
        .filter(|d| d.rgb[0] > 1.0 && d.rgb[0] < 254.0 && d.rgb[1] < 1.0)
        .count()
}

/// The inner orb's green, averaged (its colour is the ichor by the voice's energy; the motes are pure ichor).
fn voice_glow(dots: &[Dot]) -> f32 {
    let inner: Vec<f32> = dots
        .iter()
        .filter(|d| d.rgb[1] > 1.0 && d.rgb[1] < 254.0)
        .map(|d| d.rgb[1])
        .collect();
    inner.iter().sum::<f32>() / inner.len().max(1) as f32
}

#[test]
fn the_voice_lights_only_the_inside_and_the_reply_only_the_knot() {
    let quiet = settled(Phase::Speaking, 0.0, 0.0);
    let reply = settled(Phase::Speaking, 0.0, 0.9);
    let voice = settled(Phase::Speaking, 0.9, 0.0);
    assert!(
        reply_glow(&reply) > 40,
        "the reply lights the knot: {}",
        reply_glow(&reply)
    );
    assert_eq!(
        reply_glow(&voice),
        reply_glow(&quiet),
        "your voice never lights the knot"
    );
    assert!(
        voice_glow(&voice) > voice_glow(&quiet) + 60.0,
        "your voice lights the inside"
    );
    assert!(
        (voice_glow(&reply) - voice_glow(&quiet)).abs() < 1.0,
        "the reply never lights the inside"
    );
}

#[test]
fn the_brains_work_opens_the_rift_and_the_rails() {
    let void = |dots: &[Dot]| dots.iter().filter(|d| d.rgb == [0.0, 0.0, 255.0]).count();
    assert_eq!(
        void(&settled(Phase::Idle, 0.0, 0.0)),
        0,
        "at rest: no rail, no ghost, no rift"
    );
    assert!(
        void(&settled(Phase::Thinking, 0.0, 0.0)) > 300,
        "five rails, the ghost and the rift's void"
    );
}

#[test]
fn the_weights_ease_to_the_phase_and_settle() {
    let mut f = Field::new(1);
    assert!(f.settled(Phase::Idle, 0.0, 0.0));
    f.step(1.0 / 60.0, Phase::Thinking, 0.0, 0.0, Hull::Knot, None);
    let w = f.weights();
    assert!((w.idle + w.listening + w.thinking + w.speaking - 1.0).abs() < 1e-5);
    assert!(w.thinking > 0.0 && w.thinking < 0.2);
    assert!(!f.settled(Phase::Thinking, 0.0, 0.0));
    run(&mut f, 3.0, Phase::Thinking, 0.0, 0.0);
    assert!(f.settled(Phase::Thinking, 0.0, 0.0));
    assert!(!f.ribbon_closed(), "the ribbon is made by the first frame");
    assert!(!f.frame(100.0, &opts(0.0)).is_empty());
    assert!(f.ribbon_closed());
}

#[test]
fn the_motes_stay_under_their_cap_and_a_bad_step_is_no_step() {
    let mut f = Field::new(3);
    run(&mut f, 6.0, Phase::Listening, 1.0, 1.0);
    let cap = 16 + (f.knobs().mote_density * 70.0).round() as usize;
    assert!(
        f.traffic() > 0 && f.traffic() <= cap,
        "{} of {cap}",
        f.traffic()
    );
    let before = f.weights();
    f.step(f32::NAN, Phase::Idle, f32::NAN, 9.0, Hull::Knot, None);
    assert_eq!(f.weights(), before);
}

#[test]
fn an_occupied_core_leaves_the_inside_empty() {
    let mut f = Field::new(4);
    run(&mut f, 2.0, Phase::Listening, 0.8, 0.0);
    let with = voice_glow(f.frame(360.0, &opts(2.0)));
    let without = voice_glow(f.frame(
        360.0,
        &FrameOpts {
            core_occupied: true,
            ..opts(2.0)
        },
    ));
    assert!(with > 0.0);
    assert_eq!(without, 0.0);
}

#[test]
fn the_globe_draws_its_shells_and_every_variant_its_inside() {
    let mut f = Field::new(5);
    for _ in 0..120 {
        f.step(1.0 / 60.0, Phase::Speaking, 0.3, 0.7, Hull::Globe, None);
    }
    let globe = f.frame(
        360.0,
        &FrameOpts {
            generation: Hull::Globe,
            ..opts(2.0)
        },
    );
    assert!(
        globe.len() > FIELD_MOTES,
        "two shells of the sphere: {}",
        globe.len()
    );
    for variant in [Variant::Conduit, Variant::Halo, Variant::Well] {
        let mut f = Field::new(6);
        run(&mut f, 1.0, Phase::Listening, 0.6, 0.0);
        let n = f
            .frame(
                360.0,
                &FrameOpts {
                    variant,
                    ..opts(1.0)
                },
            )
            .len();
        assert!(n > 241, "{variant:?}: {n}");
    }
}

#[test]
fn the_projector_and_the_spring_keep_their_shapes() {
    let p = Projector::new(0.0, 0.0, 50.0, 50.0, 10.0);
    assert_eq!(p.project(1.0, 1.0, 0.5), [60.0, 40.0, 0.5]);
    assert_eq!(
        spring_point(10.0, 10.0, 10.0, 10.0, 100.0, 1.0),
        [10.0, 10.0, 0.0]
    );
    let [x, _, inf] = spring_point(60.0, 50.0, 50.0, 50.0, 100.0, 1.0);
    assert!(x > 60.0 && inf > 0.0, "pushed away from the pointer");
    let d = fib_dir(3, 10);
    assert!(((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - 1.0).abs() < 1e-5);
}
