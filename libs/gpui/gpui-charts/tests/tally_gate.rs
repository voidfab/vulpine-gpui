//! The dot columns (`vulpine_gpui_charts::chart::tally`) drawn headless on Metal, on the capture kit.
//!
//! - **It grows in, then rests.** The first draw and a change of counts grow the dots in over the run; the window is
//!   asked for frames only while it runs, and at rest three draws ask none.
//! - **Reduce Motion lands it at once.** With the host's reduced motion held (`presence::hold_still`), a change is
//!   drawn whole on its first frame and asks no frame.
//! - **The pointer is a lens, not a clock.** The dots under the pointer swell on the move that brings it and ask no
//!   frame; out of the chart, the picture is the one at rest again.
//! - `tally_stills` and `tally_reel` (ignored, by name): every look at rest and under the lens, and the grow-in, a new
//!   hour, the lens across and a Reduce Motion change, at 30 fps and 2x.
//!
//! The clock, the land-at-once switch and the held reduced motion are the process's: every test here holds `LOCK`.
//! The captures land under the test target's temp folder, or under `VULPINE_NATIVE_GATE_OUT`.

mod common;

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use vulpine_gpui_charts::chart::chart;
use vulpine_gpui_charts::chart::tally::{progress, tally, Tally};
use vulpine_gpui_components::gpui::{
    div, point, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, Modifiers,
    MouseMoveEvent, ParentElement, PlatformInput, Render, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_components::presence::{hold_clock, hold_still, land_at_once};
use vulpine_gpui_components::theme::{ink, Tone};
use vulpine_gpui_gate::capture::{save_png, Flow, Options, Reel, RgbaImage, Timeline, Track};
use vulpine_gpui_gate::gate::rates::{compare, differ, moment};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::paint::PaintMode;

static LOCK: Mutex<()> = Mutex::new(());

const GROUND: u32 = 0x000b_0d12;
const PAD: f32 = 28.0;
const HOURS: usize = 24;
const ROWS: usize = 6;
const PITCH: f32 = 24.0;
const ROW: f32 = 20.0;
const CW: f32 = PITCH * HOURS as f32;
const CH: f32 = ROW * ROWS as f32;
const W: f32 = CW + 2.0 * PAD;
const H: f32 = CH + 2.0 * PAD;

/// A day of counts (answered, quiet, wrong) an hour, `shift` hours on: a quiet night, a busy afternoon, two wrong
/// calls, and the six oldest hours not recorded.
fn day(shift: usize) -> Vec<Option<Vec<f32>>> {
    const BUSY: [u32; 30] = [
        0, 0, 0, 0, 0, 0, 1, 0, 1, 2, 3, 2, 4, 3, 5, 6, 4, 5, 3, 2, 3, 1, 2, 3, 5, 4, 7, 2, 1, 3,
    ];
    const QUIET: [u32; 30] = [
        0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 0, 1, 2, 1, 0, 1, 1, 0, 1, 0, 1, 0, 1, 2, 0, 1, 1, 0, 2,
    ];
    (0..HOURS)
        .map(|c| {
            let h = c + shift;
            (c >= 6usize.saturating_sub(shift)).then(|| {
                vec![
                    BUSY[h] as f32,
                    QUIET[h] as f32,
                    f32::from(u8::from(h == 14 || h == 21 || h == 26)),
                ]
            })
        })
        .collect()
}

fn chart_of(shift: usize) -> Tally {
    Tally::new(
        day(shift),
        vec![ink(Tone::Ok), ink(Tone::Info), ink(Tone::Bad)],
        with_alpha(ink(Tone::Muted), 0.3),
        ROWS,
    )
    .lit_last_column()
}

struct Stage {
    shift: usize,
    look: PaintMode,
    /// A still picture of a tally in place of the live one: what the live one is pinned to.
    still: Option<Tally>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drawn = match self.still.clone() {
            Some(still) => chart(
                "tally-still",
                "Decisions by the hour",
                "a day of turns",
                self.look,
                still,
            )
            .size_full()
            .into_any_element(),
            None => tally(
                "tally",
                "Decisions by the hour",
                "a day of turns",
                self.look,
                chart_of(self.shift),
                window,
                cx,
            ),
        };
        div()
            .size_full()
            .bg(rgb(GROUND))
            .p(px(PAD))
            .child(div().w(px(CW)).h(px(CH)).child(drawn))
    }
}

fn open(gate: &mut Headless, look: PaintMode) -> (AnyWindowHandle, Entity<Stage>) {
    open_with(gate, look, None)
}

fn open_with(
    gate: &mut Headless,
    look: PaintMode,
    still: Option<Tally>,
) -> (AnyWindowHandle, Entity<Stage>) {
    let mut kept = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · tally", W, H, |window, cx| {
            let stage = cx.new(|_| Stage {
                shift: 0,
                look,
                still,
            });
            kept = Some(stage.clone());
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the stage opens headless");
    (handle.into(), kept.expect("the stage"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// The clock held at `now`, `then` run on the stage, and a frame drawn.
fn at(
    gate: &mut Headless,
    window: AnyWindowHandle,
    stage: &Entity<Stage>,
    now: f64,
    then: impl FnOnce(&mut Stage),
) {
    hold_clock(Some(now));
    gate.app().update(|cx| {
        stage.update(cx, |s, cx| {
            then(s);
            cx.notify();
        })
    });
    gate.draw(window).unwrap();
}

fn pointer(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(x), px(y)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })
        .unwrap();
    gate.draw(window).unwrap();
}

/// Every pixel of the window as it stands.
fn picture(gate: &mut Headless, window: AnyWindowHandle) -> Vec<u8> {
    gate.capture(window).unwrap().into_raw()
}

/// The picture §still§ draws as a plain chart, in a window of its own.
fn still_picture(gate: &mut Headless, still: Tally) -> Vec<u8> {
    let (window, _) = open_with(gate, PaintMode::Flat, Some(still));
    gate.draw(window).unwrap();
    picture(gate, window)
}

/// The pointer at §(x, y)§ in the window, in the chart's box.
fn local(x: f32, y: f32) -> Option<(f32, f32)> {
    Some((x - PAD, y - PAD))
}

fn quiet(gate: &mut Headless, window: AnyWindowHandle, what: &str) {
    // A frame asked by the draw that ended the run shows once.
    let _ = frames_asked(gate, window);
    for draw in 0..3 {
        gate.draw(window).unwrap();
        assert_eq!(frames_asked(gate, window), 0, "{what}, draw {draw}");
    }
}

#[test]
fn the_tally_grows_in_rests_and_lands_at_once_under_reduce_motion() {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // A headless gate lands motion at once (common::kit_headless): this test turns that off after it.
    let mut gate = common::kit_headless();
    land_at_once(false);
    hold_still(false);
    hold_clock(Some(10.0));
    let (window, stage) = open(&mut gate, PaintMode::Flat);
    gate.draw(window).unwrap();
    assert!(
        frames_asked(&mut gate, window) > 0,
        "the first draw grows in"
    );
    at(&mut gate, window, &stage, 10.5, |_| {});
    assert!(frames_asked(&mut gate, window) > 0, "mid-run");
    let mid = picture(&mut gate, window);
    let day = chart_of(0);
    let t = progress(10.5, 10.0, false);
    assert!(
        mid == still_picture(&mut gate, day.clone().grown_from(day.bare(), t)),
        "mid-run: the day grown in to {t} of its run"
    );
    at(&mut gate, window, &stage, 11.2, |_| {});
    quiet(&mut gate, window, "grown in");
    let rest = picture(&mut gate, window);
    assert!(
        rest == still_picture(&mut gate, chart_of(0)),
        "at rest: the day whole"
    );
    at(&mut gate, window, &stage, 15.0, |_| {});
    assert!(
        picture(&mut gate, window) == rest,
        "at rest the picture holds"
    );
    // A new hour: the run again, then rest.
    at(&mut gate, window, &stage, 20.0, |s| s.shift = 1);
    assert!(frames_asked(&mut gate, window) > 0, "a change grows in");
    at(&mut gate, window, &stage, 21.2, |_| {});
    quiet(&mut gate, window, "the new hour grown in");
    assert!(
        picture(&mut gate, window) == still_picture(&mut gate, chart_of(1)),
        "the new hour whole"
    );
    // Reduce Motion: a change is whole on its first frame and asks none.
    hold_still(true);
    at(&mut gate, window, &stage, 30.0, |s| s.shift = 2);
    assert_eq!(
        frames_asked(&mut gate, window),
        0,
        "Reduce Motion asks no frame"
    );
    let still = picture(&mut gate, window);
    assert!(
        still == still_picture(&mut gate, chart_of(2)),
        "under Reduce Motion the first frame is the next hour whole"
    );
    hold_still(false);
    at(&mut gate, window, &stage, 40.0, |_| {});
    assert!(
        picture(&mut gate, window) == still,
        "under Reduce Motion the first frame is the picture at rest"
    );
    hold_clock(None);
    land_at_once(true);
}

#[test]
fn the_pointer_is_a_lens_that_asks_no_frame() {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    land_at_once(true);
    hold_still(false);
    hold_clock(Some(50.0));
    let mut gate = common::kit_headless();
    let (window, _) = open(&mut gate, PaintMode::Flat);
    gate.draw(window).unwrap();
    quiet(&mut gate, window, "at rest");
    let rest = picture(&mut gate, window);
    assert!(rest == still_picture(&mut gate, chart_of(0)));
    // Over the busiest hour's lower dots.
    let (x, y) = (PAD + PITCH * 15.5, PAD + CH - ROW * 1.5);
    pointer(&mut gate, window, x, y);
    assert!(
        picture(&mut gate, window) == still_picture(&mut gate, chart_of(0).lens(local(x, y))),
        "the dots under the pointer swell as the chart's lens draws them"
    );
    assert_eq!(frames_asked(&mut gate, window), 0, "a lens is not a run");
    pointer(
        &mut gate,
        window,
        PAD + PITCH * 15.5 + 2.0,
        PAD + CH - ROW * 1.5,
    );
    assert_eq!(
        frames_asked(&mut gate, window),
        0,
        "a pointer that moves asks no frame"
    );
    pointer(&mut gate, window, 4.0, 4.0);
    assert!(
        picture(&mut gate, window) == rest,
        "out of the chart: at rest again"
    );
    hold_clock(None);
}

fn stills_dir(name: &str) -> std::path::PathBuf {
    out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
}

fn look_name(look: PaintMode) -> String {
    format!("{look:?}").to_lowercase()
}

/// The grow-in played at `fps` from the moment `start` for 1.2 s, the frame kept at every 30 fps moment (the gate's
/// `play_at`), the kit's motion clock held at each frame's moment.
fn grow_in_at(gate: &mut Headless, fps: u64, start: f64) -> Vec<RgbaImage> {
    hold_clock(Some(start));
    let (window, stage) = open(gate, PaintMode::Flat);
    let shots = gate
        .play_at(
            window,
            fps,
            30,
            Duration::from_millis(1200),
            |gate, _, k| {
                hold_clock(Some(start + moment(k, fps) as f64 / 1e9));
                gate.app()
                    .update(|cx| stage.update(cx, |_, cx| cx.notify()));
            },
        )
        .expect("the grow-in plays");
    gate.app()
        .update_window(window, |_, window, _| window.remove_window())
        .expect("closes");
    shots
}

#[test]
fn the_grow_in_at_30_and_120_fps_draws_the_same_frames_at_equal_times() {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut gate = common::kit_headless();
    land_at_once(false);
    hold_still(false);
    let slow = grow_in_at(&mut gate, 30, 10.0);
    let fast = grow_in_at(&mut gate, 120, 10.0);
    assert_eq!(slow.len(), 37);
    // The grow-in moves: its first frame and the one half a second in differ (else equal frames would prove nothing).
    let (moved, _) = differ(&slow[0], &slow[15]).expect("one size");
    assert!(moved > 32, "the grow-in barely moves: {moved}");
    let gap = compare(&slow, &fast).expect("the same moments");
    println!("{}", gap.json("tally_grow_in_30_vs_120"));
    assert!(
        gap.none(),
        "frame {}: a channel {} apart over {} pixels",
        gap.worst_frame,
        gap.max_channel,
        gap.pixels
    );
    hold_clock(None);
    land_at_once(true);
}

#[test]
#[ignore = "writes stills; run by name"]
fn tally_stills() {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    land_at_once(true);
    hold_clock(Some(5.0));
    let dir = stills_dir("tally-stills");
    for look in PaintMode::ALL {
        let mut gate = common::kit_headless();
        let (window, _) = open(&mut gate, look);
        gate.draw(window).unwrap();
        save_png(
            &dir,
            &format!("tally-{}.png", look_name(look)),
            &gate.capture(window).unwrap(),
        )
        .unwrap();
        pointer(&mut gate, window, PAD + PITCH * 15.5, PAD + CH - ROW * 1.5);
        save_png(
            &dir,
            &format!("tally-{}-lens.png", look_name(look)),
            &gate.capture(window).unwrap(),
        )
        .unwrap();
    }
    hold_clock(None);
    eprintln!("tally stills: {}", dir.display());
}

#[test]
#[ignore = "writes a film; run by name"]
fn tally_reel() {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = stills_dir("tally-reel");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel folder");
    let mut gate = common::kit_headless();
    land_at_once(false);
    hold_still(false);
    hold_clock(Some(0.0));
    let (window, stage) = open(&mut gate, PaintMode::Flat);
    let film = Timeline::new(30)
        .frames("the day grows in", 45, Track::Rest)
        .frames("at rest", 15, Track::Rest)
        .frames("a new hour", 45, Track::Rest)
        .frames("the lens across the day", 90, Track::Rest)
        .frames(
            "Reduce Motion: the next hour lands at once",
            30,
            Track::Rest,
        )
        .frames("at rest again", 15, Track::Rest);
    reel.record_view(&mut gate, window, &film, |gate, step| {
        hold_clock(Some(step.clock));
        let n = step.local as f32;
        match (step.segment, step.local) {
            ("a new hour", 0) => at(gate, window, &stage, step.clock, |s| s.shift = 1),
            ("the lens across the day", _) => {
                pointer(
                    gate,
                    window,
                    PAD + CW * (0.03 + 0.94 * n / 89.0),
                    PAD + CH * 0.6,
                );
            }
            ("Reduce Motion: the next hour lands at once", 0) => {
                pointer(gate, window, 2.0, 2.0);
                hold_still(true);
                at(gate, window, &stage, step.clock, |s| s.shift = 2);
            }
            _ => {}
        }
        Flow::Go
    })
    .expect("films the tally");
    hold_still(false);
    hold_clock(None);
    land_at_once(true);
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("tally reel: {frames} frames in {}", dir.display());
}
