//! A tracks timeline. Lanes stacked top to bottom over one time span, each lane a quiet groove holding its spans as
//! rounded segments; inside a segment, short vertical strokes (a waveform's rhythm, seeded by the span, never random
//! per frame); a playhead across every lane. The ruler's words are the caller's.
//!
//! `reveal` is the time the timeline has been drawn up to: spans grow to it as the playhead scrubs, so a turn plays
//! out left to right, and the lane under the playhead glows.

use gpui::Rgba;

use super::cell_grid;
use super::fx::{self, glow};
use super::{share, Chart};
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// One lane: its spans (start, end, in the timeline's units) and its color; a muted lane draws grey.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub spans: Vec<(f32, f32)>,
    pub color: Rgba,
    pub muted: bool,
}

/// Lanes across `span`.
#[derive(Clone, Debug, PartialEq)]
pub struct Swimlanes {
    pub lanes: Vec<Lane>,
    pub span: (f32, f32),
    /// The groove and the muted color.
    pub groove: Rgba,
    pub quiet: Rgba,
    /// The playhead's time and color.
    pub playhead: Option<(f32, Rgba)>,
    /// Drawn up to this time (the span's end: everything).
    pub reveal: f32,
}

/// A lane's share of its row (the rest is the gap between lanes).
pub const LANE: f32 = 0.72;

impl Swimlanes {
    pub fn new(lanes: Vec<Lane>, span: (f32, f32), groove: Rgba, quiet: Rgba) -> Self {
        Swimlanes {
            lanes,
            span,
            groove,
            quiet,
            playhead: None,
            reveal: span.1,
        }
    }

    pub fn playhead(mut self, at: f32, color: Rgba) -> Self {
        self.playhead = Some((at, color));
        self
    }

    pub fn reveal(mut self, at: f32) -> Self {
        self.reveal = at;
        self
    }

    /// A time's x in a `w` px box.
    pub fn x(&self, t: f32, w: f32) -> f32 {
        w * share(t, self.span)
    }

    /// Lane `i`'s groove: (y, height).
    pub fn lane_box(&self, i: usize, h: f32) -> (f32, f32) {
        let row = h / self.lanes.len().max(1) as f32;
        let lh = row * LANE;
        (row * i as f32 + (row - lh) / 2.0, lh)
    }

    /// The spans' rects in a lane, cut at `reveal`: (x, width).
    pub fn cut(&self, lane: &Lane, w: f32) -> Vec<(f32, f32)> {
        let end = self.x(self.reveal.min(self.span.1), w);
        lane.spans
            .iter()
            .filter_map(|(a, b)| {
                let (x0, x1) = (self.x(*a, w), self.x(*b, w).min(end));
                (x1 - x0 >= 1.0).then_some((x0, x1 - x0))
            })
            .collect()
    }
}

/// The fill inside a groove. Effects on a span use the same inset as its ink.
pub(crate) fn span_box(x: f32, width: f32, y: f32, height: f32) -> (f32, f32, f32, f32) {
    let inset = 2.0;
    (
        x + inset * 0.5,
        y + inset,
        (width - inset).max(1.0),
        height - 2.0 * inset,
    )
}

/// A stroke's height (0.2..1) at stroke `k` of a span seeded by `seed`: a fixed rhythm per span.
fn stroke(seed: f32, k: u32) -> f32 {
    let v = ((seed * 12.9898 + k as f32 * 78.233).sin() * 43_758.547)
        .fract()
        .abs();
    0.25 + 0.75 * v * (0.6 + 0.4 * ((k as f32) * 0.9 + seed).sin().abs())
}

impl Chart for Swimlanes {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.lanes.is_empty() {
            return Vec::new();
        }
        if look == PaintMode::Ascii {
            let grid = cell_grid::text(w, h);
            let (cols, rows) = (grid.cols, grid.rows);
            if cols == 0 || rows == 0 {
                return Vec::new();
            }
            let line = grid.cell.1;
            let head = self
                .playhead
                .map(|(t, _)| cell_grid::bin(grid, self.x(t, w)));
            let mut out = Vec::new();
            for (i, lane) in self.lanes.iter().enumerate() {
                let mut cells = vec!['·'; cols];
                for (x, sw) in self.cut(lane, w) {
                    let c0 = cell_grid::bin(grid, x);
                    let c1 = cell_grid::bin(grid, x + sw) + 1;
                    for (k, cell) in cells.iter_mut().enumerate().take(c1.min(cols)).skip(c0) {
                        *cell = if lane.muted {
                            '░'
                        } else if k == c0 && c1 > c0 + 1 {
                            '▐'
                        } else if k + 1 == c1 && c1 > c0 + 1 {
                            '▌'
                        } else {
                            '█'
                        };
                    }
                }
                if let Some(c) = head {
                    cells[c] = '│';
                }
                let ty =
                    grid.y(((i as f32 + 0.5) * rows as f32 / self.lanes.len() as f32) as usize);
                if ty + line <= h + 0.5 {
                    let color = if lane.muted { self.quiet } else { lane.color };
                    out.extend(fx::ascii_at(
                        vec![cells.into_iter().collect()],
                        grid.x0,
                        ty,
                        color,
                    ));
                }
            }
            return out;
        }
        let (mut grooves, mut spans, mut strokes) = (Vec::new(), Vec::new(), Vec::new());
        let head_x = self.playhead.map(|(t, _)| self.x(t, w));
        for (i, lane) in self.lanes.iter().enumerate() {
            let (y, lh) = self.lane_box(i, h);
            grooves.push(Figure::Rect {
                x: 0.0,
                y,
                w,
                h: lh,
                color: self.groove,
                radius: (lh / 4.0).min(6.0),
            });
            let color = if lane.muted { self.quiet } else { lane.color };
            for (j, (x, sw)) in self.cut(lane, w).into_iter().enumerate() {
                let under = head_x.is_some_and(|hx| hx >= x && hx <= x + sw);
                let (sx, sy, sw, sh) = span_box(x, sw, y, lh);
                spans.push(Figure::Rect {
                    x: sx,
                    y: sy,
                    w: sw,
                    h: sh,
                    color: if lane.muted {
                        with_alpha(color, 0.16)
                    } else if under {
                        color
                    } else {
                        with_alpha(color, color.a * 0.88)
                    },
                    radius: (sh / 4.0).min(5.0),
                });
                // The strokes: dark on a lit span, grey on a muted one, every 4 px.
                let ink = if lane.muted {
                    with_alpha(color, 0.75)
                } else {
                    Rgba {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.55,
                    }
                };
                let seed = i as f32 * 7.0 + j as f32 * 3.1 + x * 0.01;
                let count = ((sw - 6.0) / 4.0).floor().max(0.0) as u32;
                for k in 0..count {
                    let sh2 = (sh - 6.0).max(1.0)
                        * if look == PaintMode::Pixel {
                            stroke(i as f32, k.min(count - 1 - k))
                        } else {
                            stroke(seed, k)
                        };
                    strokes.push(Figure::Rect {
                        x: sx + (sw - 1.6) / 2.0 + (k as f32 - (count - 1) as f32 / 2.0) * 4.0,
                        y: sy + (sh - sh2) / 2.0,
                        w: 1.6,
                        h: sh2,
                        color: ink,
                        radius: 0.8,
                    });
                }
            }
        }
        let mut out = fx::relook(grooves, look, w, h);
        if look == PaintMode::Flat {
            // The span under the playhead glows: the selective light.
            let lit: Vec<Figure> = spans
                .iter()
                .filter(|s| {
                    matches!(s, Figure::Rect { x, w: sw, color, .. }
                    if color.a >= 0.99 && head_x.is_some_and(|hx| hx >= *x && hx <= x + sw))
                })
                .cloned()
                .collect();
            out.extend(glow(&lit, 4.0, 0.3, w, h));
        }
        out.extend(fx::relook(spans, look, w, h));
        if matches!(look, PaintMode::Flat | PaintMode::Crt | PaintMode::Pixel) {
            out.extend(fx::relook(strokes, look, w, h));
        }
        if let Some((t, color)) = self.playhead {
            let x = self.x(t, w).clamp(1.0, w - 1.0);
            let head = vec![Figure::Rect {
                x: x - 1.0,
                y: 0.0,
                w: 2.0,
                h,
                color,
                radius: 1.0,
            }];
            out.extend(fx::relook(head, look, w, h));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn tracks() -> Swimlanes {
        let lane = |spans: Vec<(f32, f32)>, color, muted| Lane {
            spans,
            color: rgb(color),
            muted,
        };
        Swimlanes::new(
            vec![
                lane(vec![(0.0, 29.0)], 0x8d929b, true),
                lane(vec![(0.0, 29.0)], 0x2fd3a4, false),
                lane(vec![(0.0, 10.0), (17.0, 23.0)], 0x7a5cff, false),
                lane(vec![(12.0, 16.5), (24.0, 28.5)], 0xe0409a, false),
            ],
            (0.0, 29.0),
            rgb(0x2a2c30),
            rgb(0x6b6f76),
        )
        .playhead(15.0, rgb(0xffffff))
    }

    #[test]
    fn spans_are_cut_at_the_reveal_time() {
        let t = tracks().reveal(14.0);
        let lane = &t.lanes[3];
        let cut = t.cut(lane, 290.0);
        assert_eq!(cut.len(), 1);
        assert!((cut[0].0 - 120.0).abs() < 0.01 && (cut[0].1 - 20.0).abs() < 0.01);
        assert!(tracks().reveal(0.0).cut(lane, 290.0).is_empty());
        assert_eq!(stroke(1.0, 3), stroke(1.0, 3));
    }

    #[test]
    fn every_look_paints_inside_the_box_and_only_ascii_writes() {
        for look in PaintMode::ALL {
            let shapes = tracks().shapes(look, 400.0, 160.0);
            assert!(!shapes.is_empty(), "{look:?}");
            fx::inside(&shapes, 400.0, 160.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
            assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
        }
    }
}
