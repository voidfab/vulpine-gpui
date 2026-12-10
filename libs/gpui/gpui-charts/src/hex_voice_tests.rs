use super::*;

pub(crate) const FPS: f32 = 60.0;
const DT: f32 = 1.0 / FPS;
const PANE: (f32, f32) = (480.0, 300.0);
/// The hex speaker and the dot-matrix one: the same motion, so every motion test holds for both.
const BOTH: [Tune; 2] = [Tune::DEFAULT, Tune::DOTS];
/// The column form on both faces.
const COLUMNS: [Tune; 2] = [
    Tune {
        form: Form::Columns,
        ..Tune::DEFAULT
    },
    Tune {
        form: Form::Columns,
        ..Tune::DOTS
    },
];

/// Every form on both faces.
fn every_form() -> Vec<Tune> {
    Form::ALL
        .into_iter()
        .flat_map(|form| BOTH.map(|t| Tune { form, ..t }))
        .collect()
}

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

/// The highest row (above the base) holding a cell brighter than the texture and the breath.
fn top_row(b: &Backdrop) -> f32 {
    b.places
        .iter()
        .zip(b.intensities())
        .filter(|(p, g)| **g > 0.3 && p.row > 1.2)
        .map(|(p, _)| p.row)
        .fold(0.0, f32::max)
}

#[test]
fn the_envelope_attacks_quickly_and_releases_slowly() {
    let mut e = Envelope::new(120.0, 800.0);
    for _ in 0..7 {
        e.step(1.0, DT);
    }
    let up = e.value();
    assert!((0.55..0.7).contains(&up), "after 117 ms: {up}");
    let mut e2 = e;
    for _ in 0..7 {
        e2.step(0.0, DT);
    }
    assert!(
        up - e2.value() < 0.1,
        "release is slow: {up} -> {}",
        e2.value()
    );
    assert_eq!(Envelope::new(10.0, 10.0).step(f32::NAN, DT), 0.0);
}

#[test]
fn it_grows_from_the_centre_out_and_recedes_inward() {
    for tune in every_form().into_iter().filter(|t| t.form != Form::States) {
        grows_and_recedes(tune);
    }
}

fn grows_and_recedes(tune: Tune) {
    let mut b = Backdrop::new(tune);
    run(&mut b, speaking(0.0), 0.5);
    let lit_reach = |b: &Backdrop| -> f32 {
        b.places
            .iter()
            .zip(b.intensities())
            .filter(|(_, g)| **g > 0.01)
            .map(|(p, _)| p.reach)
            .fold(0.0, f32::max)
    };
    let early = lit_reach(&b);
    assert!(early > 0.0 && early < 0.6, "0.5 s in, lit out to {early}");
    run(&mut b, speaking(0.0), 1.5);
    assert!(lit_reach(&b) > 0.95, "grown: {}", lit_reach(&b));
    // Stop: the outer cells go first.
    run(&mut b, VoiceInput::default(), 0.5);
    let receding = lit_reach(&b);
    assert!(receding < 0.95, "0.5 s after stop, still lit to {receding}");
    assert!(!b.resting());
    run(&mut b, VoiceInput::default(), 2.0);
    assert!(b.resting(), "receded and dark");
}

#[test]
fn louder_lifts_the_columns_higher_and_the_middle_reaches_highest() {
    for tune in COLUMNS {
        heights(tune);
    }
}

fn heights(tune: Tune) {
    let tall = |level: f32| {
        let mut b = Backdrop::new(tune);
        run(&mut b, speaking(level), 2.5);
        b
    };
    let (whisper, strong) = (tall(0.25), tall(0.9));
    assert!(
        top_row(&strong) > top_row(&whisper) + 2.0,
        "whisper {} strong {}",
        top_row(&whisper),
        top_row(&strong)
    );
    // The lit rows by column: the middle columns reach higher than the edges.
    let reach_at = |b: &Backdrop, near: bool| -> f32 {
        b.places
            .iter()
            .zip(b.intensities())
            .filter(|(p, g)| {
                **g > 0.3
                    && if near {
                        p.column.abs() < 2.0
                    } else {
                        p.column.abs() > 8.0
                    }
            })
            .map(|(p, _)| p.row)
            .fold(0.0, f32::max)
    };
    assert!(reach_at(&strong, true) > reach_at(&strong, false) + 1.0);
    // Listening: the input drives it the same way; thinking breathes at the base only.
    let mut b = Backdrop::new(tune);
    let listening = VoiceInput {
        phase: VoicePhase::Listening,
        input: 0.9,
        ..VoiceInput::default()
    };
    run(&mut b, listening, 2.5);
    assert!(top_row(&b) > top_row(&whisper));
    let mut b = Backdrop::new(tune);
    let thinking = VoiceInput {
        phase: VoicePhase::Thinking,
        output: 0.9,
        ..VoiceInput::default()
    };
    run(&mut b, thinking, 2.5);
    assert_eq!(top_row(&b), 0.0, "no columns while thinking");
    assert!(b.intensities().iter().any(|g| *g > 0.12), "the breath");
}

#[test]
fn only_a_columns_top_cells_glow() {
    let mut b = Backdrop::new(COLUMNS[0]);
    run(&mut b, speaking(0.85), 2.5);
    let BackdropFrame::Hex(comb) = b.frame() else {
        panic!("the default is the honeycomb")
    };
    let glowing: Vec<&HexMark> = comb.marks.iter().filter(|m| m.glow > 0.0).collect();
    assert!(!glowing.is_empty());
    assert!(
        glowing.len() * 6 < comb.marks.len(),
        "{} of {}",
        glowing.len(),
        comb.marks.len()
    );
    let g: std::collections::BTreeMap<Hex, f32> =
        comb.marks.iter().map(|m| (m.hex, m.level)).collect();
    for m in glowing {
        // The cell above in the same column (flat tops: r - 1 is straight up a row) is dimmer.
        let above = g
            .get(&Hex::new(m.hex.q, m.hex.r - 1))
            .copied()
            .unwrap_or(0.0);
        assert!(above < m.level, "{:?} glows under a brighter cell", m.hex);
    }
}

#[test]
fn reduce_motion_draws_a_level_bar_on_the_base_row() {
    for tune in COLUMNS {
        level_bar(tune);
    }
}

fn level_bar(tune: Tune) {
    let quiet = |level: f32| {
        let mut b = Backdrop::new(tune);
        let input = VoiceInput {
            motion: MotionPreference::Reduced,
            ..speaking(level)
        };
        run(&mut b, input, 3.0);
        b
    };
    for level in [0.3, 0.9] {
        let b = quiet(level);
        assert_eq!(b.presence(), 1.0, "no growth under reduced motion");
        for (p, g) in b.places.iter().zip(b.intensities()) {
            if *g > 0.0 {
                assert!((0.0..1.0).contains(&p.row), "a lit cell off the bar");
            }
        }
        assert!(b.intensities().iter().all(|g| Backdrop::glow(*g) == 0.0));
    }
    let lit = |b: &Backdrop| b.intensities().iter().filter(|g| **g > 0.5).count();
    assert!(lit(&quiet(0.9)) > lit(&quiet(0.3)));
}

#[test]
fn the_frame_paints_in_every_look_inside_the_pane() {
    for tune in every_form() {
        every_look(tune);
    }
}

fn every_look(tune: Tune) {
    let mut b = Backdrop::new(tune);
    run(&mut b, speaking(0.7), 1.5);
    let (w, h) = PANE;
    for look in PaintMode::ALL {
        let shapes = b.frame().shapes(look, w, h);
        assert!(!shapes.is_empty(), "{look:?}");
        // The grid covers the pane edge to edge: its edge cells reach past it by up to a cell (and a halo).
        crate::chart::hex_cells::within(&shapes, w, h, tune.cell * 1.5)
            .unwrap_or_else(|e| panic!("{look:?}: {e}"));
    }
}

/// A level that changes every frame: square waves from 1 to 30 Hz, a 2 Hz start-stop and seeded noise.
/// A named input per frame.
pub(crate) type Case = (String, Box<dyn Fn(usize) -> VoiceInput>);

/// Also the trace speaker's worst cases (`trace_tests`), at [`FPS`].
pub(crate) fn worst_cases() -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for hz in [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 15.0, 20.0, 30.0] {
        cases.push((
            format!("square {hz} Hz"),
            Box::new(move |i| {
                let on = ((i as f32 / FPS) * hz * 2.0).floor() as i64 % 2 == 0;
                speaking(if on { 1.0 } else { 0.0 })
            }),
        ));
    }
    cases.push((
        "start-stop 2 Hz".into(),
        Box::new(|i| {
            if ((i as f32 / FPS) * 4.0).floor() as i64 % 2 == 0 {
                speaking(1.0)
            } else {
                VoiceInput::default()
            }
        }),
    ));
    cases.push((
        "phases and mic at 4 Hz".into(),
        Box::new(|i| {
            let k = (i as f32 / FPS * 4.0).floor() as usize;
            let phase = [
                VoicePhase::Idle,
                VoicePhase::Listening,
                VoicePhase::Thinking,
                VoicePhase::Speaking,
            ][k % 4];
            VoiceInput {
                phase,
                input: 1.0,
                output: 1.0,
                mic: if k % 5 == 4 { Mic::Off } else { Mic::On },
                ..VoiceInput::default()
            }
        }),
    ));
    cases.push((
        "visemes at 12 Hz".into(),
        Box::new(|i| {
            let k = (i as f32 / FPS * 12.0).floor() as usize;
            let mut w = [0.0; 5];
            w[k % 5] = 1.0;
            VoiceInput {
                viseme: Some(if k % 3 == 2 {
                    Viseme::CLOSED
                } else {
                    Viseme::from_vowels(w)
                }),
                ..speaking(1.0)
            }
        }),
    ));
    cases.push((
        "states with visemes at 4 Hz".into(),
        Box::new(|i| {
            let k = (i as f32 / FPS * 4.0).floor() as usize;
            let phase = [
                VoicePhase::Speaking,
                VoicePhase::Listening,
                VoicePhase::Speaking,
                VoicePhase::Thinking,
                VoicePhase::Idle,
            ][k % 5];
            VoiceInput {
                phase,
                input: 1.0,
                output: 1.0,
                viseme: Some(Viseme::from_vowels([1.0, 0.0, 0.0, 0.0, 0.0])),
                ..VoiceInput::default()
            }
        }),
    ));
    cases.push((
        "noise".into(),
        Box::new(|i| {
            let h = reveal::hash(Hex::new(i as i32, 7), 3);
            speaking((h & 0xff) as f32 / 255.0)
        }),
    ));
    cases.push((
        "bands at 12 Hz".into(),
        Box::new(|i| {
            let k = (i as f32 / FPS * 24.0).floor() as usize;
            VoiceInput {
                bands: Some([
                    (k % 2) as f32,
                    ((k + 1) % 2) as f32,
                    f32::from(u8::from(k.is_multiple_of(3))),
                ]),
                ..speaking(1.0)
            }
        }),
    ));
    cases
}

#[test]
fn no_cell_and_no_pane_flashes_more_than_three_times_a_second_whatever_the_level() {
    for tune in every_form() {
        flashes(tune);
    }
}

fn flashes(tune: Tune) {
    let bound = Backdrop::new(tune).flash_bound();
    assert!(
        bound < 3.0,
        "the slew limits allow {bound} flashes a second"
    );
    let mut worst = (0usize, String::new());
    for (name, input) in worst_cases() {
        let mut b = Backdrop::new(tune);
        let frames = (10.0 * FPS) as usize;
        let mut per_cell: Vec<Vec<f32>> = Vec::new();
        let mut pane = Vec::with_capacity(frames);
        for i in 0..frames {
            b.step(&input(i), DT, PANE);
            let y: Vec<f32> = b
                .colors()
                .into_iter()
                .map(|c| flash::luminance(c, b.palette.ground))
                .collect();
            if per_cell.is_empty() {
                per_cell = vec![Vec::with_capacity(frames); y.len()];
            }
            pane.push(y.iter().sum::<f32>() / y.len() as f32);
            for (series, v) in per_cell.iter_mut().zip(y) {
                series.push(v);
            }
        }
        let cells = per_cell
            .iter()
            .map(|s| flash::max_per_second(s, FPS))
            .max()
            .unwrap_or(0);
        let whole = flash::max_per_second(&pane, FPS);
        println!(
            "{:?} {:?} {name}: worst cell {cells} flashes/s, pane {whole}",
            tune.form, tune.cells
        );
        assert!(
            cells <= 3 && whole <= 3,
            "{:?} {:?} {name}: cell {cells}, pane {whole}",
            tune.form,
            tune.cells
        );
        if cells >= worst.0 {
            worst = (cells, name);
        }
    }
    println!(
        "flash bound {bound:.2}/s; worst measured {} ({})",
        worst.0, worst.1
    );
}

#[test]
fn the_palette_keeps_its_luminance_slope_and_the_bound_follows_the_limits() {
    let p = IntensityRamp::DEFAULT;
    let k = p.max_slope();
    assert!(k > 0.2 && k < 1.5, "slope {k}");
    assert!(flash::luminance(p.at(1.0), p.ground) < 0.6);
    let fast = Backdrop::new(Tune {
        fall_per_s: 4.0,
        ..Tune::DEFAULT
    });
    assert!(fast.flash_bound() > Backdrop::new(Tune::DEFAULT).flash_bound());
}

/// The face tune sizes the cells to a small square stage in the per-state form, the flash limits untouched.
#[test]
fn the_face_tune_sizes_the_cells_to_the_stage() {
    let hex = Tune::face(Cells::Hex, 130.0);
    let dots = Tune::face(Cells::Dots, 130.0);
    assert_eq!((hex.cells, hex.form), (Cells::Hex, Form::States));
    assert_eq!((dots.cells, dots.form), (Cells::Dots, Form::States));
    assert!((hex.cell - 130.0 / 16.0).abs() < 1e-4);
    assert!((dots.cell - 130.0 / 22.0).abs() < 1e-4);
    assert_eq!(
        (hex.rise_per_s, hex.fall_per_s),
        (Tune::DEFAULT.rise_per_s, Tune::DEFAULT.fall_per_s)
    );
    for side in [f32::NAN, 0.0, -1.0, f32::INFINITY] {
        assert_eq!(Tune::face(Cells::Hex, side).cell, hex.cell, "{side}");
    }
    assert_eq!(Tune::face(Cells::Hex, 4000.0).cell, 16.0);
    assert_eq!(Tune::face(Cells::Dots, 10.0).cell, 3.0);
    assert!(Backdrop::new(hex).flash_bound() < 3.0);
    assert!(Backdrop::new(dots).flash_bound() < 3.0);
}
