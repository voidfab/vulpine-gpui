//! The listening glow through a dot screen (`AuraView::with_dots`), drawn headless on Metal.
//!
//! - **Silence asks nothing.** A dot glow that hears nothing asks no frame and draws only the ground.
//! - **A voice draws round dots, ground between them.** On a dot row the foot is lit; on the line half way between two
//!   rows the ground shows through (the soft glow lights it).
//! - **The dots rest exactly.** After the voice the dots ask frames while the envelope falls, then none, and the ground
//!   is back.
//! - **Reduce Motion holds the dots still.** The thinking beam under Reduce Motion is one still picture, no sparks
//!   dealt anew.
//! - **A square screen paints square cells.** A cell's corner is lit on a square screen and the ground on a round one.
//! - `dots_reel` and `dots_stills` (ignored, run by name): today (the soft glow) and new (the dots) through the same
//!   turn and at five levels, on the capture kit.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use image::RgbaImage;
use vulpine_gpui_components::aura::AuraView;
use vulpine_gpui_components::gpui::{
    div, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::capture::{self, Flow, LabelStyle, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::aura::{dots::Halftone, Colorway, Dress};

const FRAME: f64 = 1.0 / 60.0;
const GROUND: u32 = 0x0011_1111;
/// A composer's box (the reference's proportions), points.
const SIZE: (f32, f32) = (440.0, 140.0);
const SCALE: f32 = 2.0;

/// The glow over a dark box.
struct Stage {
    glow: Entity<AuraView>,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(GROUND)).child(self.glow.clone())
    }
}

fn style() -> Dress {
    Dress {
        palette: Colorway::Colorful,
        second: Colorway::Sunset,
        corner_radius: 18.0,
        ..Dress::default()
    }
}

fn open(
    gate: &mut Headless,
    reduced: bool,
    screen: Option<Halftone>,
) -> (AnyWindowHandle, Entity<AuraView>) {
    let mut glow = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · aura dots", SIZE.0, SIZE.1, |window, cx| {
            let g = cx.new(|_| {
                let view = AuraView::new(style())
                    .with_manual_clock()
                    .with_reduced_motion(reduced);
                match screen {
                    Some(screen) => view.with_dots(screen),
                    None => view,
                }
            });
            glow = Some(g.clone());
            let stage = cx.new(|_| Stage { glow: g });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the glow opens headless");
    (handle.into(), glow.expect("the glow"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn step(
    gate: &mut Headless,
    window: AnyWindowHandle,
    glow: &Entity<AuraView>,
    loudness: f32,
) -> usize {
    gate.app().update(|cx| {
        glow.update(cx, |g, cx| {
            g.hear(loudness, cx);
            g.advance(FRAME, cx);
        })
    });
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

fn at_rest(gate: &mut Headless, glow: &Entity<AuraView>) -> bool {
    gate.app().update(|cx| glow.read(cx).at_rest())
}

/// Whether a device pixel is the ground (within two 8-bit steps).
fn ground(px: [u8; 4]) -> bool {
    px[..3].iter().all(|v| v.abs_diff(0x11) <= 2)
}

/// The share of ground pixels along device row `y`, over the middle half of the box.
fn ground_share(image: &RgbaImage, y: f32) -> f32 {
    let (x0, x1) = (
        (SIZE.0 * SCALE * 0.25) as u32,
        (SIZE.0 * SCALE * 0.75) as u32,
    );
    let y = (y * SCALE) as u32;
    let n = (x0..x1)
        .filter(|x| ground(image.get_pixel(*x, y).0))
        .count();
    n as f32 / (x1 - x0) as f32
}

#[test]
fn dots_in_silence_ask_nothing_and_paint_nothing() {
    let mut gate = support::headless();
    let (window, glow) = open(&mut gate, false, Some(Halftone::LED));
    frames_asked(&mut gate, window);
    let before = gate.capture(window).expect("captures");
    let asked: usize = (0..3).map(|_| step(&mut gate, window, &glow, 0.0)).sum();
    assert_eq!(asked, 0, "frames asked in silence");
    assert!(at_rest(&mut gate, &glow));
    let after = gate.capture(window).expect("captures");
    assert_eq!(after, before, "nothing drawn");
    assert!(ground(after.get_pixel(20, (SIZE.1 * SCALE) as u32 - 4).0));
}

#[test]
fn a_voice_draws_round_dots_with_the_ground_between_them() {
    let pitch = Halftone::LED.pitch;
    let on_row = SIZE.1 - pitch / 2.0;
    let between = SIZE.1 - pitch;
    let mut shares = Vec::new();
    for screen in [Some(Halftone::LED), None] {
        let mut gate = support::headless();
        let (window, glow) = open(&mut gate, false, screen);
        frames_asked(&mut gate, window);
        for _ in 0..40 {
            step(&mut gate, window, &glow, 0.12);
        }
        let lit = gate.capture(window).expect("captures");
        shares.push((ground_share(&lit, on_row), ground_share(&lit, between)));
    }
    let (dots, glow) = (shares[0], shares[1]);
    assert!(dots.0 < 0.6, "the dots' foot row is mostly dark: {dots:?}");
    assert!(
        dots.1 > 0.9,
        "the ground does not show between the dot rows: {dots:?}"
    );
    assert!(
        glow.1 < 0.5,
        "the soft glow lights the line between the rows: {glow:?}"
    );
}

#[test]
fn the_dots_rest_exactly_after_the_voice() {
    let mut gate = support::headless();
    let (window, glow) = open(&mut gate, false, Some(Halftone::LED));
    frames_asked(&mut gate, window);
    let before = gate.capture(window).expect("captures");
    let speaking: usize = (0..60).map(|_| step(&mut gate, window, &glow, 0.1)).sum();
    assert!(speaking >= 58, "a voice asks frames: {speaking}");
    assert_ne!(
        gate.capture(window).expect("captures"),
        before,
        "a voice lights dots"
    );
    let mut falling = 0;
    while !at_rest(&mut gate, &glow) {
        falling += step(&mut gate, window, &glow, 0.0);
        assert!(falling < 600, "the dots never rest");
    }
    let resting: usize = (0..3).map(|_| step(&mut gate, window, &glow, 0.0)).sum();
    assert_eq!(resting, 0, "frames asked at rest");
    assert_eq!(
        gate.capture(window).expect("captures"),
        before,
        "the ground is back"
    );
}

#[test]
fn reduce_motion_holds_the_dots_still() {
    let mut gate = support::headless();
    let (window, glow) = open(&mut gate, true, Some(Halftone::LED));
    frames_asked(&mut gate, window);
    gate.app()
        .update(|cx| glow.update(cx, |g, cx| g.set_thinking(true, cx)));
    step(&mut gate, window, &glow, 0.0);
    let first = gate.capture(window).expect("captures");
    let asked: usize = (0..5).map(|_| step(&mut gate, window, &glow, 0.0)).sum();
    assert_eq!(asked, 0, "the still beam asks frames");
    assert_eq!(
        gate.capture(window).expect("captures"),
        first,
        "the dots moved"
    );
    assert!(
        ground_share(&first, SIZE.1 - Halftone::LED.pitch / 2.0) < 0.95,
        "the still beam draws its dots"
    );
}

/// A square screen paints square cells: a big cell's corner (inside the square, outside its inscribed circle) is lit on
/// a square screen and the ground on a round one.
#[test]
fn a_square_screen_paints_square_cells() {
    let big = Halftone {
        pitch: 20.0,
        fill: 0.9,
        gain: 4.0,
        floor: 0.02,
        sparks: 0,
        inset: 0.0,
        vivid: 1.0,
        dither: 0.0,
        square: false,
    };
    let mut corners = Vec::new();
    for square in [true, false] {
        let mut gate = support::headless();
        let (window, glow) = open(&mut gate, false, Some(Halftone { square, ..big }));
        frames_asked(&mut gate, window);
        for _ in 0..40 {
            step(&mut gate, window, &glow, 0.12);
        }
        let lit = gate.capture(window).expect("captures");
        // the foot row's middle cell: its centre and its top left corner, 1 px in
        let cells = (SIZE.0 / big.pitch).floor();
        let left = (SIZE.0 - cells * big.pitch) / 2.0;
        let column = (cells / 2.0).floor();
        let cx = left + column * big.pitch + big.pitch / 2.0;
        let cy = SIZE.1 - big.pitch / 2.0;
        let half = big.max_radius();
        let at = |x: f32, y: f32| lit.get_pixel((x * SCALE) as u32, (y * SCALE) as u32).0;
        assert!(
            !ground(at(cx, cy)),
            "the middle cell is dark (square {square})"
        );
        corners.push(ground(at(cx - half + 0.75, cy - half + 0.75)));
    }
    assert_eq!(
        corners,
        [false, true],
        "the cell's corner: lit on a square screen, the ground on a round one"
    );
}

/// Tuning: the glow through a handful of screens at a quiet and a loud voice, one row each, painted by the real painter
/// and stacked into one sheet (ignored, run by name): the sheet the screen's look was picked from.
#[test]
#[ignore = "writes the tuning sheet: run by name"]
fn dots_tuning_sheet() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "aura-dots-tune");
    std::fs::create_dir_all(&dir).expect("the sheet folder");
    let tuned = |pitch: f32, gain: f32, floor: f32, square: bool, dither: f32| Halftone {
        pitch,
        gain,
        floor,
        square,
        dither,
        inset: 12.0,
        vivid: 1.0,
        ..Halftone::LED
    };
    let screens = [
        Halftone::LED,
        tuned(3.0, 1.0, 0.2, true, 0.8),
        tuned(3.0, 1.0, 0.3, true, 0.8),
        tuned(3.0, 1.0, 0.4, true, 0.8),
        tuned(3.0, 0.8, 0.3, true, 0.6),
        tuned(3.5, 1.0, 0.3, false, 0.8),
    ];
    let mut rows = Vec::new();
    for (n, screen) in screens.iter().enumerate() {
        let shots: Vec<RgbaImage> = [0.03_f32, 0.2]
            .into_iter()
            .map(|loudness| {
                let mut gate = support::headless();
                let (window, glow) = open(&mut gate, false, Some(*screen));
                frames_asked(&mut gate, window);
                for _ in 0..45 {
                    step(&mut gate, window, &glow, loudness);
                }
                gate.capture(window).expect("captures")
            })
            .collect();
        let row = capture::side_by_side(
            &[("quiet", &shots[0]), ("loud", &shots[1])],
            24,
            [0x11, 0x11, 0x11, 0xff],
            LabelStyle::default(),
        );
        capture::save_png(&dir, &format!("screen-{n}.png"), &row).expect("saves");
        eprintln!("aura-dots tune screen-{n}: {screen:?}");
        rows.push(row);
    }
    let sheet = capture::stack(&rows, false, 16, [0x11, 0x11, 0x11, 0xff]);
    capture::save_png(&dir, "sheet.png", &sheet).expect("saves");
    eprintln!("aura-dots tuning sheet in {}", dir.display());
}

/// A sentence's loudness at frame `n` (60 a second): syllables over a breath.
fn sentence(n: usize, gain: f32) -> f32 {
    let t = n as f32 / 60.0;
    let syllable = (t * 2.0 * std::f32::consts::PI * 3.1).sin().abs();
    let phrase = (t * 2.0 * std::f32::consts::PI * 0.35).sin().max(0.0);
    gain * (0.03 + 0.14 * syllable * phrase)
}

/// Films one turn (rest, listening, thinking, settling) of a glow in `screen` into `name`.
fn film(name: &str, screen: Option<Halftone>) -> usize {
    let heard: Vec<f32> = (0..200).map(|n| sentence(n, 1.0)).collect();
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
    let mut reel = Reel::create(
        &dir,
        Options {
            labels: true,
            ..Options::default()
        },
    )
    .expect("the reel folder");
    let mut gate = support::headless();
    let (window, glow) = open(&mut gate, false, screen);
    let h = heard.clone();
    let timeline = Timeline::new(60)
        .frames("at rest", 20, Track::Rest)
        .frames(
            "listening",
            h.len() + 20,
            Track::curve(move |n| Some(h.get(n).copied().unwrap_or(0.0))),
        )
        .frames("thinking", 200, Track::Rest)
        .frames("settling", 120, Track::Rest)
        .frames("at rest again", 20, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let level = step.level.unwrap_or(0.0);
        gate.app().update(|cx| {
            glow.update(cx, |g, cx| {
                match step.segment {
                    "listening" => g.hear(level, cx),
                    "thinking" => {
                        g.hear(0.0, cx);
                        g.set_thinking(true, cx);
                    }
                    _ => {
                        g.hear(0.0, cx);
                        g.set_thinking(false, cx);
                    }
                }
                g.advance(f64::from(step.dt), cx);
            })
        });
        Flow::Go
    })
    .expect("films the glow");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("{name}: {frames} frames in {}", dir.display());
    frames
}

#[test]
#[ignore = "films today and new: run by name"]
fn dots_reel() {
    let today = film("aura-dots-today", None);
    let new = film("aura-dots-new", Some(Halftone::PIXELS));
    assert_eq!(today, new, "both reels run the same timeline");
}

#[test]
#[ignore = "writes the stills: run by name"]
fn dots_stills() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "aura-dots-stills");
    std::fs::create_dir_all(&dir).expect("the stills folder");
    let shoot = |screen: Option<Halftone>, loudness: f32| -> RgbaImage {
        let mut gate = support::headless();
        let (window, glow) = open(&mut gate, false, screen);
        frames_asked(&mut gate, window);
        for _ in 0..45 {
            step(&mut gate, window, &glow, loudness);
        }
        gate.capture(window).expect("captures")
    };
    let mut rows = Vec::new();
    for (i, loudness) in [0.03_f32, 0.06, 0.1, 0.14, 0.2].into_iter().enumerate() {
        let today = shoot(None, loudness);
        let new = shoot(Some(Halftone::PIXELS), loudness);
        let pair = capture::side_by_side(
            &[("today", &today), ("new", &new)],
            24,
            [0x11, 0x11, 0x11, 0xff],
            LabelStyle::default(),
        );
        capture::save_png(&dir, &format!("level-{i}.png"), &pair).expect("saves");
        rows.push(pair);
    }
    let sheet = capture::stack(&rows, false, 16, [0x11, 0x11, 0x11, 0xff]);
    capture::save_png(&dir, "levels.png", &sheet).expect("saves");
    eprintln!("aura-dots stills in {}", dir.display());
}
