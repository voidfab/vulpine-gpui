//! Apply a palette-pass table after a GPUI panel has painted. A Metal framebuffer
//! fetch reads only the pixel being graded; no readback, copy, timer, or global
//! choice. Put labels outside the graded subtree. The painter and its one cached
//! table belong to the window, not a process-wide registry.

use gpui::{
    canvas, div, px, Div, GpuPainterHandle, GpuResetReason, IntoElement, ParentElement, Pixels,
    Result, Styled, Window,
};
use gpui_apple::{metal, MetalDrawContext, MetalSharedPainter};
use std::sync::{Arc, Once};
use vulpine_gpui_looks::lut::{Lut, Sampling};

/// One reusable layer per graded panel. A retained frame holds its own table
/// even after a new grade is selected.
#[derive(Clone)]
pub struct PanelGradeLayer(GpuPainterHandle<Shot>);

struct Shot {
    lut: Arc<Lut>,
    sampling: Sampling,
}

impl PanelGradeLayer {
    /// Register once, in the window which will paint the layer.
    pub fn register(window: &mut Window) -> Result<Self> {
        window
            .register_gpu_painter(gpui_apple::metal_shared_painter(Painter::default()))
            .map(Self)
    }

    /// Grade just the content, respecting rounded clips, scroll masks and
    /// opacity. Like the renderer's subtree effects this includes a translucent
    /// panel's backdrop. Opaque content isolates the grade.
    pub fn over(
        &self,
        content: impl IntoElement,
        radius: Pixels,
        lut: Arc<Lut>,
        sampling: Sampling,
    ) -> Div {
        let handle = self.0.clone();
        let shot = Arc::new(Shot { lut, sampling });
        div()
            .relative()
            .overflow_hidden()
            .rounded(radius.max(px(0.0)))
            .child(content)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        if let Err(error) = window.paint_gpu(bounds, &handle, shot) {
                            // said once: this is every paint
                            static SAID: Once = Once::new();
                            SAID.call_once(|| eprintln!("panel grade: {error}"));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
    }

    /// Grade the completed ASCII, CRT or dither group, **after** the fork's
    /// effect blit. The outer painter doesn't consume a sentinel slot. On a
    /// build without the effect renderer the LUT still grades the plain panel.
    #[cfg(feature = "effect")]
    pub fn over_effect(
        &self,
        content: impl IntoElement,
        uniforms: Option<vulpine_gpui_looks::effect::Uniforms>,
        radius: Pixels,
        lut: Arc<Lut>,
        sampling: Sampling,
    ) -> Div {
        self.over(
            vulpine_gpui_looks::effect::over(uniforms, radius).child(content),
            radius,
            lut,
            sampling,
        )
    }
}

#[derive(Default)]
struct Painter {
    pipeline: Option<(metal::MTLPixelFormat, u32, metal::RenderPipelineState)>,
    table: Option<(Arc<Lut>, metal::Buffer)>,
}

fn compile(ctx: &MetalDrawContext<'_>) -> Result<metal::RenderPipelineState> {
    let library = ctx
        .device
        .new_library_with_source(
            vulpine_gpui_looks::lut::PANEL_GRADE_MSL,
            &metal::CompileOptions::new(),
        )
        .map_err(std::io::Error::other)?;
    let vertex = library
        .get_function("panel_vertex", None)
        .map_err(std::io::Error::other)?;
    let fragment = library
        .get_function("panel_grade", None)
        .map_err(std::io::Error::other)?;
    let descriptor = metal::RenderPipelineDescriptor::new();
    descriptor.set_label("panel grade");
    descriptor.set_vertex_function(Some(&vertex));
    descriptor.set_fragment_function(Some(&fragment));
    descriptor.set_raster_sample_count(u64::from(ctx.target.sample_count.max(1)));
    let color = descriptor
        .color_attachments()
        .object_at(0)
        .ok_or_else(|| std::io::Error::other("panel grade: no attachment"))?;
    color.set_pixel_format(ctx.color_format);
    color.set_blending_enabled(false);
    Ok(ctx
        .device
        .new_render_pipeline_state(&descriptor)
        .map_err(std::io::Error::other)?)
}

impl MetalSharedPainter for Painter {
    type Snapshot = Shot;
    fn paint(&mut self, ctx: &mut MetalDrawContext<'_>, shot: &Shot) -> Result<()> {
        let samples = ctx.target.sample_count;
        if self
            .pipeline
            .as_ref()
            .is_none_or(|(format, n, _)| *format != ctx.color_format || *n != samples)
        {
            self.pipeline = Some((ctx.color_format, samples, compile(ctx)?));
        }
        let lut = &shot.lut;
        let ramp = lut.lightness();
        if self
            .table
            .as_ref()
            .is_none_or(|(old, _)| !Arc::ptr_eq(old, lut))
        {
            let data = ramp.map_or_else(|| lut.table(), |row| row.entries().as_slice());
            let buffer = ctx.device.new_buffer_with_data(
                data.as_ptr().cast(),
                std::mem::size_of_val(data) as u64,
                metal::MTLResourceOptions::StorageModeShared,
            );
            self.table = Some((lut.clone(), buffer));
        }
        let (_, _, pipeline) = self.pipeline.as_ref().expect("pipeline prepared");
        let (_, buffer) = self.table.as_ref().expect("table uploaded");
        let params = [
            ramp.map_or(lut.side() as f32, |_| 0.0),
            ramp.map_or_else(
                || {
                    if shot.sampling == Sampling::Nearest {
                        0.0
                    } else {
                        1.0
                    }
                },
                |r| f32::from(r.steps()),
            ),
            ctx.target.opacity,
            ctx.rounded_clips.len() as f32,
        ];
        let encoder = ctx.encoder;
        encoder.set_render_pipeline_state(pipeline);
        encoder.set_fragment_buffer(0, Some(buffer), 0);
        encoder.set_fragment_bytes(
            1,
            std::mem::size_of_val(&params) as u64,
            params.as_ptr().cast(),
        );
        let clips = if ctx.rounded_clips.is_empty() {
            &[[0.0; 12]][..]
        } else {
            ctx.rounded_clips
        };
        encoder.set_fragment_bytes(
            2,
            std::mem::size_of_val(clips) as u64,
            clips.as_ptr().cast(),
        );
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 3);
        Ok(())
    }
    fn reset(&mut self, _: GpuResetReason) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{rgb, AppContext, Context, Render};
    use vulpine_gpui_looks::palette::{Colormap, Grade, PeriodPalette};

    struct Probe {
        grade: Grade,
        layer: PanelGradeLayer,
    }
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let lut = Arc::new(self.grade.bake(16));
            let patch = div().size_full().bg(rgb(0x010203));
            div().size_full().bg(rgb(0x354657)).p(px(8.)).child(
                self.layer
                    .over(patch, px(12.), lut, self.grade.sampling())
                    .size_full(),
            )
        }
    }

    #[test]
    fn panel_palette_retarget_preserves_clip_and_matches_the_scene_table() {
        let mut gate = crate::test_gate::headless();
        let handle = gate
            .open("Grades", 80., 60., |window, cx| {
                cx.new(|_| Probe {
                    grade: Grade::Identity,
                    layer: PanelGradeLayer::register(window).unwrap(),
                })
            })
            .unwrap();
        for grade in [
            Grade::Snap(PeriodPalette::Nord),
            Grade::Colormap {
                map: Colormap::Magma,
                steps: 0,
            },
            Grade::Colormap {
                map: Colormap::Viridis,
                steps: 7,
            },
            Grade::Identity,
        ] {
            gate.app().update(|cx| {
                handle
                    .update(cx, |probe, _, cx| {
                        probe.grade = grade;
                        cx.notify();
                    })
                    .unwrap()
            });
            gate.draw(handle.into()).unwrap();
            let shot = gate.capture(handle.into()).unwrap();
            let want = grade
                .bake(16)
                .sample([1., 2., 3.].map(|v| v / 255.), grade.sampling())
                .map(|v| (v * 255.).round() as u8);
            let got = shot.get_pixel(80, 60).0;
            assert!(
                (0..3).all(|i| got[i].abs_diff(want[i]) <= 1),
                "{grade:?} {got:?} want {want:?}"
            );
            assert_eq!(
                shot.get_pixel(16, 16),
                shot.get_pixel(0, 0),
                "rounded corner"
            );
        }
    }
}
