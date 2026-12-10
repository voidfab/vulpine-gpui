//! `vulpine_gpui_components::LatticeDots`, the thinking lattice as GPUI dots, drawn headless on Metal.
//!
//! - **At rest: drawn once, 0 frames.** A new lattice draws the dim, still lattice and asks nothing, draw after draw.
//! - **The model at work asks frames, then rests exactly.** A second of waiting on the model asks a frame every draw;
//!   once the work rests the fade asks frames for its 1.2 s and then none, and the rest picture is back.
//! - **Reduce Motion draws one still frame per change.** The reply under Reduce Motion asks nothing and draws the same
//!   lit lattice draw after draw.
//! - `phone_band_reel` (ignored, run by name): the phone's Talk band through one turn, the listening dots
//!   (`aura::AuraView::with_dots`) over the lattice, on the capture kit.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::aura::AuraView;
use vulpine_gpui_components::gpui::{
    div, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::LatticeDots;
use vulpine_gpui_gate::capture::{Flow, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::aura::dots::Halftone;
use vulpine_gpui_looks::aura::{Colorway, Dress};
use vulpine_gpui_looks::lattice::{LatticeColors, Reading, Work, REST_FADE_S};

const FRAME: f64 = 1.0 / 60.0;
const GROUND: u32 = 0x000f_1216;
/// Talk's band on a phone, points.
const SIZE: (f32, f32) = (390.0, 56.0);

struct Stage {
    lattice: Entity<LatticeDots>,
    dots: Option<Entity<AuraView>>,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .bg(rgb(GROUND))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(self.lattice.clone()),
            )
            .children(
                self.dots
                    .clone()
                    .map(|d| div().absolute().top_0().left_0().size_full().child(d)),
            )
    }
}

fn colors() -> LatticeColors {
    LatticeColors {
        ground: LatticeColors::rgb(0x0f1216),
        edge: LatticeColors::rgb(0x2a3340),
        pulse: LatticeColors::rgb(0x5aa9ff),
        tool: LatticeColors::rgb(0x38d27f),
        token: LatticeColors::rgb(0xebf2ff),
        wait: LatticeColors::rgb(0xe0a43a),
    }
}

type Opened = (
    AnyWindowHandle,
    Entity<LatticeDots>,
    Option<Entity<AuraView>>,
);

fn open(gate: &mut Headless, reduced: bool, with_dots: bool) -> Opened {
    let mut made = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · lattice dots", SIZE.0, SIZE.1, |window, cx| {
            let lattice = cx.new(|_| {
                LatticeDots::new(colors())
                    .with_cell(14.0)
                    .with_manual_clock()
                    .with_reduced_motion(reduced)
            });
            let dots = with_dots.then(|| {
                cx.new(|_| {
                    AuraView::new(Dress {
                        palette: Colorway::Ocean,
                        second: Colorway::Sunset,
                        ..Dress::default()
                    })
                    .with_manual_clock()
                    .with_reduced_motion(reduced)
                    .with_dots(Halftone::LED)
                })
            });
            made = Some((lattice.clone(), dots.clone()));
            let stage = cx.new(|_| Stage { lattice, dots });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the lattice opens headless");
    let (lattice, dots) = made.expect("the views");
    (handle.into(), lattice, dots)
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// One draw `dt` later; the frames it asked for.
fn step(
    gate: &mut Headless,
    window: AnyWindowHandle,
    lattice: &Entity<LatticeDots>,
    dt: f64,
) -> usize {
    gate.app()
        .update(|cx| lattice.update(cx, |l, cx| l.advance(dt, cx)));
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

fn observe(gate: &mut Headless, lattice: &Entity<LatticeDots>, work: Work, reply_bytes: u64) {
    gate.app().update(|cx| {
        lattice.update(cx, |l, cx| {
            l.observe(
                Reading {
                    work,
                    tools: 0,
                    reply_bytes,
                    turn: 1,
                },
                cx,
            )
        })
    });
}

/// The share of the band's pixels that are not the ground.
fn lit_share(img: &image::RgbaImage) -> f32 {
    let g = [0x0f, 0x12, 0x16];
    let lit = img
        .pixels()
        .filter(|p| (0..3).any(|i| (i32::from(p.0[i]) - g[i]).abs() > 6))
        .count();
    lit as f32 / (img.width() * img.height()) as f32
}

#[test]
fn at_rest_the_lattice_is_drawn_once_and_asks_nothing() {
    let mut gate = support::headless();
    let (window, lattice, _) = open(&mut gate, false, false);
    assert_eq!(
        frames_asked(&mut gate, window),
        0,
        "a new lattice asks nothing"
    );
    let first = gate.capture(window).expect("captures");
    let asked: usize = (0..5)
        .map(|_| step(&mut gate, window, &lattice, FRAME))
        .sum();
    assert_eq!(asked, 0, "frames asked at rest");
    assert_eq!(
        gate.capture(window).expect("captures"),
        first,
        "the still lattice holds"
    );
    let share = lit_share(&first);
    assert!(
        share > 0.01 && share < 0.4,
        "a dim lattice of dots: {share}"
    );
}

#[test]
fn the_brain_at_work_asks_frames_then_the_fade_rests_exactly() {
    let mut gate = support::headless();
    let (window, lattice, _) = open(&mut gate, false, false);
    frames_asked(&mut gate, window);
    let rest = gate.capture(window).expect("captures");
    observe(&mut gate, &lattice, Work::Wait, 0);
    let waiting: Vec<usize> = (0..60)
        .map(|_| step(&mut gate, window, &lattice, FRAME))
        .collect();
    assert!(
        waiting.iter().sum::<usize>() >= 58,
        "the wait asks frames: {waiting:?}"
    );
    let lit = gate.capture(window).expect("captures");
    assert!(
        lit_share(&lit) > lit_share(&rest),
        "the work lights the lattice"
    );
    observe(&mut gate, &lattice, Work::Reply, 300);
    (0..30).for_each(|_| {
        step(&mut gate, window, &lattice, FRAME);
    });
    observe(&mut gate, &lattice, Work::Rest, 300);
    let fade = (REST_FADE_S / FRAME).ceil() as usize;
    let fading: usize = (0..fade)
        .map(|_| step(&mut gate, window, &lattice, FRAME))
        .sum();
    assert!(
        fading + 2 >= fade,
        "the fade asks frames: {fading} of {fade}"
    );
    let after: usize = (0..10)
        .map(|_| step(&mut gate, window, &lattice, FRAME))
        .sum();
    assert_eq!(after, 0, "frames asked after the fade");
    assert_eq!(
        gate.capture(window).expect("captures"),
        rest,
        "the rest picture is back"
    );
    let counted = gate.app().update(|cx| lattice.read(cx).frames_asked());
    (0..10).for_each(|_| {
        step(&mut gate, window, &lattice, FRAME);
    });
    assert_eq!(
        gate.app().update(|cx| lattice.read(cx).frames_asked()),
        counted,
        "the view's own count stops at rest"
    );
}

#[test]
fn reduce_motion_draws_one_still_frame_per_change() {
    let mut gate = support::headless();
    let (window, lattice, _) = open(&mut gate, true, false);
    frames_asked(&mut gate, window);
    let rest = gate.capture(window).expect("captures");
    observe(&mut gate, &lattice, Work::Reply, 120);
    let asked: usize = (0..5)
        .map(|_| step(&mut gate, window, &lattice, FRAME))
        .sum();
    assert_eq!(asked, 0, "Reduce Motion asks nothing");
    let lit = gate.capture(window).expect("captures");
    assert_ne!(lit, rest, "the reply lights the still lattice");
    step(&mut gate, window, &lattice, 0.5);
    assert_eq!(
        gate.capture(window).expect("captures"),
        lit,
        "one still frame"
    );
}

/// A speech-shaped loudness (an RMS) at frame `n`: syllables over a phrase.
fn sentence(n: usize, gain: f32) -> f32 {
    let t = n as f32 / 60.0;
    let syllable = (t * 9.0).sin().abs();
    let phrase = (t * 1.3).sin().abs().max(0.3);
    0.02 + 0.12 * gain * syllable * phrase
}

#[test]
#[ignore = "a film: run by name"]
fn phone_band_reel() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "phone-band-reel");
    let mut reel = Reel::create(
        &dir,
        Options {
            labels: true,
            ..Options::default()
        },
    )
    .expect("the reel folder");
    let mut gate = support::headless();
    let (window, lattice, dots) = open(&mut gate, false, true);
    let dots = dots.expect("the dots");
    let timeline = Timeline::new(60)
        .frames("at rest", 30, Track::Rest)
        .frames("listening", 150, Track::curve(|n| Some(sentence(n, 1.0))))
        .frames("thinking", 120, Track::Rest)
        .frames("calling a tool", 90, Track::Rest)
        .frames(
            "speaking",
            180,
            Track::curve(|n| Some(sentence(n + 30, 0.8))),
        )
        .until("settling", 300, Track::Rest)
        .frames("at rest again", 30, Track::Rest);
    let mut bytes = 0u64;
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let level = step.level.unwrap_or(0.0);
        let work = match step.segment {
            "thinking" => Work::Wait,
            "calling a tool" => Work::Tool,
            "speaking" => {
                bytes += 6;
                Work::Reply
            }
            _ => Work::Rest,
        };
        let tools = u32::from(matches!(step.segment, "calling a tool" | "speaking"));
        gate.app().update(|cx| {
            dots.update(cx, |g, cx| {
                match step.segment {
                    "listening" => g.hear(level, cx),
                    "thinking" | "calling a tool" => {
                        g.hear(0.0, cx);
                        g.set_thinking(true, cx);
                    }
                    "speaking" => {
                        g.set_thinking(false, cx);
                        g.speak(Some(level), cx);
                    }
                    _ => {
                        g.hear(0.0, cx);
                        g.speak(None, cx);
                    }
                }
                g.advance(f64::from(step.dt), cx);
            });
            lattice.update(cx, |l, cx| {
                l.observe(
                    Reading {
                        work,
                        tools,
                        reply_bytes: bytes,
                        turn: 1,
                    },
                    cx,
                );
                l.advance(f64::from(step.dt), cx);
            });
        });
        if step.segment == "settling" && step.local > 2 {
            let rest = gate
                .app()
                .update(|cx| dots.read(cx).at_rest() && !lattice.read(cx).moving(false));
            if rest {
                return Flow::Done;
            }
        }
        Flow::Go
    })
    .expect("films");
    reel.finish().expect("the reel's index");
}
