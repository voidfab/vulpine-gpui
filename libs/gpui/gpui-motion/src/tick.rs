//! An exact frame clock: a frame period held as a rational number of seconds, so the frame index at a time is
//! integer arithmetic and never drifts. A period cut to whole milliseconds (24 fps as 41 ms, not 41.67) runs
//! 1.6 % fast, and a looping clip drifts a frame every 2.5 s; here 24 fps at 1000 s is frame 24000, exactly.
//! Technique after frame-tick's rational timing (re-derived, no code taken).

/// The shortest period a delay may have (a delay under it is read as this): 10 ms.
const FLOOR_MS: u128 = 10;

/// A frame period of `num / den` seconds, in lowest terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    num: u64,
    den: u64,
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

impl Tick {
    fn reduced(num: u64, den: u64) -> Self {
        let (num, den) = (num.max(1), den.max(1));
        let g = gcd(num, den);
        Self {
            num: num / g,
            den: den / g,
        }
    }

    /// `fps` frames a second (0 reads as 1).
    pub fn fps(fps: u64) -> Self {
        Self::reduced(1, fps)
    }

    /// A period of `ms` whole milliseconds.
    pub fn from_ms(ms: u64) -> Self {
        Self::reduced(ms, 1000)
    }

    /// An APNG delay of `num / den` seconds: a zero denominator reads as 100, and a delay under 10 ms is 10 ms.
    pub fn from_delay(num: u64, den: u64) -> Self {
        let den = if den == 0 { 100 } else { den };
        // num/den < 10/1000  <=>  num*1000 < 10*den
        match (num as u128) * 1000 < FLOOR_MS * den as u128 {
            true => Self::from_ms(FLOOR_MS as u64),
            false => Self::reduced(num, den),
        }
    }

    /// The index of the frame showing `ms` milliseconds in: `floor(ms / period)`, exact.
    pub fn frame_at_ms(&self, ms: u64) -> u64 {
        (ms as u128 * self.den as u128 / (self.num as u128 * 1000)) as u64
    }

    /// The first whole millisecond at which frame `index` is showing: `ceil(index * period)`.
    pub fn start_ms(&self, index: u64) -> u64 {
        let top = index as u128 * self.num as u128 * 1000;
        top.div_ceil(self.den as u128) as u64
    }

    /// The start of the frame after the one showing at `ms`.
    pub fn next_boundary_ms(&self, ms: u64) -> u64 {
        self.start_ms(self.frame_at_ms(ms) + 1)
    }

    /// `frames` frames long, in milliseconds (nearest).
    pub fn span_ms(&self, frames: u64) -> u64 {
        let top = frames as u128 * self.num as u128 * 1000;
        ((top * 2 + self.den as u128) / (2 * self.den as u128)) as u64
    }

    /// `frames` frames long, in seconds, from one division (no per-frame rounding).
    pub fn span_s(&self, frames: u64) -> f64 {
        frames as f64 * self.num as f64 / self.den as f64
    }
}
