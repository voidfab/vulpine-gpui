//! The voice line: a PCM WAV read to mono (a vulpine TTS render, never committed), or, without one, a synthetic line
//! of vowels made from the crate's formant table so the example runs anywhere.

use vulpine_gpui_music::vowel::Vowel;

pub struct Voice {
    pub samples: Vec<f32>,
    pub rate: u32,
    /// True when no WAV was given and the synthetic line stands in.
    pub synthetic: bool,
}

/// A RIFF WAV of 16- or 24-bit PCM or 32-bit float, any channel count, averaged to mono (vulpine-gpui-audio-io's reader).
pub fn read_wav(bytes: &[u8]) -> Result<Voice, String> {
    let wav = vulpine_gpui_audio_io::wav::decode(bytes).map_err(|e| e.to_string())?;
    Ok(Voice {
        samples: wav.mono(),
        rate: wav.sample_rate,
        synthetic: false,
    })
}

/// A stand-in line at 24 kHz: a glottal pulse train with a falling pitch through two-pole resonators that glide
/// along a run of the table's vowels, one syllable every 0.3 s.
pub fn synthetic_line() -> Voice {
    const RATE: u32 = 24_000;
    let fs = RATE as f64;
    let syllables = [
        Vowel::A,
        Vowel::E,
        Vowel::I,
        Vowel::O,
        Vowel::U,
        Vowel::A,
        Vowel::I,
        Vowel::O,
        Vowel::E,
        Vowel::A,
        Vowel::U,
        Vowel::O,
        Vowel::A,
        Vowel::I,
    ];
    let syl = 0.3f64;
    let n = (syllables.len() as f64 * syl * fs) as usize;
    let mut res = [(0.0f64, 0.0f64); 4];
    let mut phase = 0.0f64;
    let mut tilt = 0.0f64;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / fs;
        let k = ((t / syl) as usize).min(syllables.len() - 1);
        let next = (k + 1).min(syllables.len() - 1);
        let frac = (t / syl - k as f64) as f32;
        let f = syllables[k]
            .formants()
            .lerp(&syllables[next].formants(), (frac * 2.0 - 1.0).max(0.0));
        let f0 = 150.0 - 40.0 * t / (n as f64 / fs);
        phase += f0 / fs;
        let pulse = if phase >= 1.0 {
            phase -= 1.0;
            1.0
        } else {
            0.0
        };
        tilt = pulse + 0.9 * tilt;
        let mut x = tilt;
        for (j, (y1, y2)) in res.iter_mut().enumerate() {
            let r = (-std::f64::consts::PI * f.bw[j] as f64 / fs).exp();
            let c1 = 2.0 * r * (std::f64::consts::TAU * f.hz[j] as f64 / fs).cos();
            let y = (1.0 - r) * x + c1 * *y1 - r * r * *y2;
            *y2 = *y1;
            *y1 = y;
            x = y;
        }
        // each syllable swells and falls
        let env = (std::f64::consts::PI * (t / syl).fract()).sin().powf(0.6);
        out.push(x * env);
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-12);
    Voice {
        samples: out.iter().map(|v| (0.5 * v / peak) as f32).collect(),
        rate: RATE,
        synthetic: true,
    }
}

/// `x` from `from` Hz to `to` Hz by linear interpolation.
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    let step = from as f64 / to as f64;
    let n = (x.len() as f64 / step) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * step;
            let j = p as usize;
            let a = x.get(j).copied().unwrap_or(0.0);
            let b = x.get(j + 1).copied().unwrap_or(0.0);
            a + (b - a) * (p - j as f64) as f32
        })
        .collect()
}
