//! Triangle lists for the square inks. Figure generation stays pure, and light, text, rounded marks and strokes
//! remain painter-order barriers. Only disjoint device rectangles can move into an earlier ink's path: a heat
//! tile has a ground *under* its grain, and two translucent marks over one pixel must still blend twice.
use gpui::{point, px, App, Bounds, Path, PathVertex, Pixels, Rgba, Window};
use vulpine_gpui_components::look::{self, Figure};
use vulpine_gpui_looks::paint::PaintMode;

pub(super) fn paint(
    mode: PaintMode,
    shapes: &[Figure],
    origin: (f32, f32),
    window: &mut Window,
    cx: &mut App,
) {
    if matches!(mode, PaintMode::Dither | PaintMode::Pixel) {
        squares(shapes, origin, window, cx);
    } else {
        look::paint(shapes, origin, window, cx);
    }
}

fn square(shape: &Figure) -> bool {
    matches!(shape, Figure::Rect { radius: 0.0, .. })
}

pub(super) fn squares(shapes: &[Figure], origin: (f32, f32), window: &mut Window, cx: &mut App) {
    for run in shapes.chunk_by(|a, b| square(a) == square(b)) {
        if !square(&run[0]) {
            look::paint(run, origin, window, cx);
            continue;
        }
        for (ink, path) in paths(run, origin, window.scale_factor().max(1.0)) {
            window.paint_path(path, ink);
        }
    }
}

#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    fn intersects(self, b: Self) -> bool {
        self.x < b.right && self.right > b.x && self.y < b.bottom && self.bottom > b.y
    }
}

// Accumulate the four extents as scalars. GPUI only needs the box once, when the whole path is ready.
struct Batch {
    ink: Rgba,
    bounds: Rect,
    path: Path<Pixels>,
}

impl Batch {
    fn append(&mut self, rect: Rect) {
        let b = &mut self.bounds;
        b.x = b.x.min(rect.x);
        b.y = b.y.min(rect.y);
        b.right = b.right.max(rect.right);
        b.bottom = b.bottom.max(rect.bottom);
        // Solid triangles share the same diagonal and st=(0,1) at all six vertices.
        let vertex = |x, y| PathVertex {
            xy_position: point(px(x), px(y)),
            st_position: point(0.0, 1.0),
            content_mask: Default::default(),
        };
        let v = &mut self.path.vertices;
        v.push(vertex(rect.x, rect.y));
        v.push(vertex(rect.right, rect.y));
        v.push(vertex(rect.right, rect.bottom));
        v.push(vertex(rect.x, rect.y));
        v.push(vertex(rect.right, rect.bottom));
        v.push(vertex(rect.x, rect.bottom));
    }
    fn finish(mut self) -> (Rgba, Path<Pixels>) {
        let b = self.bounds;
        self.path.bounds =
            Bounds::from_corners(point(px(b.x), px(b.y)), point(px(b.right), px(b.bottom)));
        (self.ink, self.path)
    }
}

// Keep a small spatial index for the run. Buckets are 8 points wide at normal chart sizes, capped in both
// dimensions for outlying coordinates. Checking the actual bounds avoids false barriers between neighbors.
struct Coverage {
    cols: usize,
    rows: usize,
    tiles: Vec<Vec<(Rect, usize)>>,
}

impl Coverage {
    fn new(run: &[Figure]) -> Self {
        let (mut width, mut height) = (0.0f32, 0.0f32);
        for shape in run {
            if let Figure::Rect { x, y, w, h, .. } = shape {
                width = width.max(x + w);
                height = height.max(y + h);
            }
        }
        let cols = ((width / 8.0) as usize).min(511) + 1;
        let rows = ((height / 8.0) as usize).min(511) + 1;
        Self {
            cols,
            rows,
            tiles: vec![Vec::new(); cols * rows],
        }
    }

    /// Earliest path into which `rect` can be placed, or `next` for a new layer. Store it on the way back out.
    fn insert(&mut self, rect: Rect, origin: (f32, f32), candidate: usize, next: usize) -> usize {
        let x = |v: f32| (((v - origin.0) / 8.0) as usize).min(self.cols - 1);
        let y = |v: f32| (((v - origin.1) / 8.0) as usize).min(self.rows - 1);
        let (x0, x1) = (x(rect.x), x(rect.right));
        let (y0, y1) = (y(rect.y), y(rect.bottom));
        let mut slot = candidate;
        for row in y0..=y1 {
            for tile in &self.tiles[row * self.cols + x0..=row * self.cols + x1] {
                if tile
                    .iter()
                    .rev()
                    .any(|&(b, i)| i >= slot && rect.intersects(b))
                {
                    slot = next;
                    break;
                }
            }
        }
        for row in y0..=y1 {
            for tile in &mut self.tiles[row * self.cols + x0..=row * self.cols + x1] {
                tile.push((rect, slot));
            }
        }
        slot
    }
}

/// Bars and areas come out one column at a time. Prove that these columns and the marks *within* each
/// column are disjoint, in either vertical direction, before dispensing with the overlap index. A subpixel
/// span is not safe here: device_span can grow it past its neighbor when snapping to one device pixel.
fn disjoint_columns(run: &[Figure], scale: f32) -> bool {
    let (mut left, mut right, mut low, mut high) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0.0, 0.0);
    for shape in run {
        let Figure::Rect { x, y, w, h, .. } = *shape else {
            return false;
        };
        if w * scale < 1.0 || h * scale < 1.0 {
            return false;
        }
        if x >= right {
            (left, right, low, high) = (x, x + w, y, y + h);
        } else if x == left && x + w == right && y >= high {
            high = y + h;
        } else if x == left && x + w == right && y + h <= low {
            low = y;
        } else {
            return false;
        }
    }
    true
}

pub(super) fn paths(run: &[Figure], origin: (f32, f32), scale: f32) -> Vec<(Rgba, Path<Pixels>)> {
    let mut out: Vec<Batch> = Vec::new();
    let mut last = 0;
    let mut coverage = (!disjoint_columns(run, scale)).then(|| Coverage::new(run));
    let mut latest = std::collections::BTreeMap::new();
    for shape in run {
        let Figure::Rect {
            x, y, w, h, color, ..
        } = *shape
        else {
            continue;
        };
        if !(w > 0.0 && h > 0.0 && color.a > 0.0) {
            continue;
        }
        let (x, w) = look::device_span(origin.0 + x, w, scale);
        let (y, h) = look::device_span(origin.1 + y, h, scale);
        let rect = Rect {
            x,
            y,
            right: x + w,
            bottom: y + h,
        };
        // Almost every bar has one ink throughout, or alternates two levels of it. Avoid a
        // map lookup on the common consecutive case, still indexing long ramps logarithmically.
        if coverage.is_none() && !out.is_empty() && out[last].ink == color {
            out[last].append(rect);
            continue;
        }
        let key = [
            color.r.to_bits(),
            color.g.to_bits(),
            color.b.to_bits(),
            color.a.to_bits(),
        ];
        let index = latest.entry(key).or_insert(out.len());
        if let Some(ref mut layers) = coverage {
            *index = layers.insert(rect, origin, *index, out.len());
        }
        if *index == out.len() {
            let mut path = Path::new(point(px(x), px(y)));
            if out.is_empty() {
                path.vertices.reserve(run.len().min(16_384) * 6);
            }
            out.push(Batch {
                ink: color,
                bounds: rect,
                path,
            });
        }
        last = *index;
        out[last].append(rect);
    }
    out.into_iter().map(Batch::finish).collect()
}
