//! Relief: a picture's grains lifted off the page as a point cloud with depth, turned in space and seen in
//! perspective, the way a game turns an item over in the hand. Plain numbers, no toolkit: a host samples a part of its
//! page into [`crate::shatter::Fleck`]s (its real pixels, `shatter::sample_rgba_cells`), and paints the
//! [`crate::shatter::Shard`]s [`Relief::project`] answers as small quads, nearest last.
//!
//! - Each grain's depth comes from its light: the brightest strokes stand forward by up to `depth`, the dimmest sit
//!   back by a third of it, so outlines and letters float over their own fills.
//! - [`Relief::FLAT`] (no depth, no turn, no zoom) answers every grain where it was: a host swaps the live part out at
//!   the start of a lift and back in at its end with nothing to see.
//! - A grain behind the eye's plane is dropped; a far grain draws smaller and dimmer (fog), a near one larger.

use crate::shatter::{Fleck, Shard};

/// How a picture is lifted: its turn (radians, `yaw` round the vertical, `pitch` round the horizontal), how far its
/// grains stand out (picture units), the eye's distance (picture units), the scale, and where the picture's middle
/// is drawn (`from` is its middle on the page, `to` the place it is shown at).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Relief {
    pub yaw: f32,
    pub pitch: f32,
    pub depth: f32,
    pub eye: f32,
    pub zoom: f32,
    pub from: (f32, f32),
    pub to: (f32, f32),
}

impl Relief {
    /// No lift at all: every grain where it was.
    pub const FLAT: Relief = Relief {
        yaw: 0.0,
        pitch: 0.0,
        depth: 0.0,
        eye: 1600.0,
        zoom: 1.0,
        from: (0.0, 0.0),
        to: (0.0, 0.0),
    };

    /// A grain's depth from its light: forward for the bright, back for the dim.
    pub fn height(&self, g: &Fleck) -> f32 {
        let light = g.rgba[0].max(g.rgba[1]).max(g.rgba[2]) * g.rgba[3];
        self.depth * (light * 1.33 - 0.33)
    }

    /// Every grain lifted, turned and seen, written over `out` (far first, so a host painting in order draws the
    /// near over the far). A grain's `size` is its perspective scale times the zoom.
    pub fn project(&self, grains: &[Fleck], out: &mut Vec<Shard>) {
        out.clear();
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let eye = self.eye.max(1.0);
        let mut keyed: Vec<(f32, Shard)> = Vec::with_capacity(grains.len());
        for g in grains {
            let (x, y, z) = (g.x - self.from.0, g.y - self.from.1, self.height(g));
            let x1 = x * cy + z * sy;
            let z1 = -x * sy + z * cy;
            let y1 = y * cp - z1 * sp;
            let z2 = y * sp + z1 * cp;
            if z2 >= eye * 0.95 {
                continue;
            }
            let s = eye / (eye - z2);
            let fog = (0.55 + 0.45 * s).clamp(0.0, 1.0);
            keyed.push((
                z2,
                Shard {
                    x: self.to.0 + x1 * s * self.zoom,
                    y: self.to.1 + y1 * s * self.zoom,
                    size: s * self.zoom,
                    rgba: [g.rgba[0], g.rgba[1], g.rgba[2], g.rgba[3] * fog],
                },
            ));
        }
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.extend(keyed.into_iter().map(|(_, s)| s));
    }
}

#[cfg(test)]
#[path = "relief_tests.rs"]
mod tests;
