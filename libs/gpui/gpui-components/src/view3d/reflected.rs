//! A picture's own light reflected into its margin, in the same command
//! buffer as the picture. Never samples or snapshots the window.

use gpui::Result as GpuResult;
use gpui_apple::metal;
use vulpine_gpui_looks::passes::bleed::{Bleed, ReflectionBounds, ReflectionClock, SHADER};

use super::program_frame::{draw, encode, Program, Programmed};
use crate::gpu_view::{render_texture, MetalTarget};

const fn pass(label: &'static str, fragment: &'static str) -> Program {
    Program {
        label,
        wgsl: SHADER,
        vertex: "vs_full",
        fragment,
    }
}

static PREPARE: Program = pass("reflection fold", "prepare");
static BLUR: Program = pass("reflection diffusion", "blur");
static COMPOSITE: Program = pass("reflection margin", "composite");

struct Fields {
    size: [u32; 2],
    near: metal::Texture,
    far: metal::Texture,
}

/// Holds two quarter-resolution fields between animation frames only.
#[derive(Default)]
pub struct Reflection {
    cadence: ReflectionClock,
    fields: Option<Fields>,
}

impl Reflection {
    /// The host lays out `margin` extra points on each side. Supply the
    /// animation time in seconds while moving, `None` for a settled picture.
    pub fn draw<P: Programmed>(
        &mut self,
        frame: &mut MetalTarget<'_>,
        picture: &P,
        margin: f32,
        ground: [f32; 4],
        motion: Option<f64>,
    ) -> GpuResult<()> {
        let pad = (margin * frame.scale).round() as u32;
        let size = frame.size.map(|n| n.saturating_sub(pad.saturating_mul(2)));
        if pad == 0 || size.contains(&0) {
            *self = Self::default();
            return draw(frame, picture);
        }
        let source = render_texture(frame.device, size, frame.format);
        draw(
            &mut MetalTarget {
                texture: &source,
                size,
                ..*frame
            },
            picture,
        )?;

        let bleed = Bleed {
            content: ReflectionBounds {
                min: [pad as f32; 2],
                max: size.map(|s| (s + pad) as f32),
            },
            margin: pad as f32,
            strength: 0.7,
        };
        let refresh = self
            .cadence
            .refresh(motion.unwrap_or_default(), motion.is_some());
        let fields = match self.fields.take() {
            Some(fields) if !refresh && fields.size == size => fields,
            _ => {
                let quarter = frame.size.map(|n| n.div_ceil(4));
                let format = metal::MTLPixelFormat::RGBA16Float;
                let make = || render_texture(frame.device, quarter, format);
                let (base, scratch, near, far) = (make(), make(), make(), make());
                let filter =
                    |program, axis, input: &metal::TextureRef, output: &metal::TextureRef| {
                        let target = MetalTarget {
                            texture: output,
                            size: quarter,
                            format,
                            ..*frame
                        };
                        encode(
                            &target,
                            program,
                            [0.; 4],
                            &bleed.uniforms(axis, ground),
                            None,
                            &[input],
                        )
                    };
                filter(&PREPARE, [0.; 2], &source, &base)?;
                for (stride, output) in [(1., &near), (2., &far)] {
                    filter(&BLUR, [stride, 0.], &base, &scratch)?;
                    filter(&BLUR, [0., stride], &scratch, output)?;
                }
                Fields { size, near, far }
            }
        };
        encode(
            frame,
            &COMPOSITE,
            [0.; 4],
            &bleed.uniforms([0.; 2], ground),
            None,
            &[&source, &fields.near, &fields.far],
        )?;
        if motion.is_some() {
            self.fields = Some(fields);
        }
        Ok(())
    }
}
