//! The ripple grid is CFL-stable, the wavefront reaches the wall and returns, and the scene draws nothing at rest.

use super::{Grid, RippleControl, RippleField, N, REST_ENERGY};
use vulpine_gpui_surface::offscreen::render;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

#[test]
fn undriven_energy_decays_over_thousands_of_steps() {
    let mut g = Grid::new();
    for _ in 0..200 {
        g.step(0.35);
    }
    // The leapfrog's energy wobbles a little each step (its velocities sit half a step off), so the envelope over
    // each block of steps is what must never grow.
    let mut block_max = Vec::new();
    for _ in 0..8 {
        let mut m = 0.0f32;
        for _ in 0..500 {
            g.step(0.0);
            m = m.max(g.energy());
        }
        block_max.push(m);
    }
    assert!(block_max[0] > 0.0);
    for w in block_max.windows(2) {
        assert!(
            w[1] <= w[0] * 1.001,
            "the envelope never grows: {block_max:?}"
        );
    }
    assert!(
        block_max[7] < block_max[0] * 0.5,
        "and it falls: {block_max:?}"
    );
}

#[test]
fn the_wave_reaches_a_wall_and_a_reflection_comes_back() {
    let mut g = Grid::new();
    for _ in 0..40 {
        g.step(0.6);
    }
    // The source stops; track a probe a few cells in from the wall nearest the centre's right.
    let probe = |g: &Grid| g.pressure()[N / 2 * N + N - 6].abs();
    let mut first_peak = 0.0f32;
    let mut at_peak = 0;
    for n in 0..120 {
        g.step(0.0);
        if probe(&g) > first_peak {
            first_peak = probe(&g);
            at_peak = n;
        }
    }
    assert!(first_peak > 1e-3, "the front arrives: {first_peak}");
    let mut second = 0.0f32;
    for _ in 0..120 {
        g.step(0.0);
        second = second.max(probe(&g));
    }
    assert!(
        second > first_peak * 0.05,
        "a bounce returns past the probe (peak at step {at_peak}): {second}"
    );
}

#[test]
fn the_scene_rests_with_zero_frames_after_the_voice_stops() {
    let gpu = Gpu::headless().expect("a Metal device");
    let control = RippleControl::new();
    let mut scene = RippleField::new(&gpu, FORMAT, control.clone());
    control.set_level(0.8);
    for n in 0..30 {
        let w = render(&gpu, &mut scene, (128, 128), 1.0, n as f64 / 120.0)
            .expect("drawn")
            .wake;
        assert_eq!(w, Wake::Frame);
    }
    control.set_level(0.0);
    let mut frames = 0;
    let mut woke = Wake::Frame;
    for n in 30..6000 {
        woke = render(&gpu, &mut scene, (128, 128), 1.0, n as f64 / 120.0)
            .expect("drawn")
            .wake;
        frames += 1;
        if woke == Wake::Idle {
            break;
        }
    }
    assert_eq!(woke, Wake::Idle, "settled after {frames} frames");
    assert!(scene.grid().energy() < REST_ENERGY);
    control.set_level(0.8);
    let again = render(&gpu, &mut scene, (128, 128), 1.0, 60.0)
        .expect("drawn")
        .wake;
    assert_eq!(again, Wake::Frame, "a new voice wakes it");
}
