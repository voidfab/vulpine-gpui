//! The generating card's CPU a frame, the field once per cell and the reveal, at a chat card's sizes up to a 4K pane
//! (the cell cap holds the count), for each preset: loading (the field) and resolving (the field, the mask and the
//! drop-out); and the arrival of a 40-megapixel picture (its copy and palette), against a walk of every source pixel
//! (the arrival before the review's strided sampling). Release build:
//! `cargo run --release --example generating_cost --features generating --manifest-path libs/gpui/gpui-looks/Cargo.toml`.

use std::time::Instant;

use vulpine_gpui_looks::generating::palette::ChannelOrder;
use vulpine_gpui_looks::generating::presets::{chromium_flow, gradient_sweep, nebula, Polarity};
use vulpine_gpui_looks::generating::Card;

/// The arrival before the review: a box filter that reads every source pixel (the old downsample's loop).
fn full_walk(bytes: &[u8], width: usize, height: usize, cols: usize, rows: usize) -> Vec<[u8; 4]> {
    let mut out = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        let (y0, y1) = (
            r * height / rows,
            ((r + 1) * height / rows).max(r * height / rows + 1),
        );
        for c in 0..cols {
            let (x0, x1) = (
                c * width / cols,
                ((c + 1) * width / cols).max(c * width / cols + 1),
            );
            let mut acc = [0u64; 4];
            let mut n = 0u64;
            for y in y0..y1.min(height) {
                for x in x0..x1.min(width) {
                    let i = (y * width + x) * 4;
                    for k in 0..4 {
                        acc[k] += u64::from(bytes[i + k]);
                    }
                    n += 1;
                }
            }
            out.push(acc.map(|a| (a / n.max(1)) as u8));
        }
    }
    out
}

fn main() {
    let picture: Vec<u8> = (0..640 * 400)
        .flat_map(|i| [(i % 640 / 3) as u8, (i / 640 / 2) as u8, 90, 255])
        .collect();
    println!("preset,size,cells,loading_ms,resolving_ms");
    for params in [
        chromium_flow(Polarity::Dark),
        nebula(Polarity::Dark),
        gradient_sweep(Polarity::Dark),
    ] {
        for (w, h) in [
            (320.0f32, 200.0f32),
            (440.0, 280.0),
            (640.0, 400.0),
            (1600.0, 1000.0),
            (3840.0, 2160.0),
        ] {
            let mut card = Card::new(params.clone(), 9, 0.0);
            let frames = 60;
            let t0 = Instant::now();
            let mut cells = 0;
            for n in 0..frames {
                cells = card.frame(n as f64 / 10.0, w, h).cells.len();
            }
            let loading = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
            card.arrive(6.0, &picture, 640, 400, ChannelOrder::Rgba);
            let t1 = Instant::now();
            for n in 0..frames {
                let _ = card.frame(6.0 + n as f64 / 30.0, w, h);
            }
            let resolving = t1.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
            println!(
                "{},{}x{},{cells},{loading:.3},{resolving:.3}",
                params.effect.name(),
                w,
                h
            );
        }
    }
    // a 40-megapixel picture arriving: the card's copy and palette now, and a walk of every pixel (before)
    let (bw, bh) = (8000usize, 5000usize);
    let big: Vec<u8> = (0..bw * bh)
        .flat_map(|i| [(i % bw / 32) as u8, (i / bw / 20) as u8, 120, 255])
        .collect();
    let mut card = Card::new(chromium_flow(Polarity::Dark), 9, 0.0);
    let t = Instant::now();
    card.arrive(1.0, &big, bw, bh, ChannelOrder::BgraPremultiplied);
    let now_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let walked = full_walk(&big, bw, bh, 160, 100);
    let before_ms = t.elapsed().as_secs_f64() * 1000.0;
    println!(
        "arrival,{bw}x{bh},strided_ms,{now_ms:.3},full_walk_ms,{before_ms:.3},{}",
        walked.len()
    );
}
