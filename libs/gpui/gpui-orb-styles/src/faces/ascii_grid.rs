//! The ASCII face's design (this repository's): the fox drawn as a terminal's character grid, worked out here once
//! and handed to the shader as a table (`ascii_grid.wgsl`, written by the `ascii_grid` example from [`wgsl`] and held
//! to it by a test).
//!
//! - **The fox** is re-derived from the Vulpi Mark's proportions (the faceted head, the
//!   inner ears, the muzzle mask and the forehead's circuit line), in the mark's unit square; the eyes are this face's
//!   own (the mark has none): two almonds on the facet line, tilted up at the outer corner.
//! - **The grid** is a terminal's: [`COLS`] x [`ROWS`] cells twice as tall as wide, the mark filling all but a one-cell
//!   margin. Each cell is sampled [`SAMPLES`] times for what covers it; the heaviest part names its role, the cover
//!   its light, and a silhouette cell the stroke that runs along it (`/`, `\\`, `|`, `_`, `-`), as ASCII art draws one.
//! - **The characters** are a 5 x 7 dot font drawn here from ASCII art, never a font file; the ramp a cell's light picks
//!   from ([`RAMP`]) is ordered by each glyph's dots, so a brighter cell always wears a heavier character.
//! - **The reveal** is vulpine-gpui-motion's eyes-first order ([`cellfx::Order::lead`]): the eyes are the lead, lit whole
//!   before any other cell, then the face in rings out from between them. Each place is stored in a byte, the lead's
//!   rounded down and the rest's up, so the shader keeps the order's promise.
//!
//! The eyes-first idea is arakun's (AGPL-3.0): technique only, re-derived; none of its code, glyph tables or numbers.

use vulpine_gpui_motion::cellfx::{self, Grid, Order};

/// The grid's columns and rows (a terminal's cells, twice as tall as wide).
pub const COLS: u16 = 32;
pub const ROWS: u16 = 16;

/// The grid as cellfx sees it.
pub const GRID: Grid = Grid {
    cols: COLS,
    rows: ROWS,
    row_weight: Grid::TERMINAL,
};

/// The reveal's band and the share of the order the eyes take.
pub const BAND: f32 = 0.16;
pub const LEAD_SHARE: f32 = 0.06;

/// Samples a cell is read at, across and down.
pub const SAMPLES: (usize, usize) = (6, 12);

/// What a cell shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellRole {
    Empty = 0,
    Head = 1,
    Ear = 2,
    Muzzle = 3,
    /// The silhouette: its stroke in [`Cell::hint`] ([`EDGE_GLYPHS`]).
    Edge = 4,
    /// The forehead's circuit line: its stroke in [`Cell::hint`] ([`EDGE_GLYPHS`]).
    Line = 5,
    /// An eye: [`Cell::hint`] 0 the left, 1 the right; [`Cell::aux`] its column from the eye's middle.
    Eye = 6,
    /// The nose: [`Cell::hint`] 0 its left half, 1 its right.
    Nose = 7,
    Mouth = 8,
}

/// The 5 x 7 dot font, each glyph's seven rows top first (`#` a dot).
pub const GLYPHS: [(char, &str); 20] = [
    (' ', "..... ..... ..... ..... ..... ..... ....."),
    ('.', "..... ..... ..... ..... ..... .##.. .##.."),
    (':', "..... .##.. .##.. ..... .##.. .##.. ....."),
    ('+', "..... ..#.. ..#.. ##### ..#.. ..#.. ....."),
    ('=', "..... ..... ##### ..... ##### ..... ....."),
    ('*', "..... #.#.# .###. ##### .###. #.#.# ....."),
    ('#', ".#.#. ##### .#.#. .#.#. ##### .#.#. ....."),
    ('@', ".###. #...# #.### #.#.# #.### #.... .####"),
    ('%', "##### ##### ##.## ##### ##.## ##### #####"),
    ('|', "..#.. ..#.. ..#.. ..#.. ..#.. ..#.. ..#.."),
    ('/', "....# ....# ...#. ..#.. .#... #.... #...."),
    ('\\', "#.... #.... .#... ..#.. ...#. ....# ....#"),
    ('_', "..... ..... ..... ..... ..... ..... #####"),
    ('-', "..... ..... ..... ##### ..... ..... ....."),
    ('o', "..... ..... .###. #...# #...# .###. ....."),
    ('O', ".###. #...# #...# #...# #...# #...# .###."),
    ('^', "..#.. .#.#. #...# ..... ..... ..... ....."),
    ('<', "...#. ..#.. .#... #.... .#... ..#.. ...#."),
    ('>', ".#... ..#.. ...#. ....# ...#. ..#.. .#..."),
    ('~', "..... ..... .#... #.#.# ...#. ..... ....."),
];

/// The light ramp, blank to full, each glyph heavier than the last (`%` is this font's near-solid block).
pub const RAMP: [char; 9] = [' ', '.', ':', '+', '=', '*', '#', '@', '%'];

/// A silhouette's or a line's stroke by [`Cell::hint`].
pub const EDGE_GLYPHS: [char; 5] = ['|', '/', '\\', '_', '-'];

/// The font's place of `c`, if it draws it.
pub fn glyph_index(c: char) -> Option<usize> {
    GLYPHS.iter().position(|(g, _)| *g == c)
}

/// `c`'s seven rows, each a byte, its five low bits the dots left to right.
pub fn glyph_rows(c: char) -> [u8; 7] {
    let art = glyph_index(c).map_or(GLYPHS[0].1, |i| GLYPHS[i].1);
    let mut rows = [0u8; 7];
    for (row, word) in rows.iter_mut().zip(art.split(' ')) {
        *row = word
            .bytes()
            .fold(0u8, |bits, b| (bits << 1) | u8::from(b == b'#'));
    }
    rows
}

/// How many dots `c` lights.
pub fn coverage(c: char) -> u32 {
    glyph_rows(c).iter().map(|r| r.count_ones()).sum()
}

/// The head, round from the left ear's tip, in the mark's unit square (y down).
const HEAD: [(f32, f32); 25] = [
    (0.165, 0.056),
    (0.115, 0.217),
    (0.034, 0.498),
    (0.033, 0.521),
    (0.052, 0.579),
    (0.076, 0.614),
    (0.171, 0.721),
    (0.251, 0.802),
    (0.346, 0.886),
    (0.433, 0.952),
    (0.492, 0.984),
    (0.508, 0.984),
    (0.567, 0.952),
    (0.654, 0.886),
    (0.749, 0.802),
    (0.807, 0.744),
    (0.872, 0.674),
    (0.924, 0.614),
    (0.948, 0.579),
    (0.964, 0.538),
    (0.966, 0.498),
    (0.885, 0.217),
    (0.835, 0.057),
    (0.602, 0.346),
    (0.398, 0.346),
];

/// The left ear's inner triangle (the right is its mirror).
const EAR: [(f32, f32); 3] = [(0.178, 0.165), (0.114, 0.4375), (0.331, 0.377)];

/// The muzzle's mask, from the left cheek round the chin.
const MUZZLE: [(f32, f32); 18] = [
    (0.137, 0.551),
    (0.217, 0.576),
    (0.302, 0.606),
    (0.399, 0.656),
    (0.5, 0.715),
    (0.601, 0.656),
    (0.698, 0.606),
    (0.783, 0.576),
    (0.863, 0.551),
    (0.797, 0.661),
    (0.709, 0.759),
    (0.617, 0.841),
    (0.535, 0.903),
    (0.5, 0.925),
    (0.465, 0.903),
    (0.383, 0.841),
    (0.291, 0.759),
    (0.203, 0.661),
];

/// The forehead's circuit line and its half width.
const LINE: [(f32, f32); 4] = [(0.535, 0.348), (0.535, 0.41), (0.41, 0.535), (0.41, 0.676)];
const LINE_HALF: f32 = 0.016;

/// The left eye: its middle, half its length and height, and how far its outer corner rises (radians).
const EYE: (f32, f32) = (0.30, 0.47);
const EYE_HALF: (f32, f32) = (0.088, 0.034);
const EYE_TILT: f32 = 0.2;

/// The nose and the mouth: middles and half sizes.
const NOSE: ((f32, f32), (f32, f32)) = ((0.5, 0.80), (0.036, 0.028));
const MOUTH: ((f32, f32), (f32, f32)) = ((0.5, 0.872), (0.07, 0.024));

fn inside(poly: &[(f32, f32)], p: (f32, f32)) -> bool {
    let mut odd = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
        j = i;
    }
    odd
}

fn mirrored(poly: &[(f32, f32)]) -> Vec<(f32, f32)> {
    poly.iter().map(|&(x, y)| (1.0 - x, y)).collect()
}

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    (qx * qx + qy * qy).sqrt()
}

fn in_ellipse(p: (f32, f32), c: (f32, f32), half: (f32, f32), tilt: f32) -> bool {
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let (s, k) = tilt.sin_cos();
    let (x, y) = (dx * k + dy * s, -dx * s + dy * k);
    (x / half.0).powi(2) + (y / half.1).powi(2) <= 1.0
}

/// The eye a point is in: 0 the left, 1 the right.
fn eye_at(p: (f32, f32)) -> Option<u8> {
    // The outer corners rise: the left eye turns its left end up (y down, so a negative tilt), the right its right.
    if in_ellipse(p, EYE, EYE_HALF, EYE_TILT) {
        Some(0)
    } else if in_ellipse(p, (1.0 - EYE.0, EYE.1), EYE_HALF, -EYE_TILT) {
        Some(1)
    } else {
        None
    }
}

/// Cell (`x`, `y`)'s point at the share (`fx`, `fy`) across it, in the mark's unit square.
fn mark_point(x: u16, y: u16, fx: f32, fy: f32) -> (f32, f32) {
    (
        (f32::from(x) + fx - 1.0) / f32::from(COLS - 2),
        (f32::from(y) + fy - 0.5) / f32::from(ROWS - 1),
    )
}

/// One cell of the face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub role: CellRole,
    /// Its light awake, 0..255.
    pub lum: u8,
    /// Its place in the reveal, 0..255 (the lead's rounded down, the rest's up).
    pub place: u8,
    pub hint: u8,
    /// An eye cell's column from its eye's middle, in quarter cells, offset by 128.
    pub aux: u8,
}

impl Cell {
    /// The cell as the shader reads it: light, place, role and hint, aux, a byte each from the low end.
    pub fn packed(&self) -> u32 {
        u32::from(self.lum)
            | u32::from(self.place) << 8
            | (self.role as u32) << 16
            | u32::from(self.hint & 15) << 20
            | u32::from(self.aux) << 24
    }
}

/// What covers each sample of a cell.
#[derive(Default)]
struct Cover {
    head: usize,
    ear: usize,
    muzzle: usize,
    line: usize,
    eye: [usize; 2],
    nose: usize,
    mouth: usize,
    /// The covered head samples' mean offset from the cell's middle (visual units: a cell is 1 x 2).
    inward: (f32, f32),
    left: usize,
}

fn cover(x: u16, y: u16) -> Cover {
    let right_ear = mirrored(&EAR);
    let (sx, sy) = SAMPLES;
    let mut c = Cover::default();
    for j in 0..sy {
        for i in 0..sx {
            let (fx, fy) = ((i as f32 + 0.5) / sx as f32, (j as f32 + 0.5) / sy as f32);
            let p = mark_point(x, y, fx, fy);
            if inside(&HEAD, p) {
                c.head += 1;
                c.inward.0 += fx - 0.5;
                c.inward.1 += 2.0 * (fy - 0.5);
            }
            if inside(&EAR, p) || inside(&right_ear, p) {
                c.ear += 1;
            }
            if inside(&MUZZLE, p) {
                c.muzzle += 1;
            }
            if LINE
                .windows(2)
                .any(|w| segment_distance(p, w[0], w[1]) <= LINE_HALF)
            {
                c.line += 1;
            }
            if let Some(e) = eye_at(p) {
                c.eye[usize::from(e)] += 1;
            }
            if in_ellipse(p, NOSE.0, NOSE.1, 0.0) {
                c.nose += 1;
                c.left += usize::from(p.0 < 0.5);
            }
            if in_ellipse(p, MOUTH.0, MOUTH.1, 0.0) {
                c.mouth += 1;
            }
        }
    }
    c
}

/// A silhouette cell's stroke ([`EDGE_GLYPHS`]) from the side its cover lies on.
fn stroke(inward: (f32, f32)) -> u8 {
    // The boundary runs across the inward direction.
    let (tx, ty) = (-inward.1, inward.0);
    let mut angle = ty.atan2(tx).to_degrees();
    if angle < 0.0 {
        angle += 180.0;
    }
    if !(22.5..157.5).contains(&angle) {
        // Level: under the cover a low stroke, over it a middle one.
        if inward.1 < 0.0 {
            3
        } else {
            4
        }
    } else if angle < 67.5 {
        2
    } else if angle < 112.5 {
        0
    } else {
        1
    }
}

/// Every cell of the face, row after row.
pub fn cells() -> Vec<Cell> {
    let total = (SAMPLES.0 * SAMPLES.1) as f32;
    let mut out: Vec<Cell> = Vec::with_capacity(GRID.cells());
    for y in 0..ROWS {
        for x in 0..COLS {
            let c = cover(x, y);
            let (u, v) = mark_point(x, y, 0.5, 0.5);
            let share = |n: usize| n as f32 / total;
            let (head, eyes) = (share(c.head), share(c.eye[0].max(c.eye[1])));
            let mut cell = Cell {
                role: CellRole::Empty,
                lum: 0,
                place: 0,
                hint: 0,
                aux: 128,
            };
            let light = |l: f32| (l.clamp(0.0, 1.0) * 255.0).round() as u8;
            if eyes >= 0.22 {
                let e = u8::from(c.eye[1] > c.eye[0]);
                let middle = if e == 0 { EYE.0 } else { 1.0 - EYE.0 };
                let column = (u - middle) * f32::from(COLS - 2);
                cell = Cell {
                    role: CellRole::Eye,
                    lum: 255,
                    hint: e,
                    aux: (128.0 + (column * 4.0).round()).clamp(0.0, 255.0) as u8,
                    ..cell
                };
            } else if share(c.nose) >= 0.25 {
                cell = Cell {
                    role: CellRole::Nose,
                    lum: light(0.95),
                    hint: u8::from(c.left * 2 < c.nose),
                    ..cell
                };
            } else if share(c.mouth) >= 0.25 {
                cell = Cell {
                    role: CellRole::Mouth,
                    lum: light(0.7),
                    ..cell
                };
            } else if share(c.line) >= 0.14 && head > 0.5 {
                let on = |a: (f32, f32), b: (f32, f32)| segment_distance((u, v), a, b);
                let diagonal =
                    on(LINE[1], LINE[2]) < on(LINE[0], LINE[1]).min(on(LINE[2], LINE[3]));
                cell = Cell {
                    role: CellRole::Line,
                    lum: light(0.92),
                    hint: if diagonal { 1 } else { 0 },
                    ..cell
                };
            } else if head > 0.1 && head < 0.86 {
                cell = Cell {
                    role: CellRole::Edge,
                    lum: light(0.9),
                    hint: stroke(c.inward),
                    ..cell
                };
            } else if share(c.ear) >= 0.4 {
                cell = Cell {
                    role: CellRole::Ear,
                    lum: light(0.74 - 0.12 * v),
                    ..cell
                };
            } else if share(c.muzzle) >= 0.45 {
                cell = Cell {
                    role: CellRole::Muzzle,
                    lum: light(0.8 - 0.3 * (v - 0.55)),
                    ..cell
                };
            } else if head >= 0.86 {
                // The facets: lit from the upper left, the left cheek a step brighter than the right.
                let facet = if u < 0.5 { 0.05 } else { -0.03 };
                cell = Cell {
                    role: CellRole::Head,
                    lum: light(0.3 + 0.2 * (1.0 - v) + facet),
                    ..cell
                };
            }
            out.push(cell);
        }
    }
    let mask: Vec<bool> = out.iter().map(|c| c.role == CellRole::Eye).collect();
    let order = Order::lead(&mask, GRID, LEAD_SHARE, BAND);
    for (i, cell) in out.iter_mut().enumerate() {
        let p = order.places()[i] * 255.0;
        // The lead's places down and the rest's up: rounding never moves a cell across the gap between them.
        cell.place = if mask[i] { p.floor() } else { p.ceil() }.clamp(0.0, 255.0) as u8;
    }
    out
}

/// The face awake and at rest as text, a row a line (the eyes open, the mouth shut): the design at a glance, for a
/// test's message and a receipt.
pub fn preview() -> String {
    let ramp =
        |lum: u8| RAMP[((f32::from(lum) / 255.0) * (RAMP.len() - 1) as f32).round() as usize];
    cells()
        .chunks(usize::from(COLS))
        .map(|row| {
            row.iter()
                .map(|c| match c.role {
                    CellRole::Empty => ' ',
                    CellRole::Edge | CellRole::Line => EDGE_GLYPHS[usize::from(c.hint).min(4)],
                    CellRole::Eye => {
                        if c.aux == 128 {
                            '@'
                        } else {
                            'o'
                        }
                    }
                    CellRole::Nose => {
                        if c.hint == 0 {
                            '\\'
                        } else {
                            '/'
                        }
                    }
                    CellRole::Mouth => '_',
                    _ => ramp(c.lum),
                })
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A byte place back to the order's 0..1.
pub fn place(byte: u8) -> f32 {
    f32::from(byte) / 255.0
}

/// The reveal's alpha for a cell at byte place `byte`, as the shader works it out (cellfx's own [`cellfx::alpha`]).
pub fn alpha(byte: u8, t: f32) -> f32 {
    cellfx::alpha(place(byte), t, BAND)
}

/// The shader's table: the grid's size, the band, the font, the ramp, the strokes and every cell, as WGSL.
pub fn wgsl() -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    s.push_str(
        "// The ASCII face's table (this repository's). GENERATED by `cargo run --example ascii_grid` from\n\
         // src/faces/ascii_grid.rs; a test holds it to that. Do not edit.\n\n",
    );
    let _ = writeln!(s, "const AS_COLS: f32 = {}.0;", COLS);
    let _ = writeln!(s, "const AS_ROWS: f32 = {}.0;", ROWS);
    let _ = writeln!(s, "const AS_BAND: f32 = {BAND:?};");
    let _ = writeln!(s, "const AS_GLYPHS: i32 = {};", GLYPHS.len());
    s.push_str("\n// The font: each glyph's rows 0..3 in x and 4..6 in y, a row a byte, its left dot the byte's bit 4.\n");
    let _ = writeln!(
        s,
        "const AS_FONT: array<vec2u, {}> = array<vec2u, {}>(",
        GLYPHS.len(),
        GLYPHS.len()
    );
    for (c, _) in GLYPHS {
        let r = glyph_rows(c);
        let lo =
            u32::from(r[0]) << 24 | u32::from(r[1]) << 16 | u32::from(r[2]) << 8 | u32::from(r[3]);
        let hi = u32::from(r[4]) << 24 | u32::from(r[5]) << 16 | u32::from(r[6]) << 8;
        let name = if c == '\\' {
            "backslash".to_string()
        } else {
            format!("{c:?}")
        };
        let _ = writeln!(s, "    vec2u(0x{lo:08x}u, 0x{hi:08x}u), // {name}");
    }
    s.push_str(");\n\n// The light ramp and the strokes, by glyph.\n");
    let index = |c: char| glyph_index(c).unwrap_or(0);
    let list = |cs: &[char]| {
        cs.iter()
            .map(|c| format!("{}", index(*c)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(
        s,
        "const AS_RAMP: array<i32, {}> = array<i32, {}>({});",
        RAMP.len(),
        RAMP.len(),
        list(&RAMP)
    );
    let _ = writeln!(
        s,
        "const AS_STROKES: array<i32, {}> = array<i32, {}>({});",
        EDGE_GLYPHS.len(),
        EDGE_GLYPHS.len(),
        list(&EDGE_GLYPHS)
    );
    for c in ['o', 'O', '@', '-', '_', '^', '<', '>', '/', '\\', '.', '~'] {
        let name = match c {
            'o' => "AS_G_LOW_O",
            'O' => "AS_G_O",
            '@' => "AS_G_AT",
            '-' => "AS_G_DASH",
            '_' => "AS_G_LOW",
            '^' => "AS_G_CARET",
            '<' => "AS_G_LT",
            '>' => "AS_G_GT",
            '/' => "AS_G_SLASH",
            '\\' => "AS_G_BACKSLASH",
            '.' => "AS_G_DOT",
            _ => "AS_G_TILDE",
        };
        let _ = writeln!(s, "const {name}: i32 = {};", index(c));
    }
    s.push_str(
        "\n// Each row's cells (light, place, role and hint, aux: a byte each from the low end).\n",
    );
    let _ = writeln!(s, "fn as_row(y: i32) -> array<u32, {COLS}> {{");
    s.push_str("    switch y {\n");
    let cells = cells();
    for (y, row) in cells.chunks(usize::from(COLS)).enumerate() {
        let words: Vec<String> = row
            .iter()
            .map(|c| format!("0x{:08x}u", c.packed()))
            .collect();
        let _ = writeln!(s, "        case {y}: {{");
        let _ = writeln!(s, "            return array<u32, {COLS}>(");
        for chunk in words.chunks(8) {
            let _ = writeln!(s, "                {},", chunk.join(", "));
        }
        s.push_str("            );\n        }\n");
    }
    let _ = writeln!(
        s,
        "        default: {{\n            return array<u32, {COLS}>();\n        }}"
    );
    s.push_str("    }\n}\n");
    s
}

#[cfg(test)]
#[path = "ascii_grid_tests.rs"]
mod tests;
