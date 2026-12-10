//! What a shader chart costs to open, with the device's one pipeline against a pipeline per chart.
//!
//! We measured +158 ms of CPU a run for the conversation window's two shader charts, each compiling the chart program
//! for itself. The program now compiles once per wgpu device and format ([`Gpu::pipeline`]), and a chart's own are its
//! two buffers and its bind group. `cargo run --release --features view3d --example chart_bench [-- --rounds N]` opens
//! four charts' scenes (a forecast, a heatmap, bars and a line, the window's [`ChartScene::new`], off screen on a
//! device with no window) two ways, N rounds each (5 unless named):
//!
//! - `per_chart`: each chart on a device of its own, so each compiles the program, as every chart did before the
//!   change;
//! - `shared`: the four on one device, so the first compiles and the other three take the cached pipeline.
//!
//! Each open is timed on the wall clock and in this process's CPU (user and system, `getrusage`); Metal compiles the
//! library in its compiler service, so the wall clock also counts the wait for it, and serves a source it has seen
//! from its cache. `cold_compile` times the program from a source Metal has not seen (`chart::compile_cold`), what a
//! chart's own pipeline cost at worst (the first launch after an update). It prints one JSON object: the
//! medians per position (first chart, each later one), the CPU and wall saved per chart after the first, and the
//! pipelines each device compiled. Nothing is shown, nothing is audible.

use std::time::Instant;

use vulpine_gpui_components::view3d::chart::{
    self, ChartScene, Day, Mark, PlotColors, Tiling, UnitPlot, Unveil,
};
use vulpine_gpui_surface::{Gpu, FORMAT};

#[repr(C)]
#[derive(Default)]
struct Timeval {
    sec: i64,
    usec: i32,
}

#[repr(C)]
#[derive(Default)]
struct Rusage {
    utime: Timeval,
    stime: Timeval,
    rest: [i64; 14],
}

unsafe extern "C" {
    fn getrusage(who: i32, usage: *mut Rusage) -> i32;
}

/// This process's CPU so far (user and system), ms.
fn cpu_ms() -> f64 {
    let mut usage = Rusage::default();
    // SAFETY: RUSAGE_SELF (0) into a struct laid out as Darwin's `struct rusage`; the buffer outlives the call.
    let rc = unsafe { getrusage(0, &mut usage) };
    if rc != 0 {
        return f64::NAN;
    }
    let ms = |t: &Timeval| t.sec as f64 * 1e3 + f64::from(t.usec) / 1e3;
    ms(&usage.utime) + ms(&usage.stime)
}

fn rounds_arg() -> usize {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--rounds")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(5)
}

fn palette() -> PlotColors {
    let rgb = PlotColors::rgb;
    PlotColors {
        ground: rgb(0x16181b),
        grid: rgb(0x2a2d32),
        ink: rgb(0xeceef1),
        quiet: rgb(0x8d929b),
        cool: rgb(0x6aa8ff),
        mild: rgb(0x5ee0ac),
        warm: rgb(0xff7468),
        empty: rgb(0x24272b),
        heat: rgb(0xff9f43),
        mark: rgb(0x4a4e55),
        series: [
            rgb(0xff9f43),
            rgb(0xc4c8cf),
            rgb(0x8d929b),
            rgb(0x4a4e55),
            rgb(0x4a4e55),
            rgb(0x4a4e55),
        ],
    }
}

/// The four charts a card log might hold at once (the window's most).
fn charts() -> Vec<vulpine_gpui_components::view3d::chart::ChartBody> {
    use vulpine_gpui_components::view3d::chart::ChartBody;
    let day = |high, low, rain| Day { high, low, rain };
    let bars = UnitPlot {
        mark: Mark::Bar,
        count: 7,
        tops: vec![0.4, 0.5, 0.35, 0.65, 0.6, 0.8, 0.3],
        floors: vec![0.0; 7],
        stacked: false,
        highlight: Some(5),
        forecast: None,
        threshold: Some(0.53),
        band: None,
        ticks: vec![0.0, 0.33, 0.67, 1.0],
    };
    let line = UnitPlot {
        mark: Mark::Line,
        count: 5,
        tops: vec![0.72, 0.84, 0.76, 0.6, 0.64, 0.28, 0.36, 0.32, 0.2, 0.24],
        floors: vec![0.0; 10],
        forecast: Some(1),
        highlight: None,
        ..bars.clone()
    };
    vec![
        ChartBody::Forecast(vec![
            day(18.0, 7.0, 0.0),
            day(21.0, 9.0, 0.0),
            day(15.0, 5.0, 0.8),
        ]),
        ChartBody::Heatmap {
            rows: 2,
            cols: 3,
            values: vec![0.0, 0.5, 1.0, 0.25, 0.0, 0.75],
            peak: Some(2),
        },
        ChartBody::Plot(bars),
        ChartBody::Plot(line),
    ]
}

/// Opens one chart's scene on `gpu`: (wall ms, CPU ms).
fn open(gpu: &Gpu, chart: vulpine_gpui_components::view3d::chart::ChartBody) -> (f64, f64) {
    let (cpu0, wall0) = (cpu_ms(), Instant::now());
    let scene = ChartScene::new(
        gpu,
        FORMAT,
        chart,
        palette(),
        Tiling::default(),
        Unveil::Still,
    );
    let out = (wall0.elapsed().as_secs_f64() * 1e3, cpu_ms() - cpu0);
    drop(scene);
    out
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() {
        return f64::NAN;
    }
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn main() {
    let rounds = rounds_arg();
    // [position] -> samples, for each way
    let mut per = vec![(Vec::new(), Vec::new()); 4];
    let mut shared = vec![(Vec::new(), Vec::new()); 4];
    let mut per_compiled = Vec::new();
    let mut shared_compiled = Vec::new();
    let mut cold: (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    for _ in 0..rounds {
        // before the cache: every chart on a device of its own compiles the program
        for (k, chart) in charts().into_iter().enumerate() {
            let gpu = Gpu::headless().expect("a Metal device");
            let (wall, cpu) = open(&gpu, chart);
            per[k].0.push(wall);
            per[k].1.push(cpu);
            per_compiled.push(gpu.pipelines_compiled());
        }
        // with it: the four on one device
        let gpu = Gpu::headless().expect("a Metal device");
        for (k, chart) in charts().into_iter().enumerate() {
            let (wall, cpu) = open(&gpu, chart);
            shared[k].0.push(wall);
            shared[k].1.push(cpu);
        }
        shared_compiled.push(gpu.pipelines_compiled());
        // the program compiled from a source Metal has not seen (as after an update): what the cache saves at worst
        let gpu = Gpu::headless().expect("a Metal device");
        for k in 0..4u32 {
            let nonce = std::process::id().wrapping_mul(64) + cold.0.len() as u32 * 4 + k;
            let (cpu0, wall0) = (cpu_ms(), Instant::now());
            let pipeline = chart::compile_cold(&gpu.device, FORMAT, nonce);
            cold.0.push(wall0.elapsed().as_secs_f64() * 1e3);
            cold.1.push(cpu_ms() - cpu0);
            drop(pipeline);
        }
    }
    let row = |samples: &[(Vec<f64>, Vec<f64>)]| {
        samples
            .iter()
            .map(|(wall, cpu)| {
                serde_json::json!({
                    "wall_ms": round3(median(wall.clone())),
                    "cpu_ms": round3(median(cpu.clone())),
                })
            })
            .collect::<Vec<_>>()
    };
    let later = |samples: &[(Vec<f64>, Vec<f64>)], cpu: bool| {
        median(
            samples[1..]
                .iter()
                .flat_map(|(wall, c)| if cpu { c.clone() } else { wall.clone() })
                .collect(),
        )
    };
    let saved_cpu = later(&per, true) - later(&shared, true);
    let saved_wall = later(&per, false) - later(&shared, false);
    let out = serde_json::json!({
        "bench": "chart_bench",
        "rounds": rounds,
        "charts": ["forecast", "heatmap", "bar", "line"],
        "per_chart": row(&per),
        "shared": row(&shared),
        "later_chart_cpu_ms": {"per_chart": round3(later(&per, true)), "shared": round3(later(&shared, true))},
        "later_chart_wall_ms": {"per_chart": round3(later(&per, false)), "shared": round3(later(&shared, false))},
        "saved_per_chart_after_the_first": {"cpu_ms": round3(saved_cpu), "wall_ms": round3(saved_wall)},
        "cold_compile": {
            "samples": cold.0.len(),
            "wall_ms": round3(median(cold.0.clone())),
            "cpu_ms": round3(median(cold.1.clone())),
        },
        "pipelines_compiled": {
            "per_chart_device": per_compiled.iter().max(),
            "shared_device_for_four": shared_compiled.iter().max(),
        },
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
}
