use crate::swim::Swimmer;
use crate::wave::{bucket, Pond};

#[test]
fn prism_pond_impulse_keeps_the_four_to_one_stencil_then_parks() {
    let mut pond = Pond::new(5, 5);
    pond.splash(2., 2., 1.);
    assert!(pond.step(32.));
    assert_eq!(pond.field()[12], 0.);
    assert!(pond.step(1.));
    assert_eq!(pond.field()[12], -1.);
    assert!(pond.step(33.));
    for (cell, scale) in [(12, 0.75), (7, 0.125), (17, 0.125), (11, 0.5), (13, 0.5)] {
        assert!((pond.field()[cell] + 0.93 * scale).abs() < 1e-6);
    }
    assert!((0..200).any(|_| !pond.step(33.)));
    assert!(pond.field().iter().all(|h| *h == 0.));
    assert!(!pond.step(100.));
    pond.disturb(1., 3., 3.);
    assert!(pond.step(0.));
}

#[test]
fn prism_pond_caps_the_queue_and_discards_stalls() {
    assert_eq!(
        [0.069, 0.07, 0.16, 0.32, 0.6, -0.61].map(bucket),
        [0, 1, 1, 2, 3, 4]
    );
    let mut pond = Pond::new(21, 12);
    for _ in 0..1024 {
        pond.splash(4., 2., 0.125);
    }
    pond.step(33.);
    assert_eq!(pond.field()[46], -8.);
    let mut control = Pond::new(21, 12);
    control.disturb(4., 2., 8.);
    control.step(100.);
    pond.step(5000.);
    assert_eq!(pond.field(), control.field());
    assert!(pond.step(1.));
    assert_eq!(pond.field(), control.field());
}

#[test]
fn prism_pond_first_hundred_steps_match_the_typescript_equations() {
    // Independent TypeScript oracle (Node 26.13.1), ascii-koi koi.ts:196–315.
    // Mulberry32 seed from render-gifs.mjs, not its altered leads or warmup.
    // Every ten steps check all four coordinates of every head so far, folded
    // in array order with FNV-1a on integers rounded to one millionth of a cell.
    let mut fish = Swimmer::new(12345);
    let mut pond = Pond::new(96, 32);
    let mut hash = 2166136261u32;
    for expected in [
        0xf8e6e644, 0x9135e147, 0x34fe3ce4, 0x7645ab06, 0xcfe6a7aa, 0x4994ef46, 0xa43c911f,
        0x67648377, 0x4ba63df6, 0xa82548d6,
    ] {
        for _ in 0..10 {
            fish.step(33., &mut pond);
            for value in fish.heads().into_iter().flatten() {
                hash = (hash ^ (value * 1e6).round() as i32 as u32).wrapping_mul(16777619);
            }
        }
        assert_eq!(hash, expected);
    }
}
