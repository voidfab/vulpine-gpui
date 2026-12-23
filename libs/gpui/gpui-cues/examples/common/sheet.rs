//! What the ear-test examples share: a sound as a picture (its waveform over a log spectrogram, written as a PNG with
//! no image crate; where its energy sits against a band is `bands.rs`). Writes files only; nothing here plays a sound.

use std::fs;
use std::path::Path;

use vulpine_gpui_audio_io::loudness;

use super::bands::fft;

pub const WIDTH: usize = 640;
const WAVE_HEIGHT: usize = 120;
const SPECTRUM_HEIGHT: usize = 240;
const FRAME: usize = 2048;
const LOW_HZ: f64 = 50.0;
const HIGH_HZ: f64 = 16_000.0;
const FLOOR_DB: f64 = -110.0;
const CEILING_DB: f64 = -30.0;

pub type Rgb = [u8; 3];
const GROUND: Rgb = [11, 13, 18];
const WAVE: Rgb = [255, 214, 170];
const MARK: Rgb = [120, 200, 255];

/// A dB value on the floor-to-ceiling scale as a color: ground, through a deep plum and fox orange, to cream.
fn heat(db: f64) -> Rgb {
    let x = ((db - FLOOR_DB) / (CEILING_DB - FLOOR_DB)).clamp(0.0, 1.0);
    let stops: [(f64, Rgb); 4] = [
        (0.0, GROUND),
        (0.35, [74, 24, 74]),
        (0.7, [242, 106, 33]),
        (1.0, [255, 240, 214]),
    ];
    let i = stops
        .iter()
        .rposition(|(at, _)| *at <= x)
        .unwrap_or(0)
        .min(stops.len() - 2);
    let ((a, ca), (b, cb)) = (stops[i], stops[i + 1]);
    let f = (x - a) / (b - a);
    [0, 1, 2].map(|c| (f64::from(ca[c]) + (f64::from(cb[c]) - f64::from(ca[c])) * f).round() as u8)
}

/// The waveform (min and max per column) over the spectrogram (50 Hz to 16 kHz, log), on a `seconds`-long scale so
/// lengths compare. Each frequency in `marks` is drawn as a dotted line across the spectrogram (a band's edges).
pub fn picture(samples: &[f32], rate: u32, seconds: f64, marks: &[f64]) -> Vec<Rgb> {
    let height = WAVE_HEIGHT + SPECTRUM_HEIGHT;
    let mut pixels = vec![GROUND; WIDTH * height];
    let per_column = seconds * f64::from(rate) / WIDTH as f64;
    let peak = loudness::peak(samples).max(1e-6);
    let row_of = |hz: f64| {
        let up = (hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln();
        ((1.0 - up) * SPECTRUM_HEIGHT as f64 - 0.5).round() as usize
    };
    let mark_rows: Vec<usize> = marks
        .iter()
        .filter(|hz| (LOW_HZ..HIGH_HZ).contains(*hz))
        .map(|hz| row_of(*hz))
        .collect();
    for x in 0..WIDTH {
        let from = (x as f64 * per_column) as usize;
        let to = (((x + 1) as f64 * per_column) as usize).min(samples.len());
        let mid = WAVE_HEIGHT / 2;
        pixels[mid * WIDTH + x] = [40, 44, 56];
        if from < to {
            let (low, high) = samples[from..to]
                .iter()
                .fold((0f32, 0f32), |(low, high), v| (low.min(*v), high.max(*v)));
            let row = |v: f32| ((0.5 - f64::from(v / peak) * 0.45) * WAVE_HEIGHT as f64) as usize;
            for y in row(high)..=row(low).min(WAVE_HEIGHT - 1) {
                pixels[y * WIDTH + x] = WAVE;
            }
        }
        let centre = ((x as f64 + 0.5) * per_column) as usize;
        let spectrum = spectrum_at(samples, centre);
        for y in 0..SPECTRUM_HEIGHT {
            let up = 1.0 - (y as f64 + 0.5) / SPECTRUM_HEIGHT as f64;
            let hz = LOW_HZ * (HIGH_HZ / LOW_HZ).powf(up);
            let bin = (hz / f64::from(rate) * FRAME as f64).round() as usize;
            pixels[(WAVE_HEIGHT + y) * WIDTH + x] = heat(spectrum[bin.min(FRAME / 2)]);
        }
        if x % 4 < 2 {
            for row in &mark_rows {
                pixels[(WAVE_HEIGHT + row) * WIDTH + x] = MARK;
            }
        }
    }
    pixels
}

/// The magnitude spectrum in dBFS of a Hann-windowed frame centered at `centre`.
fn spectrum_at(samples: &[f32], centre: usize) -> Vec<f64> {
    let mut re = vec![0.0; FRAME];
    let mut im = vec![0.0; FRAME];
    let mut window_sum = 0.0;
    for (i, value) in re.iter_mut().enumerate() {
        let hann = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / FRAME as f64).cos();
        window_sum += hann;
        let at = (centre + i).checked_sub(FRAME / 2);
        *value = at
            .and_then(|at| samples.get(at))
            .map_or(0.0, |v| f64::from(*v))
            * hann;
    }
    fft(&mut re, &mut im);
    (0..=FRAME / 2)
        .map(|k| 20.0 * ((re[k].hypot(im[k]) * 2.0 / window_sum) + 1e-12).log10())
        .collect()
}

/// An RGB PNG `WIDTH` pixels wide with stored (uncompressed) deflate blocks: no image crate for a still.
pub fn write_png(path: &Path, pixels: &[Rgb]) -> std::io::Result<()> {
    let height = pixels.len() / WIDTH;
    let mut raw = Vec::with_capacity(height * (WIDTH * 3 + 1));
    for row in pixels.as_chunks::<WIDTH>().0 {
        raw.push(0);
        for pixel in row {
            raw.extend_from_slice(pixel);
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&(WIDTH as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [
        (b"IHDR", header.as_slice()),
        (b"IDAT", zlib.as_slice()),
        (b"IEND", &[][..]),
    ] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    }
    fs::write(path, png)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xedb8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
