//! light_shots
//!
//! - **stills**: each card at rest, painted and on the GPU, `<out>/stills/<card>-<painted|gpu>.png`, cropped to the
//!   card;
//! - **strips**: each card's entrance and its change to the other fixture in both, every `--step-ms` (default
//!   1000/60) to `--strip-ms` (default 760), `<out>/strips/<card>-<mode>-<entrance|next>/f000.png`...;
//! - **frame times** per card and mode, at rest (a redraw that changes nothing) and animating (the clock stepped
//!   through the entrance at 60 fps): the CPU build (`Window::draw`: layout, prepaint, paint), the frame's GPU time
//!   (its command buffer's GPU start to end, gpui-fast-apple's `VULPINE_GPU_PAINT_TIMING`), the trail passes' GPU time
//!   (the light's prepare buffer), and the raster plus readback the table used (`render_to_image`);
//! - **the arc A/B**: the fleet arc alone at the card's size with its strokes interleaved with their joints (the order,
//!   rebuilt here from the same shapes), consecutive, with the painted halo and with the GPU halo;
//! - **the page at rest**: every card in one window at rest, painted and on the GPU (a redraw's cost when nothing on
//!   the cards moves), and whether any card still asks for frames.
//!
//! `VULPINE_GPU_PAINT_TIMING=1 cargo run --release --features dash --example light_shots -- --out DIR
//! [--frames N] [--strip-ms MS] [--step-ms MS] [--only CARD] [--no-strips]`
//!
//! One JSON object on the last line holds every number.

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::time::Instant;

use vulpine_gpui_charts::chart::arc::ArcGauge;
use vulpine_gpui_charts::chart::{chart, Chart};
use vulpine_gpui_charts::dash::fleet::RAMP;
use vulpine_gpui_charts::dash::gallery::{Card, Cards};
use vulpine_gpui_charts::dash::{CardColors, GlowPath, Lights};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyView, AnyWindowHandle, AppContext, Context, IntoElement, ParentElement,
    Render, Styled, Window,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::light;
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_components::motion_trace::TimeSource;
use vulpine_gpui_gate::gate::{encode_png, Headless};
use vulpine_gpui_looks::paint::PaintMode;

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

/// The cards whose treatment moves to the GPU (the others draw the same in both modes).
const TREATED: [Card; 6] = [
    Card::Metrics,
    Card::Routes,
    Card::Budget,
    Card::Week,
    Card::Fleet,
    Card::Fanout,
];

struct Args {
    out: PathBuf,
    frames: usize,
    strip_ms: f64,
    step_ms: f64,
    only: Option<String>,
    strips: bool,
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
        strip_ms: num("--strip-ms", 760.0)?,
        step_ms: num("--step-ms", 1000.0 / 60.0)?,
        only: get("--only"),
        strips: !raw.iter().any(|a| a == "--no-strips"),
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

fn stats(v: &[f64]) -> serde_json::Value {
    serde_json::json!({"n": v.len(), "p50": pct(v.to_vec(), 0.5), "p95": pct(v.to_vec(), 0.95)})
}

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
    (0, 0, (x1 + 20).min(w), (y1 + 20).min(h))
}

fn save(path: &Path, img: &image::RgbaImage) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match encode_png(img) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(path, bytes) {
                eprintln!("light_shots: {}: {e}", path.display());
            }
        }
        Err(e) => eprintln!("light_shots: {e}"),
    }
}

fn crop(img: &image::RgbaImage, b: (u32, u32, u32, u32)) -> image::RgbaImage {
    image::imageops::crop_imm(img, b.0, b.1, b.2, b.3).to_image()
}

fn ground() -> [u8; 3] {
    let g = CardColors::PHOSPHOR.ground;
    [g.r, g.g, g.b].map(|v| (v * 255.0).round() as u8)
}

fn ink(mode: &str) -> CardColors {
    CardColors {
        light: if mode == "gpu" {
            Lights::GPU
        } else {
            Lights::PAINTED
        },
        ..CardColors::PHOSPHOR
    }
}

/// One frame: the CPU build, then the GPU render (and readback). Returns (build ms, frame GPU ms, trail GPU ms,
/// raster+readback ms).
fn frame(gate: &mut Headless, window: AnyWindowHandle) -> (f64, Option<f64>, f64, f64) {
    let _ = light::take_frame_gpu_ms();
    let _ = light::take_prepare_gpu_ms();
    let t = Instant::now();
    gate.draw(window).expect("draw");
    let build = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let _ = gate.capture(window).expect("capture");
    let raster = t.elapsed().as_secs_f64() * 1000.0;
    let gpu = light::take_frame_gpu_ms().last().copied();
    let trail: f64 = light::take_prepare_gpu_ms().iter().sum();
    (build, gpu, trail, raster)
}

#[derive(Default)]
struct Series {
    build: Vec<f64>,
    gpu: Vec<f64>,
    trail: Vec<f64>,
    raster: Vec<f64>,
}

impl Series {
    fn push(&mut self, (build, gpu, trail, raster): (f64, Option<f64>, f64, f64)) {
        self.build.push(build);
        if let Some(g) = gpu {
            self.gpu.push(g);
        }
        self.trail.push(trail);
        self.raster.push(raster);
    }

    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "build_ms": stats(&self.build),
            "gpu_ms": stats(&self.gpu),
            "trail_gpu_ms": stats(&self.trail),
            "raster_readback_ms": stats(&self.raster),
        })
    }

    fn line(&self) -> String {
        format!(
            "build p50 {:.3} p95 {:.3} · gpu p50 {:.3} p95 {:.3} · trail p50 {:.3} p95 {:.3} · raster+readback p50 {:.2} p95 {:.2} ms",
            pct(self.build.clone(), 0.5),
            pct(self.build.clone(), 0.95),
            pct(self.gpu.clone(), 0.5),
            pct(self.gpu.clone(), 0.95),
            pct(self.trail.clone(), 0.5),
            pct(self.trail.clone(), 0.95),
            pct(self.raster.clone(), 0.5),
            pct(self.raster.clone(), 0.95),
        )
    }
}

/// The fleet arc drawn the plain way: each two-point stroke followed by a round joint quad (rebuilt here
/// from the joined strokes: the same points and colors).
struct Interleaved(ArcGauge);

impl Chart for Interleaved {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let r = self.0.width / 2.0;
        let mut out = Vec::new();
        for shape in self.0.shapes(look, w, h) {
            match shape {
                Figure::Line {
                    points,
                    width,
                    color,
                    dashed,
                } if (width - self.0.width).abs() < 1e-3 && points.len() == 3
                    || (width - self.0.width).abs() < 1e-3
                        && points.len() == 2
                        && out.len() > 2 =>
                {
                    let n = points.len();
                    let (a, b) = (points[n - 2], points[n - 1]);
                    out.push(Figure::Line {
                        points: vec![a, b],
                        width,
                        color,
                        dashed,
                    });
                    out.push(Figure::Dot {
                        x: b.0,
                        y: b.1,
                        r,
                        color,
                    });
                }
                other => out.push(other),
            }
        }
        out
    }
}

struct ArcView {
    variant: &'static str,
}

impl Render for ArcView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let ink = CardColors::PHOSPHOR;
        let base = ArcGauge::new(0.93, RAMP.to_vec(), ink.dim)
            .knob(ink.white)
            .width(16.0);
        let body = match self.variant {
            "interleaved" => chart("arc", "arc", "93", PaintMode::Flat, Interleaved(base)),
            "consecutive" => chart("arc", "arc", "93", PaintMode::Flat, base),
            "painted-halo" => chart(
                "arc",
                "arc",
                "93",
                PaintMode::Flat,
                base.glow(1.0, GlowPath::Painted),
            ),
            _ => chart(
                "arc",
                "arc",
                "93",
                PaintMode::Flat,
                base.glow(1.0, GlowPath::Gpu),
            ),
        };
        div()
            .size_full()
            .bg(ink.card)
            .p(px(25.0))
            .child(div().w(px(250.0)).h(px(150.0)).child(body.size_full()))
    }
}

struct Page {
    views: Vec<AnyView>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0x090b0a))
            .flex()
            .flex_wrap()
            .children(self.views.clone())
    }
}

fn main() {
    let args = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("light_shots: {e}");
            std::process::exit(2);
        }
    };
    if std::env::var_os("VULPINE_GPU_PAINT_TIMING").is_none() {
        eprintln!(
            "light_shots: VULPINE_GPU_PAINT_TIMING is not set: the GPU columns will be empty"
        );
    }
    light::time_prepares(true);
    let mut gate = common::kit_headless();
    let mut report = serde_json::Map::new();

    // 1. Each treated card, painted and on the GPU.
    let mut cards_json = serde_json::Map::new();
    for card in TREATED {
        if args.only.as_deref().is_some_and(|o| o != card.key()) {
            continue;
        }
        let mut per_mode = serde_json::Map::new();
        for mode in ["painted", "gpu"] {
            let cards = gate
                .app()
                .update(|app| Cards::new(0, PaintMode::Flat, ink(mode), false, app));
            gate.app()
                .update(|app| cards.set_clock(TimeSource::Fixed(100.0), app));
            let view = cards.view(card);
            let (w, h) = window_size(card);
            let t = Instant::now();
            let handle = gate
                .open("vulpine · dashboard card", w, h, move |window, cx| {
                    cx.new(|cx| Root::new(view, window, cx))
                })
                .expect("a headless window");
            let window: AnyWindowHandle = handle.into();
            let rest = gate.capture(window).expect("capture");
            let first_ms = t.elapsed().as_secs_f64() * 1000.0;
            let bounds = card_box(&rest, ground());
            save(
                &args
                    .out
                    .join("stills")
                    .join(format!("{}-{mode}.png", card.key())),
                &crop(&rest, bounds),
            );

            if args.strips {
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
                                .join(format!("{}-{mode}-{name}", card.key()))
                                .join(format!("f{k:03}.png")),
                            &crop(&img, bounds),
                        );
                    }
                }
            }

            // At rest: a redraw that changes nothing on the card.
            gate.app().update(|app| {
                cards.data(0, app);
                cards.set_clock(TimeSource::Fixed(500.0), app);
            });
            let mut rest_series = Series::default();
            for _ in 0..args.frames {
                gate.app()
                    .update(|app| cards.set_clock(TimeSource::Fixed(500.0), app));
                rest_series.push(frame(&mut gate, window));
            }
            let still = !gate.app().update(|app| cards.moving(app));
            // Animating: the entrance, stepped at 60 fps, replayed as it ends.
            let mut moving = Series::default();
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
                moving.push(frame(&mut gate, window));
            }
            println!(
                "{:8} {:7} rest:   {} · at rest asks no frame: {still}",
                card.key(),
                mode,
                rest_series.line()
            );
            println!("{:8} {:7} moving: {}", card.key(), mode, moving.line());
            per_mode.insert(
                mode.into(),
                serde_json::json!({
                    "first_frame_ms": (first_ms * 1000.0).round() / 1000.0,
                    "rest": rest_series.json(),
                    "moving": moving.json(),
                    "at_rest_asks_no_frame": still,
                }),
            );
        }
        cards_json.insert(card.key().into(), serde_json::Value::Object(per_mode));
    }
    report.insert("cards".into(), serde_json::Value::Object(cards_json));

    // 2. The fleet arc alone.
    if args.only.as_deref().is_none_or(|o| o == "arc") {
        let mut arc_json = serde_json::Map::new();
        for variant in ["interleaved", "consecutive", "painted-halo", "gpu-halo"] {
            let handle = gate
                .open("vulpine · arc", 300.0, 200.0, move |_, cx| {
                    cx.new(|_| ArcView { variant })
                })
                .expect("a headless window");
            let window: AnyWindowHandle = handle.into();
            let img = gate.capture(window).expect("capture");
            save(&args.out.join("arc").join(format!("{variant}.png")), &img);
            let mut series = Series::default();
            for _ in 0..args.frames {
                series.push(frame(&mut gate, window));
            }
            println!("arc      {variant:13} {}", series.line());
            arc_json.insert(variant.into(), series.json());
        }
        report.insert("arc".into(), serde_json::Value::Object(arc_json));
    }

    // 3. The page at rest: every card in one window, painted and on the GPU.
    if args.only.is_none() {
        let mut page_json = serde_json::Map::new();
        for mode in ["painted", "gpu"] {
            let cards = gate
                .app()
                .update(|app| Cards::new(0, PaintMode::Flat, ink(mode), false, app));
            gate.app()
                .update(|app| cards.set_clock(TimeSource::Fixed(900.0), app));
            let views: Vec<AnyView> = Card::ALL.iter().map(|c| cards.view(*c)).collect();
            let handle = gate
                .open(
                    "vulpine · cards at rest",
                    1680.0,
                    1500.0,
                    move |window, cx| {
                        let page = cx.new(|_| Page { views });
                        cx.new(|cx| Root::new(page, window, cx))
                    },
                )
                .expect("a headless window");
            let window: AnyWindowHandle = handle.into();
            let img = gate.capture(window).expect("capture");
            save(&args.out.join("page").join(format!("{mode}.png")), &img);
            let mut series = Series::default();
            for _ in 0..args.frames {
                gate.app()
                    .update(|app| cards.set_clock(TimeSource::Fixed(900.0), app));
                series.push(frame(&mut gate, window));
            }
            let still = !gate.app().update(|app| cards.moving(app));
            println!(
                "page     {mode:7} rest:   {} · no card asks for a frame: {still}",
                series.line()
            );
            let mut entry = series.json();
            entry["no_card_asks_a_frame"] = serde_json::json!(still);
            page_json.insert(mode.into(), entry);
        }
        report.insert("page".into(), serde_json::Value::Object(page_json));
    }
    report.insert(
        "light".into(),
        serde_json::to_value(light::snapshot()).unwrap_or_default(),
    );
    println!("{}", serde_json::Value::Object(report));
}
