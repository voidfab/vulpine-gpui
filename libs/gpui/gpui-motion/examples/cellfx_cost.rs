//! What cellfx costs a frame, and the proof it asks nothing once settled.
//!
//! The dot-reveal tile's sequence (radial, spiral and diamond reveals behind a lit front, a shuffle and a sweep
//! between them, a wave's ping-pong) is applied to a 64 x 16 and a 160 x 48 grid at every 60 Hz frame time of its
//! run, each frame onto a fresh copy of the board (as `Board::revealed` does), and each apply is timed. Then the
//! real-clock part: a 60 Hz loop asks `Fx::wake` for the whole run and `--idle-seconds` past it, and counts the frames
//! asked after `settles_at` (must be 0).
//!
//!     cargo run --release --example cellfx_cost [-- --idle-seconds 2 --json]

use std::time::{Duration, Instant};

use vulpine_gpui_motion::cellfx::{Edge, Fx, Grid, Op, Spread};
use vulpine_gpui_motion::{Easing, Wake};

/// The showcase's dot-reveal sequence (`reveal_phases`).
fn sequence() -> Fx {
    let glint = |secs, shape| Fx::timed(secs, shape, Op::Glint { peak: 1.0 });
    Fx::Seq(vec![
        glint(1.2, Spread::radial()),
        Fx::hide(0.6, Spread::shuffle(0x5f0c_0de5).with_band(0.08)).delayed(0.5),
        glint(1.6, Spread::spiral()),
        Fx::hide(0.6, Spread::sweep(Edge::Right)).delayed(0.5),
        glint(1.2, Spread::diamond()),
        Fx::hide(0.9, Spread::wave())
            .eased(Easing::EaseIn)
            .ping_pong()
            .delayed(0.6),
    ])
}

struct Cost {
    cols: u16,
    rows: u16,
    frames: usize,
    median_us: f64,
    p95_us: f64,
    max_us: f64,
}

fn measure(fx: &Fx, grid: Grid, rounds: usize) -> Cost {
    let base: Vec<f32> = (0..grid.cells())
        .map(|i| if i % 3 == 0 { 1.0 } else { 0.1 })
        .collect();
    let frames = (fx.settles_at() * 60.0).ceil() as usize;
    let mut samples = Vec::with_capacity(frames * rounds);
    let mut sink = 0.0f32;
    for _ in 0..rounds {
        for k in 0..frames {
            let now = k as f64 / 60.0;
            let start = Instant::now();
            let mut levels = base.clone();
            fx.apply(now, &mut levels, grid);
            samples.push(start.elapsed().as_secs_f64() * 1e6);
            sink += levels[levels.len() / 2];
        }
    }
    std::hint::black_box(sink);
    samples.sort_by(f64::total_cmp);
    let at = |q: f64| samples[((samples.len() - 1) as f64 * q).round() as usize];
    Cost {
        cols: grid.cols,
        rows: grid.rows,
        frames,
        median_us: at(0.5),
        p95_us: at(0.95),
        max_us: *samples.last().unwrap_or(&0.0),
    }
}

fn main() {
    let mut idle_seconds = 2.0;
    let mut json = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--idle-seconds" => {
                idle_seconds = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .expect("--idle-seconds takes a number of seconds");
            }
            other => panic!("unknown argument {other}; use --idle-seconds N and --json"),
        }
    }
    let fx = sequence();
    let costs: Vec<Cost> = [Grid::square(64, 16), Grid::square(160, 48)]
        .into_iter()
        .map(|grid| measure(&fx, grid, 5))
        .collect();

    // The real clock: a 60 Hz host asks the effect each tick for its run and idle_seconds past it.
    let settle = fx.settles_at();
    let tick = Duration::from_secs_f64(1.0 / 60.0);
    let clock = Instant::now();
    let (mut frames_moving, mut frames_idle, mut ticks_idle) = (0u32, 0u32, 0u32);
    loop {
        let now = clock.elapsed().as_secs_f64();
        if now >= settle + idle_seconds {
            break;
        }
        let asked = fx.wake(now) == Wake::Frame;
        if now < settle {
            frames_moving += u32::from(asked);
        } else {
            ticks_idle += 1;
            frames_idle += u32::from(asked);
        }
        std::thread::sleep(tick);
    }
    let verdict = if frames_idle == 0 && frames_moving > 0 {
        "pass"
    } else {
        "FAIL"
    };
    if json {
        let rows: Vec<String> = costs
            .iter()
            .map(|c| {
                format!(
                    "{{\"grid\":\"{}x{}\",\"cells\":{},\"frames\":{},\"median_us\":{:.1},\"p95_us\":{:.1},\"max_us\":{:.1}}}",
                    c.cols,
                    c.rows,
                    usize::from(c.cols) * usize::from(c.rows),
                    c.frames,
                    c.median_us,
                    c.p95_us,
                    c.max_us
                )
            })
            .collect();
        println!(
            "{{\"settles_at_s\":{settle},\"cost\":[{}],\"frames_moving\":{frames_moving},\"idle_seconds\":{idle_seconds},\
\"ticks_idle\":{ticks_idle},\"frames_idle\":{frames_idle},\"verdict\":\"{verdict}\"}}",
            rows.join(",")
        );
    } else {
        for c in &costs {
            println!(
                "{} x {}: {} frames x 5 rounds, apply median {:.1} us, p95 {:.1} us, max {:.1} us",
                c.cols, c.rows, c.frames, c.median_us, c.p95_us, c.max_us
            );
        }
        println!(
            "settles at {settle} s; {frames_moving} frames while it ran; {ticks_idle} ticks over {idle_seconds} s after, {frames_idle} frames asked: {verdict}"
        );
    }
    if verdict != "pass" {
        std::process::exit(1);
    }
}
