//! The wave transition in GPUI's own frame: one screen carried into the next by a single front, after
//! Libraries.dev distortion-waves (MIT, Copyright (c) 2026 Jakub Antalik; `LICENSE-distortion-waves` beside this
//! crate). The front is [`vulpine_gpui_motion::wavefront`] (a pure function of progress); this module is its clock for
//! a host ([`Stage`]) and its painter ([`paint`], `wave_stage.metal`).
//!
//! ```ignore
//! let mut stage = Stage::new(Style::pane(Way::Horizontal));
//! stage.start(page_left, page_come_to, Going::Forward, reduce_motion);      // a page change
//! // each frame: the page to draw this frame and the layer to lay over the pane (none at rest)
//! if let Some(frame) = stage.frame(now, (pane_w, pane_h)) {
//!     draw(frame.page);                                                    // the page left once, then the new one
//!     window.request_animation_frame();
//!     pane.child(frame.layer());
//! }
//! ```
//!
//! - **Two pictures, one front.** The frame a change is asked on draws the page left once more, and the painter copies
//!   it ([`PaintStep::Capture`]): that is the page left for the rest of the wave. From the next frame the page come to is
//!   drawn live, and the painter copies it as drawn and redraws the pane from the two copies through one field: ahead
//!   of the front the page left, behind it the page come to, both through the swell and a progressive blur (a mip
//!   level read), the colour band and the rim over them, sparks as GPUI quads. Its own pass on the in-frame painter
//!   (the `MetalPainter` of a commit on the voidfab/gpui-fast fork): two blits, a mip chain and one quad a frame.
//! - **A pure function of progress.** Going back is the forward wave run backwards ([`Going::Back`]: the front closes
//!   from the far side onto the source). Progress 0 and 1 draw nothing ([`Front::is_identity`]).
//! - **0 frames at rest.** [`Stage::frame`] answers none once a change has played; the host asks for frames only while
//!   it answers one.
//! - **Its own copy only.** Each change has an id its frames carry; the painter draws a wave only over the page left
//!   that change copied (a copy frame never rendered: the page come to shows plain, never an older change's page).
//!   A change made mid-wave draws the cut wave once more under its copy, so it starts from what was on screen. Until
//!   the front has crossed the pane the layer takes the pointer ([`Tableau::blocks_input`]): what is seen is not where
//!   it is hit.
//! - **Reduce Motion: a plain fade**, 0.3 s, from the page left to the page come to ([`PaintStep::Fade`]).
//!
//! Library-shaped: a host's own page keys in, the page to draw and an element out; no vulpine type.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use gpui::{
    canvas, div, px, AnyElement, Bounds, GpuPainterHandle, GpuResetReason, InteractiveElement,
    IntoElement, ParentElement, Pixels, Result as GpuResult, Styled, Window, WindowId,
};
use gpui_apple::metal;
use gpui_apple::{MetalPaintContext, MetalPainter, MetalPrepareContext};
use vulpine_gpui_motion::wavefront::{lumps, sparks, Front, Rect, Spark, Style};

/// The shader (`wave_stage.metal`).
pub const MSL: &str = include_str!("wave_stage.metal");
/// How long Reduce Motion's plain fade takes, seconds (upstream's).
pub const FADE: f64 = 0.3;
/// The floats of a packed front.
const PACKED: usize = vulpine_gpui_motion::wavefront::PACKED;

/// The process's waves, from any thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Frames the painter drew the wave (or the fade) in.
    pub paints: u64,
    /// Pages left copied (one a change).
    pub captures: u64,
    /// Painters registered (one per window that drew a wave).
    pub painters: u64,
    /// Callback errors (logged; the pane shows the page come to, plain, that frame).
    pub errors: u64,
}

static PAINTS: AtomicU64 = AtomicU64::new(0);
static CAPTURES: AtomicU64 = AtomicU64::new(0);
static PAINTERS: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);

pub fn snapshot() -> Snapshot {
    Snapshot {
        paints: PAINTS.load(Relaxed),
        captures: CAPTURES.load(Relaxed),
        painters: PAINTERS.load(Relaxed),
        errors: ERRORS.load(Relaxed),
    }
}

thread_local! {
    static HANDLES: RefCell<HashMap<WindowId, GpuPainterHandle<Shot>>> = RefCell::new(HashMap::new());
}

/// Which way a change goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Going {
    /// Out of the source and across the pane.
    Forward,
    /// The forward wave run backwards: from the far side, closing onto the source.
    Back,
}

/// Which page is nothing at all (a window opening out of, or closing into, the desktop): that side is drawn clear, the
/// other is the pane drawn live this frame, and no page left is copied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Empty {
    /// Both pages are drawn (a change between two pages: the page left is copied on the change's first frame).
    #[default]
    None,
    /// The page left is nothing: the pane drawn live is revealed (an opening).
    Left,
    /// The page come to is nothing: the pane drawn live is taken away (a closing).
    Come,
}

impl Empty {
    /// The shader's word for it (`counts.w`): 0 none, 1 the page left, 2 the page come to.
    fn code(self) -> f32 {
        match self {
            Empty::None => 0.0,
            Empty::Left => 1.0,
            Empty::Come => 2.0,
        }
    }
}

/// What the painter does this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaintStep {
    /// Copy the pane as drawn (the page left) and draw nothing over it.
    Capture,
    /// Redraw the pane from the two copies through the front.
    Wave,
    /// Reduce Motion: the page left faded into the page come to, this far (0 to 1).
    Fade(f32),
}

/// The shader's numbers (`WaveParams` in wave_stage.metal); the region, pane, scale and opacity are the painter's.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Params {
    region: [f32; 4],
    pane: [f32; 4],
    lens: [f32; 4],
    blur: [f32; 4],
    band: [f32; 4],
    rim: [f32; 4],
    hair: [f32; 4],
    counts: [f32; 4],
}

/// What one paint draws.
#[derive(Clone, Debug)]
pub struct Shot {
    mode: PaintStep,
    /// The change this paint belongs to: the painter draws a wave only over the page left this change copied.
    run: u64,
    /// The page that is nothing (none for a change between two pages).
    empty: Empty,
    /// A change's copy frame, when it cut another: the cut wave, drawn once more before the copy is taken, so the next
    /// change starts from what was on screen.
    carry: Option<Box<Shot>>,
    params: Params,
    field: [f32; PACKED],
    palette: Arc<Vec<f32>>,
    lumps: Vec<f32>,
}

impl Shot {
    /// The pane's copy for change `run` (the page left, as drawn this frame).
    pub fn capture(run: u64) -> Shot {
        Shot {
            mode: PaintStep::Capture,
            run,
            empty: Empty::None,
            carry: None,
            params: Params::default(),
            field: [0.0; PACKED],
            palette: Arc::new(Vec::new()),
            lumps: Vec::new(),
        }
    }

    /// Reduce Motion's fade at `t` (0 to 1) for change `run`.
    pub fn fade(t: f32, run: u64) -> Shot {
        let t = t.clamp(0.0, 1.0);
        let mut shot = Shot::capture(run);
        shot.mode = PaintStep::Fade(t);
        shot.params.blur[3] = t;
        shot.params.pane[3] = 1.0;
        shot
    }

    /// The wave at `front` in `style`; `back` swaps the pages' sides (the forward wave run backwards).
    pub fn wave(front: &Front, style: &Style, back: bool, run: u64) -> Shot {
        let palette = style.palette.packed();
        let lumps = lumps(front.time, front.size, style.corner_radius, style.rim_pulse);
        let params = Params {
            lens: [
                style.amplitude as f32,
                style.lens_width as f32,
                style.aberration as f32,
                if back { 1.0 } else { 0.0 },
            ],
            blur: [
                style.blur as f32,
                style.blur_ahead as f32,
                style.blur_behind as f32,
                0.0,
            ],
            band: [
                style.lead as f32,
                style.tail as f32,
                style.strength as f32,
                style.rim_width as f32,
            ],
            rim: [
                style.rim_softness as f32,
                style.corner_radius as f32,
                style.rim_unevenness as f32,
                style.rim_pulse as f32,
            ],
            hair: [
                style.hairline_width as f32,
                style.hairline_opacity as f32,
                style.hairline_white as f32,
                1.0,
            ],
            counts: [palette.len() as f32, lumps.len() as f32, 0.0, 0.0],
            ..Params::default()
        };
        Shot {
            mode: PaintStep::Wave,
            run,
            empty: Empty::None,
            carry: None,
            params,
            field: front.packed(),
            palette: Arc::new(palette),
            lumps,
        }
    }

    /// The wave at `front` with one page `empty`: an opening (`Empty::Left`) reveals the pane drawn live behind the
    /// front; a closing (`Empty::Come`, the forward wave run backwards) takes it away. Nothing is copied but the pane
    /// as drawn this frame, so the first frame already draws the pane (no capture frame to wait on).
    pub fn reveal(front: &Front, style: &Style, empty: Empty) -> Shot {
        let mut shot = Shot::wave(front, style, empty == Empty::Come, 0);
        shot.empty = empty;
        shot.params.counts[3] = empty.code();
        shot
    }

    /// Reduce Motion's fade with one page `empty`: `shown` (0 to 1) is how much of the pane drawn live shows.
    pub fn fade_reveal(shown: f32, empty: Empty) -> Shot {
        let shown = shown.clamp(0.0, 1.0);
        let page_come_to = if empty == Empty::Come {
            1.0 - shown
        } else {
            shown
        };
        let mut shot = Shot::fade(page_come_to, 0);
        shot.empty = empty;
        shot.params.counts[3] = empty.code();
        shot
    }

    pub fn mode(&self) -> PaintStep {
        self.mode
    }

    /// The page that is nothing.
    pub fn empty(&self) -> Empty {
        self.empty
    }

    /// The change this frame belongs to (its capture and its wave frames share it).
    pub fn run(&self) -> u64 {
        self.run
    }

    /// For a change's first frame: the change it interrupted, whose wave it draws once more before it copies.
    pub fn carried_run(&self) -> Option<u64> {
        self.carry.as_ref().map(|c| c.run)
    }
}

/// Paints `shot` over `pane` (the pane's bounds; the front's size should be the pane's, pt). An error is counted
/// and logged, and the pane shows as drawn.
pub fn paint(window: &mut Window, pane: Bounds<Pixels>, shot: Shot) {
    let id = window.window_handle().window_id();
    let handle = HANDLES.with(|handles| handles.borrow().get(&id).cloned());
    let handle = match handle {
        Some(handle) => handle,
        None => match window.register_gpu_painter(gpui_apple::metal_painter(Painter::default())) {
            Ok(handle) => {
                PAINTERS.fetch_add(1, Relaxed);
                HANDLES.with(|handles| handles.borrow_mut().insert(id, handle.clone()));
                handle
            }
            Err(error) => {
                ERRORS.fetch_add(1, Relaxed);
                eprintln!("native-kit: wave: {error:#}");
                return;
            }
        },
    };
    if let Err(error) = window.paint_gpu(pane, &handle, Arc::new(shot)) {
        ERRORS.fetch_add(1, Relaxed);
        eprintln!("native-kit: wave: {error:#}");
    }
}

/// A page's copy: a mipmapped texture the size of the copied region.
struct Page {
    texture: metal::Texture,
    size: (u64, u64),
    format: u64,
    levels: u64,
}

#[derive(Default)]
struct Painter {
    library: Option<metal::Library>,
    states: HashMap<u64, metal::RenderPipelineState>,
    sampler: Option<metal::SamplerState>,
    /// The page left (copied on a change's capture frame), the change it was copied for, and the page come to
    /// (copied each frame).
    left: Option<Page>,
    left_run: Option<u64>,
    come: Option<Page>,
}

fn fail<T>(why: impl Into<String>) -> GpuResult<T> {
    Err(std::io::Error::other(why.into()).into())
}

/// The mip levels a copy of `size` holds (down to 1 x 1).
fn levels_of(size: (u64, u64)) -> u64 {
    u64::from(64 - size.0.max(size.1).max(1).leading_zeros())
}

/// A copy of `size` in `format`, made again only when either changed.
fn page_of(
    slot: &mut Option<Page>,
    device: &metal::DeviceRef,
    size: (u64, u64),
    format: metal::MTLPixelFormat,
) -> u64 {
    let fits = slot
        .as_ref()
        .is_some_and(|p| p.size == size && p.format == format as u64);
    if !fits {
        let levels = levels_of(size);
        let descriptor = metal::TextureDescriptor::new();
        descriptor.set_pixel_format(format);
        descriptor.set_width(size.0);
        descriptor.set_height(size.1);
        descriptor.set_mipmap_level_count(levels);
        descriptor.set_storage_mode(metal::MTLStorageMode::Private);
        descriptor
            .set_usage(metal::MTLTextureUsage::ShaderRead | metal::MTLTextureUsage::RenderTarget);
        *slot = Some(Page {
            texture: device.new_texture(&descriptor),
            size,
            format: format as u64,
            levels,
        });
    }
    slot.as_ref().map_or(1, |p| p.levels)
}

impl Painter {
    fn pipeline(
        &mut self,
        device: &metal::DeviceRef,
        format: metal::MTLPixelFormat,
    ) -> GpuResult<metal::RenderPipelineState> {
        if let Some(state) = self.states.get(&(format as u64)) {
            return Ok(state.clone());
        }
        let library = match &self.library {
            Some(library) => library.clone(),
            None => match device.new_library_with_source(MSL, &metal::CompileOptions::new()) {
                Ok(library) => {
                    self.library = Some(library.clone());
                    library
                }
                Err(why) => return fail(format!("wave shader: {why}")),
            },
        };
        let function = |name: &str| match library.get_function(name, None) {
            Ok(function) => Ok(function),
            Err(why) => fail(format!("wave shader {name}: {why}")),
        };
        let descriptor = metal::RenderPipelineDescriptor::new();
        descriptor.set_label("wave_stage");
        let (v, f) = (function("wave_vertex")?, function("wave_stage")?);
        descriptor.set_vertex_function(Some(&v));
        descriptor.set_fragment_function(Some(&f));
        let Some(color) = descriptor.color_attachments().object_at(0) else {
            return fail("wave: no color attachment");
        };
        color.set_pixel_format(format);
        // The pane is redrawn whole (both pages are opaque copies of it): no blending.
        color.set_blending_enabled(false);
        match device.new_render_pipeline_state(&descriptor) {
            Ok(state) => {
                self.states.insert(format as u64, state.clone());
                Ok(state)
            }
            Err(why) => fail(format!("wave pipeline: {why}")),
        }
    }

    fn sampler(&mut self, device: &metal::DeviceRef) -> metal::SamplerState {
        self.sampler
            .get_or_insert_with(|| {
                let descriptor = metal::SamplerDescriptor::new();
                descriptor.set_min_filter(metal::MTLSamplerMinMagFilter::Linear);
                descriptor.set_mag_filter(metal::MTLSamplerMinMagFilter::Linear);
                descriptor.set_mip_filter(metal::MTLSamplerMipFilter::Linear);
                descriptor.set_address_mode_s(metal::MTLSamplerAddressMode::ClampToEdge);
                descriptor.set_address_mode_t(metal::MTLSamplerAddressMode::ClampToEdge);
                device.new_sampler(&descriptor)
            })
            .clone()
    }
}

/// `items` as a fragment shader's inline bytes at `index`: Metal refuses an empty buffer, so an empty slice sends
/// `zero` (the counts say it holds nothing).
fn set_bytes<T: Copy>(encoder: &metal::RenderCommandEncoderRef, index: u64, items: &[T], zero: T) {
    let one = [zero];
    let items = if items.is_empty() { &one[..] } else { items };
    encoder.set_fragment_bytes(
        index,
        std::mem::size_of_val(items) as u64,
        items.as_ptr().cast(),
    );
}

/// The copied region of the target, device pixels.
#[derive(Clone, Copy, Debug)]
struct Area {
    origin: (u32, u32),
    size: (u32, u32),
}

impl Painter {
    /// Copies the target's `area` into the page left (`into_left`) or the page come to, and fills its mip chain.
    fn copy(&mut self, context: &mut MetalPaintContext<'_>, area: Area, into_left: bool) {
        let region = (u64::from(area.size.0), u64::from(area.size.1));
        let slot = if into_left {
            &mut self.left
        } else {
            &mut self.come
        };
        let levels = page_of(slot, context.device, region, context.color_format);
        let Some(copy) = slot.as_ref() else {
            return;
        };
        let blit = context.command_buffer.new_blit_command_encoder();
        blit.copy_from_texture(
            context.color_target,
            0,
            0,
            metal::MTLOrigin {
                x: u64::from(area.origin.0),
                y: u64::from(area.origin.1),
                z: 0,
            },
            metal::MTLSize {
                width: region.0,
                height: region.1,
                depth: 1,
            },
            &copy.texture,
            0,
            0,
            metal::MTLOrigin { x: 0, y: 0, z: 0 },
        );
        if levels > 1 {
            blit.generate_mipmaps(&copy.texture);
        }
        blit.end_encoding();
    }

    /// Redraws `area` from the two copies through `shot`'s field: only when the page left is this change's own copy
    /// of this size (a copy frame never rendered, a resize mid-wave: the page come to shows plain).
    fn draw(
        &mut self,
        context: &mut MetalPaintContext<'_>,
        area: Area,
        shot: &Shot,
    ) -> GpuResult<()> {
        let target = context.target;
        let format = context.color_format;
        let region = (u64::from(area.size.0), u64::from(area.size.1));
        let fits = |p: &Option<Page>| {
            p.as_ref()
                .is_some_and(|p| p.size == region && p.format == format as u64)
        };
        // With one page nothing, the pane drawn live (copied this frame) is the other; no copy of a page left.
        let own = shot.empty != Empty::None || self.left_run == Some(shot.run) && fits(&self.left);
        if !own || !fits(&self.come) {
            return Ok(());
        }
        let state = self.pipeline(context.device, format)?;
        let sampler = self.sampler(context.device);
        let Some(come_page) = self.come.as_ref() else {
            return Ok(());
        };
        let left_page = match (shot.empty, self.left.as_ref()) {
            (Empty::None, Some(left)) => left,
            (Empty::None, None) => return Ok(()),
            _ => come_page,
        };
        let levels = come_page.levels;
        let (left, top) = area.origin;
        let (width, height) = area.size;
        let mut params = shot.params;
        params.region = [left as f32, top as f32, width as f32, height as f32];
        params.pane = [
            target.bounds.origin.x.0,
            target.bounds.origin.y.0,
            target.scale_factor,
            params.pane[3],
        ];
        params.hair[3] = target.opacity;
        params.counts[2] = levels.saturating_sub(1) as f32;
        let pass = metal::RenderPassDescriptor::new();
        let Some(attachment) = pass.color_attachments().object_at(0) else {
            return fail("wave: no color attachment");
        };
        attachment.set_texture(Some(context.color_target));
        attachment.set_load_action(metal::MTLLoadAction::Load);
        attachment.set_store_action(metal::MTLStoreAction::Store);
        let encoder = context.command_buffer.new_render_command_encoder(pass);
        encoder.set_render_pipeline_state(&state);
        encoder.set_viewport(metal::MTLViewport {
            originX: f64::from(left),
            originY: f64::from(top),
            width: f64::from(width),
            height: f64::from(height),
            znear: 0.0,
            zfar: 1.0,
        });
        encoder.set_scissor_rect(metal::MTLScissorRect {
            x: u64::from(left),
            y: u64::from(top),
            width: u64::from(width),
            height: u64::from(height),
        });
        set_bytes(encoder, 0, std::slice::from_ref(&params), Params::default());
        set_bytes(encoder, 1, &shot.field, 0.0);
        set_bytes(encoder, 2, &shot.palette, 0.0);
        set_bytes(encoder, 3, &shot.lumps, 0.0);
        encoder.set_fragment_texture(0, Some(&left_page.texture));
        encoder.set_fragment_texture(1, Some(&come_page.texture));
        encoder.set_fragment_sampler_state(0, Some(&sampler));
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        encoder.end_encoding();
        PAINTS.fetch_add(1, Relaxed);
        Ok(())
    }
}

impl MetalPainter for Painter {
    type Snapshot = Shot;

    fn prepare(&mut self, _: &mut MetalPrepareContext<'_>, _: &Shot) -> GpuResult<()> {
        Ok(())
    }

    fn paint(&mut self, context: &mut MetalPaintContext<'_>, shot: &Shot) -> GpuResult<()> {
        let target = context.target;
        // A multisampled target cannot be copied: the pane shows as drawn.
        if target.sample_count > 1 {
            return Ok(());
        }
        let [left, top, width, height] = target.scissor_rect();
        if width == 0 || height == 0 {
            return Ok(());
        }
        let area = Area {
            origin: (left, top),
            size: (width, height),
        };
        if shot.mode == PaintStep::Capture {
            // A change that cut another: the cut wave once more over the page drawn (its page come to), so the copy
            // is what was on screen and nothing pops.
            if let Some(cut) = &shot.carry {
                self.copy(context, area, false);
                self.draw(context, area, cut)?;
            }
            self.copy(context, area, true);
            self.left_run = Some(shot.run);
            CAPTURES.fetch_add(1, Relaxed);
            return Ok(());
        }
        self.copy(context, area, false);
        self.draw(context, area, shot)
    }

    fn reset(&mut self, _: GpuResetReason) {
        *self = Painter::default();
    }
}

/// One change in flight.
#[derive(Clone, Debug, PartialEq)]
struct Run<K> {
    /// The change's id (its frames carry it).
    id: u64,
    left: K,
    come: K,
    going: Going,
    fade: bool,
    /// When the page left was copied (the wave's clock starts there); none until its capture frame.
    started: Option<f64>,
}

/// A frame of a change: the page the host draws this frame, and what the painter does over it.
#[derive(Clone, Debug)]
pub struct Tableau<K> {
    pub page: K,
    pub shot: Shot,
    /// The sparks over the pane, pt (none for a capture or the fade).
    pub sparks: Vec<Spark>,
    /// The front this frame (none for a capture or the fade).
    pub front: Option<Front>,
}

impl<K> Tableau<K> {
    /// Whether the layer takes the pointer this frame: until the front has crossed the pane, what is seen is not where
    /// it is hit.
    pub fn blocks_input(&self) -> bool {
        match self.shot.mode {
            PaintStep::Capture => true,
            PaintStep::Fade(_) => false,
            PaintStep::Wave => self.front.is_none_or(|f| !f.has_cleared),
        }
    }

    /// The layer the host lays over the pane (absolutely, over its whole bounds, after the page): the painter's paint
    /// and the sparks.
    pub fn layer(&self) -> AnyElement {
        layer_of(&self.shot, &self.sparks, self.blocks_input())
    }
}

/// The layer over a pane: the painter's paint of `shot` and the `sparks`, taking the pointer while `blocks` (shared
/// with `wave_reveal`).
pub(crate) fn layer_of(shot: &Shot, sparks: &[Spark], blocks: bool) -> AnyElement {
    let shot = shot.clone();
    let dots: Vec<_> = sparks
        .iter()
        .filter(|s| s.opacity > 0.0)
        .map(|s| {
            let r = s.size as f32 / 2.0;
            div()
                .absolute()
                .left(px(s.x as f32 - r))
                .top(px(s.y as f32 - r))
                .size(px(r * 2.0))
                .rounded_full()
                .bg(gpui::Rgba {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: s.opacity as f32,
                })
        })
        .collect();
    let layer = div().absolute().top_0().left_0().size_full();
    // Until the front has crossed, what is seen is not where it is hit: the layer takes the pointer.
    let layer = if blocks { layer.occlude() } else { layer };
    layer
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window: &mut Window, _| paint(window, bounds, shot.clone()),
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .children(dots)
        .into_any_element()
}

/// The wave's clock for a host: one change between two of its page keys at a time.
#[derive(Clone, Debug)]
pub struct Stage<K> {
    style: Style,
    run: Option<Run<K>>,
    /// A change cut by the one in flight, until that one's copy frame draws it once more.
    cut: Option<Run<K>>,
    /// The next change's id.
    next: u64,
}

impl<K: Clone + PartialEq> Stage<K> {
    pub fn new(style: Style) -> Self {
        Stage {
            style,
            run: None,
            cut: None,
            next: 1,
        }
    }

    pub fn style(&self) -> &Style {
        &self.style
    }

    /// A change from `left` to `come` begins at the next frame (a change in flight is replaced: the page drawn now
    /// is the one copied). `reduced`: Reduce Motion's plain fade.
    pub fn start(&mut self, left: K, come: K, going: Going, reduced: bool) {
        let id = self.next;
        self.next += 1;
        // A change cut mid-wave is drawn once more under the next change's copy (review: no pop to the clean page).
        let cut = self.run.take().filter(|r| r.started.is_some());
        if cut.is_some() {
            self.cut = cut;
        }
        self.run = Some(Run {
            id,
            left,
            come,
            going,
            fade: reduced,
            started: None,
        });
    }

    /// Ends a change in flight at once (the page come to, at rest).
    pub fn stop(&mut self) {
        self.run = None;
        self.cut = None;
    }

    /// Whether a change is in flight (the host asks for a frame).
    pub fn moving(&self) -> bool {
        self.run.is_some()
    }

    /// How long a change takes, seconds.
    pub fn duration(&self, going: Going, fade: bool) -> f64 {
        match (fade, going) {
            (true, _) => FADE,
            (false, Going::Forward) => self.style.duration(),
            (false, Going::Back) => self.style.duration() / self.style.return_speed.max(0.1),
        }
    }

    /// The wave's progress `elapsed` seconds into a change going `going` (going back: the forward wave run
    /// backwards, on its own easing, quick through the end of the forward wave's life where little shows).
    pub fn progress(&self, going: Going, elapsed: f64) -> f64 {
        let x = (elapsed / self.duration(going, false)).clamp(0.0, 1.0);
        match going {
            Going::Forward => x,
            Going::Back => 1.0 - self.style.easing.apply(x),
        }
    }

    /// The frame at `now` (seconds) for a pane of `size` (pt): none at rest. The first frame of a change draws the
    /// page left and copies it; the clock starts there.
    pub fn frame(&mut self, now: f64, size: (f32, f32)) -> Option<Tableau<K>> {
        if self.run.as_ref()?.started.is_none() {
            let run = self.run.as_mut()?;
            run.started = Some(now);
            let (page, id) = (run.left.clone(), run.id);
            let cut = self
                .cut
                .take()
                .and_then(|cut| self.wave_of(&cut, now, size));
            let mut shot = Shot::capture(id);
            shot.carry = cut.map(|f| Box::new(f.shot));
            return Some(Tableau {
                page,
                shot,
                sparks: Vec::new(),
                front: None,
            });
        }
        let run = self.run.clone()?;
        let frame = self.wave_of(&run, now, size);
        if frame.is_none() {
            self.run = None;
        }
        frame
    }

    /// The wave frame of `run` at `now` (none once its time is up).
    fn wave_of(&self, run: &Run<K>, now: f64, size: (f32, f32)) -> Option<Tableau<K>> {
        let elapsed = (now - run.started?).max(0.0);
        if elapsed >= self.duration(run.going, run.fade) {
            return None;
        }
        if run.fade {
            return Some(Tableau {
                page: run.come.clone(),
                shot: Shot::fade((elapsed / FADE) as f32, run.id),
                sparks: Vec::new(),
                front: None,
            });
        }
        let source = Rect::new(0.0, 0.0, 12.0, f64::from(size.1));
        let pane = (f64::from(size.0), f64::from(size.1));
        let p = self.progress(run.going, elapsed);
        let front = Front::at(p, source, pane, &self.style, None);
        Some(Tableau {
            page: run.come.clone(),
            shot: Shot::wave(&front, &self.style, run.going == Going::Back, run.id),
            sparks: sparks(&front, source, &self.style).collect(),
            front: Some(front),
        })
    }
}

#[cfg(test)]
#[path = "wave_stage_tests.rs"]
mod tests;
