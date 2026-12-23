//! One input-box turn over the existing Metal aura. No microphone, network, or audio files.

use super::*;
use vulpine_gpui_components::aura::TurnLine;
use vulpine_gpui_components::gpui::px;
use vulpine_gpui_components::text_fx::{marks, Reveal, Typewriter};
use vulpine_gpui_components::theme;

const QUESTION: &str = "Is the reading light still on?";
const REPLY: &str = "Yes, the reading light is still on.";
const FPS: usize = 30;
const HEAR: usize = 27;
const SPEAK: usize = 111;

// RMS in thousandths, one sample per frame of two synthetic stock-voice phrases.
const INPUT: &[u8] = &[
    124, 202, 186, 110, 71, 54, 110, 196, 81, 6, 10, 29, 75, 201, 164, 29, 46, 63, 104, 193, 121,
    107, 98, 105, 115, 133, 162, 150, 137, 106, 34, 30, 82, 89, 40, 2, 36, 170, 190, 174, 146, 143,
    118, 85, 71, 51, 43, 47, 49, 53, 47, 40, 34, 11, 0,
];
const OUTPUT: &[u8] = &[
    114, 212, 255, 226, 202, 196, 164, 146, 111, 82, 49, 49, 46, 31, 6, 0, 0, 0, 0, 0, 0, 0, 93,
    215, 96, 15, 23, 32, 112, 239, 221, 118, 24, 81, 79, 219, 214, 250, 247, 219, 203, 211, 207,
    197, 197, 195, 104, 193, 208, 150, 92, 93, 94, 8, 27, 194, 218, 208, 204, 192, 211, 207, 207,
    198, 204, 175, 154, 136, 122, 122, 64, 13, 0,
];

struct Board {
    glow: Entity<AuraView>,
    line: TurnLine,
    reply: Typewriter,
    reduced: bool,
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0x040711))
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme::SANS)
            .child(
                div()
                    .relative()
                    .w(px(504.))
                    .h(px(134.))
                    .rounded(px(24.))
                    .border_1()
                    .border_color(rgb(0x293244))
                    .bg(rgb(0x0b0d15))
                    .overflow_hidden()
                    .child(div().absolute().inset_0().child(self.glow.clone()))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .px(px(24.))
                            .flex()
                            .items_center()
                            .child(self.line.draw("line", 1., self.reduced, cx)),
                    ),
            )
    }
}

fn board(gate: &mut Headless, reduced: bool) -> (AnyWindowHandle, Entity<Board>) {
    let mut view = None;
    let handle: WindowHandle<Root> = gate
        .open("Voice", 552., 182., |window, cx| {
            let style = Dress {
                palette: Colorway::Ocean,
                second: Colorway::Sunset,
                kind: Kind::Standard,
                corner_radius: 24.,
                dark: true,
                ..Dress::default()
            };
            let glow = cx.new(|_| {
                AuraView::new(style)
                    .with_manual_clock()
                    .with_reduced_motion(reduced)
            });
            // Approximate word boundaries in the stock-voice audio, in milliseconds.
            let timing = marks(
                REPLY,
                [
                    ("Yes", 0., 450.),
                    ("the", 730., 850.),
                    ("reading", 850., 1290.),
                    ("light", 1290., 1530.),
                    ("is", 1530., 1660.),
                    ("still", 1660., 2020.),
                    ("on", 2020., 2390.),
                ],
            );
            let reply = Typewriter::new(REPLY, timing, Reveal::Sweep);
            let b = cx.new(|_| Board {
                glow,
                line: TurnLine::default(),
                reply,
                reduced,
            });
            view = Some(b.clone());
            cx.new(|cx| Root::new(b, window, cx))
        })
        .unwrap();
    (handle.into(), view.unwrap())
}

fn drive(gate: &mut Headless, view: &Entity<Board>, i: usize, with_glow: bool) {
    gate.app().update(|cx| {
        view.update(cx, |board, cx| {
            let rms = |track: &[u8], offset| {
                f32::from(track.get(i.wrapping_sub(offset)).copied().unwrap_or(0)) / 1000.
            };
            let hear = rms(INPUT, HEAR);
            let speak = (SPEAK..SPEAK + OUTPUT.len())
                .contains(&i)
                .then(|| rms(OUTPUT, SPEAK));
            match i {
                0..12 => board.line.quiet("Ask Vulpine"),
                12..84 => {
                    let partial = match i {
                        0..32 => "",
                        32..37 => "Is",
                        37..49 => "Is the",
                        49..56 => "Is the reading",
                        56..60 => "Is the reading lights",
                        60..69 => "Is the reading light",
                        69..78 => "Is the reading light still",
                        _ => QUESTION,
                    };
                    board
                        .line
                        .listen(partial, hear, (i - 12) as f64 / FPS as f64);
                }
                84..SPEAK => board.line.think(QUESTION),
                _ => match speak {
                    Some(rms) => board.line.speak(
                        &board.reply,
                        Some((i - SPEAK) as f64 * 1000. / FPS as f64),
                        rms,
                    ),
                    None => board.line.quiet(REPLY),
                },
            }
            if with_glow {
                board.glow.update(cx, |glow, cx| {
                    glow.advance(1. / FPS as f64, cx);
                    glow.hear(hear, cx);
                    glow.set_thinking((84..SPEAK).contains(&i), cx);
                    glow.speak(speak, cx);
                });
            }
            cx.notify();
        })
    });
}

fn shot(gate: &mut Headless, w: AnyWindowHandle, view: &Entity<Board>, i: usize) -> RgbaImage {
    drive(gate, view, i, false);
    gate.draw(w).unwrap();
    gate.capture(w).unwrap()
}

#[test]
fn turn_iris_has_a_voice_but_no_idle_clock() {
    let mut gate = support::headless();
    let (w, view) = board(&mut gate, false);
    let quiet = shot(&mut gate, w, &view, 15);
    assert!(quiet == shot(&mut gate, w, &view, 24));
    let loud = shot(&mut gate, w, &view, 28);
    assert!(differ(&quiet, &loud).0 > 150);
    let _ = frames_asked(&mut gate, w);
    assert_eq!(frames_asked(&mut gate, w), 0);
    let (w, view) = board(&mut gate, true);
    assert!(shot(&mut gate, w, &view, 15) == shot(&mut gate, w, &view, 28));
}

#[test]
fn turn_ink_follows_partial_replacement_without_keeping_the_old_words() {
    let mut gate = support::headless();
    let (w, view) = board(&mut gate, false);
    let old = shot(&mut gate, w, &view, 56);
    let new = shot(&mut gate, w, &view, 62);
    assert!(old != new);
    let tree = gate.tree(w).unwrap();
    assert!(tree.find("Label", "Is the reading lights").is_empty());
    tree.one("Label", "Is the reading light").unwrap();
    shot(&mut gate, w, &view, 86);
    gate.tree(w).unwrap().one("Label", QUESTION).unwrap();
}

#[test]
fn turn_light_is_driven_by_playback_and_stops_on_interruption() {
    let mut gate = support::headless();
    let (w, view) = board(&mut gate, false);
    let first = shot(&mut gate, w, &view, SPEAK + 5);
    assert!(first == shot(&mut gate, w, &view, SPEAK + 5));
    let later = shot(&mut gate, w, &view, SPEAK + 45);
    assert!(first != later);
    gate.tree(w).unwrap().one("Label", REPLY).unwrap();
    assert!(first == shot(&mut gate, w, &view, SPEAK + 5));
    shot(&mut gate, w, &view, 15);
    assert!(gate.tree(w).unwrap().find("Label", REPLY).is_empty());
    let (w, view) = board(&mut gate, true);
    assert!(shot(&mut gate, w, &view, SPEAK + 5) == shot(&mut gate, w, &view, SPEAK + 45));
}

#[test]
fn aura_settle_edges() {
    let mut gate = support::headless();
    let (w, view) = board(&mut gate, false);
    gate.draw(w).unwrap();
    let ground = gate.capture(w).unwrap();
    for i in 0..=199 {
        drive(&mut gate, &view, i, true);
        if !matches!(i, 94 | 103 | 149 | 189 | 199) {
            continue;
        }
        gate.draw(w).unwrap();
        let frame = gate.capture(w).unwrap();
        // Four logical points across the foot, clear of the rounded corners and border.
        let light = |x| {
            let a = frame.get_pixel(x, 308);
            let b = ground.get_pixel(x, 308);
            (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap()
        };
        let peak = (96..1008).map(light).max().unwrap();
        assert!(peak > if i == 149 { 100 } else { 20 }, "frame {i}: {peak}");
        for x in 96..1000 {
            let (a, b) = (light(x), light(x + 8));
            if a.min(b) <= 1 {
                assert!(a.abs_diff(b) <= 4, "frame {i}, x={x}: {a} → {b}");
            }
        }
    }
}

#[test]
#[ignore = "writes the listening, transcript and reply film"]
fn turn_film() {
    let mut gate = support::headless();
    let (w, view) = board(&mut gate, false);
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "spark-turn");
    let mut reel = Reel::create(dir, Options::default()).unwrap();
    let timeline = Timeline::new(30)
        .frames("Listen", 48, Track::Rest)
        .frames("Transcribe", 63, Track::Rest)
        .frames("Reply", 99, Track::Rest);
    reel.record_view(&mut gate, w, &timeline, |gate, step| {
        drive(gate, &view, step.index, true);
        Flow::Go
    })
    .unwrap();
    reel.finish().unwrap();
}
