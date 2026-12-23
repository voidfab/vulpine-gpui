//! Callout: tags hung on leader lines off points that move. A host projects the points it wants named (the corners of
//! a turning object, the blips of a moving track) into its own 2D units each frame and hands them here with the size
//! of each tag; [`layout`] answers where every tag box goes and the elbowed line from the point to its tag.
//!
//! - Tags stand in two columns at the left and right edges of the frame, a point's tag on the side the point is on,
//!   so a leader never crosses the middle. A point has to pass the middle by [`CalloutSpec::hysteresis`] before its
//!   tag changes sides (pass the last layout's sides back in), so a point turning past the middle does not flip its
//!   tag back and forth.
//! - No two tags overlap and no tag touches the frame's edge: each column is stacked from each tag's wish (level with
//!   its point), pushed down past the tag above and then up from the frame's foot. A side that cannot hold all its
//!   tags hands its points nearest the middle to the other side.
//! - Each leader runs from the point (exactly), diagonally to an elbow level with the tag's middle, then straight into
//!   the tag's near edge; [`leader_upto`] gives the part of it drawn so far, for a leader that grows out of its point.
//! - A point facing away from the viewer dims its tag and leader ([`PlacedTag::alpha`], from [`TaggedPoint::facing`]).
//!
//! Plain numbers in the host's units, no toolkit and no colors, a pure function of its inputs. Our own design.

use crate::easing::smoothstep;

/// A box in the host's units: its top-left corner and its size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TagBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl TagBox {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> TagBox {
        TagBox { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    /// Whether the two boxes share any area (touching edges do not).
    pub fn overlaps(&self, o: &TagBox) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }

    /// Whether `inner` lies inside this box, at least `inset` from every edge.
    pub fn holds(&self, inner: &TagBox, inset: f32) -> bool {
        inner.x >= self.x + inset - 1e-3
            && inner.y >= self.y + inset - 1e-3
            && inner.right() <= self.right() - inset + 1e-3
            && inner.bottom() <= self.bottom() - inset + 1e-3
    }
}

/// A point to name: where it lands in the host's units, which way it faces, and the size of its tag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TaggedPoint {
    pub at: (f32, f32),
    /// How much the point faces the viewer: 1 straight on, 0 edge on, -1 straight away (the dot of its outward normal
    /// and the direction to the eye).
    pub facing: f32,
    /// The tag's width and height.
    pub size: (f32, f32),
}

/// Which column a tag stands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// Where tags may go and how their leaders run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalloutSpec {
    /// The area the tags live in (and the leaders cross).
    pub frame: TagBox,
    /// The least room between a tag and the frame's edge.
    pub margin: f32,
    /// The least room between two tags in a column.
    pub gap: f32,
    /// The straight leg of a leader beside its tag, before it turns toward its point.
    pub run: f32,
    /// How far past the frame's middle a point goes before its tag changes sides.
    pub hysteresis: f32,
    /// A tag's alpha when its point faces straight away (1 when it faces the viewer).
    pub dim: f32,
}

impl CalloutSpec {
    /// A spec over `frame` with the usual room: 12 from the edge, 8 between tags, a 20-unit run, 16 of hysteresis, and
    /// a tag at 0.35 when its point faces away.
    pub fn new(frame: TagBox) -> CalloutSpec {
        CalloutSpec {
            frame,
            margin: 12.0,
            gap: 8.0,
            run: 20.0,
            hysteresis: 16.0,
            dim: 0.35,
        }
    }

    fn middle(&self) -> f32 {
        self.frame.x + self.frame.w * 0.5
    }

    /// The height a column may fill.
    fn room(&self) -> f32 {
        self.frame.h - 2.0 * self.margin
    }
}

/// One point's tag: its box, its leader (the point, the elbow, the tag's near edge), its column and how lit it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedTag {
    pub tag: TagBox,
    pub leader: [(f32, f32); 3],
    pub side: Side,
    pub alpha: f32,
}

/// The alpha of a tag whose point faces `facing` (see [`TaggedPoint::facing`]): 1 from a little past edge-on toward the
/// viewer, `dim` from a little past edge-on away from it, smooth between.
pub fn facing_alpha(facing: f32, dim: f32) -> f32 {
    dim + (1.0 - dim) * smoothstep(-0.2, 0.2, facing)
}

/// Lays out one tag per anchor (in the anchors' order). `prev` is the last layout's sides, in the same order, or
/// empty: with it, a tag changes sides only once its point is [`CalloutSpec::hysteresis`] past the middle.
pub fn layout(spec: &CalloutSpec, anchors: &[TaggedPoint], prev: &[Side]) -> Vec<PlacedTag> {
    let mid = spec.middle();
    let mut sides: Vec<Side> = anchors
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let x = a.at.0;
            match prev.get(i) {
                Some(Side::Left) if x < mid + spec.hysteresis => Side::Left,
                Some(Side::Right) if x > mid - spec.hysteresis => Side::Right,
                _ if x < mid => Side::Left,
                _ => Side::Right,
            }
        })
        .collect();
    balance(spec, anchors, &mut sides);
    let mut tags = vec![TagBox::default(); anchors.len()];
    for side in [Side::Left, Side::Right] {
        let column: Vec<usize> = (0..anchors.len()).filter(|&i| sides[i] == side).collect();
        stack(spec, anchors, side, &column, &mut tags);
    }
    anchors
        .iter()
        .zip(tags)
        .zip(sides)
        .map(|((a, tag), side)| PlacedTag {
            tag,
            leader: leader(spec, a.at, &tag, side),
            side,
            alpha: facing_alpha(a.facing, spec.dim),
        })
        .collect()
}

/// The height a column of these tags needs.
fn column_height(spec: &CalloutSpec, anchors: &[TaggedPoint], sides: &[Side], side: Side) -> f32 {
    let hs: Vec<f32> = (0..anchors.len())
        .filter(|&i| sides[i] == side)
        .map(|i| anchors[i].size.1)
        .collect();
    hs.iter().sum::<f32>() + spec.gap * hs.len().saturating_sub(1) as f32
}

/// Moves points nearest the middle off a side that cannot hold its tags, while the other side has room for them.
fn balance(spec: &CalloutSpec, anchors: &[TaggedPoint], sides: &mut [Side]) {
    let mid = spec.middle();
    for _ in 0..anchors.len() {
        let over = [Side::Left, Side::Right]
            .into_iter()
            .find(|&s| column_height(spec, anchors, sides, s) > spec.room() + 1e-3);
        let Some(over) = over else { return };
        let other = if over == Side::Left {
            Side::Right
        } else {
            Side::Left
        };
        let Some(i) = (0..anchors.len())
            .filter(|&i| sides[i] == over)
            .min_by(|&a, &b| {
                (anchors[a].at.0 - mid)
                    .abs()
                    .total_cmp(&(anchors[b].at.0 - mid).abs())
                    .then(a.cmp(&b))
            })
        else {
            return;
        };
        sides[i] = other;
        if column_height(spec, anchors, sides, other) > spec.room() + 1e-3 {
            // neither side holds it: leave it where it was and stop
            sides[i] = over;
            return;
        }
    }
}

/// Stacks one column's tags: each wishes to sit level with its point, is pushed below the tag above, then the column
/// is pushed up from the frame's foot and finally down from its top.
fn stack(
    spec: &CalloutSpec,
    anchors: &[TaggedPoint],
    side: Side,
    column: &[usize],
    tags: &mut [TagBox],
) {
    let f = &spec.frame;
    let top = f.y + spec.margin;
    let foot = f.bottom() - spec.margin;
    let mut order = column.to_vec();
    order.sort_by(|&a, &b| anchors[a].at.1.total_cmp(&anchors[b].at.1).then(a.cmp(&b)));
    let mut ys: Vec<f32> = order
        .iter()
        .map(|&i| anchors[i].at.1 - anchors[i].size.1 * 0.5)
        .collect();
    let mut floor = top;
    for (k, &i) in order.iter().enumerate() {
        ys[k] = ys[k].max(floor);
        floor = ys[k] + anchors[i].size.1 + spec.gap;
    }
    let mut ceiling = foot;
    for k in (0..order.len()).rev() {
        let h = anchors[order[k]].size.1;
        ys[k] = ys[k].min(ceiling - h);
        ceiling = ys[k] - spec.gap;
    }
    let mut floor = top;
    for (k, &i) in order.iter().enumerate() {
        ys[k] = ys[k].max(floor);
        floor = ys[k] + anchors[i].size.1 + spec.gap;
    }
    for (k, &i) in order.iter().enumerate() {
        let (w, h) = anchors[i].size;
        let x = match side {
            Side::Left => f.x + spec.margin,
            Side::Right => f.right() - spec.margin - w,
        };
        tags[i] = TagBox::new(x, ys[k], w, h);
    }
}

/// The leader from `at` to `tag`'s near edge: the point, an elbow level with the tag's middle at most `run` out from
/// the tag (never past the point, so the line never doubles back), and the middle of the tag's near edge.
pub fn leader(spec: &CalloutSpec, at: (f32, f32), tag: &TagBox, side: Side) -> [(f32, f32); 3] {
    let cy = tag.y + tag.h * 0.5;
    let (edge, dir) = match side {
        Side::Left => (tag.right(), 1.0),
        Side::Right => (tag.x, -1.0),
    };
    let out = ((at.0 - edge) * dir).max(0.0).min(spec.run);
    [at, (edge + dir * out, cy), (edge, cy)]
}

/// The length of a polyline.
pub fn length(points: &[(f32, f32)]) -> f32 {
    points
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum()
}

/// The part of a leader drawn by `t` in 0..1, from its point outward: the points it has passed and the point it has
/// reached (just the anchor at 0, the whole leader at 1).
pub fn leader_upto(leader: &[(f32, f32); 3], t: f32) -> Vec<(f32, f32)> {
    let total = length(leader);
    let mut left = total * t.clamp(0.0, 1.0);
    let mut out = vec![leader[0]];
    for w in leader.windows(2) {
        let seg = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        if left >= seg {
            out.push(w[1]);
            left -= seg;
            continue;
        }
        if seg > 0.0 && left > 0.0 {
            let u = left / seg;
            out.push((
                w[0].0 + (w[1].0 - w[0].0) * u,
                w[0].1 + (w[1].1 - w[0].1) * u,
            ));
        }
        break;
    }
    out
}

#[cfg(test)]
#[path = "callout_tests.rs"]
mod tests;
