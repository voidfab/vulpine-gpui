//! [`super::PerspectiveImage`]'s painter on GPUI's in-frame Metal pass: one quad a picture, its soft levels made once on
//! the painter's prepare buffer.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use gpui::{
    point, px, size, Bounds, GpuPainterHandle, GpuResetReason, ImageId, Pixels, RenderImage,
    Result as GpuResult, Window, WindowId,
};
use gpui_apple::metal;
use gpui_apple::{MetalDrawContext, MetalPrepareContext, MetalSharedPainter};
use vulpine_gpui_motion::layer_tilt::Homography;

use super::{PerspectiveImage, Softness};

const MSL: &str = include_str!("perspective_image.metal");
/// The GPU bytes of pictures a window's painter holds before it lets go of the ones longest undrawn.
pub const BUDGET: u64 = 160 << 20;
/// A picture drawn within this many draws is on screen: never let go, whatever the budget.
const IN_USE: u64 = 64;
/// The widest box: its tent reads 129 texels a pass.
const MAX_RADIUS: u32 = 32;
/// The tent's passes work in half floats, so no step rounds to 8 bits but the last.
const WORK: metal::MTLPixelFormat = metal::MTLPixelFormat::RGBA16Float;
const KEPT: metal::MTLPixelFormat = metal::MTLPixelFormat::BGRA8Unorm;

/// This thread's perspective images (GPUI draws a window on one thread).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageCounts {
    /// Draws made: one a picture, each frame it shows.
    pub draws: u64,
    /// Pictures uploaded, and pictures whose soft levels were made.
    pub uploads: u64,
    pub softened: u64,
    /// The GPU bytes the painter that worked last holds.
    pub bytes: u64,
    /// Errors (logged; the picture is not drawn that frame).
    pub errors: u64,
}

thread_local! {
    static COUNTS: Cell<ImageCounts> = const {
        Cell::new(ImageCounts { draws: 0, uploads: 0, softened: 0, bytes: 0, errors: 0 })
    };
    /// Each window's painter; None: the window has none.
    static HANDLES: RefCell<HashMap<WindowId, Option<Handle>>> = RefCell::new(HashMap::new());
}

/// The perspective images counted on this thread.
pub fn counts() -> ImageCounts {
    COUNTS.with(Cell::get)
}

fn count(change: impl FnOnce(&mut ImageCounts)) {
    COUNTS.with(|c| {
        let mut counts = c.get();
        change(&mut counts);
        c.set(counts);
    });
}

pub(super) type Handle = GpuPainterHandle<Quad>;

/// One picture as the painter draws it.
pub(super) struct Quad {
    image: Arc<RenderImage>,
    /// A device pixel of the window to the picture's 0 to 1.
    to_picture: Homography,
    softness: Softness,
    level: f32,
}

/// The window's painter, registered the first time.
pub(super) fn handle(window: &mut Window) -> Option<Handle> {
    let id = window.window_handle().window_id();
    if let Some(known) = HANDLES.with(|h| h.borrow().get(&id).cloned()) {
        return known;
    }
    let made = window
        .register_gpu_painter(gpui_apple::metal_shared_painter(Painter::default()))
        .inspect_err(|error| {
            count(|c| c.errors += 1);
            eprintln!("native-kit: perspective image: {error:#}");
        })
        .ok();
    HANDLES.with(|h| h.borrow_mut().insert(id, made.clone()));
    made
}

/// Where the picture lies in the element, two px wide of it; the element itself when a corner is behind the eye.
fn reach(to_picture: &Homography, element: Bounds<Pixels>) -> Bounds<Pixels> {
    let Some(map) = to_picture.inverse() else {
        return element;
    };
    let m = &map.0;
    let mut lo = (f32::MAX, f32::MAX);
    let mut hi = (f32::MIN, f32::MIN);
    let mut side = 0.0f32;
    for corner in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
        let w = m[6] * corner.0 + m[7] * corner.1 + m[8];
        let Some(p) = map.apply(corner).filter(|_| side * w >= 0.0) else {
            return element;
        };
        side = w;
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    Bounds {
        origin: point(
            element.origin.x + px(lo.0 - 2.0),
            element.origin.y + px(lo.1 - 2.0),
        ),
        size: size(px(hi.0 - lo.0 + 4.0), px(hi.1 - lo.1 + 4.0)),
    }
}

/// Queues `p` in the element at `element`.
pub(super) fn paint(
    window: &mut Window,
    handle: &Handle,
    element: Bounds<Pixels>,
    p: &PerspectiveImage,
) {
    let per_px = 1.0 / window.scale_factor();
    let to_element = Homography::affine(
        (per_px, per_px),
        (-f32::from(element.origin.x), -f32::from(element.origin.y)),
    );
    let quad = Quad {
        image: p.image.clone(),
        to_picture: p.to_picture.after(&to_element),
        softness: p.softness,
        level: p.soft_level(),
    };
    let bounds = reach(&p.to_picture, element);
    if let Err(error) = window.paint_gpu(bounds, handle, Arc::new(quad)) {
        count(|c| c.errors += 1);
        eprintln!("native-kit: perspective image: {error:#}");
    }
}

/// A picture on the GPU: itself, straight alpha, and once it has been soft its two soft levels, premultiplied.
struct Held {
    of: Weak<RenderImage>,
    sharp: metal::Texture,
    soft: Option<(Softness, [metal::Texture; 2])>,
    bytes: u64,
    used: u64,
}

#[derive(Default)]
struct Painter {
    library: Option<metal::Library>,
    /// The picture's pipelines, by the format and the samples they draw, and whether a rounded clip cuts it.
    on_screen: HashMap<(u64, u64, bool), metal::RenderPipelineState>,
    /// The soft passes' pipelines, by the format they write.
    softens: HashMap<u64, metal::RenderPipelineState>,
    held: HashMap<ImageId, Held>,
    tick: u64,
}

fn fail<T>(why: impl Into<String>) -> GpuResult<T> {
    count(|c| c.errors += 1);
    Err(std::io::Error::other(why.into()).into())
}

/// The fragment's parameters (MSL `ImageParams`).
#[repr(C)]
struct Params {
    rows: [[f32; 4]; 3],
    look: [f32; 4],
}

/// A soft pass's (MSL `SoftParams`).
#[repr(C)]
struct Pass {
    step: [i32; 2],
    radius: i32,
    factor: i32,
}

/// Whether a rounded clip group (device px: its four sides, then its corners' eight radii) cuts into the pixels
/// `drawn`, `[left, top, width, height]`. Most do not: a window's own group covers its whole page with corners under a
/// pixel, and working its corners out at every fragment took 1.2 ms of a 2560 x 1600 page of four pictures.
pub(super) fn cuts(clip: &[f32; 12], drawn: [u32; 4]) -> bool {
    let [x, y, w, h] = drawn.map(|v| v as f32);
    let radius = clip[4..].iter().fold(0.5f32, |a, r| a.max(*r));
    // the outermost pixels' centers, each at least the widest corner in from its side
    let inside = (x + 0.5 - clip[0])
        .min(y + 0.5 - clip[1])
        .min(clip[2] - (x + w - 0.5))
        .min(clip[3] - (y + h - 0.5));
    inside < radius
}

fn set_bytes<T>(encoder: &metal::RenderCommandEncoderRef, index: u64, item: &T) {
    encoder.set_fragment_bytes(
        index,
        std::mem::size_of::<T>() as u64,
        std::ptr::from_ref(item).cast(),
    );
}

fn texture(
    device: &metal::DeviceRef,
    format: metal::MTLPixelFormat,
    size: (u64, u64),
    drawn: bool,
) -> metal::Texture {
    let d = metal::TextureDescriptor::new();
    d.set_pixel_format(format);
    d.set_width(size.0);
    d.set_height(size.1);
    if drawn {
        d.set_usage(metal::MTLTextureUsage::RenderTarget | metal::MTLTextureUsage::ShaderRead);
        d.set_storage_mode(metal::MTLStorageMode::Private);
    } else {
        d.set_usage(metal::MTLTextureUsage::ShaderRead);
        d.set_storage_mode(metal::MTLStorageMode::Shared);
    }
    device.new_texture(&d)
}

impl Painter {
    /// A pipeline over [`MSL`]'s one vertex function: `blended` as GPUI's image sprites are (straight alpha, over).
    fn pipeline(
        &mut self,
        device: &metal::DeviceRef,
        fragment: &str,
        format: metal::MTLPixelFormat,
        samples: u64,
        blended: bool,
    ) -> GpuResult<metal::RenderPipelineState> {
        let library = match &self.library {
            Some(library) => library.clone(),
            None => match device.new_library_with_source(MSL, &metal::CompileOptions::new()) {
                Ok(library) => self.library.insert(library).clone(),
                Err(why) => return fail(format!("perspective image shader: {why}")),
            },
        };
        let function = |name: &str| match library.get_function(name, None) {
            Ok(function) => Ok(function),
            Err(why) => fail(format!("perspective image shader {name}: {why}")),
        };
        let d = metal::RenderPipelineDescriptor::new();
        d.set_label(fragment);
        let (v, f) = (function("image_vertex")?, function(fragment)?);
        d.set_vertex_function(Some(&v));
        d.set_fragment_function(Some(&f));
        d.set_raster_sample_count(samples);
        let Some(color) = d.color_attachments().object_at(0) else {
            return fail("perspective image: no colour attachment");
        };
        color.set_pixel_format(format);
        if blended {
            color.set_blending_enabled(true);
            color.set_rgb_blend_operation(metal::MTLBlendOperation::Add);
            color.set_alpha_blend_operation(metal::MTLBlendOperation::Add);
            color.set_source_rgb_blend_factor(metal::MTLBlendFactor::SourceAlpha);
            color.set_source_alpha_blend_factor(metal::MTLBlendFactor::One);
            color.set_destination_rgb_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
            color.set_destination_alpha_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        }
        match device.new_render_pipeline_state(&d) {
            Ok(state) => Ok(state),
            Err(why) => fail(format!("perspective image pipeline {fragment}: {why}")),
        }
    }

    /// The picture's own texture, uploaded the first time it shows.
    fn upload(&mut self, device: &metal::DeviceRef, image: &Arc<RenderImage>) -> GpuResult<()> {
        self.tick += 1;
        let tick = self.tick;
        // a picture whose last owner let go leaves the GPU with it
        self.held.retain(|_, h| h.of.strong_count() > 0);
        if let Some(held) = self.held.get_mut(&image.id) {
            held.used = tick;
            return Ok(());
        }
        let extent = image.size(0);
        let (w, h) = (extent.width.0.max(1) as u64, extent.height.0.max(1) as u64);
        let Some(bytes) = image.as_bytes(0).filter(|b| b.len() as u64 >= w * h * 4) else {
            return fail("perspective image: a picture shorter than its size");
        };
        let sharp = texture(device, KEPT, (w, h), false);
        sharp.replace_region(
            metal::MTLRegion::new_2d(0, 0, w, h),
            0,
            bytes.as_ptr().cast(),
            w * 4,
        );
        self.held.insert(
            image.id,
            Held {
                of: Arc::downgrade(image),
                sharp,
                soft: None,
                bytes: w * h * 4,
                used: tick,
            },
        );
        count(|c| c.uploads += 1);
        Ok(())
    }

    /// One pass of the chain: `from` through `pass` into `to`.
    fn soften(
        &mut self,
        context: &MetalPrepareContext<'_>,
        from: &metal::Texture,
        to: &metal::Texture,
        format: metal::MTLPixelFormat,
        pass: &Pass,
    ) -> GpuResult<()> {
        let state = match self.softens.get(&(format as u64)) {
            Some(state) => state.clone(),
            None => {
                let state = self.pipeline(context.device, "soft_fragment", format, 1, false)?;
                self.softens.insert(format as u64, state.clone());
                state
            }
        };
        let d = metal::RenderPassDescriptor::new();
        let Some(color) = d.color_attachments().object_at(0) else {
            return fail("perspective image: no colour attachment");
        };
        color.set_texture(Some(to));
        color.set_load_action(metal::MTLLoadAction::DontCare);
        color.set_store_action(metal::MTLStoreAction::Store);
        let encoder = context.command_buffer.new_render_command_encoder(d);
        encoder.set_label("native-kit perspective image: soft");
        encoder.set_render_pipeline_state(&state);
        encoder.set_fragment_texture(0, Some(from));
        set_bytes(encoder, 0, pass);
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        encoder.end_encoding();
        Ok(())
    }

    /// The picture's soft levels, made the first time it is soft (and again if its softness changes).
    fn chain(&mut self, context: &MetalPrepareContext<'_>, quad: &Quad) -> GpuResult<()> {
        let Some(held) = self.held.get(&quad.image.id) else {
            return Ok(());
        };
        if held.soft.as_ref().is_some_and(|(s, _)| *s == quad.softness) {
            return Ok(());
        }
        let sharp = held.sharp.clone();
        let (w, h) = (sharp.width(), sharp.height());
        let factor = if quad.softness.halved { 2 } else { 1 };
        let size = ((w / factor).max(1), (h / factor).max(1));
        let device = context.device;
        // the light at the soft levels' size, and the half-blurred step; both go when the frame is done
        let light = texture(device, WORK, size, true);
        let across = texture(device, WORK, size, true);
        let first = Pass {
            step: [0, 0],
            radius: 0,
            factor: factor as i32,
        };
        self.soften(context, &sharp, &light, WORK, &first)?;
        let mut levels = vec![];
        for r in quad.softness.radii {
            let radius = r.min(MAX_RADIUS) as i32;
            let level = texture(device, KEPT, size, true);
            level.set_label("native-kit perspective image: soft level");
            let run = |step| Pass {
                step,
                radius,
                factor: 0,
            };
            self.soften(context, &light, &across, WORK, &run([1, 0]))?;
            self.soften(context, &across, &level, KEPT, &run([0, 1]))?;
            levels.push(level);
        }
        let Ok(levels) = <[metal::Texture; 2]>::try_from(levels) else {
            return Ok(());
        };
        if let Some(held) = self.held.get_mut(&quad.image.id) {
            held.soft = Some((quad.softness, levels));
            held.bytes = 4 * (w * h + 2 * size.0 * size.1);
        }
        count(|c| c.softened += 1);
        Ok(())
    }

    /// Lets go of the pictures longest undrawn while the painter holds more than [`BUDGET`].
    fn trim(&mut self) {
        let mut bytes: u64 = self.held.values().map(|h| h.bytes).sum();
        while bytes > BUDGET {
            let oldest = self
                .held
                .iter()
                .filter(|(_, h)| self.tick - h.used > IN_USE)
                .min_by_key(|(_, h)| h.used)
                .map(|(id, h)| (*id, h.bytes));
            let Some((id, freed)) = oldest else {
                break;
            };
            self.held.remove(&id);
            bytes -= freed;
        }
        count(|c| c.bytes = bytes);
    }
}

impl MetalSharedPainter for Painter {
    type Snapshot = Quad;

    fn prepare(&mut self, context: &mut MetalPrepareContext<'_>, quad: &Quad) -> GpuResult<()> {
        self.upload(context.device, &quad.image)?;
        if quad.level > 0.0 {
            self.chain(context, quad)?;
        }
        self.trim();
        Ok(())
    }

    fn paint(&mut self, context: &mut MetalDrawContext<'_>, quad: &Quad) -> GpuResult<()> {
        let samples = u64::from(context.target.sample_count.max(1));
        let drawn = context.target.scissor_rect();
        let clipped = context.rounded_clips.iter().any(|c| cuts(c, drawn));
        let key = (context.color_format as u64, samples, clipped);
        let state = match self.on_screen.get(&key) {
            Some(state) => state.clone(),
            None => {
                let format = context.color_format;
                let fragment = if clipped {
                    "image_clipped_fragment"
                } else {
                    "image_fragment"
                };
                let state = self.pipeline(context.device, fragment, format, samples, true)?;
                self.on_screen.insert(key, state.clone());
                state
            }
        };
        let Some(held) = self.held.get(&quad.image.id) else {
            return Ok(());
        };
        let soft = held.soft.as_ref().filter(|_| quad.level > 0.0);
        // the level it sits on, the one above it and that one's share: none on a whole level, so it reads one texture
        let (under, over, share) = match soft {
            None => (&held.sharp, &held.sharp, 0.0),
            Some((_, [first, _])) if quad.level < 1.0 => (&held.sharp, first, quad.level),
            Some((_, [first, second])) if quad.level < 2.0 => (first, second, quad.level - 1.0),
            Some((_, [_, second])) => (second, second, 0.0),
        };
        let m = quad.to_picture.0;
        let params = Params {
            rows: [
                [m[0], m[1], m[2], 0.0],
                [m[3], m[4], m[5], 0.0],
                [m[6], m[7], m[8], 0.0],
            ],
            look: [
                context.target.opacity,
                share,
                context.rounded_clips.len() as f32,
                f32::from(u8::from(quad.level >= 1.0 && soft.is_some())),
            ],
        };
        let encoder = context.encoder;
        encoder.set_render_pipeline_state(&state);
        // Metal wants every slot filled, read or not
        encoder.set_fragment_texture(0, Some(under));
        encoder.set_fragment_texture(1, Some(over));
        set_bytes(encoder, 0, &params);
        if clipped {
            encoder.set_fragment_bytes(
                1,
                std::mem::size_of_val(context.rounded_clips) as u64,
                context.rounded_clips.as_ptr().cast(),
            );
        }
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        count(|c| c.draws += 1);
        Ok(())
    }

    fn reset(&mut self, _: GpuResetReason) {
        *self = Painter::default();
    }
}
