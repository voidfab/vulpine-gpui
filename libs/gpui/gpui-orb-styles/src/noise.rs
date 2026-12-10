//! The value-noise field every style may sample (`field_at` in the prelude): the Glyph page's `classicNoiseField(128)`,
//! which the classic disc reads for its petals and its wobble. Moved here from the orb window's scene (the port) so the
//! renderer owns it for every style.

/// The field's side in texels.
pub const FIELD: u32 = 128;

/// `classicNoiseField(size)`: four octaves of a hashed lattice, smoothstepped, one byte a texel.
pub fn noise_field(size: u32) -> Vec<u8> {
    let lattice = |period: u32, seed: u32| -> Vec<f64> {
        let mut s = seed;
        (0..period * period)
            .map(|_| {
                s = (s ^ (s >> 15))
                    .wrapping_mul(0x2c1b_3c6d)
                    .wrapping_add(0x9e37_79b9);
                f64::from(s) / 4_294_967_296.0
            })
            .collect()
    };
    let octaves: Vec<(u32, f64, Vec<f64>)> = [4u32, 8, 16, 32]
        .iter()
        .zip(0u32..)
        .map(|(&period, k)| {
            (
                period,
                0.5f64.powi(k as i32 + 1),
                lattice(period, 1000 + k * 77),
            )
        })
        .collect();
    let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
    let mut out = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut n = 0.0;
            let mut total = 0.0;
            for (period, amp, v) in &octaves {
                let fx = (f64::from(x) / f64::from(size)) * f64::from(*period);
                let fy = (f64::from(y) / f64::from(size)) * f64::from(*period);
                let x0 = fx.floor() as u32;
                let y0 = fy.floor() as u32;
                let tx = smooth(fx - f64::from(x0));
                let ty = smooth(fy - f64::from(y0));
                let at = |i: u32, j: u32| v[((j % period) * period + (i % period)) as usize];
                let top = at(x0, y0) + (at(x0 + 1, y0) - at(x0, y0)) * tx;
                let bottom = at(x0, y0 + 1) + (at(x0 + 1, y0 + 1) - at(x0, y0 + 1)) * tx;
                n += (top + (bottom - top) * ty) * amp;
                total += amp;
            }
            out.push(((n / total).clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    out
}
