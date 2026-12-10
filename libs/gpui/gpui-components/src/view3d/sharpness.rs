//! How sharp a drawn edge is: the width of the ramp from 10 % to 90 % coverage across the edges of whatever a frame
//! drew in a region, in device pixels. A gate reads it off a picture drawn over a transparent frame (the alpha is the
//! coverage); the sharp-vectors receipt compares routes by it.
//!
//! - **The number.** Pixels whose coverage lies between 10 % and 90 % (the ramp), divided by the edges' length.
//!   The length is counted the Cauchy-Crofton way: the 50 % crossings along every row plus those along every column,
//!   times pi/4 (a straight edge of length L at any angle crosses L |sin| rows and L |cos| columns; their sum averages
//!   4L/pi over angles). One pixel of box-filtered antialiasing reads about 0.8 px; a coverage mask magnified 3x by a
//!   tilt reads about 2.4 px.
//! - **Why not a profile.** Glyphs and paths have no single edge to cut across; the ratio holds for any outline whose
//!   strokes are wider than the ramp, which a gate's shapes and its bold label are.

/// A region's edges, read off a picture's alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeReading {
    /// Pixels between 10 % and 90 % coverage.
    pub ramp: u64,
    /// Pixels at 90 % or more.
    pub solid: u64,
    /// 50 % crossings along rows and along columns.
    pub crossings: u64,
    /// The 10-90 % ramp's mean width across the edges, device pixels (`ramp / (crossings * pi / 4)`; 0 for none).
    pub width_px: f32,
}

/// Reads the edges in `rect` (x, y, width, height, pixels) of an RGBA picture `width` pixels wide, from its alpha.
pub fn edges(rgba: &[u8], width: u32, rect: [u32; 4]) -> EdgeReading {
    let height = (rgba.len() / 4) as u32 / width.max(1);
    let x1 = (rect[0] + rect[2]).min(width);
    let y1 = (rect[1] + rect[3]).min(height);
    let alpha = |x: u32, y: u32| rgba[((y * width + x) * 4 + 3) as usize];
    let (lo, hi, mid) = (26u8, 230u8, 128u8);
    let mut out = EdgeReading::default();
    for y in rect[1]..y1 {
        for x in rect[0]..x1 {
            let a = alpha(x, y);
            if a >= hi {
                out.solid += 1;
            } else if a > lo {
                out.ramp += 1;
            }
            if x + 1 < x1 && ((a >= mid) != (alpha(x + 1, y) >= mid)) {
                out.crossings += 1;
            }
            if y + 1 < y1 && ((a >= mid) != (alpha(x, y + 1) >= mid)) {
                out.crossings += 1;
            }
        }
    }
    if out.crossings > 0 {
        out.width_px = out.ramp as f32 / (out.crossings as f32 * std::f32::consts::FRAC_PI_4);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disc of radius `r` at (cx, cy) on a `w` x `h` picture, its edge ramped over `ramp` pixels.
    fn disc(w: u32, h: u32, cx: f32, cy: f32, r: f32, ramp: f32) -> Vec<u8> {
        let mut out = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() - r;
                let a = (0.5 - d / ramp).clamp(0.0, 1.0);
                out[((y * w + x) * 4 + 3) as usize] = (a * 255.0).round() as u8;
            }
        }
        out
    }

    #[test]
    fn the_width_reads_the_ramp_it_was_drawn_with() {
        for ramp in [1.0f32, 2.0, 3.0, 5.0] {
            let pic = disc(200, 200, 100.0, 100.0, 60.0, ramp);
            let e = edges(&pic, 200, [0, 0, 200, 200]);
            // the 10-90 % share of a linear ramp is 0.8 of it
            let want = 0.8 * ramp;
            assert!(
                (e.width_px - want).abs() < 0.12 * want + 0.15,
                "ramp {ramp}: read {e:?}, want {want}"
            );
        }
    }

    #[test]
    fn nothing_drawn_reads_zero() {
        let pic = vec![0u8; 64 * 64 * 4];
        assert_eq!(edges(&pic, 64, [0, 0, 64, 64]).width_px, 0.0);
    }
}
