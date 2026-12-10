//! Stills of the dot-reveal tile's board, drawn headless by the dot-matrix pass and written as PNG: the board half way
//! through a radial, a spiral and a diamond reveal, and a six-frame contact sheet of the tile's whole sequence. It also
//! proves the board rests: once the sequence has settled the pass answers `Wake::Idle`.
//!
//!     cargo run --release --features passes --example cellfx_stills -- --out <dir>
//!
//! The board and the sequence mirror the showcase's `dot-reveal` tile.

use std::io::Write;

use vulpine_gpui_looks::passes::dotmatrix::{
    board, Board, Dot, DotColors, DotMatrix, Layout, Panel,
};
use vulpine_gpui_looks::passes::{Gpu, Wake, FORMAT};
use vulpine_gpui_motion::cellfx::{Edge, Fx, Op, Spread};
use vulpine_gpui_motion::Easing;
use vulpine_gpui_surface::offscreen::{render, Picture};

const SCALE: f32 = 2.0;
const MARGIN: f32 = 24.0;
const PITCH: f32 = 9.0;
const COLS: u16 = 96;
const ROWS: u16 = 20;

fn phases() -> Vec<(&'static str, Fx)> {
    let glint = |secs, shape| Fx::timed(secs, shape, Op::Glint { peak: 1.0 });
    vec![
        ("RADIAL", glint(1.2, Spread::radial())),
        (
            "RADIAL",
            Fx::hide(0.6, Spread::shuffle(0x5f0c_0de5).with_band(0.08)).delayed(0.5),
        ),
        ("SPIRAL", glint(1.6, Spread::spiral())),
        (
            "SPIRAL",
            Fx::hide(0.6, Spread::sweep(Edge::Right)).delayed(0.5),
        ),
        ("DIAMOND", glint(1.2, Spread::diamond())),
        (
            "PING PONG",
            Fx::hide(0.9, Spread::wave())
                .eased(Easing::EaseIn)
                .ping_pong()
                .delayed(0.6),
        ),
    ]
}

fn phase(t: f64) -> &'static str {
    let mut end = 0.0;
    let all = phases();
    for (word, fx) in &all {
        end += fx.settles_at();
        if t < end {
            return word;
        }
    }
    all.last().map_or("", |(w, _)| w)
}

fn marquee() -> Board {
    board::marquee("VULPINE", 2, COLS, ROWS, 0.1)
}

/// The tile's two boards: the line as shown, and the phase's word below it.
fn layout(shown: Board, word: &str) -> Layout {
    let below = MARGIN + f32::from(ROWS) * PITCH + 24.0;
    Layout {
        panels: vec![
            Panel::new(shown, [MARGIN, MARGIN], PITCH, DotColors::signal()),
            Panel::new(board::text(word), [MARGIN, below], 3.0, DotColors::amber())
                .shaped(Dot::Square),
        ],
        ..Layout::default()
    }
}

fn size() -> (u32, u32) {
    let w = 2.0 * MARGIN + f32::from(COLS) * PITCH;
    let h = MARGIN + f32::from(ROWS) * PITCH + 24.0 + 21.0 + MARGIN;
    ((w * SCALE) as u32, (h * SCALE) as u32)
}

fn draw(gpu: &Gpu, layout: Layout) -> Picture {
    let mut scene = DotMatrix::new(gpu, FORMAT);
    scene.set(layout);
    render(gpu, &mut scene, size(), SCALE, 0.0).expect("drawn")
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

fn save(dir: &std::path::Path, name: &str, p: &Picture) {
    let path = dir.join(name);
    let mut f = std::fs::File::create(&path).expect("a still file");
    f.write_all(&png(p.width, p.height, &p.rgba))
        .expect("written");
    println!("{}", path.display());
}

/// Six pictures in a 2 x 3 sheet with a 16 px gutter.
fn sheet(frames: &[Picture]) -> Picture {
    let (w, h) = (frames[0].width, frames[0].height);
    let gutter = 16;
    let (sw, sh) = (2 * w + 3 * gutter, 3 * h + 4 * gutter);
    let mut rgba = vec![0u8; (sw * sh * 4) as usize];
    for px in rgba.chunks_mut(4) {
        px.copy_from_slice(&[12, 14, 20, 255]);
    }
    for (i, f) in frames.iter().enumerate() {
        let (ox, oy) = (
            gutter + (i as u32 % 2) * (w + gutter),
            gutter + (i as u32 / 2) * (h + gutter),
        );
        for y in 0..h {
            let src = (y * w * 4) as usize;
            let dst = (((oy + y) * sw + ox) * 4) as usize;
            rgba[dst..dst + (w * 4) as usize].copy_from_slice(&f.rgba[src..src + (w * 4) as usize]);
        }
    }
    Picture {
        width: sw,
        height: sh,
        rgba,
        wake: Wake::Idle,
    }
}

fn main() {
    let mut out = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = args.next().map(std::path::PathBuf::from),
            other => panic!("unknown argument {other}; use --out DIR"),
        }
    }
    let dir = out.expect("--out DIR");
    std::fs::create_dir_all(&dir).expect("the stills folder");
    let gpu = Gpu::headless().expect("a Metal device");
    let full = marquee();

    // Each shape half way through its own one-second reveal (eased in and out: half the order lit).
    for (name, shape) in [
        ("radial", Spread::radial()),
        ("spiral", Spread::spiral()),
        ("diamond", Spread::diamond()),
    ] {
        let fx = Fx::timed(1.0, shape, Op::Glint { peak: 1.0 });
        let p = draw(&gpu, layout(full.revealed(&fx, 0.5), &name.to_uppercase()));
        save(&dir, &format!("cellfx-board-mid-{name}.png"), &p);
    }

    // The tile's sequence: six moments.
    let seq = Fx::Seq(phases().into_iter().map(|(_, fx)| fx).collect());
    let moments = [0.6, 1.95, 3.1, 4.45, 5.5, 7.55];
    let frames: Vec<Picture> = moments
        .iter()
        .map(|t| draw(&gpu, layout(full.revealed(&seq, *t), phase(*t))))
        .collect();
    save(&dir, "cellfx-sequence-contact-sheet.png", &sheet(&frames));

    // At rest: the settled board, drawn twice, answers Idle (no frame asked).
    let settle = seq.settles_at();
    let mut scene = DotMatrix::new(&gpu, FORMAT);
    scene.set(layout(full.revealed(&seq, settle), phase(settle)));
    let first = render(&gpu, &mut scene, size(), SCALE, settle).expect("drawn");
    scene.set(layout(
        full.revealed(&seq, settle + 1.0),
        phase(settle + 1.0),
    ));
    let later = render(&gpu, &mut scene, size(), SCALE, settle + 1.0).expect("drawn");
    println!(
        "settles_at {settle} s; at rest the pass answers {:?} then {:?}; the settled board equals the line: {}",
        first.wake,
        later.wake,
        full.revealed(&seq, settle) == full
    );
    if later.wake != Wake::Idle || full.revealed(&seq, settle) != full {
        std::process::exit(1);
    }
}
