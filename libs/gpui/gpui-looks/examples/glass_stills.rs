//! The glass slab's stills on the CPU (`glass_slab::marks`), before any window draws it: a callout card as glass on a
//! dark page whose own type runs under it, at four tilts and mid-sweep, and a larger lifted slab. Every mark is filled
//! as the host fills it (convex quads, 4 x 4 samples a pixel, blended in sRGB like a window). Raw RGBA, one
//! `<name>.rgba` and its size per line in `stills.txt`, written to the folder named first.

use std::io::Write;

use vulpine_gpui_looks::dotfont;
use vulpine_gpui_looks::glass_slab::{marks, Facet, Facing, GlassSpec};

const SCALE: f32 = 3.0;
const GROUND: [f32; 3] = [0.035, 0.04, 0.055];
const BONE: [f32; 3] = [0.92, 0.90, 0.85];
const CYAN: [f32; 3] = [0.45, 0.85, 0.95];
const QUIET: [f32; 3] = [0.38, 0.40, 0.46];

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}

impl Canvas {
    fn new(w: f32, h: f32) -> Canvas {
        let (w, h) = ((w * SCALE) as usize, (h * SCALE) as usize);
        Canvas {
            w,
            h,
            px: vec![GROUND; w * h],
        }
    }

    /// A convex quad (design units) filled with `c` at alpha `a`.
    fn quad(&mut self, q: [(f32, f32); 4], c: [f32; 3], a: f32) {
        if a <= 0.002 {
            return;
        }
        let q = q.map(|(x, y)| (x * SCALE, y * SCALE));
        let x0 = q
            .iter()
            .map(|p| p.0)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let x1 = (q.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() as usize).min(self.w);
        let y0 = q
            .iter()
            .map(|p| p.1)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let y1 = (q.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() as usize).min(self.h);
        let area: f32 = (0..4)
            .map(|i| {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum();
        let sign = area.signum();
        let inside = |x: f32, y: f32| {
            (0..4).all(|i| {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                sign * ((b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)) >= 0.0
            })
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let mut n = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let (fx, fy) = (
                            x as f32 + (sx as f32 + 0.5) / 4.0,
                            y as f32 + (sy as f32 + 0.5) / 4.0,
                        );
                        n += usize::from(inside(fx, fy));
                    }
                }
                if n == 0 {
                    continue;
                }
                let k = a * n as f32 / 16.0;
                let p = &mut self.px[y * self.w + x];
                for (v, c) in p.iter_mut().zip(c) {
                    *v = c * k + *v * (1.0 - k);
                }
            }
        }
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: [f32; 3], a: f32) {
        self.quad([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], c, a);
    }

    /// Text in the dot font, `cell` design units a dot.
    fn text(&mut self, x: f32, y: f32, s: &str, cell: f32, c: [f32; 3], a: f32) {
        for (i, ch) in s.chars().enumerate() {
            let rows = dotfont::glyph(ch);
            let gx = x + i as f32 * cell * (dotfont::COLS as f32 + 1.0);
            for (r, bits) in rows.iter().enumerate() {
                for col in 0..dotfont::COLS {
                    if bits >> (dotfont::COLS - 1 - col) & 1 == 1 {
                        let (dx, dy) = (gx + col as f32 * cell, y + r as f32 * cell);
                        self.rect(dx, dy, cell * 0.86, cell * 0.86, c, a);
                    }
                }
            }
        }
    }

    fn facet(&mut self, ox: f32, oy: f32, f: &Facet) {
        let q = f.quad.map(|(x, y)| (ox + x, oy + y));
        self.quad(q, [f.rgba[0], f.rgba[1], f.rgba[2]], f.rgba[3]);
    }

    fn save(&self, dir: &std::path::Path, list: &mut std::fs::File, name: &str) {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            out.extend(p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            out.push(255);
        }
        std::fs::write(dir.join(format!("{name}.rgba")), out).expect("write");
        writeln!(list, "{name} {} {}", self.w, self.h).expect("list");
        println!("{name}: {}x{}", self.w, self.h);
    }
}

/// The page behind: faint rules and its own type, some of it under the card.
fn page(c: &mut Canvas, w: f32, h: f32) {
    let mut y = 14.0;
    while y < h {
        c.rect(0.0, y, w, 0.5, QUIET, 0.25);
        y += 22.0;
    }
    for (i, line) in [
        "FLEET  UNIT 03  HULL 98 PCT",
        "THE PAGE READS THROUGH THE GLASS",
        "MAST 41.2  KEEL 07.9  PODS 2 OF 2",
        "TRACK 0412 BEARING 271 RANGE 4.2",
        "EVENTS 128 / MIN  TURNS TODAY 46",
    ]
    .iter()
    .enumerate()
    {
        c.text(
            12.0,
            20.0 + i as f32 * 22.0,
            line,
            1.6,
            if i % 2 == 0 { CYAN } else { BONE },
            0.85,
        );
    }
}

/// One card as glass in its box (x, y, w, h): the frost backing, the glass, then its own type on top.
fn card(
    c: &mut Canvas,
    (x, y, w, h): (f32, f32, f32, f32),
    tilt: Facing,
    sweep: Option<f32>,
    spec: &GlassSpec,
) {
    c.rect(x, y, w, h, GROUND, 0.5);
    let m = marks(w, h, tilt, sweep, spec);
    c.facet(x, y, &m.face);
    for f in m
        .bevel
        .iter()
        .chain(&m.streak)
        .chain(&m.band)
        .chain(&m.edge)
    {
        c.facet(x, y, f);
    }
    c.text(x + 10.0, y + 10.0, "CORE", 1.5, BONE, 1.0);
    c.text(x + 10.0, y + 24.0, "41.2 C  NOMINAL", 1.5, CYAN, 1.0);
    for g in &m.glints {
        let (gx, gy) = (x + g.at.0, y + g.at.1);
        let s = g.size;
        let a = g.strength;
        c.rect(gx - s, gy - 0.25, 2.0 * s, 0.5, g.rgb, 0.85 * a);
        c.rect(gx - 0.25, gy - s, 0.5, 2.0 * s, g.rgb, 0.85 * a);
        c.rect(gx - 0.6, gy - 0.6, 1.2, 1.2, [1.0; 3], a);
    }
}

fn main() {
    let dir = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "glass-stills".into()),
    );
    std::fs::create_dir_all(&dir).expect("dir");
    let mut list = std::fs::File::create(dir.join("stills.txt")).expect("list");
    let spec = GlassSpec::CARD;
    let (pw, ph) = (300.0, 130.0);
    for (name, tilt, sweep) in [
        ("card-flat", Facing::FLAT, None),
        (
            "card-yaw-left",
            Facing {
                yaw: -0.55,
                pitch: 0.1,
            },
            None,
        ),
        (
            "card-yaw-right",
            Facing {
                yaw: 0.7,
                pitch: -0.25,
            },
            None,
        ),
        (
            "card-pitch",
            Facing {
                yaw: 0.2,
                pitch: 0.6,
            },
            None,
        ),
        ("card-sweep-35", Facing::FLAT, Some(0.35)),
        ("card-sweep-60", Facing::FLAT, Some(0.6)),
    ] {
        let mut c = Canvas::new(pw, ph);
        page(&mut c, pw, ph);
        card(&mut c, (70.0, 34.0, 168.0, 44.0), tilt, sweep, &spec);
        c.save(&dir, &mut list, name);
    }
    // a lifted part as a larger slab
    let big = GlassSpec { bevel: 8.0, ..spec };
    for (name, tilt) in [
        (
            "slab-a",
            Facing {
                yaw: 0.35,
                pitch: 0.2,
            },
        ),
        (
            "slab-b",
            Facing {
                yaw: -0.4,
                pitch: -0.1,
            },
        ),
    ] {
        let mut c = Canvas::new(pw, ph);
        page(&mut c, pw, ph);
        card(&mut c, (40.0, 12.0, 220.0, 106.0), tilt, None, &big);
        c.save(&dir, &mut list, name);
    }
}
