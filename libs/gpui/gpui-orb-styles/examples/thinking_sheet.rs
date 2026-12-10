//! The thinking orbs' still sheet, headless, on the CPU. Every state (a row, the official nine first, in
//! `ThinkingState::ALL` order) at 20, 32 and 64 logical pixels (the columns), drawn at upstream's still (`t = 0.6`) on
//! a dark and a light substrate, at 1x and 2x; then each state's motion at 32 px over eight clocks.
//!
//!     cargo run --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example thinking_sheet -- <out dir>
//!
//!     ... --example thinking_sheet -- --frames <size> <scale> <seconds> <dir>   (a video's frames)
//!
//! Writes `thinking-sheet-{dark,light}-{1x,2x}.png`, `thinking-motion-{dark,light}.png` and `thinking-sheet.txt` (the
//! row order). Nothing else: no GPU, no window.

use std::path::{Path, PathBuf};
use vulpine_gpui_orb_styles::thinking::raster::Canvas;
use vulpine_gpui_orb_styles::thinking::{
    draw, frame_interval, Linework, Substrate, ThinkingOrb, ThinkingState, FRAMES_PER_SECOND,
    STILL_CLOCK,
};

const SIZES: [f32; 3] = [20.0, 32.0, 64.0];
const GAP: f32 = 12.0;
const DARK_BG: f32 = 0.07;
const LIGHT_BG: f32 = 0.96;
const MOTION: [f32; 8] = [0.0, 0.35, 0.7, 1.05, 1.4, 1.75, 2.1, 2.45];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, size, scale, seconds, dir] = args.as_slice()
        && flag == "--frames"
    {
        let num = |s: &str| s.parse::<f32>().expect("a number");
        frames(num(size), num(scale), num(seconds), Path::new(dir));
        return;
    }
    let out = PathBuf::from(
        args.first()
            .cloned()
            .unwrap_or_else(|| "thinking-sheet".into()),
    );
    std::fs::create_dir_all(&out).expect("the out dir");
    let mut frame = Linework::new();
    for (substrate, bg, name) in [
        (Substrate::Dark, DARK_BG, "dark"),
        (Substrate::Light, LIGHT_BG, "light"),
    ] {
        for scale in [1.0_f32, 2.0] {
            let cell: f32 = SIZES.iter().map(|s| s + GAP).sum::<f32>() + GAP;
            let row = 64.0 + GAP;
            let (w, h) = (
                (cell * scale) as usize,
                ((GAP + row * ThinkingState::ALL.len() as f32) * scale) as usize,
            );
            let mut canvas = Canvas::new(w, h);
            canvas.fill(0, 0, w, h, bg);
            for (i, state) in ThinkingState::ALL.iter().enumerate() {
                let mut x = GAP;
                for size in SIZES {
                    draw(*state, size, STILL_CLOCK, scale, &mut frame);
                    let y = GAP + i as f32 * row + (64.0 - size) / 2.0;
                    canvas.draw(&frame, substrate, x * scale, y * scale, scale);
                    x += size + GAP;
                }
            }
            write_png(
                &out.join(format!("thinking-sheet-{name}-{}x.png", scale as u32)),
                &canvas,
            );
        }
        let size = 32.0;
        let scale = 2.0;
        let (w, h) = (
            ((GAP + (size + GAP) * MOTION.len() as f32) * scale) as usize,
            ((GAP + (size + GAP) * ThinkingState::ALL.len() as f32) * scale) as usize,
        );
        let mut canvas = Canvas::new(w, h);
        canvas.fill(0, 0, w, h, bg);
        for (i, state) in ThinkingState::ALL.iter().enumerate() {
            for (j, clock) in MOTION.iter().enumerate() {
                draw(*state, size, *clock, scale, &mut frame);
                let (x, y) = (GAP + j as f32 * (size + GAP), GAP + i as f32 * (size + GAP));
                canvas.draw(&frame, substrate, x * scale, y * scale, scale);
            }
        }
        write_png(&out.join(format!("thinking-motion-{name}.png")), &canvas);
    }
    let rows: Vec<String> = ThinkingState::ALL
        .iter()
        .enumerate()
        .map(|(i, s)| {
            format!(
                "{:2} {:10} {}{}",
                i + 1,
                s.name(),
                s.label(),
                if s.is_official() {
                    ""
                } else {
                    "  (fork extra)"
                }
            )
        })
        .collect();
    std::fs::write(out.join("thinking-sheet.txt"), rows.join("\n") + "\n").expect("the row list");
    println!("{}", out.display());
}

/// `--frames <size> <scale> <seconds> <dir>`: every state in a grid of six, moving, on the dark substrate, one PNG a
/// frame at 30 fps (`frame-0000.png`, ...), for a video (ffmpeg).
fn frames(size: f32, scale: f32, seconds: f32, dir: &Path) {
    std::fs::create_dir_all(dir).expect("the frames dir");
    let cols = 6;
    let rows = ThinkingState::ALL.len().div_ceil(cols);
    let pitch = size + GAP;
    let even = |v: f32| ((v * scale) as usize + 1) & !1;
    let (w, h) = (
        even(GAP + pitch * cols as f32),
        even(GAP + pitch * rows as f32),
    );
    let mut orbs: Vec<ThinkingOrb> = ThinkingState::ALL
        .iter()
        .map(|s| {
            let mut orb = ThinkingOrb::new(size);
            orb.set_state(Some(*s));
            orb
        })
        .collect();
    for n in 0..(seconds * FRAMES_PER_SECOND) as usize {
        let mut canvas = Canvas::new(w, h);
        canvas.fill(0, 0, w, h, DARK_BG);
        for (i, orb) in orbs.iter_mut().enumerate() {
            orb.tick(if n == 0 { 0.0 } else { frame_interval() }, scale);
            let (x, y) = (
                GAP + (i % cols) as f32 * pitch,
                GAP + (i / cols) as f32 * pitch,
            );
            canvas.draw(orb.frame(), Substrate::Dark, x * scale, y * scale, scale);
        }
        write_png(&dir.join(format!("frame-{n:04}.png")), &canvas);
    }
}

/// A PNG of the canvas (the library's own writer).
fn write_png(path: &Path, canvas: &Canvas) {
    std::fs::write(path, canvas.png()).expect("the png");
}
