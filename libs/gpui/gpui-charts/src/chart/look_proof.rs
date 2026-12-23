//! A fixed-clock native comparison. Run `look_proof` with gate-capture and --ignored --nocapture.
use crate::chart::{
    bars::Bars,
    burst::{Burst, Spoke},
    chart,
    dial::Dial,
    dots::DotGrid,
    hex_meter::HexMeter,
    hexbin::{Axis, HexBin},
    histo::Histo,
    orbit::{Orbit, Orbiter},
    spike::SpikeBars,
    split::{Notch, Split},
    step_area::StepArea,
    swarm::{Swarm, SwarmRow},
    ticks::TickRing,
    tracks::{Lane, Swimlanes},
    Chart,
};
use gpui::{
    canvas, div, px, AnyWindowHandle, AppContext, Context, IntoElement, ParentElement, Render,
    Styled, Window,
};
use std::{cell::RefCell, path::Path, rc::Rc, time::Instant};
use vulpine_gpui_components::{look::Figure, theme::rgb};
use vulpine_gpui_gate::{
    capture::{save_png, Flow, Options, Reel, Timeline, Track},
    gate::{out_dir, Headless},
};
use vulpine_gpui_looks::paint::PaintMode;

struct Plate {
    look: PaintMode,
    light: bool,
    width: f32,
    t: f32,
}

impl Render for Plate {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (ground, card, ink, blue, warm, track) = if self.light {
            (0xe8edf2, 0xfafcff, 0x00796d, 0x4c50c6, 0xcb4916, 0xc4ced8)
        } else {
            (0x0c1018, 0x171e29, 0x62e7c2, 0xabadff, 0xff9465, 0x39485c)
        };
        let (ink, blue, warm, track) = (rgb(ink), rgb(blue), rgb(warm), rgb(track));
        let t = self.t;
        let values = vec![
            0.25, 0.35, 0.3, 0.55, 0.8, 0.45, 0.7, 0.95, 0.7, 0.62, 0.28, 0.43,
        ];
        let rays = (0..24)
            .map(|i| Spoke {
                angle: i as f32 / 24.0,
                length: values[(i * 7) % 12],
                color: if i % 3 == 0 { warm } else { ink },
                loud: i % 3 == 0,
            })
            .collect();
        let points = (0..140)
            .map(|i| {
                let x = i as f32 / 140.0;
                (x, 0.5 + 0.17 * (x * 10.0).sin() + 0.14 * (x * 280.0).sin())
            })
            .collect();
        let peers = values
            .iter()
            .map(|v| Orbiter {
                ms: Some(v * 550.0),
                load: *v,
            })
            .collect();
        let ticks = values
            .iter()
            .enumerate()
            .map(|(i, v)| Notch {
                at: i as f32 / 11.0,
                above: *v >= 0.5,
                flagged: i == 4,
            })
            .collect();
        let lanes = (0..3)
            .map(|i| {
                let x = i as f32 * 0.17;
                Lane {
                    spans: vec![(x, x + 0.28), (x + 0.37, x + 0.56)],
                    color: [ink, blue, warm][i],
                    muted: false,
                }
            })
            .collect();
        let rows = (0..3)
            .map(|i| SwarmRow {
                samples: (0..22)
                    .map(|j| 0.5 + 0.38 * (j as f32 * 0.76 + i as f32).cos())
                    .collect(),
                within: [blue, ink, warm][i],
                over: warm,
            })
            .collect();
        let mut plate = div()
            .size_full()
            .bg(rgb(ground))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(8.0));
        let mut row = div().flex().gap(px(6.0));
        macro_rules! tile {
            ($name:expr, $chart:expr) => {
                row = row.child(
                    div()
                        .w(px((self.width - 40.0) / 5.0))
                        .h(px(133.0))
                        .bg(rgb(card))
                        .rounded(px(8.0))
                        .flex()
                        .flex_col()
                        .p(px(8.0))
                        .gap(px(4.0))
                        .child(div().text_size(px(11.0)).text_color(blue).child($name))
                        .child(
                            chart($name, $name, "Synthetic series", self.look, $chart)
                                .w_full()
                                .h(px(94.0)),
                        ),
                );
            };
        }
        tile!("Ticks", TickRing::new(0.72, ink, track).sweep(t));
        tile!(
            "Dial",
            Dial::new(values.clone(), blue, warm, track).sweep(t)
        );
        tile!(
            "Orbit",
            Orbit::new(peers, 350.0, ink, warm, warm, track).fly(t)
        );
        tile!("Burst", Burst::new(rays, ink, track).bloom(t));
        tile!("Rings", HexMeter::ring(2, 3, 0.7 * t).track(track));
        plate = plate.child(row);
        row = div().flex().gap(px(6.0));
        tile!(
            if self.width < 500.0 {
                "Bins"
            } else {
                "Histogram"
            },
            Histo::new(values.clone(), ink, track)
                .tail(9, warm)
                .rise(t, t)
        );
        tile!(
            "Spikes",
            SpikeBars::new(values.clone(), 1.0, blue)
                .spike(6, 8, warm)
                .pop(t)
        );
        tile!(
            "Steps",
            StepArea::new(values.clone(), (0.0, 1.0), ink).reveal(t)
        );
        tile!("Split", Split::new(ticks, ink, blue, warm, track).drop(t));
        tile!("Swarm", Swarm::new(rows, (0.0, 1.0), warm).settle(t));
        plate = plate.child(row);
        row = div().flex().gap(px(6.0));
        tile!(
            "Tracks",
            Swimlanes::new(lanes, (0.0, 1.0), track, blue).reveal(t)
        );
        tile!(
            "Dots",
            DotGrid::new(
                4,
                5,
                values.into_iter().cycle().take(20).collect(),
                track,
                blue
            )
            .reveal(t)
        );
        tile!("Bar", HexMeter::bar(8, 4, 0.8 * t).track(track));
        tile!("Spiral", HexMeter::spiral(3, 0.86 * t).track(track));
        tile!(
            "Binning",
            HexBin::points(points, Axis::linear(0.0, 1.0), Axis::linear(0.0, 1.0))
                .cell(5.0)
                .sweep(t)
        );
        plate.child(row)
    }
}

#[test]
#[ignore = "native stills and reel"]
fn look_proof_plate() {
    let dir = out_dir(Path::new("."), "looks");
    let mut gate = Headless::with_init(vulpine_gpui_components::init);
    for (label, light, width) in [
        ("dark", false, 825.0),
        ("light", true, 825.0),
        ("narrow", false, 390.0),
    ] {
        let handle = gate
            .open("Looks", width, 427.0, |_, cx| {
                cx.new(|_| Plate {
                    look: PaintMode::Pixel,
                    light,
                    width,
                    t: 1.0,
                })
            })
            .unwrap();
        let window: AnyWindowHandle = handle.into();
        let set = |gate: &mut Headless, look, t| {
            handle
                .update(gate.app(), |plate, _, cx| {
                    plate.look = look;
                    plate.t = t;
                    cx.notify();
                })
                .unwrap();
        };
        for look in PaintMode::ALL {
            set(&mut gate, look, 1.0);
            gate.draw(window).unwrap();
            save_png(
                &dir,
                &format!("{label}-{look:?}.png"),
                &gate.capture(window).unwrap(),
            )
            .unwrap();
        }
        let mut reel = Reel::create(
            dir.join(if label == "dark" {
                "reel".into()
            } else {
                format!("{label}-reel")
            }),
            Options::default(),
        )
        .unwrap();
        let timeline = match label {
            "narrow" => {
                Timeline::new(30)
                    .frames("ASCII", 45, Track::Rest)
                    .frames("Pixel", 45, Track::Rest)
            }
            "light" => Timeline::new(30).frames("CRT", 45, Track::Rest),
            _ => Timeline::new(30)
                .frames("Dither", 45, Track::Rest)
                .frames("Pixel", 45, Track::Rest)
                .frames("LED", 45, Track::Rest),
        };
        reel.record_view(&mut gate, window, &timeline, |gate, step| {
            let look = match step.segment {
                "ASCII" => PaintMode::Ascii,
                "CRT" => PaintMode::Crt,
                "Dither" => PaintMode::Dither,
                "Pixel" => PaintMode::Pixel,
                _ => PaintMode::DotMatrix,
            };
            let x = (step.t / 1.1).min(1.0);
            set(gate, look, x * x * (3.0 - 2.0 * x));
            Flow::Go
        })
        .unwrap();
        reel.finish().unwrap();
    }
}

#[derive(Clone, Copy, Debug)]
enum Painter {
    Quads,
    Triangles,
}

struct Dense {
    painter: Painter,
    shapes: Rc<Vec<Figure>>,
    samples: Rc<RefCell<Vec<f64>>>,
}

impl Render for Dense {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let painter = self.painter;
        let shapes = self.shapes.clone();
        let samples = self.samples.clone();
        canvas(
            |_, _, _| (),
            move |_, (), window, cx| {
                let start = Instant::now();
                match painter {
                    Painter::Quads => {
                        vulpine_gpui_components::look::paint(&shapes, (0.25, 0.25), window, cx)
                    }
                    Painter::Triangles => {
                        crate::chart::cell_paint::squares(&shapes, (0.25, 0.25), window, cx)
                    }
                }
                samples
                    .borrow_mut()
                    .push(start.elapsed().as_secs_f64() * 1000.0);
            },
        )
        .size_full()
    }
}

#[test]
#[ignore = "paint CPU and headless Metal readback, not display FPS"]
fn look_proof_cost() {
    let mut gate = Headless::with_init(vulpine_gpui_components::init);
    let dir = out_dir(Path::new("."), "dense");
    for (width, height) in [(300., 200.), (600., 400.), (900., 600.)] {
        for look in [PaintMode::Dither, PaintMode::Pixel] {
            let bars = Bars::new(
                (0..90)
                    .map(|i| 0.55 + 0.4 * (i as f32 * 0.13).sin())
                    .collect(),
                1.0,
                rgb(0x5fcca8),
            )
            .lit(45, rgb(0xfb9059));
            let shapes = Rc::new(bars.shapes(look, width, height));
            let mut reference = None;
            for painter in [Painter::Quads, Painter::Triangles] {
                let samples = Rc::new(RefCell::new(Vec::new()));
                let handle = gate
                    .open("cost", width, height, |_, cx| {
                        cx.new(|_| Dense {
                            painter,
                            shapes: shapes.clone(),
                            samples: samples.clone(),
                        })
                    })
                    .unwrap();
                let window = handle.into();
                let image = gate.capture(window).unwrap();
                save_png(&dir, &format!("{painter:?}-{look:?}-{width}.png"), &image).unwrap();
                if let Some(ref quads) = reference {
                    assert!(
                        &image == quads,
                        "{look:?} {width}: triangles changed device pixels"
                    );
                } else {
                    reference = Some(image);
                }

                samples.borrow_mut().clear();
                let mut frames = Vec::new();
                for _ in 0..21 {
                    let start = Instant::now();
                    handle.update(gate.app(), |_, _, cx| cx.notify()).unwrap();
                    gate.draw(window).unwrap();
                    gate.capture(window).unwrap();
                    frames.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                let mut cpu = samples.borrow_mut();
                assert!(cpu.len() >= 21, "only {} paints", cpu.len());
                cpu.sort_by(f64::total_cmp);
                frames.sort_by(f64::total_cmp);
                println!("{painter:?} {look:?} {width}x{height} marks={} paints={} CPU p50={:.3}ms draw+readback p50={:.3}ms",shapes.len(),cpu.len(),cpu[cpu.len()/2],frames[10]);
                gate.app()
                    .update_window(window, |_, window, _| window.remove_window())
                    .unwrap();
            }
        }
    }
}

/// Measure changed frames, not repeated submissions of a retained picture. Each painter receives the same
/// moving signal and traveling highlight. Time comparisons and checking the captures are outside the clocks.
#[test]
#[ignore = "paired changing-frame submission, draw and synchronous Metal readback"]
fn look_proof_changed() {
    let mut gate = Headless::with_init(vulpine_gpui_components::init);
    let (w, h) = (900.0, 600.0);
    for look in [PaintMode::Dither, PaintMode::Pixel] {
        let mut window_for = |painter| {
            let samples = Rc::new(RefCell::new(Vec::new()));
            let handle = gate
                .open("moving bars", w, h, |_, cx| {
                    cx.new(|_| Dense {
                        painter,
                        shapes: Rc::default(),
                        samples: samples.clone(),
                    })
                })
                .unwrap();
            (painter, handle, samples, Vec::new(), Vec::new(), Vec::new())
        };
        let mut views = [window_for(Painter::Quads), window_for(Painter::Triangles)];
        let mut previous = None;
        for frame in 0..=21 {
            let phase = frame as f32 * 0.17;
            let input = Bars::new(
                (0..90)
                    .map(|i| 0.55 + 0.4 * (i as f32 * 0.13 + phase).sin())
                    .collect(),
                1.0,
                rgb(0x5fcca8),
            )
            .lit(34 + frame, rgb(0xfb9059));
            let mut reference = None;
            for index in [frame % 2, 1 - frame % 2] {
                let (_, handle, samples, paints, draws, totals) = &mut views[index];
                let window = (*handle).into();
                samples.borrow_mut().clear();
                let start = Instant::now();
                let shapes = Rc::new(input.shapes(look, w, h));
                handle
                    .update(gate.app(), |view, _, cx| {
                        view.shapes = shapes;
                        cx.notify()
                    })
                    .unwrap();
                gate.draw(window).unwrap();
                let draw = start.elapsed().as_secs_f64() * 1000.0;
                let image = gate.capture(window).unwrap();
                let total = start.elapsed().as_secs_f64() * 1000.0;
                if frame > 0 {
                    assert_eq!(samples.borrow().len(), 1, "one paint per changed frame");
                    paints.push(samples.borrow()[0]);
                    draws.push(draw);
                    totals.push(total);
                }
                if let Some(ref other) = reference {
                    assert!(
                        other == &image,
                        "{look:?} changed frame {frame} differs across painters"
                    );
                } else {
                    reference = Some(image);
                }
            }
            assert!(
                reference != previous,
                "{look:?} frame {frame} did not change"
            );
            previous = reference;
        }
        for (painter, handle, _, mut paints, mut draws, mut totals) in views {
            let median = |samples: &mut [f64]| {
                samples.sort_by(f64::total_cmp);
                samples[samples.len() / 2]
            };
            println!("{painter:?} {look:?} 900x600 changed={} paint p50={:.3}ms build+draw p50={:.3}ms build+draw+readback p50={:.3}ms",paints.len(),median(&mut paints),median(&mut draws),median(&mut totals));
            gate.app()
                .update_window(handle.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}
