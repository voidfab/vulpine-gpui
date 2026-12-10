//! Paths that move, drawn headless on Metal: the seven-shape thinking mark, the wavy bar, a mark written on, and the
//! focus trail between three controls.
//!
//! - **At rest, nothing is asked.** Not thinking, the write landed and no focus move: three draws ask no next frame.
//!   Thinking, a write under way and a burning blaze each ask for frames; Reduce Motion lands each at once.
//! - **The trail.** A keyboard Tab to a control far away lights a blaze that asks for frames until `t >= 1` and none
//!   after; a Tab to the next control in a row (under 1.5 box sizes) lights none; a window that attaches no trail is
//!   the controls as they were.
//! - `path_motion_stills` (ignored, by name): the morph at four moments of one step, the write mid-stroke with its
//!   fill following, the blaze mid-burn. `path_motion_reel` (ignored, by name): the whole stage at 30 fps.
//!   Nothing is blessed.

#[path = "support/headless.rs"]
mod support;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::focus_ring::Ringed;
use vulpine_gpui_components::focus_trail::{self, FocusTrail, DURATION};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Rgba, Role, Styled, Window,
};
use vulpine_gpui_components::path_motion::{thinking_mark, wavy_bar, written, WriteInk};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::morph::{Thinking, STEP};
use vulpine_gpui_motion::write::{parse_svg, VectorPath, Write, Writing};

const W: f32 = 640.0;
const H: f32 = 360.0;
const GROUND: u32 = 0x000b_0d12;
const ORANGE: u32 = 0x00ff_7a3d;

/// A neutral mark to write: a filled diamond, two strokes and a filled star (no brand art in the kit's fixtures).
fn fixture() -> Writing {
    let path = |d: &str| parse_svg(d).expect("the fixture reads");
    Writing::new(vec![
        VectorPath::filled(path("M60 8 L112 60 L60 112 L8 60 Z")),
        VectorPath::stroked(path("M24 132 C44 120 76 144 96 132")),
        VectorPath::stroked(path("M24 146 h72")),
        VectorPath::filled(path(
            "M60 30 L67 50 L88 50 L71 63 L77 84 L60 71 L43 84 L49 63 L32 50 L53 50 Z",
        )),
    ])
}

fn ink() -> WriteInk {
    WriteInk {
        fills: vec![
            rgb(0x0003_2566),
            rgb(0x0028_cefc),
            rgb(0x0028_cefc),
            rgb(0x00d7_f2fc),
        ],
        pen: rgb(ORANGE),
        pen_width: 1.6,
    }
}

/// What the test drives: the clock, thinking or not, the write's progress, Reduce Motion, and whether the window
/// holds a trail.
struct Drive {
    seconds: Cell<f32>,
    thinking: Cell<bool>,
    progress: Cell<f32>,
    reduced: Cell<bool>,
}

struct Stage {
    drive: Rc<Drive>,
    form: Rc<Thinking>,
    writing: Rc<Writing>,
    ink: Rc<WriteInk>,
    trail: Option<FocusTrail>,
    attached: bool,
}

/// The three controls' boxes: the second is the first's neighbour (near), the third far below.
const CONTROLS: [(f32, f32); 3] = [(440.0, 40.0), (440.0, 84.0), (440.0, 290.0)];

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let (Some(trail), false) = (&self.trail, self.attached) {
            trail.attach(window, cx);
            self.attached = true;
        }
        let d = &self.drive;
        let mut root = div()
            .size_full()
            .relative()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .child(
                div()
                    .absolute()
                    .left(px(40.0))
                    .top(px(40.0))
                    .size(px(96.0))
                    .child(thinking_mark(
                        self.form.clone(),
                        d.seconds.get(),
                        d.thinking.get(),
                        d.reduced.get(),
                        rgb(ORANGE),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(px(40.0))
                    .top(px(180.0))
                    .w(px(320.0))
                    .h(px(16.0))
                    .child(wavy_bar(
                        d.seconds.get(),
                        d.thinking.get(),
                        d.reduced.get(),
                        rgb(ORANGE),
                        rgb(0x0022_262e),
                        4.0,
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(px(200.0))
                    .top(px(24.0))
                    .size(px(150.0))
                    .child(written(
                        self.writing.clone(),
                        Write::new(if d.reduced.get() {
                            1.0
                        } else {
                            d.progress.get()
                        }),
                        (0.0, 0.0, 120.0, 156.0),
                        self.ink.clone(),
                    )),
            );
        for (i, (x, y)) in CONTROLS.iter().enumerate() {
            let control = labeled(("control", i), Role::Button, format!("Control {}", i + 1))
                .w(px(120.0))
                .h(px(32.0))
                .rounded(px(6.0))
                .bg(rgb(0x0016_1a21))
                .ringed(Some(rgb(ORANGE)));
            root = root.child(
                div()
                    .absolute()
                    .left(px(*x))
                    .top(px(*y))
                    .child(focus_trail::spot(("control", i), control)),
            );
        }
        if let Some(trail) = &self.trail {
            root = root.child(focus_trail::layer(
                trail,
                Rgba {
                    a: 0.9,
                    ..rgb(ORANGE)
                },
            ));
        }
        root
    }
}

/// The open stage: its window, what drives it, its trail, and the view (told to draw again after the drive moves).
struct Opened {
    window: AnyWindowHandle,
    drive: Rc<Drive>,
    trail: Option<FocusTrail>,
    stage: Entity<Stage>,
}

impl Opened {
    /// The drive moved: the stage draws again (a notify, as a host's own state change makes).
    fn poke(&self, gate: &mut Headless) {
        gate.app()
            .update(|cx| self.stage.update(cx, |_, cx| cx.notify()));
        gate.draw(self.window).unwrap();
    }

    /// Draws after a change, then counts the next-frame requests that draw made.
    fn asked(&self, gate: &mut Headless) -> usize {
        self.poke(gate);
        gate.app()
            .update_window(self.window, |_, window, cx| window.simulate_next_frame(cx))
            .expect("the window")
    }

    /// After a motion stops: one draw that may still carry the last moving frame's request (the engine's), then the
    /// frames three more draws ask (the kit's other gates count rest the same way).
    fn at_rest(&self, gate: &mut Headless) -> usize {
        self.asked(gate);
        (0..3).map(|_| self.asked(gate)).sum()
    }

    /// A keyboard Tab: a key the window ignores (so its last input is the keyboard), then the focus moves on.
    fn tab(&self, gate: &mut Headless) {
        gate.key(self.window, "f19").unwrap();
        gate.tab(self.window).unwrap();
    }

    /// Where the focus is, by the control's name.
    fn focused(&self, gate: &mut Headless) -> Option<String> {
        gate.stop(self.window).unwrap().node.and_then(|n| n.label)
    }
}

fn open(gate: &mut Headless, with_trail: bool) -> Opened {
    let drive = Rc::new(Drive {
        seconds: Cell::new(0.0),
        thinking: Cell::new(false),
        progress: Cell::new(1.0),
        reduced: Cell::new(false),
    });
    let trail = with_trail.then(|| {
        let t = FocusTrail::new(false);
        t.pin_clock(Some(0.0));
        t
    });
    let (kept_drive, kept_trail) = (drive.clone(), trail.clone());
    let handle = gate
        .open("paths that move", W, H, move |_, cx| {
            cx.new(|_| Stage {
                drive: kept_drive,
                form: Rc::new(Thinking::new()),
                writing: Rc::new(fixture()),
                ink: Rc::new(ink()),
                trail: kept_trail,
                attached: false,
            })
        })
        .expect("the stage opens headless");
    let stage = gate
        .app()
        .read_window(&handle, |root, _| root)
        .expect("the stage");
    let window = handle.into();
    gate.draw(window).unwrap();
    Opened {
        window,
        drive,
        trail,
        stage,
    }
}

#[test]
fn at_rest_nothing_asks_a_frame_and_each_motion_does() {
    let mut gate = support::headless();
    let s = open(&mut gate, true);
    for _ in 0..3 {
        assert_eq!(
            s.asked(&mut gate),
            0,
            "not thinking, written, no move: at rest"
        );
    }
    s.drive.thinking.set(true);
    s.drive.seconds.set(0.3);
    assert!(s.asked(&mut gate) > 0, "thinking asks for frames");
    s.drive.reduced.set(true);
    assert_eq!(
        s.at_rest(&mut gate),
        0,
        "Reduce Motion: thinking holds still"
    );
    s.drive.reduced.set(false);
    s.drive.thinking.set(false);
    s.drive.progress.set(0.4);
    assert!(s.asked(&mut gate) > 0, "a write under way asks for frames");
    s.drive.progress.set(1.0);
    assert_eq!(s.at_rest(&mut gate), 0, "a written mark rests");
}

#[test]
fn a_far_tab_burns_half_a_second_and_a_near_one_lights_nothing() {
    let mut gate = support::headless();
    let s = open(&mut gate, true);
    let trail = s.trail.clone().unwrap();
    s.tab(&mut gate);
    assert!(
        trail.trail().at().is_some(),
        "the first control reported its box"
    );
    assert_eq!(s.asked(&mut gate), 0, "the first focus lights nothing");
    s.tab(&mut gate);
    assert!(
        !trail.wants_frame(),
        "the neighbour is under 1.5 boxes away"
    );
    assert_eq!(s.asked(&mut gate), 0);
    s.tab(&mut gate);
    assert!(trail.wants_frame(), "the third is far: a blaze");
    assert!(s.asked(&mut gate) > 0, "a burning blaze asks for frames");
    trail.pin_clock(Some(DURATION * 0.5));
    assert!(s.asked(&mut gate) > 0);
    trail.pin_clock(Some(DURATION));
    assert!(!trail.wants_frame());
    assert_eq!(s.at_rest(&mut gate), 0, "t = 1: out, no frame");
}

#[test]
fn a_window_with_no_trail_keeps_its_controls_as_they_were() {
    let mut gate = support::headless();
    let s = open(&mut gate, false);
    let stops: Vec<_> = (0..3)
        .map(|_| {
            s.tab(&mut gate);
            s.focused(&mut gate)
        })
        .collect();
    assert_eq!(
        stops,
        vec![
            Some("Control 1".to_string()),
            Some("Control 2".into()),
            Some("Control 3".into())
        ],
        "the same tab stops, in order"
    );
    assert_eq!(s.asked(&mut gate), 0);
}

#[test]
fn a_window_with_a_trail_keeps_the_same_tab_stops() {
    let mut gate = support::headless();
    let s = open(&mut gate, true);
    let stops: Vec<_> = (0..3)
        .map(|_| {
            s.tab(&mut gate);
            s.focused(&mut gate)
        })
        .collect();
    assert_eq!(
        stops,
        vec![
            Some("Control 1".to_string()),
            Some("Control 2".into()),
            Some("Control 3".into())
        ]
    );
}

fn stills_dir(name: &str) -> std::path::PathBuf {
    out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
}

#[test]
#[ignore = "writes stills; run by name"]
fn path_motion_stills() {
    let dir = stills_dir("path-motion-stills");
    let mut gate = support::headless();
    let s = open(&mut gate, true);
    let trail = s.trail.clone().unwrap();
    save_png(&dir, "paths-at-rest.png", &gate.capture(s.window).unwrap()).unwrap();
    s.drive.thinking.set(true);
    let mut morphs = Vec::new();
    for (i, k) in [0.0_f32, 0.25, 0.5, 0.75].iter().enumerate() {
        s.drive.seconds.set(2.0 * STEP + k * STEP);
        s.poke(&mut gate);
        let shot = gate.capture(s.window).unwrap();
        save_png(&dir, &format!("morph-t{i}.png"), &shot).unwrap();
        morphs.push(shot);
    }
    let labels = ["t = 0", "t = 0.25", "t = 0.5", "t = 0.75"];
    let pairs: Vec<(&str, &_)> = labels.iter().copied().zip(morphs.iter()).collect();
    let strip = side_by_side(&pairs, 8, [0x0b, 0x0d, 0x12, 0xff], LabelStyle::default());
    save_png(&dir, "morph-four-t.png", &strip).unwrap();
    s.drive.thinking.set(false);
    for (name, p) in [
        ("write-early", 0.2),
        ("write-mid-stroke", 0.55),
        ("write-filling", 0.8),
    ] {
        s.drive.progress.set(p);
        s.poke(&mut gate);
        save_png(
            &dir,
            &format!("{name}.png"),
            &gate.capture(s.window).unwrap(),
        )
        .unwrap();
    }
    s.drive.progress.set(1.0);
    for _ in 0..3 {
        s.tab(&mut gate);
    }
    for (name, t) in [
        ("trail-start", 0.02),
        ("trail-mid-blaze", 0.15),
        ("trail-late", 0.35),
    ] {
        trail.pin_clock(Some(t));
        s.poke(&mut gate);
        save_png(
            &dir,
            &format!("{name}.png"),
            &gate.capture(s.window).unwrap(),
        )
        .unwrap();
    }
    trail.pin_clock(Some(DURATION));
    s.poke(&mut gate);
    save_png(&dir, "trail-out.png", &gate.capture(s.window).unwrap()).unwrap();
    eprintln!("paths stills: {}", dir.display());
}

#[test]
#[ignore = "writes a film; run by name"]
fn path_motion_reel() {
    let dir = stills_dir("path-motion-reel");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel folder");
    let mut gate = support::headless();
    let s = open(&mut gate, true);
    let trail = s.trail.clone().unwrap();
    let film = Timeline::new(30)
        .frames("at rest", 15, Track::Rest)
        .frames("thinking: seven shapes", 130, Track::Rest)
        .frames("a mark written on", 60, Track::Rest)
        .frames("Tab: the next control, no blaze", 12, Track::Rest)
        .frames("Tab: far below, a blaze", 24, Track::Rest)
        .frames("at rest again", 15, Track::Rest);
    reel.record_view(&mut gate, s.window, &film, |gate, step| {
        match step.segment {
            "thinking: seven shapes" => {
                s.drive.thinking.set(true);
                s.drive.seconds.set(step.t);
            }
            "a mark written on" => {
                s.drive.thinking.set(false);
                s.drive.progress.set((step.local as f32 / 54.0).min(1.0));
            }
            "Tab: the next control, no blaze" if step.local == 0 => {
                s.tab(gate);
                s.tab(gate);
            }
            "Tab: far below, a blaze" => {
                if step.local == 0 {
                    trail.pin_clock(Some(0.0));
                    s.tab(gate);
                }
                trail.pin_clock(Some(step.t));
            }
            _ => {}
        }
        s.poke(gate);
        Flow::Go
    })
    .expect("films the paths");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("paths reel: {frames} frames in {}", dir.display());
}
