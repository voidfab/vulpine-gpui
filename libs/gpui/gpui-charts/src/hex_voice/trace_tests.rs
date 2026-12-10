use super::*;
use crate::chart::Chart;
use crate::hex_voice::flash;
use crate::hex_voice::{Mic, VoicePhase};
use vulpine_gpui_looks::paint::PaintMode;

/// The Glyph's LED stage (130 points), stepped at 60 frames a second.
const STAGE: (f32, f32) = (130.0, 130.0);
const FPS: f32 = 60.0;
const DT: f32 = 1.0 / FPS;

fn tracer() -> Tracer {
    Tracer::new(TraceTune::face(STAGE.0))
}

fn input(phase: VoicePhase, level: f32) -> VoiceInput {
    VoiceInput {
        phase,
        input: level,
        output: level,
        ..VoiceInput::default()
    }
}

fn muted() -> VoiceInput {
    VoiceInput {
        mic: Mic::Off,
        ..VoiceInput::default()
    }
}

fn reduced(i: VoiceInput) -> VoiceInput {
    VoiceInput {
        motion: MotionPreference::Reduced,
        ..i
    }
}

fn run(t: &mut Tracer, i: VoiceInput, seconds: f32) {
    for _ in 0..(seconds * FPS).round() as usize {
        t.step(&i, DT, STAGE);
    }
}

/// Column `c`'s lights, top to bottom.
fn column(t: &Tracer, c: usize) -> Vec<f32> {
    let (cols, rows) = t.grid();
    (0..rows).map(|r| t.lights()[r * cols + c]).collect()
}

/// Rows of column `c` lit brighter than `over`, as distances from the middle row.
fn lit_rows(t: &Tracer, c: usize, over: f32) -> Vec<usize> {
    let (_, rows) = t.grid();
    let mid = rows / 2;
    column(t, c)
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > over)
        .map(|(r, _)| r.abs_diff(mid))
        .collect()
}

#[test]
fn the_face_has_a_middle_row_and_is_sized_to_the_stage() {
    for side in [128.0, 130.0, 180.0, 240.0, 260.0] {
        let mut t = Tracer::new(TraceTune::face(side));
        t.step(&VoiceInput::default(), DT, (side, side));
        assert_eq!(t.grid(), (FACE_ROWS, FACE_ROWS), "{side}");
    }
    for bad in [f32::NAN, 0.0, -3.0] {
        let tune = TraceTune::face(bad);
        assert!(
            (tune.pitch - 130.0 / FACE_ROWS as f32).abs() < 1e-4,
            "{bad}"
        );
    }
    // An even board drops a row, so the trace keeps a middle row.
    let mut t = Tracer::new(TraceTune {
        pitch: 10.0,
        ..TraceTune::DEFAULT
    });
    t.step(&VoiceInput::default(), DT, (100.0, 100.0));
    assert_eq!(t.grid(), (10, 9));
}

#[test]
fn a_voice_is_written_mirrored_at_its_level_and_cools_behind_the_beam() {
    let mut t = tracer();
    run(&mut t, input(VoicePhase::Speaking, 0.6), 1.5);
    let beam = t.beam();
    assert!(beam >= 4, "the beam is {beam} columns across after 1.5 s");
    // The beam's column: the edge at round(0.6 * 9) = 5 rows each way, the spine lit, nothing past the edge.
    let rows = lit_rows(&t, beam, 0.05);
    assert_eq!(rows.iter().max(), Some(&5), "{rows:?}");
    assert!(rows.contains(&0), "the spine: {rows:?}");
    let edge = |c: usize| {
        let (_, n) = t.grid();
        let col = column(&t, c);
        col[n / 2 - 5].max(col[n / 2 + 5])
    };
    let head = edge(beam);
    assert!(head > 0.85, "the beam's edge is {head}");
    // Behind the beam the same stroke is cooler the older it is; ahead of it (not yet reached) the board is dark.
    let behind = edge(beam - 3);
    let older = edge(beam - 4);
    assert!(
        0.0 < older && older < behind && behind < head,
        "{older} {behind} {head}"
    );
    let (cols, _) = t.grid();
    for c in beam + 1..cols {
        assert!(column(&t, c).iter().all(|v| *v == 0.0), "column {c} lit");
    }
}

#[test]
fn each_column_keeps_the_hue_of_the_state_that_wrote_it() {
    let mut t = tracer();
    run(&mut t, input(VoicePhase::Listening, 0.5), 1.0);
    let heard = t.beam();
    run(&mut t, input(VoicePhase::Thinking, 0.0), 0.5);
    run(&mut t, input(VoicePhase::Speaking, 0.7), 1.0);
    let spoke = t.beam();
    assert!(spoke > heard + 4, "{heard} {spoke}");
    assert_eq!(t.hue_of(heard - 1), Some(Rhythm::Inward));
    assert_eq!(t.hue_of(spoke), Some(Rhythm::Outward));
    assert!(((heard + 1)..spoke).any(|c| t.hue_of(c) == Some(Rhythm::Sweep)));
    // Each column's brightest LED (its edge): the user's words cyan, the reply the speaker's orange.
    let brightest = |c: usize| {
        let cols = t.grid().0;
        (0..t.grid().1)
            .map(|r| r * cols + c)
            .max_by(|a, b| t.lights()[*a].total_cmp(&t.lights()[*b]))
            .expect("a row")
    };
    let (cyan, orange) = (t.color(brightest(heard - 1)), t.color(brightest(spoke)));
    assert!(cyan.b > cyan.r, "{cyan:?}");
    assert!(orange.r > orange.b, "{orange:?}");
}

#[test]
fn the_mouth_writes_its_openness_while_it_speaks() {
    let mut t = tracer();
    let open = VoiceInput {
        viseme: Some(Viseme {
            open: 1.0,
            width: 0.5,
        }),
        ..input(VoicePhase::Speaking, 0.1)
    };
    run(&mut t, open, 1.0);
    assert_eq!(t.mode(), Rhythm::Mouth);
    assert_eq!(lit_rows(&t, t.beam(), 0.05).iter().max(), Some(&9));
}

#[test]
fn idle_is_a_dim_resting_line_with_one_pulse_a_sweep() {
    let mut t = tracer();
    run(&mut t, VoiceInput::default(), 3.4);
    let (cols, _) = t.grid();
    let mid = cols / 2;
    assert!(
        t.beam() > mid + 1,
        "the beam passed the middle: {}",
        t.beam()
    );
    for c in 1..t.beam() {
        let rows = lit_rows(&t, c, 0.0);
        let reach = rows.iter().copied().max().unwrap_or(0);
        let want = if c == mid {
            2
        } else {
            usize::from(c == mid + 1)
        };
        assert_eq!(reach, want, "column {c}: {rows:?}");
    }
    assert!(t
        .lights()
        .iter()
        .all(|v| *v <= Tracer::peak(Rhythm::Breath)));
}

#[test]
fn thinking_writes_a_single_drifting_line() {
    let mut t = tracer();
    run(&mut t, input(VoicePhase::Thinking, 0.9), 2.0);
    let beam = t.beam();
    let peak = Tracer::peak(Rhythm::Sweep);
    for c in 1..=beam {
        let full = column(&t, c).iter().filter(|v| **v > 0.6 * peak).count();
        assert!(full <= 1, "column {c}: one line, not {full}");
    }
    let rows: Vec<usize> = (beam.saturating_sub(4)..=beam)
        .map(|c| lit_rows(&t, c, 0.5 * peak)[0])
        .collect();
    assert!(rows.windows(2).any(|w| w[0] != w[1]), "a sine: {rows:?}");
}

#[test]
fn the_mic_off_stops_the_beam_and_the_trail_cools_to_rest() {
    let mut t = tracer();
    run(&mut t, input(VoicePhase::Speaking, 0.8), 1.0);
    let beam = t.beam();
    run(&mut t, muted(), 0.5);
    assert_eq!(t.beam(), beam, "the beam stops where it is");
    run(&mut t, muted(), 1.5);
    assert!(t.lights().iter().all(|v| *v == 0.0), "dark");
    assert!(t.resting());
    assert_eq!(t.cadence(), Refresh::Rest);
}

#[test]
fn after_the_mic_returns_the_beam_writes_from_its_next_column() {
    let mut t = tracer();
    run(&mut t, input(VoicePhase::Speaking, 0.8), 1.0);
    let beam = t.beam();
    run(&mut t, muted(), 2.0);
    // Back on: until the beam enters its next column, its own column stays dark.
    let mut steps = 0;
    while t.beam() == beam {
        t.step(&input(VoicePhase::Speaking, 0.8), DT, STAGE);
        steps += 1;
        if t.beam() == beam {
            assert!(column(&t, beam).iter().all(|v| *v == 0.0), "rewritten");
        }
        assert!(steps < 120, "the beam never moved on");
    }
    assert!(lit_rows(&t, t.beam(), 0.5).contains(&7));
}

#[test]
fn reduce_motion_lands_at_once_ignores_the_level_and_asks_no_frame() {
    for phase in [
        VoicePhase::Idle,
        VoicePhase::Listening,
        VoicePhase::Thinking,
        VoicePhase::Speaking,
    ] {
        let mut t = tracer();
        t.step(&reduced(input(phase, 0.3)), DT, STAGE);
        let landed = t.lights().to_vec();
        assert!(landed.iter().any(|v| *v > 0.0), "{phase:?} draws");
        assert_eq!(t.cadence(), Refresh::Rest, "{phase:?}");
        t.step(&reduced(input(phase, 0.9)), DT, STAGE);
        assert_eq!(t.lights(), landed.as_slice(), "{phase:?}: the level");
        assert!(t.resting(), "{phase:?}");
    }
    let mut t = tracer();
    t.step(&reduced(muted()), DT, STAGE);
    assert!(t.lights().iter().all(|v| *v == 0.0));
    assert_eq!(t.cadence(), Refresh::Rest);
}

/// Whether a cadence asks to be paced at `fps`.
fn paced(c: Refresh, fps: f32) -> bool {
    matches!(c, Refresh::Every { seconds } if (seconds - 1.0 / fps).abs() < 1e-6)
}

#[test]
fn the_cadence_is_paced_when_quiet_full_while_a_voice_is_written_and_none_at_rest() {
    let mut t = tracer();
    run(&mut t, VoiceInput::default(), 3.0);
    assert!(paced(t.cadence(), BREATH_FPS_MIN), "{:?}", t.cadence());
    run(&mut t, input(VoicePhase::Thinking, 0.0), 3.0);
    assert!(paced(t.cadence(), QUIET_FPS), "{:?}", t.cadence());
    run(&mut t, input(VoicePhase::Listening, 0.0), 3.0);
    assert!(paced(t.cadence(), QUIET_FPS), "{:?}", t.cadence());
    run(&mut t, input(VoicePhase::Listening, 0.5), 0.5);
    assert_eq!(t.cadence(), Refresh::EveryFrame);
    run(&mut t, input(VoicePhase::Speaking, 0.0), 0.5);
    assert_eq!(t.cadence(), Refresh::EveryFrame, "speaking, even silent");
    // The exhale: every frame while the beam slows to the idle pace, then paced.
    t.step(&VoiceInput::default(), DT, STAGE);
    assert_eq!(t.cadence(), Refresh::EveryFrame);
    run(&mut t, VoiceInput::default(), 1.0);
    assert!(paced(t.cadence(), BREATH_FPS_MIN), "{:?}", t.cadence());
    assert!((t.pace() - t.target_pace()).abs() < 1e-6);
}

#[test]
fn the_idle_beam_never_rests_whatever_the_frame_timing() {
    let mut t = tracer();
    let gaps = [1.0 / 120.0, 0.000_05, 0.003, 0.012, 0.000_8, 1.0 / 15.0];
    for i in 0..2_000 {
        t.step(&VoiceInput::default(), gaps[i % gaps.len()], STAGE);
        assert!(t.cadence().moving(), "rested at step {i}");
    }
}

#[test]
fn no_led_flashes_more_than_once_a_second_whatever_the_level() {
    let mut worst = (0, String::new());
    for (name, input) in crate::hex_voice::tests::worst_cases() {
        let mut t = tracer();
        let frames = (10.0 * FPS) as usize;
        let mut per_led: Vec<Vec<f32>> = Vec::new();
        let mut pane = Vec::with_capacity(frames);
        for i in 0..frames {
            t.step(&input(i), 1.0 / crate::hex_voice::tests::FPS, STAGE);
            let y: Vec<f32> = (0..t.lights().len())
                .map(|k| flash::luminance(t.color(k), t.palette.ground))
                .collect();
            if per_led.is_empty() {
                per_led = vec![Vec::with_capacity(frames); y.len()];
            }
            pane.push(y.iter().sum::<f32>() / y.len() as f32);
            for (series, v) in per_led.iter_mut().zip(y) {
                series.push(v);
            }
        }
        let led = per_led
            .iter()
            .map(|s| flash::max_per_second(s, FPS))
            .max()
            .unwrap_or(0);
        let whole = flash::max_per_second(&pane, FPS);
        println!("{name}: worst LED {led} flashes/s, pane {whole}");
        assert!(led <= 1 && whole <= 3, "{name}: LED {led}, pane {whole}");
        if led >= worst.0 {
            worst = (led, name);
        }
    }
    println!("worst measured {} ({})", worst.0, worst.1);
}

#[test]
fn the_frame_paints_every_led_inside_the_stage_in_every_look() {
    let mut t = tracer();
    run(&mut t, input(VoicePhase::Speaking, 0.7), 1.2);
    let (w, h) = STAGE;
    let (cols, rows) = t.grid();
    for look in PaintMode::ALL {
        let shapes = t.frame().shapes(look, w, h);
        assert!(
            shapes.len() > cols * rows,
            "{look:?}: every LED and the blooms"
        );
        crate::chart::hex_cells::within(&shapes, w, h, t.tune.pitch)
            .unwrap_or_else(|e| panic!("{look:?}: {e}"));
    }
    let BackdropFrame::Dots(leds) = t.frame() else {
        panic!("an LED board");
    };
    let beam = t.beam();
    assert!(leds
        .leds
        .iter()
        .enumerate()
        .filter(|(i, _)| i % cols == beam)
        .any(|(_, l)| l.glow == 1.0));
}
