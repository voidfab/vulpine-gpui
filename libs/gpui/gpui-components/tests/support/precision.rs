//! Real settings level and bipolar dial. The films replay the same input as the assertions.

use super::*;

const X: f32 = 160.0;
const Y: f32 = 116.0;
const TRIM: Range = Range::new(-12.0, 12.0, 0.5);

struct Bench {
    dial: Option<Entity<KnobState>>,
    edits: Vec<Edit<f64>>,
    steps: Vec<f32>,
    palette: Option<theme::Theme>,
}

impl Render for Bench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let body = div()
            .size_full()
            .bg(self
                .palette
                .as_ref()
                .map_or(rgb(GROUND), |t| theme::hex(&t.ui.ground)))
            .font_family(theme::SANS)
            .flex()
            .flex_col()
            .items_center()
            .justify_center();
        if let Some(state) = &self.dial {
            let value = self.edits.last().map_or(-6.0, |edit| edit.to);
            return body.child(
                knob("trim", "Trim", state, value, TRIM)
                    .bipolar()
                    .center_detent()
                    .scale(2.5)
                    .parse(|s| s.parse().ok())
                    .format(|v| {
                        if (v * 2.).fract() == 0. {
                            format!("{v:+.1} dB")
                        } else {
                            format!("{v:+.2} dB")
                        }
                        .into()
                    })
                    .on_commit(move |edit, _, app| {
                        this.update(app, |bench, cx| {
                            bench.edits.push(edit);
                            cx.notify();
                        })
                        .unwrap();
                    }),
            );
        }
        let value = self.steps.last().copied().unwrap_or(3.0);
        let level = Control::Level {
            value,
            min: 0.0,
            max: 12.0,
            step: 1.0,
            words: format!("{value:.0}").into(),
        };
        body.child(div().w(px(288.0)).child(control_element(
            &"level".into(),
            &Row::new("level", "Level", level),
            SettingsInk::of(self.palette.as_ref().unwrap_or(&theme::Theme::fox())),
            std::rc::Rc::new(move |_, change, _, app| {
                let Set::Level(next) = change else {
                    panic!("expected a level")
                };
                this.update(app, |bench, cx| {
                    bench.steps.push(next);
                    cx.notify();
                })
                .unwrap();
            }),
        )))
    }
}

fn bench(gate: &mut Headless, dial: bool) -> (AnyWindowHandle, Entity<Bench>) {
    let mut view = None;
    let window: WindowHandle<Root> = gate
        .open("precision", 2.0 * X, 2.0 * Y, |window, cx| {
            let dial = dial.then(|| cx.new(|_| KnobState::new()));
            let b = cx.new(|_| Bench {
                dial,
                edits: Vec::new(),
                steps: Vec::new(),
                palette: None,
            });
            view = Some(b.clone());
            cx.new(|cx| Root::new(b, window, cx))
        })
        .unwrap();
    (window.into(), view.unwrap())
}

fn idle(gate: &mut Headless, window: AnyWindowHandle) {
    frames_asked(gate, window);
    gate.draw(window).unwrap();
    assert_eq!(frames_asked(gate, window), 0);
}

#[test]
fn the_stop_and_the_crest_survive_palette_and_scene_scale_changes() {
    let mut gate = support::headless();
    for set in theme::TokenSet::ALL {
        for dark in [true, false] {
            let _palette = theme::scoped_active(Some(&set.theme(dark)));
            for scale in [1., 2.] {
                for dial in [true, false] {
                    let (w, view) = bench(&mut gate, dial);
                    gate.app()
                        .update_window(w, |_, win, cx| {
                            win.set_scale_factor(scale);
                            view.update(cx, |b, cx| {
                                b.palette = Some(set.theme(dark));
                                cx.notify();
                            });
                        })
                        .unwrap();
                    gate.draw(w).unwrap();
                    let rest = gate.capture(w).unwrap();
                    let key = if dial {
                        press_at(&mut gate, w, X, Y);
                        move_to(&mut gate, w, X, Y - 54., false, true);
                        release_at(&mut gate, w, X, Y - 54.);
                        ("Trim", "+0.0 dB")
                    } else {
                        press_at(&mut gate, w, cell(6), Y);
                        release_at(&mut gate, w, cell(6), Y);
                        ("Level", "6")
                    };
                    idle(&mut gate, w);
                    let tree = gate.tree(w).unwrap();
                    assert_eq!(
                        tree.one("Slider", key.0).unwrap().value.as_deref(),
                        Some(key.1)
                    );
                    let end = gate.capture(w).unwrap();
                    let changed = rest
                        .enumerate_pixels()
                        .filter(|&(x, y, p)| {
                            x < (2. * X * scale) as u32
                                && y < (2. * Y * scale) as u32
                                && p != end.get_pixel(x, y)
                        })
                        .count();
                    assert!(changed > 32, "{} at {scale}x barely changed", key.0);
                }
            }
        }
    }
}

#[test]
fn keyboard_keeps_substeps_and_escape_drops_an_invalid_number() {
    let mut gate = support::headless();
    let (window, view) = bench(&mut gate, true);
    gate.reach(window, "Slider", "Trim").unwrap();
    gate.press(window, "right 0 . 2 5 enter").unwrap();
    gate.press(window, ". . enter escape").unwrap();
    assert_eq!(
        gate.app().update(|cx| view.read(cx).edits.clone()),
        [
            Edit {
                from: -6.,
                to: -5.5
            },
            Edit {
                from: -5.5,
                to: 0.25
            }
        ]
    );
    assert_eq!(
        gate.tree(window)
            .unwrap()
            .one("Slider", "Trim")
            .unwrap()
            .value
            .as_deref(),
        Some("+0.25 dB")
    );
    idle(&mut gate, window);
    let (window, view) = bench(&mut gate, false);
    gate.reach(window, "Slider", "Level").unwrap();
    gate.press(window, "right end home").unwrap();
    assert_eq!(
        gate.app().update(|cx| view.read(cx).steps.clone()),
        [4., 12., 0.]
    );
    idle(&mut gate, window);
}

#[test]
fn dial_catches_at_zero_and_shift_reaches_the_next_half_step() {
    let mut gate = support::headless();
    let (window, view) = bench(&mut gate, true);
    let shown = |gate: &mut Headless| {
        gate.app()
            .update(|cx| view.read(cx).dial.as_ref().unwrap().read(cx).shown(-6.0))
    };
    press_at(&mut gate, window, X, Y);
    move_to(&mut gate, window, X, Y - 54.0, false, true);
    assert_eq!(shown(&mut gate), 0.0, "four points past centre");
    move_to(&mut gate, window, X, Y - 54.0, true, true);
    assert_eq!(shown(&mut gate), 0.0, "Shift must not jump");
    move_to(&mut gate, window, X, Y - 96.0, true, true);
    assert_eq!(shown(&mut gate), 0.5);
    release_at(&mut gate, window, X, Y - 96.0);
    assert_eq!(
        gate.app().update(|cx| view.read(cx).edits.clone()),
        [Edit {
            from: -6.0,
            to: 0.5
        }]
    );
    idle(&mut gate, window);
}

// 16 pt inset, 22 pt Less, 8 pt gap, then 13 cells on a 14 pt pitch.
fn cell(step: u8) -> f32 {
    52.0 + 14.0 * f32::from(step)
}

#[test]
fn level_marks_the_step_without_changing_the_pointer_target() {
    let mut gate = support::headless();
    let (window, view) = bench(&mut gate, false);
    for step in [0, 6, 12] {
        let x = cell(step);
        move_to(&mut gate, window, x, Y, false, false);
        let hover = gate.capture(window).unwrap();
        press_at(&mut gate, window, x, Y);
        let held = gate.capture(window).unwrap();
        release_at(&mut gate, window, x, Y);
        let tree = gate.tree(window).unwrap();
        assert_eq!(
            tree.one("Slider", "Level").unwrap().value,
            Some(step.to_string())
        );
        assert!(held != hover, "the pressed cell should light before commit");
    }
    assert_eq!(
        gate.app().update(|cx| view.read(cx).steps.clone()),
        [0.0, 6.0, 12.0]
    );
    idle(&mut gate, window);
}

#[test]
#[ignore = "records the precision control reel"]
fn precision_reels() {
    let mut gate = support::headless();
    for (dial, name) in [(true, "spark-knob"), (false, "spark-level")] {
        let (window, _) = bench(&mut gate, dial);
        let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
        let mut reel = Reel::create(
            dir,
            Options {
                labels: true,
                ..Options::default()
            },
        )
        .unwrap();
        let timeline = if dial {
            Timeline::new(30)
                .frames("Trim", 18, Track::Rest)
                .frames("Drag", 42, Track::Rest)
                .frames("Centre", 24, Track::Rest)
                .frames("Shift - fine", 42, Track::Rest)
                .frames("Release", 24, Track::Rest)
                .frames("Sweep", 60, Track::Rest)
                .frames("Rest", 30, Track::Rest)
        } else {
            Timeline::new(30)
                .frames("Level", 18, Track::Rest)
                .frames("Pick a step", 54, Track::Rest)
                .frames("One step at a time", 72, Track::Rest)
                .frames("Rest", 36, Track::Rest)
        };
        reel.record_view(&mut gate, window, &timeline, |gate, s| {
            let i = s.local;
            match s.segment {
                "Drag" | "Sweep" => {
                    if i == 0 {
                        press_at(gate, window, X, Y);
                    }
                    let travel = if s.segment == "Drag" {
                        54.0 * (s.t * 0.75).min(1.0)
                    } else {
                        85.0 * (s.t * std::f32::consts::PI).sin()
                    };
                    move_to(gate, window, X, Y - travel, false, true);
                }
                "Shift - fine" => move_to(gate, window, X, Y - 54.0 - s.t * 32.0, true, true),
                "Release" if i == 0 => release_at(gate, window, X, Y - 96.0),
                "Pick a step" => {
                    let x = cell([9, 12, 1][i / 18]);
                    match i % 18 {
                        0 => move_to(gate, window, x, Y, false, false),
                        5 => press_at(gate, window, x, Y),
                        11 => release_at(gate, window, x, Y),
                        _ => {}
                    }
                }
                "One step at a time" => {
                    let x = cell(2 + (i / 8) as u8);
                    match i % 8 {
                        0 => press_at(gate, window, x, Y),
                        3 => release_at(gate, window, x, Y),
                        _ => {}
                    }
                }
                "Rest" if i == 0 && dial => release_at(gate, window, X, Y),
                "Rest" if i == 0 => move_to(gate, window, X, 28.0, false, false),
                _ => {}
            }
            Flow::Go
        })
        .unwrap();
        reel.finish().unwrap();
    }
}
