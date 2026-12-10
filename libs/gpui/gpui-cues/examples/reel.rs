//! The ear test: every cue of the default palette and the bubble theme at three emphases, rendered to files for a
//! person's ears. Nothing here plays a sound.
//!
//!     cargo run --release --manifest-path libs/gpui/gpui-cues/Cargo.toml --example reel -- <out dir>
//!
//! Writes, under <out dir>:
//! - `wav/<theme>/<nn>-<cue>-<emphasis>.wav`: one play each, exact (no strike), 48 kHz 16-bit stereo;
//! - `reel.wav`: all of them in order, each followed by 600 ms of silence (a second between themes), and
//!   `reel-index.txt` beside it: when each sound starts, with no spoken word in the reel;
//! - `sheet-<theme>/<nn>-<cue>.png`: each cue at normal emphasis as a waveform over a spectrogram (50 Hz to 16 kHz,
//!   log), on one 1.8 s time scale so lengths compare.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_audio_io::wav::{self, BitDepth};
use vulpine_gpui_cues::{Cue, Emphasis, Play, Renderer, SoundTheme, LEVEL_WINDOW_SECONDS};

const RATE: u32 = 48_000;
const THEMES: [&str; 2] = ["default", "bubble"];
const GAP_SECONDS: f64 = 0.6;
const THEME_GAP_SECONDS: f64 = 1.0;

const WIDTH: usize = 640;
const WAVE_HEIGHT: usize = 120;
const SPECTRUM_HEIGHT: usize = 240;
const SHEET_SECONDS: f64 = 1.8;
const FRAME: usize = 2048;
const LOW_HZ: f64 = 50.0;
const HIGH_HZ: f64 = 16_000.0;
const FLOOR_DB: f64 = -110.0;
const CEILING_DB: f64 = -30.0;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "gpui-cues-reel".into()),
    );
    let renderer = Renderer::new(RATE);
    let mut reel: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    let mut index = String::from(
        "vulpine-gpui-cues ear-test reel: 48 kHz 16-bit stereo, each sound followed by 600 ms of silence, one second between \
         themes. Exact plays (no per-play strike). Start time, theme, cue, emphasis, length, K-weighted level.\n\n",
    );
    for (t, name) in THEMES.iter().enumerate() {
        let theme = SoundTheme::builtin(name).ok_or("a built-in theme")?;
        if t > 0 {
            silence(&mut reel, THEME_GAP_SECONDS);
        }
        let folder = out.join("wav").join(name);
        fs::create_dir_all(&folder)?;
        for (n, cue) in Cue::ALL.into_iter().enumerate() {
            for emphasis in Emphasis::ALL {
                let [left, right] =
                    renderer.render_stereo(&theme, cue, &Play::new(emphasis).exact());
                let file = folder.join(format!("{:02}-{cue}-{emphasis}.wav", n + 1));
                fs::write(&file, wav::encode(&[&left, &right], RATE, BitDepth::Pcm16))?;
                let start = reel[0].len() as f64 / f64::from(RATE);
                writeln!(
                    index,
                    "{}  {name:<8} {cue:<10} {emphasis:<7} {:.3} s  {:6.1} LUFS",
                    clock(start),
                    left.len() as f64 / f64::from(RATE),
                    loudness::loudest(&left, RATE, LEVEL_WINDOW_SECONDS),
                )?;
                reel[0].extend_from_slice(&left);
                reel[1].extend_from_slice(&right);
                silence(&mut reel, GAP_SECONDS);
            }
            let sheet = out.join(format!("sheet-{name}"));
            fs::create_dir_all(&sheet)?;
            let mono = renderer.render(&theme, cue, &Play::new(Emphasis::Normal).exact());
            write_png(
                &sheet.join(format!("{:02}-{cue}.png", n + 1)),
                &picture(&mono),
            )?;
        }
    }
    fs::write(
        out.join("reel.wav"),
        wav::encode(&[&reel[0], &reel[1]], RATE, BitDepth::Pcm16),
    )?;
    fs::write(out.join("reel-index.txt"), index)?;
    println!(
        "wrote {} cues x {} emphases x {} themes and a {:.1} s reel to {}",
        Cue::ALL.len(),
        Emphasis::ALL.len(),
        THEMES.len(),
        reel[0].len() as f64 / f64::from(RATE),
        out.display()
    );
    Ok(())
}

fn silence(reel: &mut [Vec<f32>; 2], seconds: f64) {
    let samples = (seconds * f64::from(RATE)).round() as usize;
    for channel in reel {
        channel.resize(channel.len() + samples, 0.0);
    }
}

fn clock(seconds: f64) -> String {
    let millis = (seconds * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}.{:03}",
        millis / 60_000,
        (millis / 1000) % 60,
        millis % 1000
    )
}

type Rgb = [u8; 3];
const GROUND: Rgb = [11, 13, 18];
const WAVE: Rgb = [255, 214, 170];

/// A dB value on the floor-to-ceiling scale as a colour: ground, through a deep plum and fox orange, to cream.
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

/// The waveform (min and max per column) over the spectrogram, one 1.8 s scale.
fn picture(samples: &[f32]) -> Vec<Rgb> {
    let height = WAVE_HEIGHT + SPECTRUM_HEIGHT;
    let mut pixels = vec![GROUND; WIDTH * height];
    let per_column = SHEET_SECONDS * f64::from(RATE) / WIDTH as f64;
    let peak = loudness::peak(samples).max(1e-6);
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
            let bin = (hz / f64::from(RATE) * FRAME as f64).round() as usize;
            pixels[(WAVE_HEIGHT + y) * WIDTH + x] = heat(spectrum[bin.min(FRAME / 2)]);
        }
    }
    pixels
}

/// The magnitude spectrum in dBFS of a Hann-windowed frame centred at `centre`.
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

fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * std::f64::consts::PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (angle * k as f64).sin_cos();
                let (u, v) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[v] * c - im[v] * s, re[v] * s + im[v] * c);
                re[v] = re[u] - tr;
                im[v] = im[u] - ti;
                re[u] += tr;
                im[u] += ti;
            }
        }
        len <<= 1;
    }
}

/// An RGB PNG with stored (uncompressed) deflate blocks: no image crate for a still.
fn write_png(path: &Path, pixels: &[Rgb]) -> std::io::Result<()> {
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
