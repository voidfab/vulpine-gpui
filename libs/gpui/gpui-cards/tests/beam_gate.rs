//! `vulpine_gpui_cards::beam`, the border beam, drawn headless on Metal.
//!
//! - **Off asks nothing.** A beam that is off asks no frame and draws only the ground, draw after draw.
//! - **On, it travels, then holds, then rests exactly.** Switched on it asks a frame every draw while it fades in and
//!   travels its laps, then slows to a still glow that asks nothing and stays lit; switched off it fades out and the
//!   ground is back, byte for byte.
//! - **The GPU draws the twin.** A beam's pixels over a card (its bloom's spill included) are `BeamLayers::shade`'s
//!   over the ground, device pixel for device pixel, within a few 8-bit steps; the card's middle is never painted.
//! - **Reduce Motion is a still glow.** On under Reduce Motion: lit at once, no frame asked, the same pixels.
//! - `beam_stills` (ignored, run by name): the reference card (upstream's snapshot, 348 x 122 pt, radius 20) at md in
//!   each palette at three turns, dark and light, and sm on a pill.
//! - `beam_reel` (ignored, run by name): the beam riding a conversation-sized panel through a think on the capture
//!   kit, in Opal, then each palette.
//! - `beam_cost` (ignored, run by name with `VULPINE_GPU_PAINT_TIMING=1`): the CPU and GPU milliseconds a frame.

use std::path::Path;

use vulpine_gpui_cards::beam::gpu::{self, BeamView};
use vulpine_gpui_cards::beam::{
    Beam, BeamLayers, Lightness, Size, Spectrum, Travel, REFERENCE_CARD,
};
use vulpine_gpui_components::gpui::{
    canvas, div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement,
    Render, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::capture::{
    self, Flow, LabelStyle, Options, Reel, RgbaImage, Scale, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};

const FRAME: f64 = 1.0 / 60.0;
const GROUND: u32 = 0x0011_1111;
const SCALE: f32 = 2.0;
/// The conversation window's size (its panel border is where the beam rides while the model thinks).
const PANEL: (f32, f32) = (440.0, 640.0);
const PANEL_RADIUS: f32 = 14.0;

/// A beam over a dark box filling the window.
struct Stage {
    beam: Entity<BeamView>,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(GROUND))
            .child(div().absolute().size_full().child(self.beam.clone()))
    }
}

fn open(gate: &mut Headless, reduced: bool, beam: Beam) -> (AnyWindowHandle, Entity<BeamView>) {
    let mut view = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · beam", PANEL.0, PANEL.1, |window, cx| {
            let b = cx.new(|_| {
                BeamView::new(beam, PANEL_RADIUS)
                    .with_manual_clock()
                    .with_reduced_motion(reduced)
            });
            view = Some(b.clone());
            let stage = cx.new(|_| Stage { beam: b });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the beam opens headless");
    (handle.into(), view.expect("the beam"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn step(gate: &mut Headless, window: AnyWindowHandle, beam: &Entity<BeamView>, dt: f64) -> usize {
    gate.app()
        .update(|cx| beam.update(cx, |b, cx| b.advance(dt, cx)));
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

fn set_on(gate: &mut Headless, beam: &Entity<BeamView>, on: bool) {
    gate.app()
        .update(|cx| beam.update(cx, |b, cx| b.set_on(on, cx)));
}

fn read<T>(gate: &mut Headless, beam: &Entity<BeamView>, f: impl FnOnce(&BeamView) -> T) -> T {
    gate.app().update(|cx| f(beam.read(cx)))
}

fn panel_beam() -> Beam {
    Beam {
        palette: Spectrum::Opal,
        travel: Travel::ArcLength,
        ..Beam::default()
    }
}

fn brightest(img: &RgbaImage) -> u8 {
    img.pixels()
        .map(|p| p.0[0].max(p.0[1]).max(p.0[2]))
        .max()
        .unwrap_or(0)
}

#[test]
fn off_asks_nothing_and_paints_nothing() {
    let mut gate = Headless::new();
    let (window, beam) = open(&mut gate, false, panel_beam());
    frames_asked(&mut gate, window);
    let ground = gate.capture(window).expect("captures");
    let asked: usize = (0..3).map(|_| step(&mut gate, window, &beam, FRAME)).sum();
    assert_eq!(asked, 0, "frames asked while off");
    assert!(read(&mut gate, &beam, BeamView::at_rest));
    assert_eq!(
        gate.capture(window).expect("captures"),
        ground,
        "nothing drawn"
    );
    assert_eq!(brightest(&ground), 0x11);
}

#[test]
fn on_it_travels_then_holds_then_rests_exactly() {
    let mut gate = Headless::new();
    let (window, beam) = open(&mut gate, false, panel_beam());
    frames_asked(&mut gate, window);
    let ground = gate.capture(window).expect("captures");
    set_on(&mut gate, &beam, true);
    let travelling: Vec<usize> = (0..60)
        .map(|_| step(&mut gate, window, &beam, FRAME))
        .collect();
    assert!(
        travelling.iter().sum::<usize>() >= 58,
        "a travelling beam asks frames: {travelling:?}"
    );
    let lit = gate.capture(window).expect("captures");
    assert_ne!(lit, ground, "the beam lights the border");
    assert!(
        brightest(&lit) > 0x60,
        "the beam is bright: {}",
        brightest(&lit)
    );
    // the panel's middle is never painted
    let mid = lit
        .get_pixel(
            (PANEL.0 * SCALE / 2.0) as u32,
            (PANEL.1 * SCALE / 2.0) as u32,
        )
        .0;
    assert_eq!([mid[0], mid[1], mid[2]], [0x11; 3], "the middle untouched");
    let mut frames = 0;
    while !read(&mut gate, &beam, BeamView::held) {
        frames += step(&mut gate, window, &beam, FRAME);
        assert!(frames < 60 * 60, "never held");
    }
    let held: usize = (0..3).map(|_| step(&mut gate, window, &beam, FRAME)).sum();
    assert_eq!(held, 0, "a held beam asks nothing");
    let still = gate.capture(window).expect("captures");
    assert_ne!(still, ground, "held, it stays lit");
    eprintln!("beam: held after {} frames on", frames + 60);
    set_on(&mut gate, &beam, false);
    let mut falling = 0;
    while !read(&mut gate, &beam, BeamView::at_rest) {
        falling += step(&mut gate, window, &beam, FRAME);
        assert!(falling < 60 * 3, "never rested");
    }
    let resting: usize = (0..3).map(|_| step(&mut gate, window, &beam, FRAME)).sum();
    assert_eq!(resting, 0, "frames asked at rest");
    assert_eq!(
        gate.capture(window).expect("captures"),
        ground,
        "the ground is back"
    );
    eprintln!("beam: rest {falling} frames after off");
}

#[test]
fn reduce_motion_is_a_still_glow() {
    let mut gate = Headless::new();
    let (window, beam) = open(&mut gate, true, panel_beam());
    frames_asked(&mut gate, window);
    let ground = gate.capture(window).expect("captures");
    set_on(&mut gate, &beam, true);
    step(&mut gate, window, &beam, FRAME);
    let first = gate.capture(window).expect("captures");
    assert_ne!(first, ground, "lit at once");
    let asked: usize = (0..5).map(|_| step(&mut gate, window, &beam, FRAME)).sum();
    assert_eq!(asked, 0, "a still glow asks no frame");
    assert_eq!(
        gate.capture(window).expect("captures"),
        first,
        "the same picture"
    );
}

/// A fixed beam over a card `PAD` pt inside the window.
struct Still {
    layers: BeamLayers,
    pad: f32,
    card: Option<(u32, u32)>,
}

impl Render for Still {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let layers = self.layers.clone();
        let [w, h] = layers.size;
        let mut card = div()
            .absolute()
            .left(px(self.pad))
            .top(px(self.pad))
            .w(px(w))
            .h(px(h));
        if let Some((fill, edge)) = self.card {
            card = card
                .bg(rgb(fill))
                .border_1()
                .border_color(rgb(edge))
                .rounded(px(layers.radius));
        }
        div().size_full().bg(rgb(GROUND)).child(
            card.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| gpu::paint(window, bounds, layers.clone()),
                )
                .size_full(),
            ),
        )
    }
}

fn shoot(layers: &BeamLayers, pad: f32, card: Option<(u32, u32)>, ground: u32) -> RgbaImage {
    let [w, h] = layers.size;
    let mut gate = Headless::new();
    let l = layers.clone();
    let handle = gate
        .open("beam still", w + 2.0 * pad, h + 2.0 * pad, move |_, cx| {
            cx.new(|_| Still {
                layers: l.clone(),
                pad,
                card,
            })
        })
        .expect("opens headless");
    let _ = ground;
    let window: AnyWindowHandle = handle.into();
    gate.draw(window).expect("draws");
    gate.capture(window).expect("capture")
}

#[test]
fn the_gpu_draws_the_twin() {
    for (palette, travel) in [
        (Spectrum::Colorful, Travel::Conic),
        (Spectrum::Opal, Travel::ArcLength),
    ] {
        let (card, r) = REFERENCE_CARD;
        let beam = Beam {
            palette,
            travel,
            ..Beam::default()
        };
        let layers = beam.paint(card, r, 0.49);
        let pad = 30.0;
        let before = gpu::snapshot();
        let shot = shoot(&layers, pad, None, GROUND);
        let after = gpu::snapshot();
        assert_eq!(after.errors, before.errors, "no painter error");
        assert!(after.paints >= before.paints + 4, "{before:?} -> {after:?}");
        let g = [0x11 as f32 / 255.0; 3];
        let (mut compared, mut worst, mut over2) = (0u32, 0u8, 0u32);
        for y in 0..shot.height() {
            for x in 0..shot.width() {
                let got = shot.get_pixel(x, y).0;
                let q = [
                    (x as f32 + 0.5) / SCALE - pad,
                    (y as f32 + 0.5) / SCALE - pad,
                ];
                let c = layers.shade(q);
                let want = [0, 1, 2]
                    .map(|k| ((c[k] + g[k] * (1.0 - c[3])).clamp(0.0, 1.0) * 255.0).round() as u8);
                let d = (0..3).map(|k| got[k].abs_diff(want[k])).max().unwrap_or(0);
                worst = worst.max(d);
                over2 += u32::from(d > 2);
                compared += 1;
            }
        }
        eprintln!(
            "beam {palette:?} {travel:?}: {compared} px against the twin, worst channel {worst}, {over2} over 2 steps"
        );
        assert!(
            worst <= 4,
            "the GPU's pass is the twin's (worst channel {worst})"
        );
        assert!(
            over2 * 1000 < compared,
            "{over2} of {compared} over 2 steps"
        );
    }
}

// ------------------------------------------------------------------------------------------------ the stills and films

/// Upstream's snapshot card: #181818 with a #3d3d3d hairline on #070707 (dark), #f7f7f7 with #d9d9d9 on white (light).
fn card_colors(theme: Lightness) -> ((u32, u32), u32) {
    match theme {
        Lightness::Dark => ((0x18_1818, 0x3d_3d3d), 0x07_0707),
        Lightness::Light => ((0xf7_f7f7, 0xd9_d9d9), 0xff_ffff),
    }
}

/// A still over upstream's snapshot card at `t` seconds.
fn card_still(beam: Beam, size: [f32; 2], radius: f32, t: f32) -> RgbaImage {
    let (card, ground) = card_colors(beam.lightness);
    still_on(beam.paint(size, radius, t), 60.0, card, ground)
}

/// A frame over a card (its fill and hairline) on a ground, `pad` pt round it.
fn still_on(layers: BeamLayers, pad: f32, (fill, edge): (u32, u32), ground: u32) -> RgbaImage {
    let size = layers.size;
    let mut gate = Headless::new();
    let handle = gate
        .open(
            "beam card",
            size[0] + 2.0 * pad,
            size[1] + 2.0 * pad,
            move |_, cx| {
                cx.new(|_| CardStill {
                    layers: layers.clone(),
                    pad,
                    fill,
                    edge,
                    ground,
                })
            },
        )
        .expect("opens headless");
    let window: AnyWindowHandle = handle.into();
    gate.draw(window).expect("draws");
    gate.capture(window).expect("capture")
}

struct CardStill {
    layers: BeamLayers,
    pad: f32,
    fill: u32,
    edge: u32,
    ground: u32,
}

impl Render for CardStill {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let layers = self.layers.clone();
        let [w, h] = layers.size;
        let radius = layers.radius;
        // the card and the beam share the wrapper's bounds: the beam rides over the card's own hairline, as
        // upstream's overlay does
        div().size_full().bg(rgb(self.ground)).child(
            div()
                .absolute()
                .left(px(self.pad))
                .top(px(self.pad))
                .w(px(w))
                .h(px(h))
                .child(
                    div()
                        .absolute()
                        .size_full()
                        .bg(rgb(self.fill))
                        .border_1()
                        .border_color(rgb(self.edge))
                        .rounded(px(radius)),
                )
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| gpu::paint(window, bounds, layers.clone()),
                    )
                    .absolute()
                    .size_full(),
                ),
        )
    }
}

#[test]
#[ignore = "writes the stills: run by name"]
fn beam_stills() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "beam-stills");
    std::fs::create_dir_all(&dir).expect("the stills folder");
    let (card, r) = REFERENCE_CARD;
    let lap = 1.96_f32;
    for theme in [Lightness::Dark, Lightness::Light] {
        let mut rows = Vec::new();
        for palette in Spectrum::ALL {
            let mut row = Vec::new();
            for (k, turn) in [0.25_f32, 0.5, 0.75].iter().enumerate() {
                let beam = Beam {
                    palette,
                    lightness: theme,
                    ..Beam::default()
                };
                let shot = card_still(beam, card, r, turn * lap);
                capture::save_png(
                    &dir,
                    &format!(
                        "md-{}-{}-{}.png",
                        palette.name().to_lowercase(),
                        theme_key(theme),
                        k
                    ),
                    &shot,
                )
                .expect("saves");
                row.push(shot);
            }
            rows.push(capture::stack(&row, true, 8, [0, 0, 0, 0xff]));
        }
        let sheet = capture::stack(&rows, false, 8, [0, 0, 0, 0xff]);
        capture::save_png(&dir, &format!("md-sheet-{}.png", theme_key(theme)), &sheet)
            .expect("saves");
    }
    // sm on upstream's pill (70 x 36, radius 32 clamped to 18)
    let mut pills = Vec::new();
    for palette in Spectrum::ALL {
        let beam = Beam {
            palette,
            size: Size::Sm,
            ..Beam::default()
        };
        pills.push(card_still(beam, [70.0, 36.0], 32.0, 0.49));
    }
    let sheet = capture::stack(&pills, true, 8, [0, 0, 0, 0xff]);
    capture::save_png(&dir, "sm-sheet.png", &sheet).expect("saves");
    // the square card of upstream's small video (md on a 160 pt card, radius 16)
    for palette in Spectrum::ALL {
        let beam = Beam {
            palette,
            ..Beam::default()
        };
        let shot = card_still(beam, [160.0, 160.0], 16.0, 0.49);
        capture::save_png(
            &dir,
            &format!("square-{}.png", palette.name().to_lowercase()),
            &shot,
        )
        .expect("saves");
    }
    // the sweeps the side-by-side is matched from: upstream's site films (beam-main-card.mp4, the reference card at 2x;
    // beam-small-card.mp4, a 160 pt square at 1x) on their own grounds (#101010, the card #181818, its hairline
    // #232323), colorful, dark, every 2.5 % of a turn at five hue drifts (upstream's ±30 degree ping-pong)
    let sweep = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "beam-sweep");
    std::fs::create_dir_all(&sweep).expect("the sweep folder");
    for (name, size, radius) in [("main", card, r), ("square", [160.0, 160.0], 16.0)] {
        for (h, hue) in [-30.0_f32, -15.0, 0.0, 15.0, 30.0].into_iter().enumerate() {
            for k in 0..40 {
                let turn = k as f32 / 40.0;
                let layers = Beam::default().frame(size, radius, turn, hue, 1.0);
                let shot = still_on(layers, 60.0, (0x18_1818, 0x23_2323), 0x10_1010);
                capture::save_png(&sweep, &format!("{name}-h{h}-{k:02}.png"), &shot)
                    .expect("saves");
            }
        }
    }
    let _ = LabelStyle::default();
    eprintln!(
        "beam stills in {}, sweeps in {}",
        dir.display(),
        sweep.display()
    );
}

fn theme_key(theme: Lightness) -> &'static str {
    match theme {
        Lightness::Dark => "dark",
        Lightness::Light => "light",
    }
}

/// The beam riding a panel through a think: off, on (fade in, three laps, the slow stop into a still glow), off.
#[test]
#[ignore = "films the beam: run by name"]
fn beam_reel() {
    for palette in [
        Spectrum::Opal,
        Spectrum::Colorful,
        Spectrum::Ocean,
        Spectrum::Sunset,
        Spectrum::Mono,
    ] {
        let name = format!("beam-reel-{}", palette.name().to_lowercase());
        let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), &name);
        let mut reel = Reel::create(
            &dir,
            Options {
                labels: true,
                scale: Scale::X1,
                ..Options::default()
            },
        )
        .expect("the reel folder");
        let mut gate = Headless::new();
        let beam = Beam {
            palette,
            travel: Travel::ArcLength,
            ..Beam::default()
        };
        let (window, view) = open(&mut gate, false, beam);
        let short = palette != Spectrum::Opal;
        let timeline = Timeline::new(60)
            .frames("at rest", 20, Track::Rest)
            .until("thinking", if short { 240 } else { 1500 }, Track::Rest)
            .frames("held", 30, Track::Rest)
            .until("done", 120, Track::Rest)
            .frames("at rest again", 20, Track::Rest);
        reel.record_view(&mut gate, window, &timeline, |gate, step| {
            gate.app().update(|cx| {
                view.update(cx, |b, cx| {
                    match step.segment {
                        "thinking" | "held" => b.set_on(true, cx),
                        _ => b.set_on(false, cx),
                    }
                    b.advance(f64::from(step.dt), cx);
                })
            });
            if step.segment == "thinking" && step.local > 2 && read(gate, &view, BeamView::held) {
                return Flow::Done;
            }
            if step.segment == "done" && step.local > 2 && read(gate, &view, BeamView::at_rest) {
                return Flow::Done;
            }
            Flow::Go
        })
        .expect("films the beam");
        let frames = reel.frames();
        reel.finish().expect("the reel's manifest");
        eprintln!("beam reel {name}: {frames} frames in {}", dir.display());
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
}

/// The beam's cost a frame at the conversation window's size (440 x 640 at 2x): the CPU's step and build (the clock and
/// the layers; release), and the GPU's whole frame with the beam lit against the same window without it
/// (`VULPINE_GPU_PAINT_TIMING=1`, gpui-fast-apple's frame timer; empty without it).
#[test]
#[ignore = "the cost read: run by name with VULPINE_GPU_PAINT_TIMING=1"]
fn beam_cost() {
    use std::time::Instant;
    use vulpine_gpui_cards::beam::Circuit;
    let beam = panel_beam();
    let size = [PANEL.0, PANEL.1];
    let mut drive = Circuit::new(beam.lap_seconds(size, PANEL_RADIUS), false);
    drive.set_on(true);
    let mut cpu = Vec::new();
    for _ in 0..2000 {
        let t = Instant::now();
        drive.step(1.0 / 60.0);
        let layers = beam.frame(
            size,
            PANEL_RADIUS,
            drive.turn(),
            beam.hue_at(drive.hue_seconds()),
            drive.fade(),
        );
        std::hint::black_box(layers.packed());
        cpu.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let cpu_ms = median(&mut cpu[200..]);
    let gpu_frames = |layers: Option<BeamLayers>| -> Vec<f64> {
        let mut gate = Headless::new();
        let l = layers.clone();
        let handle = gate
            .open("beam cost", PANEL.0, PANEL.1, move |_, cx| {
                cx.new(|_| CostStill { layers: l.clone() })
            })
            .expect("opens headless");
        let window: AnyWindowHandle = handle.into();
        let mut times = Vec::new();
        for _ in 0..90 {
            let _ = vulpine_gpui_components::light::take_frame_gpu_ms();
            gate.draw(window).expect("draw");
            let _ = gate.capture(window).expect("capture");
            if let Some(ms) = vulpine_gpui_components::light::take_frame_gpu_ms().last() {
                times.push(*ms);
            }
        }
        times
    };
    let mut with = gpu_frames(Some(beam.paint(size, PANEL_RADIUS, 0.49)));
    let mut without = gpu_frames(None);
    let (w, wo) = (median(&mut with), median(&mut without));
    eprintln!(
        "beam cost: CPU step + build {cpu_ms:.4} ms (median of 1800); GPU frame {w:.3} ms with the beam lit, {wo:.3} ms \
         without, the beam's share {:.3} ms ({} and {} timed frames, 440 x 640 at 2x)",
        w - wo,
        with.len(),
        without.len()
    );
    assert!(
        cpu_ms < 1.0,
        "the CPU half stays well under a millisecond: {cpu_ms}"
    );
}

struct CostStill {
    layers: Option<BeamLayers>,
}

impl Render for CostStill {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let layers = self.layers.clone();
        div()
            .size_full()
            .bg(rgb(GROUND))
            .children(layers.map(|layers| {
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| gpu::paint(window, bounds, layers.clone()),
                )
                .size_full()
            }))
    }
}
