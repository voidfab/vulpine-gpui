//! Shared pure placement rules for native children, in window points.
//! Carried from the kit's webpanel geometry without changing rounding.

pub type Rect4 = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    Composed { surface_px: [i32; 4], view: Rect4 },
    Direct { view: Rect4 },
    Hidden,
}

pub fn placement(bounds: Rect4, mask: Rect4, scale: f32, composed: bool) -> Placement {
    let [x, y, w, h] = bounds;
    if w < 1.0 || h < 1.0 {
        return Placement::Hidden;
    }
    let px = |v: f32| (v * scale).round() as i32;
    if contains(mask, bounds) {
        return if composed {
            Placement::Composed {
                surface_px: [px(x), px(y), px(w), px(h)],
                view: [0.0, 0.0, w, h],
            }
        } else {
            Placement::Direct { view: bounds }
        };
    }
    let clip = intersection(bounds, mask);
    if !composed || clip[2] < 1.0 || clip[3] < 1.0 {
        return Placement::Hidden;
    }
    let (left, top) = (px(clip[0]), px(clip[1]));
    let surface_px = [
        left,
        top,
        px(clip[0] + clip[2]) - left,
        px(clip[1] + clip[3]) - top,
    ];
    Placement::Composed {
        surface_px,
        view: [x - left as f32 / scale, y - top as f32 / scale, w, h],
    }
}

pub fn intersection(a: Rect4, b: Rect4) -> Rect4 {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)]
}

/// A child view clipped to `mask` (the scroll area a surface sits in): the view's frame is the part of `bounds` inside
/// the mask, and the surface's layer sits at `layer` inside that view (its own origin, negative where the mask cut it),
/// keeping the whole `bounds` size. `None` when nothing of it is inside the mask.
pub fn clipped(bounds: Rect4, mask: Rect4) -> Option<(Rect4, [f32; 2])> {
    if bounds[2] < 1.0 || bounds[3] < 1.0 {
        return None;
    }
    let view = intersection(bounds, mask);
    if view[2] < 1.0 || view[3] < 1.0 {
        return None;
    }
    Some((view, [bounds[0] - view[0], bounds[1] - view[1]]))
}

pub fn contains(outer: Rect4, inner: Rect4) -> bool {
    const SLACK: f32 = 0.5;
    inner[0] >= outer[0] - SLACK
        && inner[1] >= outer[1] - SLACK
        && inner[0] + inner[2] <= outer[0] + outer[2] + SLACK
        && inner[1] + inner[3] <= outer[1] + outer[3] + SLACK
}

pub fn window_rect(placement: Placement, scale: f32) -> Option<Rect4> {
    match placement {
        Placement::Composed { surface_px, view } => Some([
            surface_px[0] as f32 / scale + view[0],
            surface_px[1] as f32 / scale + view[1],
            view[2],
            view[3],
        ]),
        Placement::Direct { view } => Some(view),
        Placement::Hidden => None,
    }
}

pub fn mismatch(a: Rect4, b: Rect4) -> f32 {
    a.iter()
        .zip(b.iter())
        .map(|(p, q)| (p - q).abs())
        .fold(0.0, f32::max)
}

#[derive(Debug, Default)]
pub struct Tracker {
    pub last: Option<(Rect4, Rect4)>,
    pub last_height: Option<f32>,
    pub placements: u64,
}

impl Tracker {
    pub fn place(
        &mut self,
        bounds: Rect4,
        mask: Rect4,
        content_height: f32,
        scale: f32,
        composed: bool,
    ) -> Option<Placement> {
        let still = self
            .last
            .is_some_and(|(b, m)| mismatch(b, bounds) < 0.01 && mismatch(m, mask) < 0.01)
            && self
                .last_height
                .is_some_and(|h| (h - content_height).abs() < 0.01);
        if still {
            return None;
        }
        self.last = Some((bounds, mask));
        self.last_height = Some(content_height);
        self.placements += 1;
        Some(placement(bounds, mask, scale, composed))
    }
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
