//! The lens flare's stills, reel and bake cost, on the CPU:
//!
//!     cargo run --release --features passes --manifest-path libs/gpui/gpui-looks/Cargo.toml --example flare_bake -- DIR
//!
//! For each catalog prescription (`passes::flare::LENSES`): its flare for a source 3 degrees up and 5 across, 256 px at
//! 64 x 64 pupil samples, as `DIR/flare-<lens>.png`; then the six-element Sonnar's flare as the source sweeps across
//! the field (90 frames, `DIR/reel/frame-%05d.png`); one JSON line per lens with the bake's milliseconds
//! (`DIR/flare-cost.jsonl`). A bake runs once per source position, never per frame.
//!
//! `DIR/flare-live-cost.jsonl` holds, per lens, the median of nine bakes each way: the default bake on one thread and
//! banded on eight, and the two qualities a light that follows a hand is baked at (`live::Quality::COARSE` while it
//! moves, `FINE` at rest, both mesh bakes); `DIR/flare-<lens>-fine.png` is the fine bake and `DIR/flare-<lens>-hex.png`
//! the same through a six-blade iris stopped down to 0.45.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use vulpine_gpui_looks::passes::flare::live::Quality;
use vulpine_gpui_looks::passes::flare::mesh::bake_mesh;
use vulpine_gpui_looks::passes::flare::{bake, bake_banded, BakeOptions, Iris, Lens, LENSES};

/// The median of nine runs of `f`, milliseconds.
fn median_ms(mut f: impl FnMut()) -> f64 {
    let mut ms: Vec<f64> = (0..9)
        .map(|_| {
            let started = Instant::now();
            f();
            started.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    ms[ms.len() / 2]
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// An RGBA picture as a PNG: unfiltered rows in stored (uncompressed) deflate blocks.
fn png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for row in rgba.chunks(width as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

/// Exposure for a still: the 99th percentile of the lit channels near 1 after the curve, so the ghosts read beside
/// the bright core.
fn exposure(rgba: &[u16]) -> f32 {
    let mut lit: Vec<f32> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            p[..3]
                .iter()
                .map(|v| vulpine_gpui_looks::passes::flare::f16_to_f32(*v))
        })
        .filter(|v| *v > 0.0)
        .collect();
    if lit.is_empty() {
        return 1.0;
    }
    lit.sort_by(f32::total_cmp);
    let p99 = lit[(lit.len() - 1) * 99 / 100];
    if p99 > 0.0 {
        1.5 / p99
    } else {
        1.0
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(std::env::args().nth(1).ok_or("usage: flare_bake DIR")?);
    let reel = out.join("reel");
    fs::create_dir_all(&reel)?;
    let px = 256;
    let mut costs = String::new();
    for (id, text) in LENSES {
        let lens = Lens::parse(text)?;
        let started = Instant::now();
        let sprite = bake(&lens, [5_f32.to_radians(), 3_f32.to_radians()], px)?;
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        fs::write(
            out.join(format!("flare-{id}.png")),
            png(px, px, &sprite.to_rgba8(exposure(&sprite.rgba))),
        )?;
        let line = format!(
            "{{\"lens\":\"{id}\",\"surfaces\":{},\"ghost_pairs\":{},\"pupil\":64,\"px\":{px},\"bake_ms\":{ms:.1}}}\n",
            lens.surfaces.len(),
            lens.pairs().len()
        );
        print!("{line}");
        costs.push_str(&line);
    }
    fs::write(out.join("flare-cost.jsonl"), &costs)?;
    // What a light that follows a hand costs a bake, off the caller's thread
    let mut live = String::new();
    let dir = [5_f32.to_radians(), 3_f32.to_radians()];
    for (id, text) in LENSES {
        let lens = Lens::parse(text)?;
        let default = BakeOptions::default();
        let serial = median_ms(|| drop(bake(&lens, dir, px)));
        let banded = median_ms(|| drop(bake_banded(&lens, dir, px, default)));
        let (c, f) = (Quality::COARSE, Quality::FINE);
        let coarse = median_ms(|| drop(bake_mesh(&lens, dir, c.px, c.opts)));
        let fine = median_ms(|| drop(bake_mesh(&lens, dir, f.px, f.opts)));
        let sprite = bake_mesh(&lens, dir, f.px, f.opts)?;
        let hex = f.with_iris(Iris {
            blades: 6,
            open: 0.45,
            turn: 0.2,
        });
        let stopped = bake_mesh(&lens, dir, hex.px, hex.opts)?;
        fs::write(
            out.join(format!("flare-{id}-hex.png")),
            png(hex.px, hex.px, &stopped.to_rgba8(exposure(&stopped.rgba))),
        )?;
        fs::write(
            out.join(format!("flare-{id}-fine.png")),
            png(f.px, f.px, &sprite.to_rgba8(exposure(&sprite.rgba))),
        )?;
        let line = format!(
            "{{\"lens\":\"{id}\",\"default_one_thread_ms\":{serial:.1},\"default_banded_ms\":{banded:.1},\"coarse_px\":{},\"coarse_grid\":{},\"coarse_ms\":{coarse:.1},\"fine_px\":{},\"fine_grid\":{},\"fine_ms\":{fine:.1}}}\n",
            c.px, c.opts.grid, f.px, f.opts.grid
        );
        print!("{line}");
        live.push_str(&line);
    }
    fs::write(out.join("flare-live-cost.jsonl"), &live)?;
    // the reel: the Sonnar's ghosts as the source sweeps from left to right, one bake per position
    let sonnar = Lens::parse(LENSES[1].1)?;
    let frames = 90;
    let first = bake(&sonnar, [-8_f32.to_radians(), 2_f32.to_radians()], px)?;
    let gain = exposure(&first.rgba);
    for f in 0..frames {
        let across = -8.0 + 16.0 * f as f32 / (frames - 1) as f32;
        let sprite = bake(&sonnar, [across.to_radians(), 2_f32.to_radians()], px)?;
        fs::write(
            reel.join(format!("frame-{f:05}.png")),
            png(px, px, &sprite.to_rgba8(gain)),
        )?;
    }
    println!("reel: {frames} frames, {px} px");
    Ok(())
}
