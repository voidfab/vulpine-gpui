//! Keep the squarified row breaks for the lifetime of a set of parcels.
//! Re-slicing those rows by current mass, rather than tweening rectangles,
//! preserves both area and disjointness, even halfway through a reversal.
use super::*;
use crate::Fonts;
use gpui::{font, relative, FontWeight, TextAlign, TextRun};

pub struct CostTile {
    pub key: String,
    pub weight: u64,
    pub ink: Rgba,
    pub label: String,
    pub detail: String,
    pub flag: Option<String>,
}

pub struct CostMap {
    pub width: f32,
    pub height: f32,
    pub parcels: Vec<CostTile>,
}

// Don't turn "131 tokens" into "131 t…" when the map narrows. Measure
// after layout: the actual map can be smaller than its design width.
fn fits(width: f32, height: f32, line: f32, bottom: f32) -> bool {
    line + 12. <= width && bottom + 6. <= height
}

struct Row {
    vertical: bool,
    end: usize,
}

// Bruls, Huizing and van Wijk (2000), largest first. Track extrema while
// extending a strip so a dense map only needs a linear pass after sorting.
fn cuts(weights: &[f32], width: f32, height: f32) -> Vec<Row> {
    let (mut w, mut h) = (width as f64, height as f64);
    let total = weights.iter().map(|&n| f64::from(n)).sum::<f64>();
    if total <= 0. || w.min(h) <= 0. {
        return Vec::new();
    }
    let scale = w * h / total;
    let mut rows = Vec::new();
    let mut start = 0;
    while start < weights.len() {
        let short = w.min(h);
        let mut worst = f64::INFINITY;
        let mut area = 0.;
        let mut end = start;
        let largest = weights[start] as f64 * scale;
        for &n in &weights[start..] {
            let smallest = n as f64 * scale;
            let side = (area + smallest) / short;
            let aspect = (largest / side.powi(2)).max(side.powi(2) / smallest);
            if end > start && aspect > worst {
                break;
            }
            end += 1;
            area += smallest;
            worst = aspect;
        }
        rows.push(Row {
            vertical: w >= h,
            end,
        });
        if w >= h {
            w -= area / short;
        } else {
            h -= area / short;
        }
        start = end;
    }
    rows
}

fn layout(rows: &[Row], weights: &[f32], width: f32, height: f32) -> Vec<[f32; 4]> {
    let mut out = vec![[0.; 4]; weights.len()];
    let sum = |ns: &[f32]| ns.iter().map(|&n| f64::from(n)).sum::<f64>();
    let mut left = sum(weights);
    let mut start = 0;
    let mut origin = [0., 0.];
    let mut size = [width as f64, height as f64];
    for row in rows {
        let mass = sum(&weights[start..row.end]);
        let axis = usize::from(!row.vertical);
        let across = 1 - axis;
        if mass > 0. && left > 0. {
            let span = size[axis] * (mass / left).min(1.);
            let mut pos = origin;
            for i in start..row.end {
                let mut dims = size;
                dims[axis] = span;
                dims[across] *= weights[i] as f64 / mass;
                out[i] = [pos[0] as f32, pos[1] as f32, dims[0] as f32, dims[1] as f32];
                pos[across] += dims[across];
            }
            size[axis] -= span;
            origin[axis] += span;
        }
        left -= mass;
        start = row.end;
    }
    out
}

impl CostMap {
    /// Host supplies a positioned box. Parcels with no mass are not drawn;
    /// keep them, and any very small parcels, in an accompanying ledger.
    pub fn draw(
        mut self,
        id: &str,
        fonts: &Fonts,
        board: &mut ReadingBoard<'_>,
    ) -> impl IntoElement + use<> {
        let t = board.t;
        self.parcels.retain(|p| p.weight > 0);
        self.parcels.sort_by(|a, b| a.key.cmp(&b.key));
        let keys = self.parcels.iter().map(|p| &p.key).collect::<Vec<_>>();
        let key = format!("{}-map-{keys:?}", board.instance(id));
        let (w, h) = (self.width, self.height);
        if !w.is_finite() || !h.is_finite() || w.min(h) <= 0. {
            return div();
        }
        let held = board.w.use_keyed_state(
            ElementId::Name(format!("{key}-rows").into()),
            board.app,
            |_, _| {
                let mut order: Vec<_> = (0..self.parcels.len()).collect();
                order.sort_by_key(|&i| std::cmp::Reverse(self.parcels[i].weight));
                let weights: Vec<_> = order
                    .iter()
                    .map(|&i| self.parcels[i].weight as f32)
                    .collect();
                (order, cuts(&weights, w, h))
            },
        );
        let values: Vec<_> = held
            .read(board.app)
            .0
            .iter()
            .map(|&i| self.parcels[i].weight as f32)
            .collect();
        let motion = travel(&key, &values, board.now, board.w, board.app);
        let (order, rows) = held.read(board.app);
        let weights = if motion.opening || motion.levels.iter().all(|&x| x == 0.) {
            &values
        } else {
            &motion.levels
        };
        let tiles = layout(rows, weights, w, h);
        let mut map = div()
            .relative()
            .w_full()
            .max_w(px(w))
            .h(px(h))
            .flex_none()
            .overflow_hidden();
        for (index, [x, y, width, height]) in tiles.into_iter().enumerate() {
            let parcel = &self.parcels[order[index]];
            let ink = parcel.ink;
            let gain = sweep(motion.phase, (x + width * 0.5) / w);
            let highlight = 0.38 + 0.18 * width / w + 0.2 * gain;
            let fonts = fonts.clone();
            let lines = [
                parcel.label.clone(),
                parcel.detail.clone(),
                parcel.weight.to_string(),
                parcel.flag.clone().unwrap_or_default(),
            ];
            let cell = div()
                .absolute()
                .left(relative(x / w))
                .top(px(y))
                .w(relative(width / w))
                .h(px(height))
                .overflow_hidden()
                .bg(glass(
                    mix(t.sunken, ink, highlight),
                    mix(t.sunken, ink, 0.13),
                ))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |b, (), window, cx| {
                            let width = f32::from(b.size.width);
                            let height = f32::from(b.size.height);
                            if width.min(height) < 4. {
                                return;
                            }
                            let o = b.origin;
                            // Nested engraved quarter circles. The traveling light
                            // runs around each parcel without shifting its boundary.
                            let extent = width.min(height) * 0.8;
                            let rings = if extent < 30. { 0 } else { 10 };
                            for j in 1..=rings {
                                let r = extent * j as f32 / 10.;
                                let wave = sweep(motion.phase, j as f32 / 10.);
                                let arc = (0..=24).map(|i| {
                                    let (s, c) =
                                        (i as f32 * std::f32::consts::FRAC_PI_2 / 24.).sin_cos();
                                    at(o, width - r * c, height - r * s)
                                });
                                beam(window, arc, 1. + 2. * wave, alpha(ink, 0.19 + 0.58 * wave));
                            }
                            window.paint_quad(fill(rect(o, 0., 0., width, 2.), ink));
                            window.paint_quad(fill(rect(o, width - 2., 0., 2., height), t.sunken));
                            window.paint_quad(fill(rect(o, 0., height - 2., width, 2.), t.sunken));
                            // Only complete lines. Prefer the exact weight alone
                            // to a clipped label; the full key lives below the map.
                            let mut top = 7.;
                            let mut priced = false;
                            for (i, words) in lines.into_iter().enumerate() {
                                if words.is_empty() || (i == 2 && priced) || (i == 3 && !priced) {
                                    continue;
                                }
                                let mut face = font(if i == 1 || i == 2 {
                                    fonts.mono.clone()
                                } else {
                                    fonts.sans.clone()
                                });
                                if i == 0 {
                                    face.weight = FontWeight::SEMIBOLD;
                                }
                                let em = if i == 0 { fonts.body } else { fonts.small };
                                let run = TextRun {
                                    len: words.len(),
                                    font: face,
                                    color: if i == 3 { t.text } else { t.strong }.into(),
                                    background_color: None,
                                    underline: None,
                                    strikethrough: None,
                                };
                                let line = window.text_system().shape_line(
                                    words.into(),
                                    px(em),
                                    &[run],
                                    None,
                                );
                                let bottom = top + em * 1.4;
                                if fits(width, height, line.width.into(), bottom) {
                                    let _ = line.paint(
                                        at(o, 6., top),
                                        px(bottom - top),
                                        TextAlign::Left,
                                        None,
                                        window,
                                        cx,
                                    );
                                    priced |= i == 1 || i == 2;
                                    top = bottom + 3.;
                                }
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            map = map.child(cell);
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MAP_W: f32 = 640.;
    const MAP_H: f32 = 220.;

    #[test]
    fn narrow_tiles_fit_the_count_without_partial_units() {
        assert!(!fits(66., MAP_H, 72., 24.));
        assert!(fits(66., MAP_H, 22., 24.));
        assert!(!fits(66., 29., 22., 24.));
    }

    fn squarify(sizes: &[u64], w: f32, h: f32) -> Vec<[f32; 4]> {
        let sizes: Vec<_> = sizes.iter().map(|&n| n as f32).collect();
        layout(&cuts(&sizes, w, h), &sizes, w, h)
    }

    #[test]
    fn the_treemap_fills_its_box_with_tiles_as_big_as_their_share() {
        let sizes = [348, 212, 176, 131];
        let r = squarify(&sizes, MAP_W, MAP_H);
        assert_eq!(r.len(), 4);
        let total: u64 = sizes.iter().sum();
        let area: f32 = r.iter().map(|t| t[2] * t[3]).sum();
        assert!((area - MAP_W * MAP_H).abs() < 1.0, "{area}");
        for (t, s) in r.iter().zip(sizes) {
            let want = s as f32 / total as f32 * MAP_W * MAP_H;
            assert!((t[2] * t[3] - want).abs() < 1.0, "{t:?} {want}");
            assert!(t[0] >= -0.01 && t[1] >= -0.01, "{t:?}");
            assert!(
                t[0] + t[2] <= MAP_W + 0.01 && t[1] + t[3] <= MAP_H + 0.01,
                "{t:?}"
            );
            let aspect = (t[2] / t[3]).max(t[3] / t[2]);
            assert!(aspect < 3.0, "squarified, not slivers: {t:?}");
        }
        assert_eq!(squarify(&[0, 0], 10.0, 10.0), [[0.0; 4]; 2]);
        assert!(squarify(&[], 10.0, 10.0).is_empty());
    }

    #[test]
    fn reweight_without_colliding_or_changing_total_area() {
        let plan = cuts(&[80., 40., 10., 5.], 640., 220.);
        for i in 0..=80 {
            let weights = [80. - i as f32, 40., 10., 5. + i as f32];
            let tiles = layout(&plan, &weights, 640., 220.);
            for (k, &[x, y, w, h]) in tiles.iter().enumerate() {
                assert!((w * h - weights[k] / 135. * 640. * 220.).abs() < 0.03);
                for &[a, b, c, d] in &tiles[..k] {
                    assert!(
                        x + w <= a + 0.001
                            || a + c <= x + 0.001
                            || y + h <= b + 0.001
                            || b + d <= y + 0.001
                    );
                }
            }
        }
        let dense = squarify(&[u64::MAX; 1024], 640., 220.);
        assert!(dense.iter().all(|r| (r[2] * r[3] - 137.5).abs() < 0.01));
    }
}
