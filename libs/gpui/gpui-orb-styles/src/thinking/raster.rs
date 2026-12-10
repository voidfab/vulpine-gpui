//! The frame drawn on the CPU (the stills and the tests): every disc and edge supersampled 4 x 4 per pixel and
//! composited over, premultiplied. Not for a live window: a GPUI host draws the same [`Linework`] with `paint_quad` and
//! `paint_path` inside one `paint_layer` (a [`Painter`] of its own).

use super::{
    paint, paint_marks, DepthColors, Dot, InkPainter, Line, Linework, Marks, Painter, Substrate,
};

/// Samples per pixel side.
const SS: usize = 4;

/// An RGBA canvas, premultiplied, 0..=1 per channel.
#[derive(Clone, Debug)]
pub struct Canvas {
    width: usize,
    height: usize,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    /// A transparent canvas of `width` x `height` device pixels.
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            px: vec![[0.0; 4]; width * height],
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Fill a rectangle with an opaque grey (a substrate behind an orb in a sheet).
    pub fn fill(&mut self, x0: usize, y0: usize, w: usize, h: usize, grey: f32) {
        self.fill_rgb(x0, y0, w, h, [grey; 3]);
    }

    /// Fill a rectangle with an opaque colour.
    pub fn fill_rgb(&mut self, x0: usize, y0: usize, w: usize, h: usize, rgb: [f32; 3]) {
        for y in y0..(y0 + h).min(self.height) {
            for x in x0..(x0 + w).min(self.width) {
                self.px[y * self.width + x] = [rgb[0], rgb[1], rgb[2], 1.0];
            }
        }
    }

    /// Draw a look's marks in `palette` with their top-left at (`x`, `y`) device pixels (a colour past 0..1 clamps:
    /// this canvas is 8-bit sRGB).
    pub fn draw_marks(&mut self, marks: &Marks, palette: &DepthColors, x: f32, y: f32, scale: f32) {
        let mut at = At {
            canvas: self,
            x,
            y,
            scale,
        };
        paint_marks(marks, palette, &mut at);
    }

    /// Copy `src` over this canvas with its top-left at (`x0`, `y0`), each of its pixels `zoom` wide (nearest: a small
    /// orb shown large keeps its pixels).
    pub fn blit(&mut self, src: &Canvas, x0: usize, y0: usize, zoom: usize) {
        for sy in 0..src.height {
            for sx in 0..src.width {
                let p = src.px[sy * src.width + sx];
                for dy in 0..zoom {
                    for dx in 0..zoom {
                        let (x, y) = (x0 + sx * zoom + dx, y0 + sy * zoom + dy);
                        if x < self.width && y < self.height {
                            let dst = &mut self.px[y * self.width + x];
                            let keep = 1.0 - p[3];
                            for c in 0..4 {
                                dst[c] = p[c] + dst[c] * keep;
                            }
                        }
                    }
                }
            }
        }
    }

    /// How far this picture is from `other` (the same size): the sum of every channel's difference.
    pub fn distance(&self, other: &Canvas) -> f32 {
        self.px
            .iter()
            .zip(&other.px)
            .map(|(a, b)| (0..4).map(|c| (a[c] - b[c]).abs()).sum::<f32>())
            .sum()
    }

    /// The canvas as a PNG file's bytes: 8 bits a channel (RGB when every pixel is opaque, else RGBA) in stored
    /// (uncompressed) deflate blocks, so no encoder crate.
    pub fn png(&self) -> Vec<u8> {
        let (w, h) = (self.width, self.height);
        let rgba = self.rgba8();
        let opaque = rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        let mut raw = Vec::with_capacity((w * 4 + 1) * h);
        for row in rgba.chunks(w * 4) {
            raw.push(0);
            if opaque {
                raw.extend(
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|p| [p[0], p[1], p[2]]),
                );
            } else {
                raw.extend_from_slice(row);
            }
        }
        let mut z = vec![0x78, 0x01];
        let mut blocks = raw.chunks(65_535).peekable();
        while let Some(block) = blocks.next() {
            z.push(u8::from(blocks.peek().is_none()));
            let len = block.len() as u16;
            z.extend_from_slice(&len.to_le_bytes());
            z.extend_from_slice(&(!len).to_le_bytes());
            z.extend_from_slice(block);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for byte in &raw {
            a = (a + u32::from(*byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(w as u32).to_be_bytes());
        ihdr.extend_from_slice(&(h as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, if opaque { 2 } else { 6 }, 0, 0, 0]);
        for (kind, data) in [(b"IHDR", ihdr), (b"IDAT", z), (b"IEND", Vec::new())] {
            png.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend_from_slice(&data);
            png.extend_from_slice(&body);
            png.extend_from_slice(&crc32(&body).to_be_bytes());
        }
        png
    }

    /// Draw `frame` with its top-left at (`x`, `y`) device pixels, `scale` device pixels per logical pixel.
    pub fn draw(&mut self, frame: &Linework, substrate: Substrate, x: f32, y: f32, scale: f32) {
        let mut at = At {
            canvas: self,
            x,
            y,
            scale,
        };
        paint(frame, substrate, &mut at);
    }

    /// The ink an orb put down: the sum of every pixel's alpha.
    pub fn ink(&self) -> f32 {
        self.px.iter().map(|p| p[3]).sum()
    }

    /// Straight-alpha RGBA bytes, row by row.
    pub fn rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            let a = p[3];
            let un = |c: f32| {
                if a > 0.0 {
                    (c / a).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            };
            for c in [un(p[0]), un(p[1]), un(p[2]), a.clamp(0.0, 1.0)] {
                out.push((c * 255.0).round() as u8);
            }
        }
        out
    }

    /// Composite a colour at `alpha` x the covered fraction of the samples `inside` accepts, over the box.
    fn cover(
        &mut self,
        bx: [f32; 4],
        rgb: [f32; 3],
        alpha: f32,
        inside: impl Fn(f32, f32) -> bool,
    ) {
        let x0 = bx[0].floor().max(0.0) as usize;
        let y0 = bx[1].floor().max(0.0) as usize;
        let x1 = (bx[2].ceil().max(0.0) as usize).min(self.width);
        let y1 = (bx[3].ceil().max(0.0) as usize).min(self.height);
        let step = 1.0 / SS as f32;
        for py in y0..y1 {
            for px in x0..x1 {
                let mut hits = 0;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let fx = px as f32 + (sx as f32 + 0.5) * step;
                        let fy = py as f32 + (sy as f32 + 0.5) * step;
                        hits += usize::from(inside(fx, fy));
                    }
                }
                if hits == 0 {
                    continue;
                }
                let a = alpha * hits as f32 / (SS * SS) as f32;
                let dst = &mut self.px[py * self.width + px];
                let keep = 1.0 - a;
                dst[0] = rgb[0] * a + dst[0] * keep;
                dst[1] = rgb[1] * a + dst[1] * keep;
                dst[2] = rgb[2] * a + dst[2] * keep;
                dst[3] = a + dst[3] * keep;
            }
        }
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

struct At<'a> {
    canvas: &'a mut Canvas,
    x: f32,
    y: f32,
    scale: f32,
}

impl At<'_> {
    fn edge(&mut self, l: &Line, rgb: [f32; 3], alpha: f32) {
        let s = self.scale;
        let (ax, ay) = (self.x + l.x1 * s, self.y + l.y1 * s);
        let (bx, by) = (self.x + l.x2 * s, self.y + l.y2 * s);
        let half = l.w * s / 2.0;
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-12);
        let bounds = [
            ax.min(bx) - half,
            ay.min(by) - half,
            ax.max(bx) + half,
            ay.max(by) + half,
        ];
        self.canvas.cover(bounds, rgb, alpha, |fx, fy| {
            let u = (((fx - ax) * dx + (fy - ay) * dy) / len2).clamp(0.0, 1.0);
            let (ex, ey) = (fx - (ax + u * dx), fy - (ay + u * dy));
            ex * ex + ey * ey <= half * half
        });
    }

    fn round(&mut self, x: f32, y: f32, r: f32, rgb: [f32; 3], alpha: f32) {
        let s = self.scale;
        let (cx, cy, r) = (self.x + x * s, self.y + y * s, r * s);
        let bounds = [cx - r, cy - r, cx + r, cy + r];
        self.canvas.cover(bounds, rgb, alpha, |fx, fy| {
            (fx - cx) * (fx - cx) + (fy - cy) * (fy - cy) <= r * r
        });
    }
}

impl Painter for At<'_> {
    fn line(&mut self, l: &Line, grey: f32, alpha: f32) {
        self.edge(l, [grey; 3], alpha);
    }

    fn dot(&mut self, d: &Dot, grey: f32, alpha: f32) {
        self.round(d.x, d.y, d.r, [grey; 3], alpha);
    }
}

fn clamped(rgba: [f32; 4]) -> [f32; 3] {
    [rgba[0], rgba[1], rgba[2]].map(|c| c.clamp(0.0, 1.0))
}

impl InkPainter for At<'_> {
    fn disc(&mut self, x: f32, y: f32, r: f32, rgba: [f32; 4]) {
        self.round(x, y, r, clamped(rgba), rgba[3]);
    }

    fn stroke(&mut self, line: &Line, rgba: [f32; 4]) {
        self.edge(line, clamped(rgba), rgba[3]);
    }
}
