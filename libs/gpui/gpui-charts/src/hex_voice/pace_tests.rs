use super::*;
use crate::hex_voice::{Cells, Mic, Tune, VoiceInput, VoicePhase};

/// The LED face's stage (the Glyph's 130-point face) and the ProMotion panel's frame.
const STAGE: (f32, f32) = (130.0, 130.0);
const VSYNC: f32 = 1.0 / 120.0;

/// The two LED speakers, as the Glyph's face draws them.
fn faces() -> [Backdrop; 2] {
    [Cells::Hex, Cells::Dots].map(|cells| Backdrop::new(Tune::face(cells, STAGE.0)))
}

fn phase(phase: VoicePhase, input: f32) -> VoiceInput {
    VoiceInput {
        phase,
        input,
        ..VoiceInput::default()
    }
}

fn idle() -> VoiceInput {
    VoiceInput::default()
}

fn run(b: &mut Backdrop, input: VoiceInput, seconds: f32, dt: f32) {
    for _ in 0..(seconds / dt).round() as usize {
        b.step(&input, dt, STAGE);
    }
}

/// Every cell's colour as 8-bit code values (unrounded).
fn codes(b: &Backdrop) -> Vec<[f32; 3]> {
    b.colors()
        .into_iter()
        .map(|c| [c.r, c.g, c.b].map(|v| v * 255.0))
        .collect()
}

fn biggest_change(a: &[[f32; 3]], b: &[[f32; 3]]) -> f32 {
    a.iter()
        .zip(b)
        .flat_map(|(x, y)| x.iter().zip(y).map(|(p, q)| (p - q).abs()))
        .fold(0.0, f32::max)
}

/// The reshow freeze: the LED face drew 0 frames a second at idle after a hide and a show. The backdrop said it rested
/// when no cell moved by 1e-6 in a step, and near the breath's peak and trough a short step (a frame drawn soon after
/// another: an order-front's synchronous draw, a late frame under load) moves none that far: the face then asked for no
/// frame, and at idle nothing woke it again. The breath is continuous by design: it never rests, whatever the step, and
/// neither does the sweep.
#[test]
fn the_idle_breath_never_rests_whatever_the_step() {
    let steps = [VSYNC, 0.0, 0.000_2, VSYNC, 0.001, 0.004, VSYNC / 2.0];
    for mut b in faces() {
        run(&mut b, idle(), 3.0, VSYNC);
        let mut t = 0.0;
        let mut i = 0;
        // A whole breath (both turning points), stepped unevenly.
        while t < b.tune.breath_s + 0.5 {
            let dt = steps[i % steps.len()];
            b.step(&idle(), dt, STAGE);
            assert!(
                !b.resting() && b.cadence().moving(),
                "{:?}: the idle breath rested {t:.4} s into the breath after a {dt} s step",
                b.tune.cells
            );
            t += dt;
            i += 1;
        }
        // The thinking sweep too.
        run(&mut b, phase(VoicePhase::Thinking, 0.0), 2.0, VSYNC);
        b.step(&phase(VoicePhase::Thinking, 0.0), 0.0, STAGE);
        assert!(!b.resting(), "{:?}: the sweep rested", b.tune.cells);
    }
}

/// A Glyph left open for days: an f32 clock stops gaining a 120 Hz step once its spacing passes twice the step (2^18 s,
/// about three days), and the breath stood still and rested. The clock is f64.
#[test]
fn a_breath_three_days_on_still_breathes() {
    for mut b in faces() {
        run(&mut b, idle(), 3.0, VSYNC);
        b.clock = 3.0 * 86_400.0;
        let centre = |b: &Backdrop| b.intensities().iter().copied().fold(0.0, f32::max);
        let (mut lo, mut hi) = (f32::INFINITY, 0.0f32);
        for _ in 0..(b.tune.breath_s / VSYNC) as usize {
            b.step(&idle(), VSYNC, STAGE);
            assert!(!b.resting(), "{:?}: rested three days on", b.tune.cells);
            lo = lo.min(centre(&b));
            hi = hi.max(centre(&b));
        }
        assert!(
            hi - lo > BREATH_SWING,
            "{:?}: the breath swung {} three days on (a full swell is {})",
            b.tune.cells,
            hi - lo,
            2.0 * BREATH_SWING
        );
    }
}

/// The idle breath's cost: a settled breath asks for a frame at its own pace; anything else that moves asks for every
/// frame; a still picture asks for none.
#[test]
fn a_settled_breath_is_paced_and_everything_else_draws_every_frame() {
    for mut b in faces() {
        let cells = b.tune.cells;
        // Thinking into idle: the crossfade and the slew draw every frame, then the breath alone is paced.
        run(&mut b, phase(VoicePhase::Thinking, 0.0), 2.0, VSYNC);
        assert_eq!(b.cadence(), Refresh::EveryFrame, "{cells:?}: the sweep");
        b.step(&idle(), VSYNC, STAGE);
        assert_eq!(
            b.cadence(),
            Refresh::EveryFrame,
            "{cells:?}: the change to idle"
        );
        run(&mut b, idle(), 3.0, VSYNC);
        let Refresh::Every { seconds } = b.cadence() else {
            panic!(
                "{cells:?}: a settled breath is paced, not {:?}",
                b.cadence()
            );
        };
        let fps = 1.0 / seconds;
        assert!(
            (BREATH_FPS_MIN - 1e-3..=BREATH_FPS_MAX + 1e-3).contains(&fps)
                && (fps - b.breath_fps()).abs() < 1e-3,
            "{cells:?}: {fps} frames a second"
        );
        // Stepped at its own pace it stays paced.
        let breath = b.tune.breath_s;
        run(&mut b, idle(), 2.0 * breath, seconds);
        assert!(
            matches!(b.cadence(), Refresh::Every { .. }),
            "{cells:?}: {:?} at its own pace",
            b.cadence()
        );
        // A word heard: every frame from the first step.
        b.step(&phase(VoicePhase::Listening, 0.6), seconds, STAGE);
        assert_eq!(b.cadence(), Refresh::EveryFrame, "{cells:?}: listening");
        // The mic off and Reduce Motion settle on still pictures.
        let off = VoiceInput {
            mic: Mic::Off,
            ..idle()
        };
        run(&mut b, off, 6.0, VSYNC);
        assert_eq!(b.cadence(), Refresh::Rest, "{cells:?}: the mic off");
        let reduced = VoiceInput {
            motion: MotionPreference::Reduced,
            ..idle()
        };
        run(&mut b, reduced, 6.0, VSYNC);
        assert_eq!(b.cadence(), Refresh::Rest, "{cells:?}: Reduce Motion");
    }
}

/// The frame budget, measured: the most any breathing cell's colour channel moves between two frames at each rate,
/// 8-bit code values, over a whole breath (printed as the receipt's table). At the paced rate no cell moves more than
/// [`BREATH_STEP`]; at the display's rate most frames move none by a whole code value, so they repaint the picture
/// before.
#[test]
fn the_paced_breath_moves_no_colour_more_than_one_code_value_a_frame() {
    for b0 in faces() {
        let mut settled = b0.clone();
        run(&mut settled, idle(), 3.0, VSYNC);
        let paced = settled.breath_fps();
        let mut rows = Vec::new();
        for fps in [120.0, 60.0, 30.0, 20.0, paced, 12.0, 10.0, 8.0, 5.0] {
            let mut b = settled.clone();
            let dt = 1.0 / fps;
            let mut before = codes(&b);
            let mut worst = 0.0f32;
            for _ in 0..(b.tune.breath_s / dt).ceil() as usize {
                b.step(&idle(), dt, STAGE);
                let now = codes(&b);
                worst = worst.max(biggest_change(&before, &now));
                before = now;
            }
            rows.push((fps, worst));
            if (fps - paced).abs() < 1e-3 {
                assert!(
                    worst <= BREATH_STEP,
                    "{:?}: {worst} code values in a frame at the paced {fps} frames a second",
                    b.tune.cells
                );
            }
        }
        eprintln!(
            "breath budget {:?}: breath_rate {:.2} code values a second, paced at {paced} fps; per-frame worst: {}",
            b0.tune.cells,
            settled.breath_rate(),
            rows.iter()
                .map(|(fps, w)| format!("{fps:.0} fps {w:.2}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}

/// The paced breath is the same breath: at every paced frame its colours are the display-rate breath's at that
/// instant (the same clock, every cell on its target), so pacing drops frames and changes no picture.
#[test]
fn the_paced_breath_shows_the_display_rate_breaths_pictures() {
    for b0 in faces() {
        let mut fast = b0.clone();
        run(&mut fast, idle(), 3.0, VSYNC);
        let mut slow = fast.clone();
        let fps = slow.breath_fps();
        let per = (120.0 / fps).round() as usize;
        let paced = per as f32 * VSYNC;
        for _ in 0..(fast.tune.breath_s / paced).ceil() as usize {
            run(&mut fast, idle(), paced, VSYNC);
            slow.step(&idle(), paced, STAGE);
            let gap = biggest_change(&codes(&fast), &codes(&slow));
            assert!(
                gap < 0.5,
                "{:?}: the paced breath is {gap} code values off the display-rate one",
                b0.tune.cells
            );
        }
    }
}

fn hex_colors(b: &Backdrop) -> Vec<String> {
    b.colors()
        .into_iter()
        .map(|c| {
            let [r, g, b] = [c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            format!("{r:02x}{g:02x}{b:02x}")
        })
        .collect()
}

/// The receipt's still strip, not a check: each speaker's breath at eight instants across one breath, drawn at the
/// display's rate and paced (the paced row shows the last paced frame at each instant: what the window shows then),
/// as `BREATH-STRIP` JSON lines a script draws. Every cell's colour as 8-bit hex.
#[test]
#[ignore = "prints the breath strip; run with --ignored --nocapture"]
fn breath_strip_for_the_receipt() {
    for b0 in faces() {
        let mut fast = b0.clone();
        run(&mut fast, idle(), 3.0, VSYNC);
        let mut paced = fast.clone();
        let centers: Vec<[f32; 2]> = fast.centers().iter().map(|&(x, y)| [x, y]).collect();
        println!(
            "BREATH-STRIP {}",
            serde_json::json!({"cells": format!("{:?}", b0.tune.cells), "cell": b0.tune.cell,
                "stage": [STAGE.0, STAGE.1], "fps": paced.breath_fps(), "centers": centers})
        );
        let samples = 8;
        let every = b0.tune.breath_s / samples as f32;
        let (mut t, mut due, mut last) = (0.0f32, 0.0f32, 0.0f32);
        let mut shown = hex_colors(&paced);
        for k in 0..samples {
            let at = k as f32 * every;
            while t < at {
                t += VSYNC;
                fast.step(&idle(), VSYNC, STAGE);
                if t >= due {
                    paced.step(&idle(), t - last, STAGE);
                    last = t;
                    shown = hex_colors(&paced);
                    if let Refresh::Every { seconds } = paced.cadence() {
                        due = t + seconds + 0.5 * VSYNC;
                    }
                }
            }
            println!(
                "BREATH-STRIP {}",
                serde_json::json!({"cells": format!("{:?}", b0.tune.cells), "t": t, "display": hex_colors(&fast),
                    "paced": shown, "paced_at": last})
            );
        }
    }
}
