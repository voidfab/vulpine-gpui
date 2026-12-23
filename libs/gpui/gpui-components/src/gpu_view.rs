//! In-frame GPU views: content drawn by Metal on GPUI's own device that sits in GPUI's frame like any element.
//!
//! Every kit window links the painter (a commit on the voidfab/gpui-fast fork, in its gpui-fast and
//! gpui-fast-apple). A view built here is:
//!
//! - **Drawn once per change.** A [`Content`] draws a snapshot into the view's own texture, in the frame's prepare
//!   stage, only when the snapshot, the view's size in device pixels or the window's color format changed. Every
//!   other frame the window draws (a scroll, a hover, a spring) composites that texture: one textured quad.
//! - **In flow.** The composite runs inside GPUI's pass at the element's place in the draw order: it is clipped by
//!   its ancestors (a scrolled list, a card's rounded corners: the rounded clip stack the renderer hands over) and
//!   covered by whatever is painted after it (a badge, a tooltip, a popover). No layer of its own to align or clip
//!   by hand, as a surface3d view needs (`surface3d::host`).
//! - **At rest at 0 frames.** It asks for no frame: a window at rest draws nothing and the view costs nothing.
//!   Animation would cost the whole window a frame each time, so big always-on scenes (the orb, the 3D fox, the
//!   lattice) stay on surface3d's own layer. A short motion on arrival is the host's to step, a new snapshot a frame
//!   (the chart's wipe, `surface3d::chart_frame::Reveal`), and ends at rest.
//!
//! ```ignore
//! let view = GpuView::register(window, MyContent::default())?; // once per window
//! labeled("picture", Role::Image, "Heat grid").child(gpu_view(&view, Arc::new(snapshot)).size_full())
//! ```
//!
//! [`snapshot`] counts the process's views, content draws and composites from any thread, for a window's journal
//! and the gates; [`GpuView::report`] reads one view (its last place in device pixels, for a gate's probes).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use gpui::{canvas, Canvas, GpuPainterHandle, GpuResetReason, Result as GpuResult, Window};
use gpui_apple::metal;
use gpui_apple::{MetalDrawContext, MetalPrepareContext, MetalSharedPainter};

/// What a view draws, once per change of its snapshot.
pub trait Content: Send + 'static {
    /// What the content is drawn from: a new one that differs (`!=`) draws the content again.
    type Snapshot: Clone + PartialEq + Send + Sync + 'static;

    /// Draws `snapshot` into `frame.texture` (the view's whole size, cleared by the content itself), encoding on
    /// `frame.command_buffer`, which is committed before the window's frame. Never commit it or reenter GPUI.
    fn render(&mut self, frame: &mut MetalTarget<'_>, snapshot: &Self::Snapshot) -> GpuResult<()>;

    /// Drops what it keeps on the device (its window is going).
    fn reset(&mut self) {}
}

/// Where a [`Content`] draws: the view's texture on the window's device.
pub struct MetalTarget<'a> {
    pub device: &'a metal::DeviceRef,
    pub command_buffer: &'a metal::CommandBufferRef,
    pub texture: &'a metal::TextureRef,
    /// The window's color format (an 8-bit BGRA drawable, or the wide-gamut half-float one).
    pub format: metal::MTLPixelFormat,
    /// The texture's size, device pixels.
    pub size: [u32; 2],
    /// Device pixels per point.
    pub scale: f32,
}

/// An error a view's code makes (the painter's callbacks take `anyhow` errors).
pub fn fail<T>(why: impl Into<String>) -> GpuResult<T> {
    Err(std::io::Error::other(why.into()).into())
}

/// One view's reading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    /// Times the content was drawn (each snapshot, size or format change).
    pub renders: u64,
    /// Frames that composited the texture into the window.
    pub composites: u64,
    /// The last composite's element bounds and visible clip, device pixels `[x, y, w, h]`.
    pub bounds: [f32; 4],
    pub clip: [f32; 4],
    /// The rounded clip groups the last composite was drawn in.
    pub rounded: usize,
}

/// The process's in-frame views, from any thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Snapshot {
    /// Views registered since the process started, and alive now.
    pub opened: u64,
    pub open: u64,
    /// Content draws (once per change) and composites (once per window frame that shows a view).
    pub renders: u64,
    pub composites: u64,
    /// Callback errors (logged; the view shows nothing that frame).
    pub errors: u64,
}

static OPENED: AtomicU64 = AtomicU64::new(0);
static OPEN: AtomicU64 = AtomicU64::new(0);
static RENDERS: AtomicU64 = AtomicU64::new(0);
static COMPOSITES: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);

/// The process's views now.
pub fn snapshot() -> Snapshot {
    Snapshot {
        opened: OPENED.load(Relaxed),
        open: OPEN.load(Relaxed),
        renders: RENDERS.load(Relaxed),
        composites: COMPOSITES.load(Relaxed),
        errors: ERRORS.load(Relaxed),
    }
}

/// Frames the process's GPUI renderers have encoded (every window, headless ones too): what "0 frames at rest"
/// reads.
pub fn frames_encoded() -> u64 {
    gpui_apple::gpu_painter::frames_encoded()
}

/// A view registered on one window: draw it with [`gpu_view`]. Dropping every clone releases its texture.
pub struct GpuView<S> {
    handle: GpuPainterHandle<S>,
    report: Arc<Mutex<Report>>,
}

impl<S> Clone for GpuView<S> {
    fn clone(&self) -> Self {
        GpuView {
            handle: self.handle.clone(),
            report: self.report.clone(),
        }
    }
}

impl<S: Clone + PartialEq + Send + Sync + 'static> GpuView<S> {
    /// Registers `content` on `window` (GPUI's own device; one texture of the view's size).
    pub fn register<C: Content<Snapshot = S>>(window: &mut Window, content: C) -> GpuResult<Self> {
        let report = Arc::new(Mutex::new(Report::default()));
        let painter = Cached {
            content,
            texture: None,
            drawn: None,
            compose: None,
            report: report.clone(),
            _open: OpenGuard::new(),
        };
        let handle = window.register_gpu_painter(gpui_apple::metal_shared_painter(painter))?;
        Ok(GpuView { handle, report })
    }
}

impl<S> GpuView<S> {
    pub fn report(&self) -> Report {
        self.report.lock().map(|r| *r).unwrap_or_default()
    }

    /// The painter's last error, taken (`None`: none since the last read).
    pub fn take_error(&self) -> Option<String> {
        self.handle.take_error()
    }

    pub fn handle(&self) -> &GpuPainterHandle<S> {
        &self.handle
    }
}

/// The view's element: a canvas that queues the view's draw at its place in the frame. Size it as any element (it
/// takes the size its parent gives it); `snapshot` is what the content draws, drawn again only when it changed.
pub fn gpu_view<S: Send + Sync + 'static>(view: &GpuView<S>, snapshot: Arc<S>) -> Canvas<()> {
    gpu_view_watched(view, snapshot, None)
}

/// What a host is told when its view is first seen.
pub type Seen = Box<dyn FnOnce(&mut Window, &mut gpui::App)>;

/// [`gpu_view`] that calls `seen` the first time this element is painted with some of its bounds inside the
/// content mask (the clip of a scrolled list, a card's corners), from inside that paint: a host whose motion starts
/// when the reader can see it (`surface3d::chart_frame::Reveal::seen`), not when the element is first built (a list
/// builds and measures rows it does not show). A paint wholly clipped away calls nothing. From inside a paint the
/// host asks for its next frame with `Window::on_next_frame` (a notify there is not honored).
pub fn gpu_view_seen<S: Send + Sync + 'static>(
    view: &GpuView<S>,
    snapshot: Arc<S>,
    seen: impl FnOnce(&mut Window, &mut gpui::App) + 'static,
) -> Canvas<()> {
    gpu_view_watched(view, snapshot, Some(Box::new(seen)))
}

fn gpu_view_watched<S: Send + Sync + 'static>(
    view: &GpuView<S>,
    snapshot: Arc<S>,
    seen: Option<Seen>,
) -> Canvas<()> {
    let handle = view.handle.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            if let Some(seen) = seen
                && shows(bounds, window.content_mask().bounds)
            {
                seen(window, cx);
            }
            if let Err(error) = window.paint_gpu(bounds, &handle, snapshot) {
                ERRORS.fetch_add(1, Relaxed);
                eprintln!("native-kit: gpu_view: {error:#}");
            }
        },
    )
}

/// Whether an element at `bounds` shows any of itself inside the content mask `mask`.
fn shows(bounds: gpui::Bounds<gpui::Pixels>, mask: gpui::Bounds<gpui::Pixels>) -> bool {
    !bounds.is_empty() && bounds.intersects(&mask)
}

struct OpenGuard;

impl OpenGuard {
    fn new() -> OpenGuard {
        OPENED.fetch_add(1, Relaxed);
        OPEN.fetch_add(1, Relaxed);
        OpenGuard
    }
}

impl Drop for OpenGuard {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Relaxed);
    }
}

/// The painter behind a [`GpuView`]: the content's texture, drawn once per change, composited every frame.
struct Cached<C: Content> {
    content: C,
    texture: Option<metal::Texture>,
    /// What the texture holds: the snapshot, its size and its format.
    drawn: Option<(C::Snapshot, [u32; 2], metal::MTLPixelFormat)>,
    compose: Option<(metal::MTLPixelFormat, u64, metal::RenderPipelineState)>,
    report: Arc<Mutex<Report>>,
    _open: OpenGuard,
}

/// The view's size in device pixels from its bounds (snapped to device pixels by `paint_gpu`).
fn device_size(width: f32, height: f32) -> [u32; 2] {
    [
        width.round().max(0.0) as u32,
        height.round().max(0.0) as u32,
    ]
}

pub(crate) fn render_texture(
    device: &metal::DeviceRef,
    size: [u32; 2],
    format: metal::MTLPixelFormat,
) -> metal::Texture {
    let descriptor = metal::TextureDescriptor::new();
    descriptor.set_pixel_format(format);
    descriptor.set_width(u64::from(size[0]));
    descriptor.set_height(u64::from(size[1]));
    descriptor.set_storage_mode(metal::MTLStorageMode::Private);
    descriptor.set_usage(metal::MTLTextureUsage::RenderTarget | metal::MTLTextureUsage::ShaderRead);
    device.new_texture(&descriptor)
}

impl<C: Content> Cached<C> {
    fn note(&self, change: impl FnOnce(&mut Report)) {
        if let Ok(mut report) = self.report.lock() {
            change(&mut report);
        }
    }

    fn texture(
        &mut self,
        device: &metal::DeviceRef,
        size: [u32; 2],
        format: metal::MTLPixelFormat,
    ) -> metal::Texture {
        let fits = self.texture.as_ref().is_some_and(|t| {
            t.width() == u64::from(size[0])
                && t.height() == u64::from(size[1])
                && t.pixel_format() == format
        });
        if !fits {
            let texture = render_texture(device, size, format);
            texture.set_label("native-kit gpu_view");
            self.texture = Some(texture);
        }
        self.texture.clone().expect("made above")
    }

    fn compose(
        &mut self,
        device: &metal::DeviceRef,
        format: metal::MTLPixelFormat,
        samples: u64,
    ) -> GpuResult<metal::RenderPipelineState> {
        if let Some((f, s, state)) = &self.compose
            && *f == format
            && *s == samples
        {
            return Ok(state.clone());
        }
        let state = compose_pipeline(device, format, samples)?;
        self.compose = Some((format, samples, state.clone()));
        Ok(state)
    }
}

impl<C: Content> MetalSharedPainter for Cached<C> {
    type Snapshot = C::Snapshot;

    fn prepare(
        &mut self,
        context: &mut MetalPrepareContext<'_>,
        snapshot: &C::Snapshot,
    ) -> GpuResult<()> {
        let bounds = context.target.bounds;
        let size = device_size(bounds.size.width.0, bounds.size.height.0);
        if size[0] == 0 || size[1] == 0 {
            return Ok(());
        }
        let format = context.color_format;
        let current = self
            .drawn
            .as_ref()
            .is_some_and(|(s, z, f)| s == snapshot && *z == size && *f == format);
        if current {
            return Ok(());
        }
        let texture = self.texture(context.device, size, format);
        let mut frame = MetalTarget {
            device: context.device,
            command_buffer: context.command_buffer,
            texture: &texture,
            format,
            size,
            scale: context.target.scale_factor,
        };
        if let Err(error) = self.content.render(&mut frame, snapshot) {
            self.drawn = None;
            ERRORS.fetch_add(1, Relaxed);
            return Err(error);
        }
        self.drawn = Some((snapshot.clone(), size, format));
        RENDERS.fetch_add(1, Relaxed);
        self.note(|r| r.renders += 1);
        Ok(())
    }

    fn paint(&mut self, context: &mut MetalDrawContext<'_>, _: &C::Snapshot) -> GpuResult<()> {
        let Some(texture) = self.texture.clone() else {
            return Ok(());
        };
        if self.drawn.is_none() {
            return Ok(());
        }
        let target = context.target;
        let state = self.compose(
            context.device,
            context.color_format,
            u64::from(target.sample_count.max(1)),
        )?;
        let encoder = context.encoder;
        encoder.set_render_pipeline_state(&state);
        encoder.set_fragment_texture(0, Some(&texture));
        let params = Params {
            origin: [target.bounds.origin.x.0, target.bounds.origin.y.0],
            opacity: target.opacity,
            count: context.rounded_clips.len() as u32,
        };
        encoder.set_fragment_bytes(
            0,
            std::mem::size_of::<Params>() as u64,
            (&params as *const Params).cast(),
        );
        // The rounded clip groups, innermost last (one zeroed entry when there are none: Metal refuses empty bytes).
        let none = [[0.0f32; 12]];
        let clips = if context.rounded_clips.is_empty() {
            &none[..]
        } else {
            context.rounded_clips
        };
        encoder.set_fragment_bytes(
            1,
            std::mem::size_of_val(clips) as u64,
            clips.as_ptr().cast(),
        );
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        COMPOSITES.fetch_add(1, Relaxed);
        let rect = |b: gpui::Bounds<gpui::ScaledPixels>| {
            [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
        };
        let rounded = context.rounded_clips.len();
        self.note(|r| {
            r.composites += 1;
            r.bounds = rect(target.bounds);
            r.clip = rect(target.clip);
            r.rounded = rounded;
        });
        Ok(())
    }

    fn reset(&mut self, _: GpuResetReason) {
        self.texture = None;
        self.drawn = None;
        self.compose = None;
        self.content.reset();
    }
}

/// The composite's fragment parameters (MSL `Params`).
#[repr(C)]
struct Params {
    origin: [f32; 2],
    opacity: f32,
    count: u32,
}

/// The composite: the texture's texel under each fragment (the element's bounds are snapped to device pixels, so one
/// texel a pixel), times the rounded clip groups' coverage (as GPUI's own fragments compute it) and the opacity.
const COMPOSE: &str = r#"
#include <metal_stdlib>
using namespace metal;
struct Clip { float4 bounds; float4 horizontal; float4 vertical; };
struct Params { float2 origin; float opacity; uint count; };
struct Out { float4 position [[position]]; };
vertex Out gpu_view_vertex(uint id [[vertex_id]]) {
    const float2 corners[] = { {-1, -1}, {1, -1}, {-1, 1}, {-1, 1}, {1, -1}, {1, 1} };
    Out out;
    out.position = float4(corners[id], 0, 1);
    return out;
}
float coverage(float2 p, constant Clip &shape) {
    float2 extent = shape.bounds.zw - shape.bounds.xy;
    if (extent.x <= 0 || extent.y <= 0) return 0;
    float2 local = p - shape.bounds.xy;
    float d = max(max(-local.x, -local.y), max(local.x - extent.x, local.y - extent.y));
    for (uint c = 0; c < 4; ++c) {
        float2 r = float2(shape.horizontal[c], shape.vertical[c]);
        if (r.x <= 0 || r.y <= 0) continue;
        bool right = c == 1 || c == 2;
        bool bottom = c >= 2;
        float2 inward = float2(right ? extent.x - local.x : local.x, bottom ? extent.y - local.y : local.y);
        if (inward.x < r.x && inward.y < r.y) {
            float2 q = (inward - r) / r;
            float lq = length(q);
            float g = length(q / r) / max(lq, 0.000001f);
            d = max(d, (lq - 1) / max(g, 0.000001f));
        }
    }
    return clamp(0.5f - d, 0.0f, 1.0f);
}
fragment float4 gpu_view_fragment(Out in [[stage_in]], texture2d<float, access::read> picture [[texture(0)]],
                                  constant Params &params [[buffer(0)]], constant Clip *clips [[buffer(1)]]) {
    float2 local = floor(in.position.xy - params.origin);
    uint2 size = uint2(picture.get_width(), picture.get_height());
    uint2 at = uint2(clamp(local, float2(0), float2(size) - 1));
    float cover = params.opacity;
    for (uint i = 0; i < params.count; ++i) cover = min(cover, params.opacity * coverage(in.position.xy, clips[i]));
    return picture.read(at) * cover;
}
"#;

fn compose_pipeline(
    device: &metal::DeviceRef,
    format: metal::MTLPixelFormat,
    samples: u64,
) -> GpuResult<metal::RenderPipelineState> {
    let library = match device.new_library_with_source(COMPOSE, &metal::CompileOptions::new()) {
        Ok(library) => library,
        Err(why) => return fail(format!("gpu_view composite: {why}")),
    };
    let function = |name: &str| match library.get_function(name, None) {
        Ok(function) => Ok(function),
        Err(why) => fail(format!("gpu_view composite {name}: {why}")),
    };
    let descriptor = metal::RenderPipelineDescriptor::new();
    descriptor.set_label("native-kit gpu_view composite");
    let (vertex, fragment) = (function("gpu_view_vertex")?, function("gpu_view_fragment")?);
    descriptor.set_vertex_function(Some(&vertex));
    descriptor.set_fragment_function(Some(&fragment));
    descriptor.set_raster_sample_count(samples);
    let Some(color) = descriptor.color_attachments().object_at(0) else {
        return fail("gpu_view composite: no color attachment");
    };
    color.set_pixel_format(format);
    // GPUI's blending: a premultiplied color over what is there.
    color.set_blending_enabled(true);
    color.set_rgb_blend_operation(metal::MTLBlendOperation::Add);
    color.set_alpha_blend_operation(metal::MTLBlendOperation::Add);
    color.set_source_rgb_blend_factor(metal::MTLBlendFactor::One);
    color.set_source_alpha_blend_factor(metal::MTLBlendFactor::One);
    color.set_destination_rgb_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
    color.set_destination_alpha_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
    match device.new_render_pipeline_state(&descriptor) {
        Ok(state) => Ok(state),
        Err(why) => fail(format!("gpu_view composite pipeline: {why}")),
    }
}

// The chart drawn in frame in a headless window (pixels against surface3d's picture, clips, covers, once).
#[cfg(all(test, feature = "view3d", target_os = "macos"))]
#[path = "gpu_view_tests.rs"]
mod frame_tests;

#[cfg(test)]
mod tests {
    use super::{device_size, shows};
    use gpui::{bounds, point, px, size};

    #[test]
    fn a_view_shows_when_any_of_it_is_inside_the_mask() {
        let mask = bounds(point(px(0.0), px(0.0)), size(px(440.0), px(600.0)));
        let at = |y: f32, h: f32| bounds(point(px(10.0), px(y)), size(px(400.0), px(h)));
        assert!(shows(at(100.0, 120.0), mask), "inside");
        assert!(shows(at(-100.0, 120.0), mask), "half under the top edge");
        assert!(!shows(at(-300.0, 120.0), mask), "scrolled away above");
        assert!(!shows(at(600.0, 120.0), mask), "below, touching the edge");
        assert!(!shows(at(100.0, 0.0), mask), "no size");
    }

    #[test]
    fn a_views_size_is_its_bounds_in_whole_device_pixels() {
        assert_eq!(device_size(600.0, 120.4), [600, 120]);
        assert_eq!(device_size(0.4, 10.0), [0, 10]);
        assert_eq!(device_size(-3.0, 2.6), [0, 3]);
    }
}
