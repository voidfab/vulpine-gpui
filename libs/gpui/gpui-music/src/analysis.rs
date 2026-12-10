//! Measurements the tests and the renders are judged by: the Schroeder RT60 fit, a radix-2 FFT, the spectral centroid
//! and the golden hash. Loudness (BS.1770-4 integrated LUFS) and the peak are vulpine-gpui-audio-io's `loudness`
//! module, the meter vulpine-gpui-music shares with vulpine-gpui-cues.

/// FNV-1a over the samples' bits: the golden hash of a render (exact samples, so any change moves it).
pub fn fnv1a(x: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for v in x {
        for b in v.to_bits().to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// RT60 from an impulse response by Schroeder's backward integration, fitted over -5..-35 dB (T30) and extended to
/// 60 dB. None when the response does not fall 35 dB.
pub fn rt60_schroeder(ir: &[f32], rate: u32) -> Option<f32> {
    let mut edc = vec![0.0f64; ir.len()];
    let mut acc = 0.0;
    for i in (0..ir.len()).rev() {
        acc += (ir[i] as f64) * (ir[i] as f64);
        edc[i] = acc;
    }
    let total = *edc.first()?;
    if total <= 0.0 {
        return None;
    }
    let pts: Vec<(f64, f64)> = edc
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let db = 10.0 * (e / total).log10();
            (-35.0..=-5.0)
                .contains(&db)
                .then_some((i as f64 / rate as f64, db))
        })
        .collect();
    if pts.len() < 10 {
        return None;
    }
    let n = pts.len() as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
    let (mx, my) = (sx / n, sy / n);
    let (num, den) = pts.iter().fold((0.0, 0.0), |(a, b), (x, y)| {
        (a + (x - mx) * (y - my), b + (x - mx) * (x - mx))
    });
    let slope = num / den;
    (slope < 0.0).then(|| (-60.0 / slope) as f32)
}

/// An in-place radix-2 FFT; `re.len()` must be a power of two.
pub fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// The power-weighted mean frequency of `x` (Hann-windowed, zero-padded to a power of two).
pub fn spectral_centroid(x: &[f32], rate: u32) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    let n = x.len().next_power_of_two();
    let mut re = vec![0.0f64; n];
    let mut im = vec![0.0f64; n];
    let m = x.len() as f64;
    for (i, v) in x.iter().enumerate() {
        re[i] = *v as f64 * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / m).cos());
    }
    fft(&mut re, &mut im);
    let (mut num, mut den) = (0.0, 0.0);
    for k in 1..n / 2 {
        let p = re[k] * re[k] + im[k] * im[k];
        num += p * k as f64 * rate as f64 / n as f64;
        den += p;
    }
    if den > 0.0 {
        (num / den) as f32
    } else {
        0.0
    }
}
