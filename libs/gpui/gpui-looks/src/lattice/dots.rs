//! The thinking lattice as round dots: the same nodes the WGSL lattice draws (one per cell, jittered
//! by the same PCG hash, tied to the right, lower and one-in-two diagonal neighbours), sampled as dots a host paints as
//! GPUI quads, so a phone draws a Mac window's lattice in the dot screen's language with no GPU pass of its own.
//!
//! - **Nodes** are dots, dim at rest and lit with the [`Drive`]'s glow; **edges** are rows of small dots.
//! - **The model at work:** each edge carries one pulse per beat, kept by the activity (the shader's own beat, hash and
//!   trail), drawn as a bright dot and its fading trail; **the reply's tokens** run fast and white the same way.
//! - **A tool call** rings out from the hub node (a third of the way in, mid-height) as three rings of dots.
//! - **The provider wait:** a slow amber sweep crosses the lattice, lighting the nodes and edges it passes.
//!
//! Plain numbers in, plain dots out ([`Dot`], the listening dots' own type, so one painter draws both). The same drive,
//! box and colors give the same dots. No vulpine type.

use super::{Drive, LatticeColors, JITTER};
use crate::aura::dots::Dot;

/// A node's radius, a share of the cell.
pub const NODE: f32 = 0.085;
/// An edge dot's radius, a share of the cell.
pub const EDGE_DOT: f32 = 0.03;
/// The gap between an edge's dots, a share of the cell.
pub const EDGE_STEP: f32 = 0.24;
/// A pulse's or a token's head, a share of the cell.
pub const HEAD: f32 = 0.085;
/// A tool ring's dots: one per this share of the cell along the ring.
pub const RING_STEP: f32 = 0.3;

/// PCG's output permutation (Jarzynski and Olano, JCGT 2020): vulpine-gpui-motion's WGSL `pcg`, on the CPU.
pub fn pcg(v: u32) -> u32 {
    let s = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let w = ((s >> ((s >> 28) + 4)) ^ s).wrapping_mul(277_803_737);
    (w >> 22) ^ w
}

/// The top 24 bits of a hash as 0..1 (WGSL's `hash_unit`).
pub fn hash_unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// One hash per cell: its node's jitter (bits 0-14 and 16-30) and whether it has a diagonal (bit 15).
pub fn cell_hash(c: [i32; 2]) -> u32 {
    pcg((c[0] as u32) ^ pcg((c[1] as u32).wrapping_add(2_654_435_769)))
}

/// A cell's node, in cells.
pub fn node_at(c: [i32; 2], h: u32) -> [f32; 2] {
    let j = [
        (h & 32_767) as f32 / 32_767.0 - 0.5,
        ((h >> 16) & 32_767) as f32 / 32_767.0 - 0.5,
    ];
    [
        c[0] as f32 + 0.5 + j[0] * JITTER,
        c[1] as f32 + 0.5 + j[1] * JITTER,
    ]
}

fn beat_unit(e: u32, beat: f32, salt: u32) -> f32 {
    hash_unit(pcg(e
        ^ ((beat.floor() as i32) as u32)
            .wrapping_mul(2_246_822_519)
            .wrapping_add(salt)))
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn with_alpha(c: [f32; 4], alpha: f32) -> [f32; 4] {
    [c[0], c[1], c[2], alpha.clamp(0.0, 1.0)]
}

/// The lattice over a box `size` px with cells `cell` px wide, as dots. Nothing outside the box.
pub fn dots(drive: &Drive, colors: &LatticeColors, size: [f32; 2], cell: f32) -> Vec<Dot> {
    let mut out = Vec::new();
    dots_into(drive, colors, size, cell, &mut out);
    out
}

/// [`dots`] into `out`, cleared first, so a host that paints every frame keeps one buffer.
pub fn dots_into(
    drive: &Drive,
    colors: &LatticeColors,
    size: [f32; 2],
    cell: f32,
    out: &mut Vec<Dot>,
) {
    out.clear();
    let [w, h] = size;
    if w <= 0.0 || h <= 0.0 || cell <= 0.0 {
        return;
    }
    let inside = |p: [f32; 2], r: f32| p[0] >= -r && p[1] >= -r && p[0] <= w + r && p[1] <= h + r;
    let put = |out: &mut Vec<Dot>, p: [f32; 2], radius: f32, color: [f32; 4]| {
        if color[3] > 0.01 && radius > 0.0 && inside(p, 0.0) {
            out.push(Dot {
                center: p,
                radius,
                color,
                square: false,
            });
        }
    };
    let lit = 0.18 + 0.82 * drive.glow.clamp(0.0, 1.0);
    let span = [w / cell, h / cell];
    // the provider wait's sweep: its column, in cells, and how much it lights a node at `x` (cells)
    let sweep_x = fract(drive.time * 0.35) * (span[0] + 6.0) - 3.0;
    let sweep = |x: f32| {
        if drive.wait <= 0.0 {
            0.0
        } else {
            let d = x - sweep_x;
            (-d * d * 0.6).exp() * drive.wait
        }
    };
    let px = |c: [f32; 2]| [c[0] * cell, c[1] * cell];
    let (cols, rows) = (span[0].ceil() as i32, span[1].ceil() as i32);
    let mut heads: Vec<Dot> = Vec::new();
    for y in -1..=rows {
        for x in -1..=cols {
            let c = [x, y];
            let hc = cell_hash(c);
            let a = node_at(c, hc);
            for k in 0..3u32 {
                if k == 2 && hc & 32_768 == 0 {
                    continue;
                }
                let to = match k {
                    0 => [x + 1, y],
                    1 => [x, y + 1],
                    _ => [x + 1, y + 1],
                };
                let b = node_at(to, cell_hash(to));
                let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
                let at = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                // the edge: a row of small dots between the nodes
                let n = ((len / EDGE_STEP).floor() as usize).max(2);
                for i in 1..n {
                    let p = at(i as f32 / n as f32);
                    let glow = sweep(p[0]);
                    let color = mix(colors.edge, colors.wait, (0.9 * glow).min(1.0));
                    put(
                        out,
                        px(p),
                        EDGE_DOT * cell,
                        with_alpha(color, 0.3 + 0.45 * lit + 0.5 * glow),
                    );
                }
                let e = pcg(hc ^ k.wrapping_mul(668_265_263).wrapping_add(374_761_393));
                // the model at work: one pulse per edge per beat, kept by the activity (none at 0)
                if drive.activity > 1e-4 {
                    let beat = drive.time * 0.6 + hash_unit(e);
                    if beat_unit(e, beat, 1) < drive.activity {
                        let head = fract(beat);
                        let tint = (e & 255) as f32 / 255.0;
                        let color = mix(colors.pulse, colors.tool, 0.25 * tint);
                        for (i, behind) in [0.0f32, 0.09, 0.18].into_iter().enumerate() {
                            if head - behind >= 0.0 {
                                let fade = (-behind * 8.0).exp();
                                heads.push(Dot {
                                    center: px(at(head - behind)),
                                    radius: HEAD * cell * (1.0 - 0.22 * i as f32),
                                    color: with_alpha(color, fade),
                                    square: false,
                                });
                            }
                        }
                    }
                }
                // the reply's tokens: fast and white, as many as the stream's rate
                if drive.tokens > 1e-4 {
                    let tb = drive.time * 2.4 + ((e >> 8) & 65_535) as f32 / 65_535.0;
                    if beat_unit(e, tb, 2) < drive.tokens * 0.6 {
                        let head = fract(tb);
                        for (i, behind) in [0.0f32, 0.05].into_iter().enumerate() {
                            if head - behind >= 0.0 {
                                heads.push(Dot {
                                    center: px(at(head - behind)),
                                    radius: HEAD * cell * (1.0 - 0.3 * i as f32),
                                    color: with_alpha(colors.token, (-behind * 20.0).exp()),
                                    square: false,
                                });
                            }
                        }
                    }
                }
            }
            // the node, lit with the work and the sweep
            let glow = sweep(a[0]);
            let base = mix(colors.edge, colors.pulse, lit);
            let color = mix(base, colors.wait, (0.6 * glow).min(1.0));
            put(
                out,
                px(a),
                NODE * cell,
                with_alpha(color, 0.55 + 0.45 * lit),
            );
        }
    }
    // a tool call: rings of dots from the hub node
    if drive.tool >= 0.0 {
        let hc = [(span[0] / 3.0) as i32, (span[1] / 2.0) as i32];
        let hub = node_at(hc, cell_hash(hc));
        for n in 0..3 {
            let ring = drive.tool * 3.2 - n as f32 * 0.8;
            if ring > 0.0 {
                let fade = (-ring * 0.35).exp() * (1.0 - drive.tool / 2.4);
                let count = ((std::f32::consts::TAU * ring / RING_STEP).ceil() as usize).max(8);
                for i in 0..count {
                    let t = i as f32 / count as f32 * std::f32::consts::TAU;
                    let p = [hub[0] + ring * t.cos(), hub[1] + ring * t.sin()];
                    heads.push(Dot {
                        center: px(p),
                        radius: EDGE_DOT * 1.6 * cell,
                        color: with_alpha(colors.tool, fade),
                        square: false,
                    });
                }
            }
        }
        heads.push(Dot {
            center: px(hub),
            radius: NODE * 1.6 * cell,
            color: with_alpha(colors.tool, 1.0),
            square: false,
        });
    }
    // the moving heads over the still lattice
    for d in heads {
        put(out, d.center, d.radius, d.color);
    }
}

#[cfg(test)]
#[path = "dots_tests.rs"]
mod tests;
