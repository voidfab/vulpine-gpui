//! Round points: a point cloud as one instanced draw, each point one screen-facing quad with a round, soft edge.
//!
//! WebGPU's point primitive is one pixel wide, so three.js draws wide points as a `Sprite` with a `count` and a
//! `PointsNodeMaterial`: the one quad drawn once per point, pushed out from the point's clip position by its size in
//! pixels. [`RoundPoints`] is that object with a dot's own shape, its points in one float texture the vertex
//! stage reads by instance: a new cloud each frame is one upload and builds no program, pipeline or bind group. (A
//! texture and not a storage buffer: three-rs copies a texture's floats whole and a storage attribute's one at a time,
//! ten times the cost on a cloud of 20,000.)
//!
//! A [`RoundPoint`]'s `size` is the width at which the dot has faded to nothing, so the quad is no larger than what it
//! shows. The light falls off over the outer [`EDGE_PX`] (the whole radius, on a dot smaller than two of them), which
//! keeps a small dot's light even wherever it lands between pixels. Under [`MIN_PX`] a dot stays that wide and dims by
//! its area instead, so it never falls between pixels.
//!
//! Points blend in the order they are given, a later one over an earlier one, and write no depth: a quad's clear
//! corners never cut a neighbor. A host that wants near points over far ones gives them far to near.
//!
//! It is on three-rs's public API alone.

use three_rs::materials::PointsNodeMaterial;
use three_rs::nodes::node::Type;
use three_rs::nodes::tsl::{
    float, instance_index, int, ivec2, length, smoothstep, texture_load_texel, to_varying, uv,
};
use three_rs::objects::{Payload, Sprite};
use three_rs::textures::DataTexture;
use three_rs::ObjectRef;

/// The soft edge's width, px.
pub const EDGE_PX: f32 = 1.5;
/// The narrowest a dot is drawn, px; a smaller one is this wide and dimmer.
pub const MIN_PX: f32 = 2.0;
/// The points a row of the texture holds, two texels each.
const ROW: usize = 512;

/// One point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundPoint {
    /// Where, in the object's own space.
    pub at: [f32; 3],
    /// Its width in pixels, to where its edge has faded out (times the renderer's pixel ratio).
    pub size: f32,
    /// Its color in the renderer's linear working space, and its opacity.
    pub rgba: [f32; 4],
}

/// A cloud of round points: one object, one draw.
pub struct RoundPoints {
    object: ObjectRef,
    /// Two texels a point: its place and size, then its linear color and opacity.
    texels: DataTexture,
    capacity: usize,
}

/// Texels for `capacity` points, in whole rows.
fn texels(capacity: usize) -> DataTexture {
    let rows = capacity.div_ceil(ROW);
    DataTexture::new_f32(vec![0.0; rows * ROW * 8], 2 * ROW as u32, rows as u32)
}

/// The dots' material over those texels.
fn material(texels: &DataTexture) -> PointsNodeMaterial {
    let i = instance_index().to(Type::I32);
    let (x, y) = (
        i.modulo(int(ROW as i64)).mul(int(2)),
        i.div(int(ROW as i64)),
    );
    let read = |x| texture_load_texel(texels, ivec2(x, y.clone()), Type::Vec4);
    let place = read(x.clone());
    // read once a corner and carried to the pixels, never read again at each
    let colour = to_varying(None, read(x.add(int(1))));
    let corner = place.w().max(float(MIN_PX));
    let size = to_varying(None, place.w());
    let drawn = size.max(float(MIN_PX));
    // a dot under the least width keeps that width and dims by its area
    let kept = size.div(drawn.clone()).min(float(1.0));
    let radius = drawn.mul(0.5);
    let edge = radius.min(float(EDGE_PX));
    let from_middle = length(uv().sub(0.5)).mul(drawn.clone());
    let disc = smoothstep(radius.sub(edge), radius, from_middle).one_minus();

    let mut m = PointsNodeMaterial::points();
    m.position_node = Some(place.xyz());
    m.size_node = Some(corner);
    m.size_attenuation = false;
    m.color_node = Some(colour.xyz());
    m.opacity_node = Some(colour.w().mul(kept.mul(kept.clone())).mul(disc));
    m.depth_write = false;
    m
}

impl RoundPoints {
    /// An empty cloud with room for `capacity` points. More than that makes room by doubling; that builds the
    /// draw again, so give it the size a cloud reaches.
    pub fn new(capacity: usize) -> RoundPoints {
        let capacity = capacity.max(1);
        let texels = texels(capacity);
        let object = Sprite::new(material(&texels));
        // three culls a sprite by its one quad at the object's origin, which says nothing of where the points are
        object.borrow_mut().frustum_culled = false;
        let mut points = RoundPoints {
            object,
            texels,
            capacity,
        };
        points.count(0);
        points
    }

    /// The object to add to a scene. It stays the same one however the cloud changes.
    pub fn object(&self) -> &ObjectRef {
        &self.object
    }

    /// The points it has room for before it grows.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// The points it draws.
    pub fn len(&self) -> usize {
        match &self.object.borrow().payload {
            Payload::Sprite(s) => s.count,
            _ => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Draws `points` from now on; the next render uploads them.
    pub fn set(&mut self, points: &[RoundPoint]) {
        if points.len() > self.capacity {
            while self.capacity < points.len() {
                self.capacity *= 2;
            }
            self.texels = texels(self.capacity);
            let material = material(&self.texels);
            self.object.borrow_mut().payload = Payload::Sprite(Sprite::of(Some(material)));
        }
        self.texels.with_f32_mut(|a| {
            for (to, p) in a.as_chunks_mut::<8>().0.iter_mut().zip(points) {
                let ([x, y, z], [r, g, b, a]) = (p.at, p.rgba);
                *to = [x, y, z, p.size, r, g, b, a];
            }
        });
        self.count(points.len());
    }

    /// Draws the first `n` points; none, and there is no draw at all.
    fn count(&mut self, n: usize) {
        let mut object = self.object.borrow_mut();
        object.visible = n > 0;
        if let Payload::Sprite(s) = &mut object.payload {
            s.count = n;
        }
    }
}
