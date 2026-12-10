//! The pitch panel under each clip's contact-sheet row: time across (the sheet's own mapping, the clip's length over
//! 1200 px), log frequency up, the C major / A minor notes as faint lines (A brighter), and per 5 ms frame the
//! input's pitch (grey), the note it was pulled to (orange) and the pitch measured on the result (cyan).

use crate::genres::Song;
use crate::png::encode_rgb;

pub const W: usize = 1200;
pub const H: usize = 200;
const BG: [u8; 3] = [14, 12, 20];
const GRID: [u8; 3] = [38, 34, 48];
const GRID_A: [u8; 3] = [70, 60, 84];
const INPUT: [u8; 3] = [150, 150, 160];
const TARGET: [u8; 3] = [240, 128, 48];
const MEASURED: [u8; 3] = [80, 220, 240];

/// The panel for `song`, a PNG.
pub fn pitch_panel(song: &Song, rate: u32) -> Vec<u8> {
    let mut rgb = BG.repeat(W * H);
    let secs = song.mix.frames() as f32 / rate as f32;
    let all: Vec<f32> = song
        .vocals
        .iter()
        .flat_map(|v| v.input_hz.iter().chain(&v.target_hz).chain(&v.measured_hz))
        .copied()
        .filter(|h| *h > 0.0)
        .collect();
    let (lo, hi) = if all.is_empty() {
        (80.0f32, 500.0f32)
    } else {
        let lo = all.iter().copied().fold(f32::MAX, f32::min) * 0.85;
        let hi = all.iter().copied().fold(0.0f32, f32::max) * 1.15;
        (lo, hi.max(lo * 1.5))
    };
    let y_of = |hz: f32| -> Option<usize> {
        let u = (hz / lo).ln() / (hi / lo).ln();
        (0.0..=1.0)
            .contains(&u)
            .then(|| ((1.0 - u) * (H - 1) as f32).round() as usize)
    };
    let mut set = |x: usize, y: usize, c: [u8; 3]| {
        if x < W && y < H {
            let i = (y * W + x) * 3;
            rgb[i..i + 3].copy_from_slice(&c);
        }
    };
    for midi in 24..108 {
        let pc = midi % 12;
        if ![0, 2, 4, 5, 7, 9, 11].contains(&pc) {
            continue;
        }
        let hz = 440.0 * 2f32.powf((midi as f32 - 69.0) / 12.0);
        if let Some(y) = y_of(hz) {
            for x in 0..W {
                set(x, y, if pc == 9 { GRID_A } else { GRID });
            }
        }
    }
    for v in &song.vocals {
        for (curve, colour, size) in [
            (&v.input_hz, INPUT, 1usize),
            (&v.target_hz, TARGET, 2),
            (&v.measured_hz, MEASURED, 1),
        ] {
            for (i, hz) in curve.iter().enumerate() {
                if *hz <= 0.0 {
                    continue;
                }
                let t = v.at_s + i as f32 * v.hop_s;
                let x = (t / secs * W as f32) as usize;
                if let Some(y) = y_of(*hz) {
                    for dx in 0..size {
                        for dy in 0..size {
                            set(x + dx, y + dy, colour);
                        }
                    }
                }
            }
        }
    }
    encode_rgb(W as u32, H as u32, &rgb)
}
