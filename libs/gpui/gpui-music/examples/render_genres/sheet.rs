//! The contact sheet: per genre a label, the waveform (min/max per column) and a log-frequency spectrogram
//! (2048-point Hann frames, 30 Hz to 16 kHz, -90..0 dB).

use vulpine_gpui_music::analysis::fft;

use crate::genres::Song;
use crate::png::encode_rgb;

const W: usize = 1200;
const LABEL_H: usize = 26;
const WAVE_H: usize = 110;
const SPEC_H: usize = 220;
const GAP: usize = 12;
const BG: [u8; 3] = [14, 12, 20];
const ACCENT: [u8; 3] = [240, 128, 48];
const FRAME: usize = 2048;

struct Canvas {
    rgb: Vec<u8>,
    height: usize,
}

impl Canvas {
    fn set(&mut self, x: usize, y: usize, c: [u8; 3]) {
        if x < W && y < self.height {
            let i = (y * W + x) * 3;
            self.rgb[i..i + 3].copy_from_slice(&c);
        }
    }
}

/// 5×7 glyphs, one row per byte, bit 4 the left column.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'Y' => [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        '-' => [0, 0, 0, 0x1F, 0, 0, 0],
        _ => [0; 7],
    }
}

fn text(c: &mut Canvas, x0: usize, y0: usize, s: &str, color: [u8; 3]) {
    for (k, ch) in s.to_uppercase().chars().enumerate() {
        for (row, bits) in glyph(ch).iter().enumerate() {
            for col in 0..5 {
                if bits & (0x10 >> col) != 0 {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        c.set(x0 + k * 12 + col * 2 + dx, y0 + row * 2 + dy, color);
                    }
                }
            }
        }
    }
}

/// Black, violet, ember, gold, near white.
fn heat(t: f32) -> [u8; 3] {
    const STOPS: [(f32, [f32; 3]); 5] = [
        (0.0, [8.0, 6.0, 16.0]),
        (0.35, [90.0, 20.0, 110.0]),
        (0.65, [220.0, 80.0, 50.0]),
        (0.9, [250.0, 200.0, 80.0]),
        (1.0, [255.0, 250.0, 220.0]),
    ];
    let t = t.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if t <= b {
            let f = (t - a) / (b - a);
            return std::array::from_fn(|i| (ca[i] + (cb[i] - ca[i]) * f) as u8);
        }
    }
    [255, 250, 220]
}

fn waveform(c: &mut Canvas, x: &[f32], y0: usize) {
    let mid = y0 + WAVE_H / 2;
    for col in 0..W {
        let a = col * x.len() / W;
        let b = ((col + 1) * x.len() / W).max(a + 1).min(x.len());
        let (lo, hi) = x[a..b]
            .iter()
            .fold((0.0f32, 0.0f32), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        let half = (WAVE_H / 2 - 2) as f32;
        let top = mid as f32 - hi * half;
        let bottom = mid as f32 - lo * half;
        for y in top as usize..=bottom as usize {
            c.set(col, y, ACCENT);
        }
        c.set(col, mid, [70, 60, 80]);
    }
}

fn spectrogram(c: &mut Canvas, x: &[f32], rate: u32, y0: usize) {
    let window: Vec<f64> = (0..FRAME)
        .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / FRAME as f64).cos())
        .collect();
    let (lo, hi) = (30f64.ln(), 16_000f64.ln());
    let bins: Vec<usize> = (0..SPEC_H)
        .map(|row| {
            let f = (hi - (hi - lo) * row as f64 / (SPEC_H - 1) as f64).exp();
            ((f * FRAME as f64 / rate as f64).round() as usize).clamp(1, FRAME / 2 - 1)
        })
        .collect();
    for col in 0..W {
        let centre = col * x.len() / W;
        let start = centre.saturating_sub(FRAME / 2);
        let mut re: Vec<f64> = (0..FRAME)
            .map(|i| x.get(start + i).map_or(0.0, |v| *v as f64) * window[i])
            .collect();
        let mut im = vec![0.0; FRAME];
        fft(&mut re, &mut im);
        for (row, bin) in bins.iter().enumerate() {
            let mag = (re[*bin] * re[*bin] + im[*bin] * im[*bin]).sqrt() / (FRAME as f64 / 4.0);
            let db = 20.0 * mag.max(1e-9).log10();
            c.set(col, y0 + row, heat(((db + 90.0) / 90.0) as f32));
        }
    }
}

/// The PNG of every song's label, waveform and spectrogram, top to bottom.
pub fn contact_sheet(songs: &[Song], rate: u32) -> Vec<u8> {
    let row_h = LABEL_H + WAVE_H + SPEC_H + GAP;
    let height = row_h * songs.len();
    let mut c = Canvas {
        rgb: BG.repeat(W * height),
        height,
    };
    for (k, s) in songs.iter().enumerate() {
        let y0 = k * row_h;
        let secs = s.mix.frames() as f32 / rate as f32;
        text(
            &mut c,
            8,
            y0 + 6,
            &format!("{}  {} BPM  {:.1} S", s.name, s.bpm, secs),
            ACCENT,
        );
        let mono: Vec<f32> = s
            .mix
            .left
            .iter()
            .zip(&s.mix.right)
            .map(|(a, b)| (a + b) * 0.5)
            .collect();
        waveform(&mut c, &mono, y0 + LABEL_H);
        spectrogram(&mut c, &mono, rate, y0 + LABEL_H + WAVE_H);
    }
    encode_rgb(W as u32, height as u32, &c.rgb)
}
