//! The regenerate flow's palette sampling (img-fx src/engine/palette.ts): a picture's colours put on the field's seven
//! slots by luminance rank, so the mosaic keeps its preset's contrast (which slots read dark, which light) but wears
//! the picture's colours: the pixelation looks born from the picture rather than from the preset.
//!
//! [`palette_from_image`] sorts the picture's pixels by luminance and gives each slot the pixel at the slot's own
//! luminance rank in the preset, the ranks spread over the picture's 5th to 95th percentile. img-fx first draws the
//! picture into a 24 by 24 canvas; [`downsample`] is that step (a box filter). Ported from img-fx (MIT, Copyright (c)
//! 2026 Jakub Antalik); the notice is LICENSE-img-fx beside this crate.

use super::Rgb;

/// The edge img-fx samples a picture at before ranking its pixels (576 samples: plenty for seven colours).
pub const GRID: usize = 24;

/// A palette read from a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sampled {
    /// One colour per slot of the preset's palette.
    pub colors: [Rgb; 7],
    /// The picture's mean colour (img-fx's card ground behind the recoloured effect).
    pub card_bg: Rgb,
}

/// Luma on 8-bit channels, in f64 as img-fx's JavaScript computes it.
fn luma(c: [u8; 3]) -> f64 {
    0.299 * f64::from(c[0]) + 0.587 * f64::from(c[1]) + 0.114 * f64::from(c[2])
}

/// The seven slots of `preset` recoloured from `pixels` (RGBA, any count; a pixel under 8 of alpha is skipped as a
/// rounded corner's), or None when no pixel counts. Pure: the same pixels always give the same palette.
pub fn palette_from_image(pixels: &[[u8; 4]], preset: &[Rgb; 7]) -> Option<Sampled> {
    let mut px: Vec<([u8; 3], f64)> = pixels
        .iter()
        .filter(|p| p[3] >= 8)
        .map(|p| ([p[0], p[1], p[2]], luma([p[0], p[1], p[2]])))
        .collect();
    if px.is_empty() {
        return None;
    }
    let n = px.len() as f64;
    let mut sum = [0.0f64; 3];
    for (c, _) in &px {
        for k in 0..3 {
            sum[k] += f64::from(c[k]);
        }
    }
    let mean = sum.map(|s| (s / n).round().clamp(0.0, 255.0) as u8);
    // a stable sort, as JavaScript's: equal lumas keep their order
    px.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut ranked: Vec<(usize, f64)> = preset
        .iter()
        .enumerate()
        .map(|(slot, c)| (slot, luma(c.to_u8())))
        .collect();
    ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
    let last = px.len() - 1;
    let mut colors = [Rgb::BLACK; 7];
    for (rank, (slot, _)) in ranked.iter().enumerate() {
        let q = 0.05 + (0.9 * rank as f64) / ((ranked.len() - 1).max(1) as f64);
        let at = ((q * last as f64).round() as usize).min(last);
        colors[*slot] = Rgb::from_u8(px[at].0);
    }
    Some(Sampled {
        colors,
        card_bg: Rgb::from_u8(mean),
    })
}

/// The channel order of a picture's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelOrder {
    Rgba,
    Bgra,
    /// GPUI's `RenderImage` bytes: BGRA with the colour premultiplied by alpha, read back as straight colour (as
    /// img-fx's canvas getImageData un-premultiplies).
    BgraPremultiplied,
}

/// The most source pixels [`downsample`] reads along each side of one output pixel: a cell spanning more is sampled at
/// this many evenly spaced taps, so a huge picture costs what a small one does.
pub const MAX_TAPS: usize = 4;

/// A `width` by `height` picture (four bytes a pixel in `order`) box-filtered to `cols` by `rows` RGBA pixels (straight
/// colour), row 0 at the top. Each output pixel is the mean of the source pixels whose centres fall in its cell (at
/// least the nearest one), alpha included; a cell wider or taller than [`MAX_TAPS`] pixels is sampled at that many
/// evenly spaced taps each way. Empty when either size is 0 or the bytes are short.
pub fn downsample(
    bytes: &[u8],
    width: usize,
    height: usize,
    order: ChannelOrder,
    cols: usize,
    rows: usize,
) -> Vec<[u8; 4]> {
    if width == 0 || height == 0 || cols == 0 || rows == 0 || bytes.len() < width * height * 4 {
        return Vec::new();
    }
    let span = |i: usize, n: usize, of: usize| {
        let lo = i * of / n;
        let hi = ((i + 1) * of / n).max(lo + 1).min(of);
        (lo.min(of - 1), hi)
    };
    // the taps of [lo, hi): every pixel when it is short, else MAX_TAPS evenly spaced (each a sub-span's middle)
    let taps = |lo: usize, hi: usize| {
        let len = hi.saturating_sub(lo).max(1);
        let n = len.min(MAX_TAPS);
        (0..n).map(move |k| (lo + (2 * k + 1) * len / (2 * n)).min(hi.max(lo + 1) - 1))
    };
    let mut out = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        let (y0, y1) = span(r, rows, height);
        for c in 0..cols {
            let (x0, x1) = span(c, cols, width);
            let mut acc = [0u64; 4];
            let mut count = 0u64;
            for y in taps(y0, y1) {
                for x in taps(x0, x1) {
                    let i = (y * width + x) * 4;
                    let p = straight([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]], order);
                    for k in 0..4 {
                        acc[k] += u64::from(p[k]);
                    }
                    count += 1;
                }
            }
            out.push(acc.map(|a| ((a + count / 2) / count.max(1)) as u8));
        }
    }
    out
}

/// A source pixel as straight RGBA.
fn straight(p: [u8; 4], order: ChannelOrder) -> [u8; 4] {
    match order {
        ChannelOrder::Rgba => p,
        ChannelOrder::Bgra => [p[2], p[1], p[0], p[3]],
        ChannelOrder::BgraPremultiplied => {
            let a = u16::from(p[3]);
            if a == 0 || a == 255 {
                return [p[2], p[1], p[0], p[3]];
            }
            let un = |c: u8| ((u16::from(c) * 255 + a / 2) / a).min(255) as u8;
            [un(p[2]), un(p[1]), un(p[0]), p[3]]
        }
    }
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
