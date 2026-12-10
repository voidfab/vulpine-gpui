//! The capture kit's scene half (feature `scene`): a surface3d scene filmed or stilled off screen through
//! `surface3d::offscreen::render`, at the reel's own scale (a scene draws at 1x itself; nothing is shrunk).

use image::RgbaImage;

use super::{over_ground, Flow, GateResult, Reel, Shot, Step, Timeline};
use vulpine_gpui_surface::offscreen::render;
use vulpine_gpui_surface::{Gpu, Scene3d};

/// `scene` drawn once at `size` points and `scale`, at `now` on its clock, over `ground`.
pub fn scene_still(
    gpu: &Gpu,
    scene: &mut dyn Scene3d,
    size: (u32, u32),
    scale: u32,
    now: f64,
    ground: [u8; 4],
) -> GateResult<RgbaImage> {
    let scale = scale.max(1);
    let (w, h) = (size.0.max(1) * scale, size.1.max(1) * scale);
    #[allow(clippy::cast_precision_loss)]
    let picture = render(gpu, scene, (w, h), scale as f32, now)?;
    RgbaImage::from_raw(
        picture.width,
        picture.height,
        over_ground(&picture.rgba, ground),
    )
    .ok_or_else(|| "scene still: the picture's size".to_string())
}

impl Reel {
    /// Films a surface3d scene off screen: each step `drive` moves the scene (its level, its state), then it is drawn
    /// at `size` points and the reel's scale with the step's [`Step::clock`] as its clock, over the reel's ground.
    pub fn record_scene<S: Scene3d>(
        &mut self,
        gpu: &Gpu,
        scene: &mut S,
        size: (u32, u32),
        timeline: &Timeline,
        mut drive: impl FnMut(&mut S, &Step<'_>) -> Flow,
    ) -> GateResult<()> {
        let scale = self.options().scale.factor();
        let ground = self.options().ground;
        self.play(timeline, |step| {
            if drive(scene, step) == Flow::Done {
                return Ok(None);
            }
            Ok(Some(Shot {
                image: scene_still(gpu, scene, size, scale, step.clock, ground)?,
                scale,
            }))
        })
    }
}
