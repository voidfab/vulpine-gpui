//! Where a sound's energy sits against a band (how much of it lands where a voice talks), and the plain FFT the
//! examples and the direction tests share. Reads samples only; nothing here plays a sound.

/// The shortest FFT a sound is measured over, so a short sound still gets a fine frequency grid.
const MIN_FFT: usize = 2048;

/// Where a sound's energy sits: the shares below, inside and above a band, its spectral centroid, and the
/// frequencies under which 10 % and 90 % of its energy lie.
#[derive(Clone, Copy, Debug)]
pub struct Bands {
    pub below: f64,
    pub inside: f64,
    pub above: f64,
    pub centroid: f64,
    pub low: f64,
    pub high: f64,
}

/// The whole sound's power spectrum, split at `band`'s edges.
pub fn bands(samples: &[f32], rate: u32, band: (f64, f64)) -> Bands {
    let n = samples.len().next_power_of_two().max(MIN_FFT);
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    for (value, sample) in re.iter_mut().zip(samples) {
        *value = f64::from(*sample);
    }
    fft(&mut re, &mut im);
    let hz = |k: usize| k as f64 * f64::from(rate) / n as f64;
    let power: Vec<f64> = (0..=n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
    let total: f64 = power.iter().sum::<f64>().max(1e-30);
    let (mut below, mut inside, mut above, mut moment) = (0.0, 0.0, 0.0, 0.0);
    for (k, p) in power.iter().enumerate() {
        let f = hz(k);
        if f < band.0 {
            below += p;
        } else if f <= band.1 {
            inside += p;
        } else {
            above += p;
        }
        moment += f * p;
    }
    let under = |share: f64| {
        let mut sum = 0.0;
        for (k, p) in power.iter().enumerate() {
            sum += p;
            if sum >= share * total {
                return hz(k);
            }
        }
        hz(n / 2)
    };
    Bands {
        below: below / total,
        inside: inside / total,
        above: above / total,
        centroid: moment / total,
        low: under(0.1),
        high: under(0.9),
    }
}

pub fn fft(re: &mut [f64], im: &mut [f64]) {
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
