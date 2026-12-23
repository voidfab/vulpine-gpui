//! A dark treemap finish for small sets. The contours are a fingerprint of the
//! key, not a time series. The area and the words still come from the treemap.

use std::rc::Rc;

use super::{mix, unit, Chart, Figure, HashMap, PaintMode, Parcel, Phase, Rect, Treemap};

#[path = "treemap_tide_paint.rs"]
mod paint;

#[derive(Clone)]
struct Plate {
    tile: Parcel,
    light: f32,
    detail: f32,
}

/// A single sampled pose, including partially departed tiles. No animation history.
#[derive(Clone)]
pub struct TideFrame {
    size: [f32; 2],
    plates: Rc<[Plate]>,
}

/// Contour tiles on a dark ground in the flat look. Other looks keep the
/// original treemap. The host owns time and reports the target's `says()`.
pub struct Tide {
    target: Treemap,
    start: Option<TideFrame>,
    progress: f32,
}

impl Tide {
    /// A settled reading. Use this directly for reduced motion.
    pub fn new(target: Treemap) -> Self {
        Self {
            target,
            start: None,
            progress: 1.,
        }
    }

    /// Move from a previous sample over linear progress 0..1. At 1 the
    /// temporary lighting, spacing and departing tiles are gone.
    pub fn from(mut self, frame: TideFrame, progress: f32) -> Self {
        self.progress = unit(progress);
        self.start = (self.progress < 1.).then_some(frame);
        self
    }

    /// Sample the frame on screen before redirecting it to another reading.
    pub fn sample(&self, w: f32, h: f32) -> TideFrame {
        let size = [w, h];
        let tiles = self.target.tiles(w, h);
        let Some(start) = self
            .start
            .as_ref()
            .filter(|s| s.size[0] > 0. && s.size[1] > 0.)
        else {
            let plates = tiles
                .into_iter()
                .map(|tile| Plate {
                    tile,
                    light: 0.,
                    detail: 1.,
                })
                .collect();
            return TideFrame { size, plates };
        };
        if self.progress == 0. && size == start.size {
            return start.clone();
        }

        // Keep the old paint order through the crossing. A key arriving again
        // while it is leaving turns around rather than growing a second copy.
        let t = self.progress;
        let e = ease(t);
        let mut lookup: HashMap<_, _> = tiles
            .iter()
            .enumerate()
            .map(|(i, tile)| (tile.item.key.as_str(), i))
            .collect();
        let mut plates = Vec::with_capacity(tiles.len() + start.plates.len());
        // Bound old exits even if a stream replaces its entire key set faster
        // than a frame can land. Keep the newest exits and all surviving keys.
        let mut skip = start
            .plates
            .iter()
            .filter(|p| !lookup.contains_key(p.tile.item.key.as_str()))
            .count()
            .saturating_sub(tiles.len().max(32));
        for old in start.plates.iter() {
            let mut old = old.clone();
            if size != start.size {
                let r = &mut old.tile.rect;
                r.x *= w / start.size[0];
                r.w *= w / start.size[0];
                r.y *= h / start.size[1];
                r.h *= h / start.size[1];
            }
            if let Some(i) = lookup.remove(old.tile.item.key.as_str()) {
                plates.push(old.toward(tiles[i].clone(), e));
            } else if skip > 0 {
                skip -= 1;
            } else {
                let mut leaving = old;
                let k = 1. - ease(t * 1.45);
                leaving.tile.phase = Phase::Leaving;
                leaving.tile.rect = leaving.tile.rect.scaled(k);
                leaving.tile.alpha *= k;
                leaving.light *= k;
                if leaving.tile.alpha > 0.003 {
                    plates.push(leaving);
                }
            }
        }
        // Delay new arrivals just enough to let the previous occupants clear.
        let enter = ease((t - 0.18) / 0.82);
        for mut tile in tiles
            .iter()
            .filter(|p| lookup.contains_key(p.item.key.as_str()))
            .cloned()
        {
            tile.phase = Phase::Entering;
            tile.rect = tile.rect.scaled(enter);
            tile.alpha = enter;
            plates.push(Plate {
                tile,
                light: pulse(enter),
                detail: enter,
            });
        }
        TideFrame {
            size,
            plates: plates.into(),
        }
    }
}

fn ease(t: f32) -> f32 {
    let t = unit(t);
    t * t * (3. - 2. * t)
}

fn pulse(e: f32) -> f32 {
    4. * e * (1. - e)
}

impl Plate {
    fn toward(&self, mut tile: Parcel, e: f32) -> Self {
        let old = &self.tile;
        let a = old.rect;
        let b = tile.rect;
        let (ax, ay) = a.centre();
        let (bx, by) = b.centre();
        let dx = bx - ax;
        let dy = by - ay;
        // Bow to opposite sides of the chord. The inset pays for the whole
        // excursion, even when a tile touches the edge of the chart.
        let travel = dx.hypot(dy);
        let lift = pulse(e) * (travel / 130.).min(1.);
        let line = Rect::lerp(a, b, e);
        let mut r = line.scaled(1. - 0.28 * lift);
        let bow = 0.13 * line.w.min(line.h).min(180.) * lift / travel.max(1.);
        r.x -= dy * bow;
        r.y += dx * bow;
        tile.rect = r;
        tile.alpha = old.alpha + (1. - old.alpha) * e;
        tile.item.color = mix(old.item.color, tile.item.color, e);
        tile.item.level = old.item.level + (tile.item.level - old.item.level) * e;
        let changed = old.item.detail != tile.item.detail || old.item.label != tile.item.label;
        let detail = if changed && e < 0.5 {
            tile.item.detail.clone_from(&old.item.detail);
            tile.item.label.clone_from(&old.item.label);
            self.detail * (1. - 2. * e)
        } else if changed {
            2. * e - 1.
        } else {
            self.detail + (1. - self.detail) * e
        };
        let flash = if changed || a != b { pulse(e) } else { 0. };
        Self {
            tile,
            light: self.light * (1. - e) + (1. - self.light) * flash,
            detail,
        }
    }
}

impl Chart for Tide {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if look != PaintMode::Flat {
            return self.target.shapes(look, w, h);
        }
        let mut out = Vec::new();
        for plate in self.sample(w, h).plates.iter() {
            plate.paint(self.target.ink, self.target.labels, &mut out);
        }
        out
    }
}
