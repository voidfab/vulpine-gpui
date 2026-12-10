//! `vulpine_gpui_components::wave_band` drawn headless on Metal.
//!
//! - **Down, it asks nothing.** Three draws of a band that is down ask no frame and no tick, and draw only the ground.
//! - **Up, it waves on 30 Hz ticks, not frames.** The rise asks animation frames until the spring settles; then a draw
//!   asks no frame, only one timer to the next tick, and the picture changes only on the 30 Hz boundaries (two draws
//!   10 ms apart inside one tick are the same pixels; one tick later they differ).
//! - **Down again, it rests.** The sink asks frames, then nothing, and the ground is back.
//! - **Reduce Motion** (the band's own switch and `App::reduce_motion`): it snaps up and holds a still wave, asking nothing.
//! - **The meter** (`level_bars`): silent it asks nothing; a burst asks frames while its bars fall and its caps hang,
//!   then none once every bar and cap is 0.
//! - `wave_band_reel` (ignored, run by name).

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::level_bars::LevelBars;
use vulpine_gpui_components::wave_band::WaveBand;
use vulpine_gpui_gate::capture::{Flow, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};

const FRAME: f64 = 1.0 / 60.0;
const GROUND: u32 = 0x000b_0d12;

/// The band along the foot of a bar.
struct Stage {
    band: Entity<WaveBand>,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(GROUND))
            .flex()
            .items_end()
            .justify_center()
            .child(div().w(px(420.)).h(px(40.)).child(self.band.clone()))
    }
}

fn open(gate: &mut Headless, reduced: bool) -> (AnyWindowHandle, Entity<WaveBand>) {
    let mut band = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · wave band", 480., 64., |window, cx| {
            let b = cx.new(|_| {
                WaveBand::new()
                    .with_manual_clock()
                    .with_reduced_motion(reduced)
            });
            band = Some(b.clone());
            let stage = cx.new(|_| Stage { band: b });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the band opens headless");
    (handle.into(), band.expect("the band"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn step(
    gate: &mut Headless,
    window: AnyWindowHandle,
    band: &Entity<WaveBand>,
    dt: f64,
    level: f32,
) -> usize {
    gate.app().update(|cx| {
        band.update(cx, |b, cx| {
            b.set_level(level, cx);
            b.advance(dt, cx);
        })
    });
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

fn set_active(gate: &mut Headless, band: &Entity<WaveBand>, on: bool) {
    gate.app()
        .update(|cx| band.update(cx, |b, cx| b.set_active(on, cx)));
}

fn counts(gate: &mut Headless, band: &Entity<WaveBand>) -> (usize, usize) {
    gate.app().update(|cx| {
        let b = band.read(cx);
        (b.frames_asked(), b.ticks_asked())
    })
}

#[test]
fn down_the_band_asks_nothing() {
    let mut gate = support::headless();
    let (window, band) = open(&mut gate, false);
    frames_asked(&mut gate, window);
    let ground = gate.capture(window).expect("captures");
    let asked: usize = (0..3)
        .map(|_| step(&mut gate, window, &band, FRAME, 0.7))
        .sum();
    assert_eq!(asked, 0, "frames asked while down");
    assert_eq!(counts(&mut gate, &band), (0, 0));
    assert!(gate.app().update(|cx| band.update(cx, |b, _| b.at_rest())));
    assert_eq!(
        gate.capture(window).expect("captures"),
        ground,
        "nothing drawn"
    );
}

#[test]
fn up_it_waves_on_30_hz_ticks_not_frames() {
    let mut gate = support::headless();
    let (window, band) = open(&mut gate, false);
    frames_asked(&mut gate, window);
    set_active(&mut gate, &band, true);
    // the rise: frames while the spring moves
    let rising: Vec<usize> = (0..120)
        .map(|_| step(&mut gate, window, &band, FRAME, 0.3))
        .collect();
    assert!(
        rising.iter().take(10).sum::<usize>() >= 9,
        "the rise asks frames: {rising:?}"
    );
    let (frames_after_rise, _) = counts(&mut gate, &band);
    // settled up: no frames, a tick
    let asked: usize = (0..3)
        .map(|_| step(&mut gate, window, &band, 0.0, 0.3))
        .sum();
    assert_eq!(asked, 0, "no animation frames once up");
    let (frames, ticks) = counts(&mut gate, &band);
    assert_eq!(frames, frames_after_rise);
    assert!(ticks >= 1, "a 30 Hz tick is scheduled");
    // the picture holds inside a tick and moves on the next: start on a boundary (2.0 s + the rise's whole frames)
    let now: f64 = 120.0 * FRAME;
    let to_boundary = (now * 30.0).ceil() / 30.0 - now + 0.001;
    step(&mut gate, window, &band, to_boundary, 0.3);
    let a = gate.capture(window).expect("captures");
    step(&mut gate, window, &band, 0.010, 0.3);
    let b = gate.capture(window).expect("captures");
    step(&mut gate, window, &band, 0.024, 0.3);
    let c = gate.capture(window).expect("captures");
    assert_eq!(a, b, "inside one tick the band is the same picture");
    assert_ne!(b, c, "the next tick moves it");
}

#[test]
fn down_again_it_sinks_then_rests() {
    let mut gate = support::headless();
    let (window, band) = open(&mut gate, false);
    frames_asked(&mut gate, window);
    let ground = gate.capture(window).expect("captures");
    set_active(&mut gate, &band, true);
    for _ in 0..120 {
        step(&mut gate, window, &band, FRAME, 0.5);
    }
    set_active(&mut gate, &band, false);
    let sinking: Vec<usize> = (0..180)
        .map(|_| step(&mut gate, window, &band, FRAME, 0.0))
        .collect();
    assert!(
        sinking.iter().take(10).sum::<usize>() >= 9,
        "the sink asks frames"
    );
    let resting: usize = (0..3)
        .map(|_| step(&mut gate, window, &band, FRAME, 0.0))
        .sum();
    assert_eq!(resting, 0, "frames asked once down");
    assert!(gate.app().update(|cx| band.update(cx, |b, _| b.at_rest())));
    assert_eq!(
        gate.capture(window).expect("captures"),
        ground,
        "the ground is back"
    );
}

/// The voice's level falls the same in real time whatever the draw rate: 60 and 120 draws a second (a slide's vsync,
/// a host pushing levels at its feed's rate) end at the same height.
#[test]
fn the_level_falls_the_same_at_60_and_120_hz() {
    let mut shown = Vec::new();
    for hz in [60.0_f64, 120.0] {
        let mut gate = support::headless();
        let (window, band) = open(&mut gate, false);
        frames_asked(&mut gate, window);
        set_active(&mut gate, &band, true);
        for _ in 0..120 {
            step(&mut gate, window, &band, FRAME, 1.0);
        }
        let draws = (0.2 * hz).round() as usize;
        for _ in 0..draws {
            step(&mut gate, window, &band, 1.0 / hz, 0.0);
        }
        shown.push(gate.app().update(|cx| band.read(cx).level_shown()));
    }
    assert!(
        shown[0] > 0.0 && shown[0] < 1.0,
        "it fell, not to the floor: {shown:?}"
    );
    assert!(
        (shown[0] - shown[1]).abs() < 1e-3,
        "60 and 120 Hz differ: {shown:?}"
    );
}

#[test]
fn reduce_motion_snaps_up_and_asks_nothing() {
    let mut gate = support::headless();
    for app_wide in [false, true] {
        let (window, band) = open(&mut gate, !app_wide);
        if app_wide {
            gate.app().update(|cx| cx.set_reduce_motion(true));
        }
        frames_asked(&mut gate, window);
        set_active(&mut gate, &band, true);
        let asked: usize = (0..30)
            .map(|_| step(&mut gate, window, &band, FRAME, 0.8))
            .sum();
        assert_eq!(
            asked, 0,
            "app-wide {app_wide}: frames asked under Reduce Motion"
        );
        assert_eq!(counts(&mut gate, &band), (0, 0), "app-wide {app_wide}");
        gate.app().update(|cx| cx.set_reduce_motion(false));
    }
}

/// A sentence's level for the reel: syllables at about 4.5 Hz in three phrases.
fn sentence(n: usize) -> Option<f32> {
    let t = n as f32 / 60.0;
    let on = [(0.0, 0.9), (1.1, 2.0), (2.25, 3.0)]
        .iter()
        .any(|&(a, b)| (a..b).contains(&t));
    let syl = ((std::f32::consts::TAU * 4.5 * t).sin().max(0.0)) * (0.55 + 0.45 * (1.3 * t).sin());
    Some(if on { syl.max(0.08) } else { 0.0 })
}

#[test]
#[ignore = "writes the reel's frames (60 fps, 2x) for an MP4; run by name"]
fn wave_band_reel() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "wave-band-reel");
    let mut reel = Reel::create(
        &dir,
        Options {
            canvas: Some((960, 128)),
            ..Options::default()
        },
    )
    .expect("the reel folder");
    let mut gate = support::headless();
    let (window, band) = open(&mut gate, false);
    let timeline = Timeline::new(60)
        .frames("down", 20, Track::Rest)
        .frames("rising, listening", 200, Track::curve(sentence))
        .until("sinking", 240, Track::Rest)
        .frames("down again", 20, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        if step.segment == "rising, listening" && step.local == 0 {
            set_active(gate, &band, true);
        }
        if step.segment == "sinking" {
            if step.local == 0 {
                set_active(gate, &band, false);
            } else if gate.app().update(|cx| band.update(cx, |b, _| b.at_rest())) {
                return Flow::Done;
            }
        }
        gate.app().update(|cx| {
            band.update(cx, |b, cx| {
                b.set_level(step.level.unwrap_or(0.0), cx);
                b.advance(f64::from(step.dt), cx);
            })
        });
        Flow::Go
    })
    .expect("films the band");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("wave-band reel: {frames} frames in {}", dir.display());
}

// ------------------------------------------------------------------------------------------------ the meter

/// A speech-shaped level spread over eight bins (a syllable envelope times a fixed profile), never audio.
fn bins(n: usize) -> Vec<f32> {
    let level = sentence(n).unwrap_or(0.0);
    let t = n as f32 / 60.0;
    (0..8)
        .map(|i| {
            let profile = 1.0 - (i as f32 / 8.0 - 0.3).abs() * 1.2;
            (level * profile * (0.8 + 0.2 * (t * 3.0 + i as f32).sin())).clamp(0.0, 1.0)
        })
        .collect()
}

struct MeterStage {
    meter: Entity<LevelBars>,
}

impl Render for MeterStage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(GROUND))
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(160.)).h(px(72.)).child(self.meter.clone()))
    }
}

fn open_meter(gate: &mut Headless) -> (AnyWindowHandle, Entity<LevelBars>) {
    let mut meter = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · level bars", 200., 96., |window, cx| {
            let m = cx.new(|_| LevelBars::new(8, 0.5, 0.05).with_manual_clock());
            meter = Some(m.clone());
            let stage = cx.new(|_| MeterStage { meter: m });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the meter opens headless");
    (handle.into(), meter.expect("the meter"))
}

fn meter_step(
    gate: &mut Headless,
    window: AnyWindowHandle,
    meter: &Entity<LevelBars>,
    levels: &[f32],
) -> usize {
    gate.app().update(|cx| {
        meter.update(cx, |m, cx| {
            m.set_levels(levels, cx);
            m.advance(FRAME as f32, cx);
        })
    });
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

#[test]
fn the_meter_rests_silent_and_settles_after_a_burst() {
    let mut gate = support::headless();
    let (window, meter) = open_meter(&mut gate);
    frames_asked(&mut gate, window);
    let silent: usize = (0..3)
        .map(|_| meter_step(&mut gate, window, &meter, &[0.0; 8]))
        .sum();
    assert_eq!(silent, 0, "a silent meter asks nothing");
    for n in 0..30 {
        meter_step(&mut gate, window, &meter, &bins(n + 6));
    }
    let falling: Vec<usize> = (0..240)
        .map(|_| meter_step(&mut gate, window, &meter, &[0.0; 8]))
        .collect();
    assert!(
        falling.iter().take(10).sum::<usize>() >= 9,
        "the fall asks frames: {falling:?}"
    );
    let settled = falling.iter().position(|f| *f == 0).expect("it settles");
    assert!(settled < 150, "settled after {settled} frames");
    let resting: usize = (0..3)
        .map(|_| meter_step(&mut gate, window, &meter, &[0.0; 8]))
        .sum();
    assert_eq!(resting, 0, "frames asked at rest");
    assert!(gate.app().update(|cx| meter.read(cx).at_rest()));
}

#[test]
#[ignore = "writes the meter's reel (60 fps, 2x) for an MP4; run by name"]
fn level_bars_reel() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "level-bars-reel");
    let mut reel = Reel::create(
        &dir,
        Options {
            canvas: Some((400, 192)),
            ..Options::default()
        },
    )
    .expect("the reel folder");
    let mut gate = support::headless();
    let (window, meter) = open_meter(&mut gate);
    let timeline = Timeline::new(60)
        .frames("silent", 20, Track::Rest)
        .frames("speaking", 200, Track::curve(sentence))
        .until("the caps fall", 240, Track::Rest)
        .frames("at rest", 20, Track::Rest);
    let mut n = 0usize;
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let levels = if step.segment == "speaking" {
            bins(n)
        } else {
            vec![0.0; 8]
        };
        n += 1;
        if step.segment == "the caps fall" && gate.app().update(|cx| meter.read(cx).at_rest()) {
            return Flow::Done;
        }
        gate.app().update(|cx| {
            meter.update(cx, |m, cx| {
                m.set_levels(&levels, cx);
                m.advance(step.dt, cx);
            })
        });
        Flow::Go
    })
    .expect("films the meter");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("level-bars reel: {frames} frames in {}", dir.display());
}
