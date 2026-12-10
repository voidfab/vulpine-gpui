//! dash_shots
//!
//! - **stills**: each card at rest in every look, `<out>/stills/<card>-<look>.png`, cropped to the card;
//! - **frame strips**: each card's entrance (`replay`) and its change to the other fixture (`next`), stepped on a
//!   fixed clock every `--step-ms` ms (default 1000/30) to `--strip-ms` (default 760),
//!   `<out>/strips/<card>-<entrance|next>/f000.png`...;
//! - **frame times**: per card and look, `--frames` (default 300) draws at rest (each after a notify, so the card is
//!   built again: GPUI's layout, prepaint and paint, the CPU half of a frame) and the same count with the card mid
//!   animation (the clock cycling through its entrance); then a smaller count (`--raster`, default 60) of Metal
//!   rasterizations of the last scene read back to memory (`render_to_image`: an upper bound on the GPU half, the
//!   readback included). p50 and p95 of each, the scene's quad count, as one JSON object on the last line.
//!
//! `cargo run --release --features dash --example dash_shots -- --out DIR [--frames N] [--raster N]
//! [--strip-ms MS] [--step-ms MS] [--only CARD] [--ink phosphor|fox|slate|fox-light|slate-light]`

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::time::Instant;

use vulpine_gpui_charts::dash::gallery::{Card, Cards};
use vulpine_gpui_charts::dash::CardColors;
use vulpine_gpui_components::gpui::{AnyWindowHandle, AppContext};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::motion_trace::TimeSource;
use vulpine_gpui_gate::gate::{encode_png, Headless};
use vulpine_gpui_looks::paint::PaintMode;

/// The headless window per card (logical px): wide enough for the card and its 10 px margin, tall enough for any.
fn window_size(card: Card) -> (f32, f32) {
    match card {
        Card::Metrics | Card::Routes => (400.0, 760.0),
        Card::Budget => (380.0, 620.0),
        Card::Legs => (440.0, 520.0),
        Card::Run => (660.0, 420.0),
        Card::Week => (580.0, 480.0),
        Card::Fleet => (420.0, 720.0),
        Card::Fanout => (460.0, 700.0),
        // The four.
        Card::Latency | Card::Address => (420.0, 520.0),
        Card::Hours => (400.0, 560.0),
        Card::Peers => (400.0, 640.0),
    }
}

struct Args {
    out: PathBuf,
    frames: usize,
    raster: usize,
    strip_ms: f64,
    step_ms: f64,
    only: Option<String>,
    /// The ink: `phosphor` (the default) or a token file's name (`fox`, `slate`, `fox-light`, ...).
    ink: CardColors,
}

fn args() -> Result<Args, String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let get = |name: &str| {
        raw.iter()
            .position(|a| a == name)
            .and_then(|i| raw.get(i + 1))
            .cloned()
    };
    let num = |name: &str, default: f64| -> Result<f64, String> {
        get(name).map_or(Ok(default), |v| {
            v.parse().map_err(|_| format!("{name} wants a number"))
        })
    };
    Ok(Args {
        out: PathBuf::from(get("--out").ok_or("--out DIR")?),
        frames: num("--frames", 300.0)? as usize,
        raster: num("--raster", 60.0)? as usize,
        strip_ms: num("--strip-ms", 760.0)?,
        step_ms: num("--step-ms", 1000.0 / 30.0)?,
        only: get("--only"),
        ink: match get("--ink").as_deref() {
            None | Some("phosphor") => CardColors::PHOSPHOR,
            Some(name) => CardColors::of(
                &vulpine_gpui_components::theme::Theme::named(name)
                    .ok_or(format!("--ink {name}: no such token file"))?,
            ),
        },
    })
}

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    (v[i] * 1000.0).round() / 1000.0
}

/// The card's box in a capture: the rows and columns that differ from the page's ground, plus a margin.
fn card_box(img: &image::RgbaImage, ground: [u8; 3]) -> (u32, u32, u32, u32) {
    let (w, h) = img.dimensions();
    let differs = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        (0..3).any(|c| (p[c] as i16 - ground[c] as i16).abs() > 2)
    };
    let (mut x1, mut y1) = (0, 0);
    for y in 0..h {
        for x in 0..w {
            if differs(x, y) {
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    let margin = 20;
    (0, 0, (x1 + margin).min(w), (y1 + margin).min(h))
}

fn save(path: &Path, img: &image::RgbaImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let bytes = encode_png(img).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn crop(img: &image::RgbaImage, b: (u32, u32, u32, u32)) -> image::RgbaImage {
    image::imageops::crop_imm(img, b.0, b.1, b.2, b.3).to_image()
}

fn ground(ink: &CardColors) -> [u8; 3] {
    let g = ink.ground;
    [g.r, g.g, g.b].map(|v| (v * 255.0).round() as u8)
}

fn main() {
    let args = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("dash_shots: {e}");
            std::process::exit(2);
        }
    };
    let mut gate = common::kit_headless();
    let mut report = serde_json::Map::new();
    for card in Card::ALL {
        if args.only.as_deref().is_some_and(|o| o != card.key()) {
            continue;
        }
        let cards = gate
            .app()
            .update(|app| Cards::new(0, PaintMode::Flat, args.ink, false, app));
        gate.app()
            .update(|app| cards.set_clock(TimeSource::Fixed(100.0), app));
        let view = cards.view(card);
        let (w, h) = window_size(card);
        let handle = gate
            .open("vulpine · dashboard card", w, h, move |window, cx| {
                cx.new(|cx| Root::new(view, window, cx))
            })
            .expect("a headless window");
        let window: AnyWindowHandle = handle.into();
        // The card's box, from its flat still at rest.
        gate.draw(window).expect("draw");
        let rest = gate.capture(window).expect("capture");
        let bounds = card_box(&rest, ground(&args.ink));

        // Stills, every look at rest.
        for look in PaintMode::ALL {
            gate.app().update(|app| cards.set_look(look, app));
            gate.draw(window).expect("draw");
            let img = gate.capture(window).expect("capture");
            save(
                &args
                    .out
                    .join("stills")
                    .join(format!("{}-{}.png", card.key(), look.key())),
                &crop(&img, bounds),
            )
            .unwrap_or_else(|e| eprintln!("dash_shots: {e}"));
        }
        gate.app()
            .update(|app| cards.set_look(PaintMode::Flat, app));

        // Frame strips: the entrance, then the change to the other fixture.
        for (name, start) in [("entrance", 0u32), ("next", 1u32)] {
            let t0 = 200.0 + f64::from(start) * 10.0;
            gate.app().update(|app| {
                cards.data(0, app);
                cards.set_clock(TimeSource::Fixed(t0), app);
            });
            gate.app().update(|app| {
                if start == 0 {
                    cards.replay(app);
                } else {
                    cards.data(1, app);
                }
            });
            let steps = (args.strip_ms / args.step_ms).ceil() as usize;
            for k in 0..=steps {
                let t = t0 + k as f64 * args.step_ms / 1000.0;
                gate.app()
                    .update(|app| cards.set_clock(TimeSource::Fixed(t), app));
                gate.draw(window).expect("draw");
                let img = gate.capture(window).expect("capture");
                save(
                    &args
                        .out
                        .join("strips")
                        .join(format!("{}-{name}", card.key()))
                        .join(format!("f{k:03}.png")),
                    &crop(&img, bounds),
                )
                .unwrap_or_else(|e| eprintln!("dash_shots: {e}"));
            }
            let still = gate.app().update(|app| cards.moving(app));
            println!(
                "{} {name}: at rest after {:.0} ms: {}",
                card.key(),
                args.strip_ms,
                if still { "no, still moving" } else { "yes" }
            );
        }

        // Frame times, per look.
        let mut per_look = serde_json::Map::new();
        for look in PaintMode::ALL {
            gate.app().update(|app| {
                cards.set_look(look, app);
                cards.data(0, app);
                cards.set_clock(TimeSource::Fixed(500.0), app);
            });
            let mut rest_ms = Vec::with_capacity(args.frames);
            for _ in 0..args.frames {
                gate.app()
                    .update(|app| cards.set_clock(TimeSource::Fixed(500.0), app));
                let t = Instant::now();
                gate.draw(window).expect("draw");
                rest_ms.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            let quads = gate
                .app()
                .update_window(window, |_, window, _| window.painted_quads().len())
                .unwrap_or(0);
            let mut moving_ms = Vec::with_capacity(args.frames);
            let cycle = (args.strip_ms / (1000.0 / 60.0)).ceil() as usize;
            for k in 0..args.frames {
                let phase = k % cycle.max(1);
                let t0 = 600.0 + (k / cycle.max(1)) as f64;
                if phase == 0 {
                    gate.app().update(|app| {
                        cards.set_clock(TimeSource::Fixed(t0), app);
                        cards.replay(app);
                    });
                }
                let t = t0 + phase as f64 / 60.0;
                gate.app()
                    .update(|app| cards.set_clock(TimeSource::Fixed(t), app));
                let start = Instant::now();
                gate.draw(window).expect("draw");
                moving_ms.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            gate.app()
                .update(|app| cards.set_clock(TimeSource::Fixed(900.0), app));
            gate.draw(window).expect("draw");
            let mut raster_ms = Vec::with_capacity(args.raster);
            for _ in 0..args.raster {
                let start = Instant::now();
                let _ = gate.capture(window).expect("capture");
                raster_ms.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            println!(
                "{:8} {:10} build rest p50 {:.3} p95 {:.3} ms · build moving p50 {:.3} p95 {:.3} ms · raster+readback p50 {:.3} p95 {:.3} ms · {quads} quads",
                card.key(),
                look.key(),
                pct(rest_ms.clone(), 0.5),
                pct(rest_ms.clone(), 0.95),
                pct(moving_ms.clone(), 0.5),
                pct(moving_ms.clone(), 0.95),
                pct(raster_ms.clone(), 0.5),
                pct(raster_ms.clone(), 0.95),
            );
            per_look.insert(
                look.key().into(),
                serde_json::json!({
                    "frames": args.frames,
                    "build_rest_p50_ms": pct(rest_ms.clone(), 0.5),
                    "build_rest_p95_ms": pct(rest_ms, 0.95),
                    "build_moving_p50_ms": pct(moving_ms.clone(), 0.5),
                    "build_moving_p95_ms": pct(moving_ms, 0.95),
                    "raster_frames": args.raster,
                    "raster_readback_p50_ms": pct(raster_ms.clone(), 0.5),
                    "raster_readback_p95_ms": pct(raster_ms, 0.95),
                    "quads": quads,
                }),
            );
        }
        report.insert(
            card.key().into(),
            serde_json::json!({"reference": card.reference(), "looks": per_look}),
        );
    }
    println!("{}", serde_json::Value::Object(report));
}
