use super::*;
use crate::hex_voice::{Tune, Viseme, VoiceInput, VoicePhase};

const FPS: f32 = 60.0;
const DT: f32 = 1.0 / FPS;
const PANE: (f32, f32) = (480.0, 300.0);
const BOTH: [Tune; 2] = [Tune::DEFAULT, Tune::DOTS];

fn speaking(level: f32) -> VoiceInput {
    VoiceInput {
        phase: VoicePhase::Speaking,
        output: level,
        ..VoiceInput::default()
    }
}

fn run(b: &mut Backdrop, input: VoiceInput, seconds: f32) {
    for _ in 0..(seconds * FPS).round() as usize {
        b.step(&input, DT, PANE);
    }
}

/// Each cell's place and intensity.
fn cells(b: &Backdrop) -> impl Iterator<Item = (&super::super::Place, f32)> {
    b.places.iter().zip(b.intensities().iter().copied())
}

#[test]
fn radial_lights_more_rings_for_more_energy_on_all_six_sides() {
    for tune in BOTH {
        let lit_rings = |level: f32| {
            let mut b = Backdrop::new(tune);
            run(&mut b, speaking(level), 2.5);
            let rings = cells(&b)
                .filter(|(_, g)| *g > 0.3)
                .map(|(p, _)| p.ring)
                .fold(0.0, f32::max);
            (b, rings)
        };
        let ((_, quiet), (strong, loud)) = (lit_rings(0.25), lit_rings(0.9));
        assert!(loud > quiet + 1.0, "{:?}: {quiet} -> {loud}", tune.cells);
        // Every sixth of the turn holds lit cells out to (nearly) the same ring.
        let mut reach = [0.0f32; 6];
        for (p, g) in cells(&strong) {
            if g > 0.3 {
                let k = ((p.angle * 6.0) as usize).min(5);
                reach[k] = reach[k].max(p.ring);
            }
        }
        let lo = reach.iter().copied().fold(f32::MAX, f32::min);
        let hi = reach.iter().copied().fold(0.0, f32::max);
        assert!(hi - lo <= 1.5, "{:?}: {reach:?}", tune.cells);
        // The glowing cells sit on the outer rings: none glows inside half the lit radius.
        for (p, g) in cells(&strong) {
            if Backdrop::glow(g) > 0.0 {
                assert!(
                    p.ring > loud * 0.5,
                    "{:?}: a glow at ring {}",
                    tune.cells,
                    p.ring
                );
            }
        }
    }
}

#[test]
fn mirrored_columns_light_above_and_below_the_middle() {
    let mut b = Backdrop::new(Tune {
        form: Form::Mirrored,
        ..Tune::DEFAULT
    });
    run(&mut b, speaking(0.9), 2.5);
    let mid = PANE.1 / 2.0;
    let lit = |above: bool| {
        b.centers()
            .iter()
            .zip(b.intensities())
            .filter(|((_, y), g)| {
                **g > 0.3
                    && if above {
                        *y < mid - 20.0
                    } else {
                        *y > mid + 20.0
                    }
            })
            .count()
    };
    assert!(
        lit(true) > 3 && lit(false) > 3,
        "{} {}",
        lit(true),
        lit(false)
    );
}

#[test]
fn arms_run_along_the_six_axes_one_band_per_opposite_pair() {
    for tune in BOTH {
        let mut b = Backdrop::new(Tune {
            form: Form::Arms,
            ..tune
        });
        let input = VoiceInput {
            bands: Some([1.0, 0.0, 0.0]),
            ..speaking(1.0)
        };
        run(&mut b, input, 2.5);
        let centre = b.centre_rings();
        for (p, g) in cells(&b) {
            if g > 0.3 && p.ring >= centre {
                assert!(
                    matches!(p.arm, Some(0 | 3)),
                    "{:?}: lit off the low band's arms: {p:?}",
                    tune.cells
                );
            }
        }
        assert!(cells(&b).any(|(p, g)| g > 0.3 && p.arm == Some(3)));
    }
}

#[test]
fn the_per_state_form_draws_inward_listening_a_thinking_sweep_and_a_dim_mic_off() {
    for tune in BOTH {
        let tune = Tune {
            form: Form::States,
            ..tune
        };
        // Listening: the lit band starts at the edge and reaches further in when louder.
        let inner = |level: f32| {
            let mut b = Backdrop::new(tune);
            let input = VoiceInput {
                phase: VoicePhase::Listening,
                input: level,
                ..VoiceInput::default()
            };
            run(&mut b, input, 2.5);
            assert_eq!(b.mode(), Rhythm::Inward);
            cells(&b)
                .filter(|(_, g)| *g > 0.3)
                .map(|(p, _)| p.ring)
                .fold(f32::MAX, f32::min)
        };
        let (soft, loud) = (inner(0.3), inner(0.9));
        assert!(
            loud + 1.0 < soft,
            "{:?}: innermost lit ring {soft} -> {loud}",
            tune.cells
        );
        // Thinking: the brightest cell turns round the centre, whatever the level.
        let mut b = Backdrop::new(tune);
        let thinking = VoiceInput {
            phase: VoicePhase::Thinking,
            output: 1.0,
            ..VoiceInput::default()
        };
        let brightest = |b: &Backdrop| {
            cells(b)
                .max_by(|a, c| a.1.total_cmp(&c.1))
                .map(|(p, _)| p.angle)
                .expect("cells")
        };
        run(&mut b, thinking, 2.0);
        let a = brightest(&b);
        run(&mut b, thinking, 0.7);
        let turned = (brightest(&b) - a).rem_euclid(1.0);
        assert!(
            (0.1..0.45).contains(&turned),
            "{:?}: turned {turned}",
            tune.cells
        );
        // The mic off: dark but for the centre, then still.
        let off = VoiceInput {
            mic: Mic::Off,
            ..speaking(1.0)
        };
        run(&mut b, off, 4.0);
        let centre = b.centre_rings();
        for (p, g) in cells(&b) {
            assert!(
                g == 0.0 || p.ring < centre,
                "{:?}: lit at ring {}",
                tune.cells,
                p.ring
            );
        }
        assert!(b.intensities().iter().any(|g| *g > 0.1));
        assert!(b.resting(), "the mic-off picture is still");
    }
}

#[test]
fn a_change_of_behaviour_crossfades_its_targets_in_300_ms() {
    assert!((200.0..=400.0).contains(&MODE_MS));
    let mut b = Backdrop::new(Tune {
        form: Form::States,
        ..Tune::DEFAULT
    });
    run(&mut b, VoiceInput::default(), 1.0);
    b.step(&speaking(0.5), DT, PANE);
    assert_eq!((b.mode(), b.from_mode), (Rhythm::Outward, Rhythm::Breath));
    assert!(b.since < 0.1);
    run(&mut b, speaking(0.5), 0.4);
    assert!(b.since * 1000.0 >= MODE_MS);
    let off = VoiceInput {
        mic: Mic::Off,
        ..speaking(1.0)
    };
    assert_eq!(Rhythm::of(&off), Rhythm::Muted);
}

#[test]
fn every_form_has_a_key_and_a_word_and_the_run_lights_to_its_length() {
    for f in Form::ALL {
        assert!(!f.key().is_empty() && !f.word().is_empty());
    }
    assert_eq!(Form::default(), Form::Radial);
    assert_eq!(lit(0.0, 0.0, 5.0), 0.0);
    assert_eq!(lit(3.0, 4.0, 5.0), 0.0);
    // The cell just filled glows most; a cell deep inside is the dim body.
    assert!(lit(3.0, 2.0, 5.0) > lit(3.0, 0.0, 5.0));
}

fn states(tune: Tune) -> Tune {
    Tune {
        form: Form::States,
        ..tune
    }
}

#[test]
fn every_state_palette_keeps_the_speakers_luminance_and_changes_its_hue() {
    use crate::hex_voice::{flash, tint, IntensityRamp};
    let base = IntensityRamp::DEFAULT;
    for mode in Rhythm::ALL {
        let p = tint::for_mode(&base, mode);
        for (a, b) in base.stops.iter().zip(p.stops) {
            let (ya, yb) = (
                flash::luminance(*a, base.ground),
                flash::luminance(b, base.ground),
            );
            assert!((ya - yb).abs() < 0.006, "{mode:?}: {ya} vs {yb}");
        }
        // Between the stops too (the ramp is mixed in OKLab).
        for i in 0..=20 {
            let g = i as f32 / 20.0;
            let (ya, yb) = (
                flash::luminance(base.at(g), base.ground),
                flash::luminance(p.at(g), base.ground),
            );
            assert!((ya - yb).abs() < 0.03, "{mode:?} at {g}: {ya} vs {yb}");
        }
    }
    assert_ne!(
        tint::for_mode(&base, Rhythm::Inward).stops[3],
        base.stops[3]
    );
    let law = tint::Law::of(&base);
    for i in 0..=100 {
        let g = i as f32 / 100.0;
        assert!(law.y(g) <= law.y((g + 0.01).min(1.0)) + 1e-6);
        assert!((law.y(law.g(law.y(g))) - law.y(g)).abs() < 0.004);
    }
}

#[test]
fn a_state_change_turns_the_hue_at_once_at_the_same_luminance() {
    let mut b = Backdrop::new(states(Tune::DEFAULT));
    let listening = VoiceInput {
        phase: VoicePhase::Listening,
        input: 0.6,
        ..VoiceInput::default()
    };
    run(&mut b, listening, 2.0);
    let before = b.color_at(0.5);
    let thinking = VoiceInput {
        phase: VoicePhase::Thinking,
        ..VoiceInput::default()
    };
    run(&mut b, thinking, 0.2);
    let after = b.color_at(0.5);
    let ground = b.palette.ground;
    let d = (before.r - after.r).abs() + (before.g - after.g).abs() + (before.b - after.b).abs();
    assert!(
        d > 0.2,
        "the hue turned within 200 ms: {before:?} -> {after:?}"
    );
    let (ya, yb) = (
        crate::hex_voice::flash::luminance(before, ground),
        crate::hex_voice::flash::luminance(after, ground),
    );
    assert!((ya - yb).abs() < 0.03, "{ya} vs {yb}");
}

/// Seconds from a change of `from` to `to` (after `from` held 2.5 s) until no cell is ever again more than 0.03 of
/// luminance brighter than the new behaviour wants it (watched for 4 s).
fn settle_after(tune: Tune, from: VoiceInput, to: VoiceInput) -> f32 {
    let mut b = Backdrop::new(tune);
    run(&mut b, from, 2.5);
    let mut last_off = 0;
    for k in 1..=240 {
        b.step(&to, DT, PANE);
        let off = (0..b.places.len())
            // What is left of the old picture: a cell brighter than the new behaviour wants (a new cell coming up
            // rises at 1.4 a second and is not the wait).
            .map(|i| (b.law.y(b.intensity[i]) - b.law.y(b.target(i))).max(0.0))
            .fold(0.0, f32::max);
        if off >= 0.03 {
            last_off = k;
        }
    }
    // The targets themselves crossfade over MODE_MS: the change is never complete before that.
    (last_off as f32 * DT).max(MODE_MS / 1000.0)
}

#[test]
fn state_changes_read_complete_quickly() {
    let listening = VoiceInput {
        phase: VoicePhase::Listening,
        input: 0.7,
        ..VoiceInput::default()
    };
    let thinking = VoiceInput {
        phase: VoicePhase::Thinking,
        ..VoiceInput::default()
    };
    let idle = VoiceInput::default();
    let mouth = VoiceInput {
        viseme: Some(Viseme::from_vowels([0.8, 0.0, 0.0, 0.0, 0.0])),
        ..speaking(0.7)
    };
    for tune in BOTH {
        let tune = states(tune);
        let times = [
            (
                "listening -> thinking",
                settle_after(tune, listening, thinking),
            ),
            (
                "thinking -> speaking",
                settle_after(tune, thinking, speaking(0.7)),
            ),
            ("idle -> listening", settle_after(tune, idle, listening)),
            ("speaking -> idle", settle_after(tune, speaking(0.7), idle)),
            ("mouth -> listening", settle_after(tune, mouth, listening)),
        ];
        for (name, s) in times {
            println!("{:?} {name}: {s:.2} s", tune.cells);
        }
        assert!(
            times[0].1 <= 0.6,
            "{:?} listening -> thinking {}",
            tune.cells,
            times[0].1
        );
        // A change out of speaking settles in 0.6 s too.
        for (name, s) in [times[3], times[4]] {
            assert!(s <= 0.6, "{:?} {name} {s}", tune.cells);
        }
        assert!(
            times.iter().all(|(_, s)| *s <= 2.0),
            "{:?}: {times:?}",
            tune.cells
        );
    }
}

#[test]
fn the_mouth_follows_the_visemes_oo_narrow_and_tall_ee_wide_and_short() {
    let oo = Viseme::from_vowels([0.0, 0.0, 1.0, 0.0, 0.0]);
    let ee = Viseme::from_vowels([0.0, 0.0, 0.0, 1.0, 0.0]);
    let aa = Viseme::from_vowels([1.0, 0.0, 0.0, 0.0, 0.0]);
    assert!(oo.open > ee.open && oo.width < ee.width && aa.open >= oo.open && aa.width > oo.width);
    assert_eq!(Viseme::from_vowels([0.0; 5]), Viseme::CLOSED);
    assert_eq!(Viseme::from_open(f32::NAN).open, 0.0);
    for tune in BOTH {
        let shape = |v: Viseme| {
            let mut b = Backdrop::new(states(tune));
            let input = VoiceInput {
                viseme: Some(v),
                ..speaking(0.8)
            };
            run(&mut b, input, 1.5);
            assert_eq!(b.mode(), Rhythm::Mouth);
            let lit: Vec<&super::super::Place> = cells(&b)
                .filter(|(_, g)| *g > 0.3)
                .map(|(p, _)| p)
                .collect();
            let columns: std::collections::BTreeSet<i32> =
                lit.iter().map(|p| p.column as i32).collect();
            let tall = lit.iter().map(|p| p.mid_row).fold(0.0, f32::max);
            (columns.len(), tall, b)
        };
        let (oo_cols, oo_tall, _) = shape(oo);
        let (ee_cols, ee_tall, _) = shape(ee);
        assert!(
            oo_cols < ee_cols,
            "{:?}: columns oo {oo_cols} ee {ee_cols}",
            tune.cells
        );
        assert!(
            oo_tall > ee_tall,
            "{:?}: height oo {oo_tall} ee {ee_tall}",
            tune.cells
        );
        // Silence closes it to a dim line along the middle row.
        let (_, _, closed) = shape(Viseme::CLOSED);
        for (p, g) in cells(&closed) {
            assert!(
                g < 0.3 && (g <= 0.11 || p.mid_row < 0.6),
                "{:?}: {p:?} {g}",
                tune.cells
            );
        }
    }
}
