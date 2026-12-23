//! The swarm's shapes: each one a list of targets, as many as the dots, so no dot is ever without a place.

use std::f32::consts::{PI, TAU};

/// The most dots a swarm holds.
pub const SWARM_CAP: usize = 2_000;
/// The eye's distance from a ball's middle, in radii: near enough that the near side reads larger.
const EYE: f32 = 3.4;
/// The dots a lit cell is laid out for, first rung; each rung holds four times the last.
const CELL_RUNG: usize = 12;
/// How much of a cell's pitch a full cell's dots fill, from its middle.
const CELL_FILL: f32 = 0.48;

/// One place in a shape: where, and how near (0 the far side of a ball, 1 the near side or a flat shape).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwarmTarget {
    pub x: f32,
    pub y: f32,
    pub shade: f32,
}

impl SwarmTarget {
    const fn flat(x: f32, y: f32) -> SwarmTarget {
        SwarmTarget { x, y, shade: 1.0 }
    }
}

/// A shape the dots can stand in: one target a dot, all of them distinct places.
#[derive(Clone, Debug, PartialEq)]
pub struct SwarmShape {
    targets: Vec<SwarmTarget>,
}

fn dots(n: usize) -> usize {
    n.clamp(1, SWARM_CAP)
}

impl SwarmShape {
    /// The places a host lays out itself (cut at [`SWARM_CAP`]; none becomes one at the origin).
    pub fn of(mut targets: Vec<SwarmTarget>) -> SwarmShape {
        targets.truncate(SWARM_CAP);
        if targets.is_empty() {
            targets.push(SwarmTarget::flat(0.0, 0.0));
        }
        SwarmShape { targets }
    }

    pub fn targets(&self) -> &[SwarmTarget] {
        &self.targets
    }

    /// How many dots stand in it.
    pub fn len(&self) -> usize {
        self.targets.len()
    }

    /// Never: a shape holds at least one place.
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    /// `n` dots in rows of `cols`, one square pitch, as large as fits `area` (x, y, w, h) and centered in it.
    pub fn grid(n: usize, cols: usize, area: [f32; 4]) -> SwarmShape {
        let n = dots(n);
        let cols = cols.clamp(1, n);
        let rows = n.div_ceil(cols);
        let [x, y, w, h] = area;
        let pitch = (w / cols as f32).min(h / rows as f32);
        let x0 = x + (w - pitch * (cols - 1) as f32) * 0.5;
        let y0 = y + (h - pitch * (rows - 1) as f32) * 0.5;
        SwarmShape::of(
            (0..n)
                .map(|i| {
                    let (c, r) = ((i % cols) as f32, (i / cols) as f32);
                    SwarmTarget::flat(x0 + c * pitch, y0 + r * pitch)
                })
                .collect(),
        )
    }

    /// `n` dots in `rows` circles between the radii `r0` and `r1` round `centre`, each circle holding its share by its
    /// length.
    pub fn ring(n: usize, centre: (f32, f32), r0: f32, r1: f32, rows: usize) -> SwarmShape {
        let n = dots(n);
        let rows = rows.clamp(1, n);
        let radius = |i: usize| {
            if rows == 1 {
                (r0 + r1) * 0.5
            } else {
                r0 + (r1 - r0) * i as f32 / (rows - 1) as f32
            }
        };
        let whole: f32 = (0..rows).map(radius).sum::<f32>().max(1e-3);
        let mut out = Vec::with_capacity(n);
        let mut length = 0.0;
        for i in 0..rows {
            let r = radius(i);
            length += r;
            // the running share, so the last circle always takes what is left
            let upto = if i + 1 == rows {
                n
            } else {
                ((n as f32 * length / whole).round() as usize).min(n)
            };
            let here = upto.saturating_sub(out.len());
            for k in 0..here {
                // every other circle half a step on, as bricks lie
                let a = (k as f32 + 0.5 * (i % 2) as f32) / here as f32 * TAU - PI * 0.5;
                out.push(SwarmTarget::flat(
                    centre.0 + r * a.cos(),
                    centre.1 + r * a.sin(),
                ));
            }
        }
        SwarmShape::of(out)
    }

    /// `n` dots spread evenly over a ball seen in perspective, still, its outline `r` from `centre`; `shade` is how
    /// near each one is, so a host can draw the far side small and faint.
    pub fn ball(n: usize, centre: (f32, f32), r: f32) -> SwarmShape {
        let n = dots(n);
        let turn = PI * (3.0 - 5.0_f32.sqrt());
        // the outline of a unit ball from EYE radii off
        let outline = EYE / (EYE * EYE - 1.0).sqrt();
        // tipped, so the winding's pole is neither on the outline nor in the middle
        let (st, ct) = 0.6_f32.sin_cos();
        SwarmShape::of(
            (0..n)
                .map(|i| {
                    let v = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
                    let flat = (1.0 - v * v).sqrt();
                    let (s, c) = (i as f32 * turn).sin_cos();
                    let (x, z) = (flat * c, flat * s);
                    let (y, z) = (v * ct - z * st, v * st + z * ct);
                    let near = EYE / (EYE - z) / outline;
                    SwarmTarget {
                        x: centre.0 + r * x * near,
                        y: centre.1 + r * y * near,
                        shade: (0.5 + 0.5 * z).clamp(0.0, 1.0),
                    }
                })
                .collect(),
        )
    }

    /// `n` dots shared over the lit cells of a board `cols` wide (`lit` row by row: a word in a dot font, say), centered
    /// in `area`. Each cell fills from its middle outward by one fixed winding, so two boards that differ in a few
    /// cells differ in few places.
    pub fn cells(n: usize, cols: usize, lit: &[bool], area: [f32; 4]) -> SwarmShape {
        let n = dots(n);
        let cols = cols.max(1);
        let rows = lit.len().div_ceil(cols).max(1);
        let mut on: Vec<usize> = (0..lit.len()).filter(|i| lit[*i]).collect();
        if on.is_empty() {
            on = (0..cols * rows).collect();
        }
        let [x, y, w, h] = area;
        let pitch = (w / cols as f32).min(h / rows as f32);
        let x0 = x + (w - pitch * (cols - 1) as f32) * 0.5;
        let y0 = y + (h - pitch * (rows - 1) as f32) * 0.5;
        let (each, over) = (n / on.len(), n % on.len());
        let mut room = CELL_RUNG;
        while room < each {
            room *= 4;
        }
        let turn = PI * (3.0 - 5.0_f32.sqrt());
        let mut out = Vec::with_capacity(n);
        for (at, cell) in on.iter().enumerate() {
            let (cx, cy) = (
                x0 + (cell % cols) as f32 * pitch,
                y0 + (cell / cols) as f32 * pitch,
            );
            for k in 0..each + usize::from(at < over) {
                let r = CELL_FILL * pitch * ((k as f32 + 0.5) / room as f32).sqrt();
                let (s, c) = (k as f32 * turn).sin_cos();
                out.push(SwarmTarget::flat(cx + r * c, cy + r * s));
            }
        }
        SwarmShape::of(out)
    }

    /// `n` dots along the edge of a picture's solid part (`alpha` row by row, `cols` wide, solid from `solid` up),
    /// centered in `area`: the edge first, then as many layers in from it as the dots need.
    pub fn outline(n: usize, cols: usize, alpha: &[u8], solid: u8, area: [f32; 4]) -> SwarmShape {
        let n = dots(n);
        let cols = cols.max(1);
        let rows = alpha.len() / cols;
        let count = alpha[..cols * rows].iter().filter(|a| **a >= solid).count();
        if count == 0 {
            return SwarmShape::grid(n, (n as f32).sqrt().ceil() as usize, area);
        }
        // each pixel cut into `cut` x `cut` until the solid part holds every dot
        let mut cut = 1;
        while count * cut * cut < n {
            cut += 1;
        }
        let (gw, gh) = (cols * cut, rows * cut);
        let mut left: Vec<bool> = (0..gw * gh)
            .map(|i| alpha[(i / gw / cut) * cols + (i % gw) / cut] >= solid)
            .collect();
        let mut picked: Vec<usize> = Vec::with_capacity(n);
        while picked.len() < n {
            let layer: Vec<usize> = (0..gw * gh)
                .filter(|i| {
                    let (c, r) = (i % gw, i / gw);
                    left[*i]
                        && (c == 0
                            || r == 0
                            || c + 1 == gw
                            || r + 1 == gh
                            || !left[i - 1]
                            || !left[i + 1]
                            || !left[i - gw]
                            || !left[i + gw])
                })
                .collect();
            for i in &layer {
                left[*i] = false;
            }
            let want = n - picked.len();
            if layer.len() <= want {
                picked.extend(layer);
            } else {
                picked.extend((0..want).map(|k| layer[k * layer.len() / want]));
            }
        }
        let [x, y, w, h] = area;
        let pitch = (w / gw as f32).min(h / gh as f32);
        let x0 = x + (w - pitch * (gw - 1) as f32) * 0.5;
        let y0 = y + (h - pitch * (gh - 1) as f32) * 0.5;
        SwarmShape::of(
            picked
                .into_iter()
                .map(|i| {
                    SwarmTarget::flat(x0 + (i % gw) as f32 * pitch, y0 + (i / gw) as f32 * pitch)
                })
                .collect(),
        )
    }
}
