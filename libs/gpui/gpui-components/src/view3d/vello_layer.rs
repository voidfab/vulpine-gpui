//! A vello vector layer in a surface3d frame (feature `vello`): linebender's sparse-strip GPU renderer `vello_gpu`
//! 0.3.0 (the renamed `vello_hybrid`, a crates.io dependency under its own licence), which builds on the kit's wgpu
//! 30.0.1, drawing a 2D scene in the frame's own encoder, straight into its drawable.
//!
//! - **Into the frame, loaded.** `TargetInit::SrcOver` begins vello's root pass with `LoadOp::Load`, so the scene's
//!   picture stays under the layer and nothing is copied (`labels.rs` waited for this: vello's main branch was on
//!   wgpu 29.0.3 when the labels were built; the published 0.3.0 is on 30.0.1, one wgpu in the kit's graph).
//! - **What it is for.** A full 2D scene: gradients, blend modes, clips, blurred rounded rects, images by id. Its
//!   scenes are affine, so [`VelloLayer::draw_shapes`] carries a tilted [`PlanePath`]'s points through its plane one by
//!   one (straight lines stay exact; curves are close, not exact); paths that must be true on a 3D plane go through
//!   [`super::mesh_paths::VectorPass`].

use super::mesh_paths::{lyon, PlanePath};
use super::sharp_labels::Plane;
use vulpine_gpui_surface::{wgpu, Frame, Gpu};

pub use vello_gpu;
use vello_gpu::kurbo::{self, BezPath};

/// What a [`VelloLayer`] has drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VelloCounts {
    pub frames: u64,
    /// Frames vello refused (its error is logged once).
    pub refused: u64,
}

/// One view's vello renderer and scene, on its device. Make it in the scene's build; draw with it once a frame.
pub struct VelloLayer {
    renderer: vello_gpu::Renderer,
    resources: vello_gpu::Resources,
    scene: vello_gpu::Scene,
    format: wgpu::TextureFormat,
    size: (u16, u16),
    counts: VelloCounts,
}

fn clamp16(v: u32) -> u16 {
    v.clamp(1, u32::from(u16::MAX)) as u16
}

/// A plane's point carried to device pixels (behind the eye: left where it is).
fn project(plane: &Plane, size: (u32, u32), p: lyon::math::Point) -> kurbo::Point {
    let q = plane.project([p.x, p.y], size).unwrap_or([p.x, p.y]);
    kurbo::Point::new(f64::from(q[0]), f64::from(q[1]))
}

/// `path`'s events, each point carried through `plane` to device pixels.
pub fn bez_path(path: &lyon::path::Path, plane: &Plane, size: (u32, u32)) -> BezPath {
    let mut out = BezPath::new();
    for event in path.iter() {
        match event {
            lyon::path::Event::Begin { at } => out.move_to(project(plane, size, at)),
            lyon::path::Event::Line { to, .. } => out.line_to(project(plane, size, to)),
            lyon::path::Event::Quadratic { ctrl, to, .. } => {
                out.quad_to(project(plane, size, ctrl), project(plane, size, to))
            }
            lyon::path::Event::Cubic {
                ctrl1, ctrl2, to, ..
            } => out.curve_to(
                project(plane, size, ctrl1),
                project(plane, size, ctrl2),
                project(plane, size, to),
            ),
            lyon::path::Event::End { close, .. } => {
                if close {
                    out.close_path();
                }
            }
        }
    }
    out
}

fn color(c: [f32; 4]) -> vello_gpu::peniko::Color {
    vello_gpu::peniko::Color::new(c)
}

impl VelloLayer {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, size: (u32, u32)) -> VelloLayer {
        let size = (clamp16(size.0), clamp16(size.1));
        let (renderer, resources) = vello_gpu::Renderer::new(
            &gpu.device,
            &vello_gpu::RenderTargetConfig {
                format,
                width: size.0,
                height: size.1,
            },
        );
        VelloLayer {
            renderer,
            resources,
            scene: vello_gpu::Scene::new(size.0, size.1),
            format,
            size,
            counts: VelloCounts::default(),
        }
    }

    pub fn counts(&self) -> VelloCounts {
        self.counts
    }

    /// Draws what `paint` puts in the layer's scene (device pixels, top left origin) over the frame's picture.
    pub fn draw(&mut self, frame: &mut Frame<'_>, paint: impl FnOnce(&mut vello_gpu::Scene)) {
        let gpu = frame.gpu;
        let size = (clamp16(frame.size.0), clamp16(frame.size.1));
        if size != self.size || frame.format != self.format {
            *self = VelloLayer::new(gpu, frame.format, frame.size);
        }
        self.scene.reset_and_resize(size.0, size.1);
        paint(&mut self.scene);
        let render_size = vello_gpu::RenderSize {
            width: size.0,
            height: size.1,
        };
        let result = self.renderer.render(
            &self.scene,
            &mut self.resources,
            &gpu.device,
            &gpu.queue,
            frame.encoder,
            &render_size,
            frame.target,
            None,
            &vello_gpu::TextureBindings::new(),
            vello_gpu::TargetInit::SrcOver,
        );
        match result {
            Ok(()) => self.counts.frames += 1,
            Err(e) => {
                if self.counts.refused == 0 {
                    eprintln!("surface3d vello layer: {e}");
                }
                self.counts.refused += 1;
            }
        }
    }

    /// Draws `shapes` (fills, then each stroke over its fill) through vello, their points carried through their
    /// planes. One vello draw a frame: a scene that paints more draws once with [`VelloLayer::draw`] and
    /// [`paint_shapes`].
    pub fn draw_shapes(&mut self, frame: &mut Frame<'_>, shapes: &[PlanePath]) {
        let (size, scale) = (frame.size, frame.scale);
        self.draw(frame, |scene| paint_shapes(scene, shapes, size, scale));
    }
}

/// Puts `shapes` into a vello scene for a frame of `size` device pixels at `scale` (a stroke's width is its plane's
/// points times `scale`: exact on a flat plane).
pub fn paint_shapes(
    scene: &mut vello_gpu::Scene,
    shapes: &[PlanePath],
    size: (u32, u32),
    scale: f32,
) {
    let scale = f64::from(scale.max(0.25));
    for s in shapes {
        let path = bez_path(&s.path, &s.plane, size);
        if let Some(ink) = s.fill {
            scene.set_fill_rule(vello_gpu::peniko::Fill::NonZero);
            scene.set_paint(color(ink));
            scene.fill_path(&path);
        }
        if let Some(k) = s.stroke {
            let join = match k.join {
                lyon::path::LineJoin::Round => kurbo::Join::Round,
                lyon::path::LineJoin::Bevel => kurbo::Join::Bevel,
                _ => kurbo::Join::Miter,
            };
            let cap = match k.cap {
                lyon::path::LineCap::Round => kurbo::Cap::Round,
                lyon::path::LineCap::Square => kurbo::Cap::Square,
                lyon::path::LineCap::Butt => kurbo::Cap::Butt,
            };
            scene.set_stroke(
                kurbo::Stroke::new(f64::from(k.width) * scale)
                    .with_join(join)
                    .with_caps(cap),
            );
            scene.set_paint(color(k.ink));
            scene.stroke_path(&path);
        }
    }
}
