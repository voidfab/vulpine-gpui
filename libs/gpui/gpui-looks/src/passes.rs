//! The post passes over a surface3d frame (moved from the kit's `surface3d`, which re-exported each at its old
//! path): every pass wraps any [`Scene3d`], draws it into its own target and puts the look on the drawable, resting
//! with its scene (0 frames at rest).
//!
//! - [`dither_pass`], [`glyphs`] (ASCII cells), [`dotmatrix`], [`pixel`], [`edr_pass`] (wide-gamut HDR), [`bloom`],
//!   [`foil`] and [`palette_pass`] (palettes, LUTs, colormaps): the looks;
//! - [`echo`]: one-tap video feedback behind any scene's frame (a window opts in by wrapping its scene), resting with it;
//! - [`history`]: the previous-frame buffer the looks with memory share: [`ghost`] (phosphor ghosting, a trail that
//!   fades) and [`mosh`] (the datamosh hand-over from one scene to the next);
//! - [`glow`]: an additive scene's strand sums resolved onto the drawable, cut at white or hue-kept;
//! - [`shaders`]: the timed shader-module cache every pass compiles through;
//! - the off-screen render the passes' tests read is the engine's (`vulpine_gpui_surface::offscreen`);
//! - [`edr_orbs`] and [`test_card`]: the scenes the HDR and palette looks are judged on.
//!
//! The engine's types are re-exported here, so a pass names them as `super::Frame` as it did in the kit.

pub use vulpine_gpui_surface::{
    profile, wgpu, Frame, Gpu, OutputColor, OwnFrame, OwnTarget, Scene3d, Wake, FORMAT,
};

pub mod bleed;
pub mod bloom;
// Real text in a GPU cell grid (8-byte instances, an LRU glyph atlas, dirty-chunk uploads), revealed by cellfx shapes.
pub mod cells;
// The Lottes beam, the classic tube and the broadcast / tape feeds, alone or as a sheet.
pub mod crt_pass;
pub mod dither_pass;
// The dither family side by side (Bayer, blue noise, the 45° halftone, Atkinson) and diorama's post.
pub mod diorama_pass;
pub mod dither_sheet;
pub mod dotmatrix;
// One-tap video feedback behind a scene's frame, through the soft rail (crate::echo's rules).
pub mod echo;
pub mod edr_orbs;
pub mod edr_pass;
// Auto exposure over a scene (a clipped luminance histogram, fast and slow EV, after kajiya), fed by spd, the luminance
// mip pyramid in one dispatch (after webgpu-spd and FidelityFX SPD, MIT).
pub mod exposure;
pub mod foil;
// Phosphor ghosting over the previous-frame buffer (a trail that fades, resting with its scene).
pub mod ghost;
// A ghost-ray lens flare baked on the CPU from a lens prescription into a sprite, once per source position, and
// composited additively.
pub mod flare;
// An additive scene's sums resolved hue-kept (after gpui-maps' arc glow), and its strands.
pub mod glow;
pub mod glyphs;
pub mod hadal;
// The previous-frame buffer the looks with memory share (phosphor ghosting, the datamosh hand-over).
pub mod history;
// The datamosh hand-over (the outgoing frame held, the incoming one decoded onto it, healing).
pub mod mosh;
// Palette, LUT and colormap looks over one scene draw, and their test card.
pub mod palette_pass;
pub mod pixel;
pub mod planet;
#[cfg(test)]
mod planet_tests;
pub mod pond;
pub mod shaders;
pub mod spd;
pub mod test_card;

fn post_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    label: &'static str,
) -> wgpu::RenderPass<'e> {
    use profile::Profiled;
    encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

// The pixel and terminal looks over the 2D puppets (vulpine-gpui-scene3d-live2d, a dev-dependency), the renderers' own
// tests until the Live2D loader left the kit: a renderer links no look.
#[cfg(test)]
mod glyphs_puppet_tests;
#[cfg(test)]
mod pixel_fox_tests;
