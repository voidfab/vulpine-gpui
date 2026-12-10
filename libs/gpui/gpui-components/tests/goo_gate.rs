//! The segmented strip's liquid indicator drawn headless on Metal (feature `goo`).
//!
//! - **At rest it is the plain strip and asks nothing.** Three draws of a strip that does not change ask no frame and
//!   paint no goo.
//! - **A pick slides as liquid, then rests on the plain strip.** The fill travels through the middle segment as goo
//!   (frames asked, goo painted), and once settled the strip is pixel for pixel a strip opened on the new choice, and
//!   asks nothing more.
//! - **Reduce Motion crossfades.** No goo and no travel: the old fill fades out and the new one in, then rest.
//! - The drag, a lost release and two copies of one strip are `goo_drag_gate`'s.
//! - `goo_strip_reel`, `goo_morph_reel` and `goo_stills` (ignored, by name) film the strip, the pill-to-sheet morph
//!   with its plus-menu droplets, and the two-chips apart / bridged pair on the capture kit.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::goo::{self, Goo, GooItem, GooLook, Rim, Shadow};
use vulpine_gpui_components::gpui::{
    canvas, div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement,
    Render, Rgba, SharedString, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::light;
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{self, Flow, LabelStyle, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::goo::{Blob, Evolve, Trail};

#[path = "goo_strip_kit/mod.rs"]
mod kit;
use kit::*;

fn open(gate: &mut Headless, id: &'static str, current: &str) -> (AnyWindowHandle, Entity<Strip>) {
    let mut strip = None;
    let handle: WindowHandle<Root> = gate
        .open(
            "vulpine · liquid strip",
            WINDOW.0,
            WINDOW.1,
            |window, cx| {
                let s = cx.new(|_| Strip {
                    id,
                    current: current.to_string().into(),
                    picks: Vec::new(),
                });
                strip = Some(s.clone());
                cx.new(|cx| Root::new(s, window, cx))
            },
        )
        .expect("the strip opens headless");
    (handle.into(), strip.expect("the strip"))
}

fn pick(gate: &mut Headless, strip: &Entity<Strip>, key: &str) {
    let key: SharedString = key.to_string().into();
    gate.app().update(|cx| {
        strip.update(cx, |s, cx| {
            s.current = key;
            cx.notify();
        })
    });
}

/// Each segment's fill (device px: left, right, top, bottom), found where a strip opened on it draws its fill.
fn spans(gate: &mut Headless, bare: bool) -> [[u32; 4]; 3] {
    let ids = ["probe-system", "probe-dark", "probe-light"];
    let keys = ["system", "dark", "light"];
    let mut t = 0.0;
    std::array::from_fn(|i| {
        let (window, _) = if bare {
            open_bare(gate, ids[i], keys[i])
        } else {
            open(gate, ids[i], keys[i])
        };
        frame(gate, window, &mut t);
        let shot = gate.capture(window).expect("captures");
        let is_fill = |x: u32, y: u32| {
            let p = shot.get_pixel(x, y).0;
            near([p[0], p[1], p[2]], quiet()) <= 3
        };
        let row = ((AT.1 + 3.5) * 2.0) as u32;
        let xs: Vec<u32> = (0..shot.width()).filter(|&x| is_fill(x, row)).collect();
        let (x0, x1) = (
            xs.first().copied().unwrap_or(0),
            xs.last().copied().unwrap_or(0),
        );
        let column = x0 + 8;
        let ys: Vec<u32> = (0..shot.height()).filter(|&y| is_fill(column, y)).collect();
        let (y0, y1) = (
            ys.first().copied().unwrap_or(0),
            ys.last().copied().unwrap_or(0),
        );
        [x0, x1, y0, y1]
    })
}

/// The gap between the first two segments at their middle height, device px: the ground's until the fill passes.
fn first_gap(gate: &mut Headless) -> (u32, u32) {
    let s = spans(gate, false);
    ((s[0][1] + s[1][0]) / 2, (s[0][2] + s[0][3]) / 2)
}

fn sunken() -> [u8; 3] {
    let c: Rgba = theme::rgb(theme::role::SUNKEN);
    [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
}

#[test]
fn at_rest_the_strip_asks_nothing_and_paints_no_goo() {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut gate = support::headless();
    let (window, _) = open(&mut gate, "rest", "dark");
    let mut t = 0.0;
    frame(&mut gate, window, &mut t);
    let (asked, painted): (Vec<usize>, Vec<u64>) =
        (0..3).map(|_| frame(&mut gate, window, &mut t)).unzip();
    assert_eq!(asked.iter().sum::<usize>(), 0, "frames asked at rest");
    assert_eq!(painted.iter().sum::<u64>(), 0, "goo painted at rest");
    goo::hold_clock(None);
}

#[test]
fn a_pick_slides_as_liquid_then_rests_on_the_plain_strip() {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut gate = support::headless();
    let (reference, _) = open(&mut gate, "reference", "light");
    let mut t = 0.0;
    frame(&mut gate, reference, &mut t);
    let want = gate.capture(reference).expect("the plain strip on Light");

    let probe = first_gap(&mut gate);
    let (window, strip) = open(&mut gate, "pick", "system");
    frame(&mut gate, window, &mut t);
    let before = gate.capture(window).expect("on System");
    pick(&mut gate, &strip, "light");
    let (mut asked, mut painted, mut through) = (0, 0, false);
    let mut frames = 0;
    // The gap between the first two segments: the strip's own ground at rest, the fill while the blob passes.
    for _ in 0..180 {
        let (a, p) = frame(&mut gate, window, &mut t);
        asked += a;
        painted += p;
        frames += 1;
        let shot = gate.capture(window).expect("captures");
        let px = shot.get_pixel(probe.0, probe.1).0;
        if near([px[0], px[1], px[2]], quiet()) < near([px[0], px[1], px[2]], sunken()) {
            through = true;
        }
        if a == 0 {
            break;
        }
    }
    eprintln!("liquid strip: {frames} frames, {asked} asked, {painted} goo paints, through the middle {through}");
    assert!(
        asked >= 10 && painted >= 10,
        "it moved as goo: {asked} {painted}"
    );
    assert!(
        through,
        "the fill travelled over the gap between the segments"
    );
    assert!(
        frames < 120,
        "it rests within two seconds ({frames} frames)"
    );
    let rest: usize = (0..3).map(|_| frame(&mut gate, window, &mut t).0).sum();
    assert_eq!(rest, 0, "nothing asked once at rest");
    let got = gate.capture(window).expect("at rest on Light");
    assert_ne!(got, before);
    assert_eq!(got, want, "at rest the strip is the plain strip on Light");
    goo::hold_clock(None);
}

#[test]
fn reduce_motion_crossfades_without_travel() {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut gate = support::headless();
    let (reference, _) = open(&mut gate, "reduce-reference", "light");
    let mut t = 0.0;
    frame(&mut gate, reference, &mut t);
    let want = gate.capture(reference).expect("the plain strip on Light");
    let probe = first_gap(&mut gate);
    let (window, strip) = open(&mut gate, "reduce", "system");
    gate.app().update(|cx| cx.set_reduce_motion(true));
    frame(&mut gate, window, &mut t);
    let at_rest = gate
        .capture(window)
        .expect("on System")
        .get_pixel(probe.0, probe.1)
        .0;
    pick(&mut gate, &strip, "light");
    // frames that asked for another (a frame paints the strip more than once: the draw and the capture)
    let (mut painted, mut asked) = (0, 0);
    for _ in 0..30 {
        let (a, p) = frame(&mut gate, window, &mut t);
        asked += usize::from(a > 0);
        painted += p;
        let shot = gate.capture(window).expect("captures");
        let px = shot.get_pixel(probe.0, probe.1).0;
        assert!(
            // the fill is lighter than the strip's ground: a blob passing would lighten the gap
            (0..3).all(|i| px[i] <= at_rest[i].saturating_add(3)),
            "nothing travels over the gap: {px:?} (at rest {at_rest:?})"
        );
        if a == 0 {
            break;
        }
    }
    assert_eq!(painted, 0, "no goo under Reduce Motion");
    assert!(
        asked >= 3,
        "the crossfade asks frames while it fades: {asked}"
    );
    // the fade is 0.15 s: nine or ten frames at 60 a second
    assert!(asked <= 12, "and only for the fade: {asked} frames");
    assert_eq!(gate.capture(window).expect("at rest"), want);
    gate.app().update(|cx| cx.set_reduce_motion(false));
    goo::hold_clock(None);
}

// ------------------------------------------------------------------------------------------------ films and stills

fn lane_dir(name: &str) -> std::path::PathBuf {
    out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
}

#[test]
#[ignore = "writes the liquid strip's reel (60 fps, 2x) for an MP4; run by name"]
fn goo_strip_reel() {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = lane_dir("goo-strip-reel");
    let mut reel = Reel::create(
        &dir,
        Options {
            canvas: Some((720, 144)),
            labels: true,
            ..Options::default()
        },
    )
    .expect("the reel folder");
    let mut gate = support::headless();
    let (window, strip) = open_bare(&mut gate, "reel", "system");
    let mut t = 0.0;
    frame(&mut gate, window, &mut t);
    let xs = centres("reel");
    frame(&mut gate, window, &mut t);
    let timeline = Timeline::new(60)
        .frames("at rest", 20, Track::Rest)
        .until("pick Light", 150, Track::Rest)
        .until("pick Dark", 150, Track::Rest)
        .frames("drag to Follow the system", 40, Track::Rest)
        .until("let go", 150, Track::Rest)
        .frames("Reduce Motion: pick Light", 24, Track::Rest)
        .frames("at rest again", 20, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        match (step.segment, step.local) {
            ("pick Light", 0) => pick(gate, &strip, "light"),
            ("pick Dark", 0) => pick(gate, &strip, "dark"),
            ("drag to Follow the system", 0) => mouse(gate, window, "down", xs[1]),
            ("drag to Follow the system", n) => {
                let x = xs[1] + (xs[0] - xs[1]) * (n as f32 / 39.0);
                mouse(gate, window, "move", x);
            }
            ("let go", 0) => mouse(gate, window, "up", xs[0]),
            ("Reduce Motion: pick Light", 0) => {
                gate.app().update(|cx| cx.set_reduce_motion(true));
                pick(gate, &strip, "light");
            }
            _ => {}
        }
        let (asked, _) = frame(gate, window, &mut t);
        if matches!(step.segment, "pick Light" | "pick Dark" | "let go")
            && step.local > 2
            && asked == 0
        {
            return Flow::Done;
        }
        Flow::Go
    })
    .expect("films the strip");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    gate.app().update(|cx| cx.set_reduce_motion(false));
    goo::hold_clock(None);
    eprintln!("goo strip reel: {frames} frames in {}", dir.display());
}

/// The showcase's pill-to-sheet morph on the kit alone: a pill that becomes a sheet (`Evolve`), two round actions
/// beside it that it swallows as it grows and lets go as it folds (`Trail`), one goo under crisp words.
struct Morph {
    open: bool,
    body: Evolve,
    actions: [Trail; 2],
    t: f64,
}

const STAGE: (f32, f32) = (420.0, 460.0);

fn pill() -> Blob {
    Blob::rect(150.0, 380.0, 120.0, 44.0, 22.0)
}

fn sheet() -> Blob {
    Blob::rect(30.0, 60.0, 360.0, 364.0, 34.0)
}

fn action(i: usize, open: bool) -> Blob {
    let r = 19.0;
    if open {
        // swallowed: inside the sheet's top corners
        let x = if i == 0 { 60.0 } else { 322.0 };
        Blob::rect(x, 84.0, 2.0 * r, 2.0 * r, r)
    } else {
        // 30 px from the pill: past twice the goo's reach, so at rest they stand apart
        let x = if i == 0 { 82.0 } else { 300.0 };
        Blob::rect(x, 383.0, 2.0 * r, 2.0 * r, r)
    }
}

impl Morph {
    fn new() -> Morph {
        Morph {
            open: false,
            body: Evolve::new(pill()),
            actions: [Trail::new(action(0, false)), Trail::new(action(1, false))],
            t: 0.0,
        }
    }

    fn toggle(&mut self) {
        self.open = !self.open;
        self.body
            .set_target(if self.open { sheet() } else { pill() });
        for (i, a) in self.actions.iter_mut().enumerate() {
            a.set_target(action(i, self.open));
        }
    }

    fn step(&mut self, dt: f64) {
        self.t += dt;
        self.body.step(dt);
        for a in &mut self.actions {
            a.step(dt);
        }
    }

    fn settled(&self) -> bool {
        self.body.is_settled() && self.actions.iter().all(Trail::is_settled)
    }

    fn goo(&self) -> Goo {
        let mut items = vec![GooItem::from(self.body.blob())];
        for a in &self.actions {
            items.push(a.body().into());
            items.extend(
                a.drops()
                    .into_iter()
                    .filter(|d| d.radius > 0.0)
                    .map(GooItem::from),
            );
        }
        let look = GooLook::new(rgb(0x00f2_f4f8), 14.0)
            .rim(Rim {
                width: 1.5,
                color: Rgba {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.9,
                },
            })
            .shadow(Shadow {
                offset: [0.0, 6.0],
                blur: 14.0,
                color: Rgba {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.45,
                },
            });
        Goo::new(items, look)
    }
}

impl Render for Morph {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let goo = self.goo();
        let b = self.body.blob();
        let [x, y] = b.origin();
        let shown = 1.0 - self.body.motion();
        let words = if self.open {
            "Thinking with you"
        } else {
            "Ask"
        };
        div()
            .size_full()
            .bg(rgb(0x0018_1b22))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| goo::paint(window, bounds, &goo),
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(b.size[0]))
                    .h(px(b.size[1]))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(if self.open { 20.0 } else { 15.0 }))
                    .text_color(Rgba {
                        r: 0.1,
                        g: 0.11,
                        b: 0.14,
                        a: shown,
                    })
                    .child(words),
            )
    }
}

#[test]
#[ignore = "writes the pill-to-sheet morph's reel (60 fps, 2x) for an MP4; run by name"]
fn goo_morph_reel() {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = lane_dir("goo-morph-reel");
    let mut reel = Reel::create(
        &dir,
        Options {
            labels: true,
            ..Options::default()
        },
    )
    .expect("the reel folder");
    let mut gate = support::headless();
    let mut morph = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · liquid morph", STAGE.0, STAGE.1, |window, cx| {
            let m = cx.new(|_| Morph::new());
            morph = Some(m.clone());
            cx.new(|cx| Root::new(m, window, cx))
        })
        .expect("opens headless");
    let (window, morph) = (handle.into(), morph.expect("the morph"));
    let timeline = Timeline::new(60)
        .frames("the pill", 20, Track::Rest)
        .until("opens to the sheet", 180, Track::Rest)
        .frames("the sheet", 20, Track::Rest)
        .until("folds to the pill", 180, Track::Rest)
        .frames("the pill again", 20, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let first = step.local == 0;
        let done = gate.app().update(|cx| {
            morph.update(cx, |m, cx| {
                if first && matches!(step.segment, "opens to the sheet" | "folds to the pill") {
                    m.toggle();
                }
                m.step(f64::from(step.dt));
                cx.notify();
                !first && m.settled()
            })
        });
        if done && matches!(step.segment, "opens to the sheet" | "folds to the pill") {
            return Flow::Done;
        }
        Flow::Go
    })
    .expect("films the morph");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("goo morph reel: {frames} frames in {}", dir.display());
}

/// Two chips apart and bridged: the design's still pair (and the merge's k at work).
struct Chips {
    gap: f32,
}

impl Render for Chips {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let gap = self.gap;
        let goo = Goo::new(
            [
                GooItem::rect(40.0, 40.0, 110.0, 40.0, 20.0),
                GooItem::rect(150.0 + gap, 40.0, 110.0, 40.0, 20.0),
            ],
            GooLook::new(rgb(0x00ff_7a3d), 12.0).shadow(Shadow {
                offset: [0.0, 4.0],
                blur: 10.0,
                color: Rgba {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.5,
                },
            }),
        );
        div()
            .size_full()
            .bg(rgb(GROUND))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| goo::paint(window, bounds, &goo),
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(40.0))
                    .top(px(40.0))
                    .w(px(110.0))
                    .h(px(40.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(0x0012_141a))
                    .child("Lights"),
            )
            .child(
                div()
                    .absolute()
                    .left(px(150.0 + gap))
                    .top(px(40.0))
                    .w(px(110.0))
                    .h(px(40.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(0x0012_141a))
                    .child("Music"),
            )
    }
}

#[test]
#[ignore = "writes the two-chips apart / bridged still pair; run by name"]
fn goo_stills() {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = lane_dir("goo-stills");
    std::fs::create_dir_all(&dir).expect("the stills folder");
    let mut shots = Vec::new();
    for gap in [40.0_f32, 6.0] {
        let mut gate = support::headless();
        let handle: WindowHandle<Root> = gate
            .open("vulpine · chips", 340.0, 120.0, |window, cx| {
                let c = cx.new(|_| Chips { gap });
                cx.new(|cx| Root::new(c, window, cx))
            })
            .expect("opens headless");
        shots.push(gate.capture(handle.into()).expect("captures"));
    }
    let pair = capture::side_by_side(
        &[("apart", &shots[0]), ("bridged", &shots[1])],
        24,
        capture::GROUND,
        LabelStyle::default(),
    );
    let path = capture::save_png(&dir, "chips-apart-bridged", &pair).expect("saves");
    eprintln!("goo stills: {}", path.display());

    // liquid-gooey's connected-circles mark (design/gooey-connected-circles-latest.svg, a 32-unit box) drawn as goo at
    // 7.5 points (15 device px) a unit: a smaller and a larger disc 4 units apart, bridged; for a side by side with the
    // package's own mark.
    let mut gate = support::headless();
    let handle: WindowHandle<Root> = gate
        .open(
            "vulpine · connected circles",
            240.0,
            240.0,
            |window, cx| {
                let c = cx.new(|_| Connected);
                cx.new(|cx| Root::new(c, window, cx))
            },
        )
        .expect("opens headless");
    let shot = gate.capture(handle.into()).expect("captures");
    let path = capture::save_png(&dir, "connected-circles", &shot).expect("saves");
    eprintln!("goo stills: {}", path.display());
}

/// The package's mark's two circles (centres 9.4 and 26.0, radii 5.7 and 6.8 on a 32-unit box) at 7.5 points a unit.
struct Connected;

impl Render for Connected {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let u = 7.5;
        let goo = Goo::new(
            [
                GooItem::disc(9.4 * u, 16.0 * u, 5.7 * u),
                GooItem::disc(26.0 * u, 16.0 * u, 6.8 * u),
            ],
            GooLook::new(rgb(0x00ff_7a3d), 5.0 * u),
        );
        div().size_full().bg(rgb(0x00ff_ffff)).child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| goo::paint(window, bounds, &goo),
            )
            .absolute()
            .size_full(),
        )
    }
}

/// p50, p95 and max of §ms§, as text.
fn spread(name: &str, ms: &mut [f64]) -> String {
    if ms.is_empty() {
        return format!("{name}: no GPU times (run with VULPINE_GPU_PAINT_TIMING=1)");
    }
    format!(
        "{name}: {} frames, GPU ms p50 {:.3}, p95 {:.3}, max {:.3}",
        ms.len(),
        capture::percentile(ms, 0.5),
        capture::percentile(ms, 0.95),
        capture::percentile(ms, 1.0)
    )
}

#[test]
#[ignore = "times each frame's GPU work with and without the goo (VULPINE_GPU_PAINT_TIMING=1); run by name"]
fn goo_gpu_cost() {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut lines = Vec::new();
    // The strip: sixty frames at rest, then a pick sliding as goo, frame by frame.
    let mut gate = support::headless();
    let (window, strip) = open(&mut gate, "cost", "system");
    let mut t = 0.0;
    frame(&mut gate, window, &mut t);
    let _ = light::take_frame_gpu_ms();
    for _ in 0..60 {
        frame(&mut gate, window, &mut t);
    }
    let mut rest = light::take_frame_gpu_ms();
    pick(&mut gate, &strip, "light");
    while frame(&mut gate, window, &mut t).0 > 0 {}
    let mut moving = light::take_frame_gpu_ms();
    lines.push(spread("strip at rest (plain fill)", &mut rest));
    lines.push(spread("strip sliding (goo pass)", &mut moving));
    // The pill-to-sheet morph (the showcase part's goo: a body, two actions, their droplets, a rim and a shadow).
    let mut gate = support::headless();
    let mut morph = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · liquid morph", STAGE.0, STAGE.1, |window, cx| {
            let m = cx.new(|_| Morph::new());
            morph = Some(m.clone());
            cx.new(|cx| Root::new(m, window, cx))
        })
        .expect("opens headless");
    let (window, morph) = (handle.into(), morph.expect("the morph"));
    let draw = |gate: &mut Headless| {
        gate.draw(window).expect("draws");
        gate.capture(window).expect("captures");
    };
    draw(&mut gate);
    let _ = light::take_frame_gpu_ms();
    gate.app().update(|cx| morph.update(cx, |m, _| m.toggle()));
    for _ in 0..90 {
        gate.app().update(|cx| {
            morph.update(cx, |m, cx| {
                m.step(FRAME);
                cx.notify();
            })
        });
        draw(&mut gate);
    }
    let mut morphing = light::take_frame_gpu_ms();
    lines.push(spread(
        "pill-to-sheet morph (goo pass every frame)",
        &mut morphing,
    ));
    goo::hold_clock(None);
    let text = lines.join("\n") + "\n";
    eprintln!("{text}");
    let dir = lane_dir("goo-cost");
    std::fs::create_dir_all(&dir).expect("the cost folder");
    std::fs::write(dir.join("goo-gpu-ms.txt"), text).expect("writes");
}
