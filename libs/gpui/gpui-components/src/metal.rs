//! Liquid metal on one element, drawn by the GPU in GPUI's own frame: the painter for [`vulpine_gpui_looks::metal`] on
//! the in-frame GPU painter every kit window links (a commit on the voidfab/gpui-fast fork), and [`rim`], an element
//! that wears it round its parent (a status pill, a badge) and moves it only while the pointer is near.
//!
//! ```ignore
//! // a pill whose rim is liquid metal (the parent is `relative()`):
//! pill.relative().child(metal::rim(look, content_key).absolute().inset_0())
//! ```
//!
//! - **0 frames at rest.** The material's clock runs only while the pointer moves within the rim's reach (and
//!   [`HOLD`] after its last move, so a pointer that leaves the window never keeps it running), while the dent
//!   springs back, and for [`SETTLE`] after the element's content changes at the same place. Otherwise the element
//!   paints the frame it stopped on and asks for nothing; a mouse listener wakes the window when the pointer enters.
//! - **Reduce Motion** ([`set_reduced`], or GPUI's own `App::reduce_motion`): a still metal, no flow, no dent.
//! - **Described, not read back.** The shader draws the material in closed form over the element's bounds padded by the
//!   dent's and the glow's reach, at its place in the draw order, clipped by its ancestors (rounded clips kept).
//!
//! One painter per window, registered at the first paint (its pipeline compiled from [`MSL`] then, with fast math off
//! so the GPU matches [`vulpine_gpui_looks::metal::Ring::pixel`]). [`snapshot`] counts the process's paints and errors.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use gpui::{
    canvas, px, Bounds, DispatchPhase, GpuPainterHandle, GpuResetReason, IntoElement,
    MouseMoveEvent, Pixels, Result as GpuResult, Styled, Window, WindowId,
};
use gpui_apple::metal;
use gpui_apple::{MetalDrawContext, MetalSharedPainter};

use vulpine_gpui_looks::metal::dent::{Dent, DentConfig, Field};
use vulpine_gpui_looks::metal::hotspot::Hotspot;
use vulpine_gpui_looks::metal::{Coverage, Light, MetalLook, Params, Ring, MSL};

/// How long the material keeps flowing after the pointer's last move within reach, s.
pub const HOLD: f64 = 2.0;
/// How long the material flows after an element's content changes in place, s.
pub const SETTLE: f64 = 1.2;
/// The rim's width on a status pill, px.
pub const PILL_RIM: f32 = 1.5;
/// The states kept at most (one per metal element drawn; the oldest go first).
const KEPT: usize = 512;

/// The process's metal paints, from any thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Metal paints drawn (each element, each frame it shows).
    pub paints: u64,
    /// Painters registered (one per window that drew metal).
    pub painters: u64,
    /// Callback errors (logged; the element draws without its metal that frame).
    pub errors: u64,
    /// Frames asked for by metal elements (one per animating element per frame).
    pub frames_asked: u64,
    /// Windows woken by the pointer (entering or leaving an element's reach, or moving within it while it rests).
    pub wakes: u64,
}

static PAINTS: AtomicU64 = AtomicU64::new(0);
static PAINTERS: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);
static ASKED: AtomicU64 = AtomicU64::new(0);
static WAKES: AtomicU64 = AtomicU64::new(0);

pub fn snapshot() -> Snapshot {
    Snapshot {
        paints: PAINTS.load(Relaxed),
        painters: PAINTERS.load(Relaxed),
        errors: ERRORS.load(Relaxed),
        frames_asked: ASKED.load(Relaxed),
        wakes: WAKES.load(Relaxed),
    }
}

thread_local! {
    /// Each window's painter (GPUI draws on the main thread).
    static HANDLES: RefCell<HashMap<WindowId, GpuPainterHandle<Shot>>> = RefCell::new(HashMap::new());
    /// The look the kit's status pills wear (none: the pills as they were).
    static PILLS: Cell<Option<MetalLook>> = const { Cell::new(None) };
    /// The window's Reduce Motion setting, as its shell publishes it.
    static REDUCED: Cell<bool> = const { Cell::new(false) };
    /// A clock held for a film or a test, s (none: the wall clock).
    static CLOCK: Cell<Option<f64>> = const { Cell::new(None) };
    /// Each metal element's motion, by window and place.
    static STATES: RefCell<HashMap<(WindowId, i32, i32), State>> = RefCell::new(HashMap::new());
}

/// The kit's status pills wear `look` on their rim from the next frame (none: as they were). A window's shell
/// publishes it before its panels draw, as it does the dropdowns' frost.
pub fn set_pills(look: Option<MetalLook>) {
    PILLS.with(|p| p.set(look));
}

/// What the status pills wear now.
pub fn pills() -> Option<MetalLook> {
    PILLS.with(Cell::get)
}

/// The window's Reduce Motion setting (GPUI's `App::reduce_motion` is read as well).
pub fn set_reduced(on: bool) {
    REDUCED.with(|r| r.set(on));
}

/// Whether the window published Reduce Motion.
pub fn reduced() -> bool {
    REDUCED.with(Cell::get)
}

/// Asks for the next frame for an animating metal element (counted in [`snapshot`]).
pub fn ask(window: &mut Window) {
    ASKED.fetch_add(1, Relaxed);
    window.request_animation_frame();
}

/// A recorded box (window px), its material clock and its look.
type Recorded = ([f32; 4], f64, MetalLook);

thread_local! {
    /// The reflection sources and occluders drawn lately, by key.
    static RECORDED: RefCell<HashMap<&'static str, Recorded>> = RefCell::new(HashMap::new());
}

/// Records a reflection source's or an occluder's box (window px), clock and look for this frame.
pub fn record(key: &'static str, bounds: Bounds<Pixels>, time: f64, look: MetalLook) {
    let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    RECORDED.with(|r| {
        r.borrow_mut()
            .insert(key, ([x, y, x + w, y + h], time, look))
    });
}

/// What was last recorded as `key`.
pub fn recorded(key: &'static str) -> Option<Recorded> {
    RECORDED.with(|r| r.borrow().get(key).copied())
}

/// Holds every metal element's clock at `seconds` (a film's or a test's), or lets it follow the wall clock (none).
pub fn set_clock(seconds: Option<f64>) {
    CLOCK.with(|c| c.set(seconds));
}

fn now() -> f64 {
    thread_local! {
        static START: Instant = Instant::now();
    }
    CLOCK
        .with(Cell::get)
        .unwrap_or_else(|| START.with(|s| s.elapsed().as_secs_f64()))
}

/// A text's glyph coverage for [`Mode::Text`]: 8-bit gray, `width` x `height` device pixels, the element's box at
/// `offset` px into it (px: device pixels over `scale`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    /// The painter's texture cache key (the text, its size and weight, the scale).
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub coverage: Vec<u8>,
    /// Device pixels per px.
    pub scale: u32,
    /// The box's top left in the mask, device pixels.
    pub offset: [u32; 2],
}

/// One frame of metal for the painter: the ring, the padding its bounds were dilated by and a text's mask.
#[derive(Clone, Debug)]
pub struct Shot {
    pub ring: Ring,
    pub pad: f32,
    pub mask: Option<std::sync::Arc<Mask>>,
}

/// Paints `ring` over the element at `bounds` (its own box): the bounds padded by the ring's reach. Call it in a
/// paint closure; an error is counted and logged, and the element shows without its metal.
pub fn paint(window: &mut Window, bounds: Bounds<Pixels>, ring: Ring) {
    paint_masked(window, bounds, ring, None);
}

/// [`paint`] with a text's glyph mask (a [`Mode::Text`] ring).
pub fn paint_masked(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    ring: Ring,
    mask: Option<std::sync::Arc<Mask>>,
) {
    let pad = ring.pad();
    let padded = bounds.dilate(px(pad));
    let id = window.window_handle().window_id();
    let handle = HANDLES.with(|handles| handles.borrow().get(&id).cloned());
    let handle = match handle {
        Some(handle) => handle,
        None => match window
            .register_gpu_painter(gpui_apple::metal_shared_painter(Painter::default()))
        {
            Ok(handle) => {
                PAINTERS.fetch_add(1, Relaxed);
                HANDLES.with(|handles| handles.borrow_mut().insert(id, handle.clone()));
                handle
            }
            Err(error) => {
                ERRORS.fetch_add(1, Relaxed);
                eprintln!("native-kit: metal: {error:#}");
                return;
            }
        },
    };
    if let Err(error) = window.paint_gpu(
        padded,
        &handle,
        std::sync::Arc::new(Shot { ring, pad, mask }),
    ) {
        ERRORS.fetch_add(1, Relaxed);
        eprintln!("native-kit: metal: {error:#}");
    }
}

/// One element's motion between frames.
#[derive(Clone, Debug)]
struct State {
    /// The material's clock, s.
    time: f64,
    /// When the element was last drawn, on [`now`]'s clock.
    last: f64,
    /// When the pointer last moved within reach.
    moved: Option<f64>,
    pointer: Option<[f32; 2]>,
    settle_until: f64,
    content: Option<u64>,
    inlay: f32,
    high_contrast: bool,
    dent: Dent,
    field: Option<Field>,
    hotspot: Hotspot,
    alloy: Option<MetalLook>,
    drawn: f64,
}

impl State {
    fn new(seed: f64, now: f64) -> State {
        State {
            time: seed,
            last: now,
            moved: None,
            pointer: None,
            settle_until: f64::NEG_INFINITY,
            content: None,
            inlay: 0.,
            high_contrast: false,
            dent: Dent::default(),
            field: None,
            hotspot: Hotspot::default(),
            alloy: None,
            drawn: now,
        }
    }
}

/// A place's own starting phase, so pills side by side show different stretches of the metal (deterministic).
fn seed(x: i32, y: i32) -> f64 {
    let h = (x as i64).wrapping_mul(73_856_093) ^ (y as i64).wrapping_mul(19_349_663);
    (h.rem_euclid(1000)) as f64 / 100.0
}

/// What one paint decided: the ring to draw and whether to ask for the next frame.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub ring: Ring,
    pub animating: bool,
    /// The pointer within reach, px in the box (the cursor light's place).
    pub pointer: Option<[f32; 2]>,
}

/// Advances the element at `bounds` (`content`: a key of what it shows, so a change in place settles) with the
/// pointer at `pointer` (window px) and returns what to draw. Pure apart from the element's kept state; [`rim`]
/// calls it each paint, a test may call it directly.
#[allow(clippy::too_many_arguments)]
pub fn step(
    window: WindowId,
    bounds: Bounds<Pixels>,
    radius: f32,
    width: f32,
    look: MetalLook,
    content: u64,
    pointer: Option<[f32; 2]>,
    reduced: bool,
) -> Step {
    let size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
    advance(
        window,
        bounds,
        Ring::new(size, radius, width, look),
        Some(content),
        pointer,
        reduced,
    )
}

fn advance(
    window: WindowId,
    bounds: Bounds<Pixels>,
    ring: Ring,
    // An inlay has no rest material: it responds only to a direct hover.
    content: Option<u64>,
    pointer: Option<[f32; 2]>,
    reduced: bool,
) -> Step {
    let origin = [f32::from(bounds.origin.x), f32::from(bounds.origin.y)];
    let size = ring.size;
    let key = (
        window,
        (origin[0] * 2.0).round() as i32,
        (origin[1] * 2.0).round() as i32,
    );
    let now = now();
    let cfg = DentConfig::for_size(size);
    STATES.with(|states| {
        let mut states = states.borrow_mut();
        if states.len() >= KEPT
            && !states.contains_key(&key)
            && let Some(oldest) = states
                .iter()
                .min_by(|a, b| a.1.drawn.total_cmp(&b.1.drawn))
                .map(|(k, _)| *k)
        {
            states.remove(&oldest);
        }
        let st = states
            .entry(key)
            .or_insert_with(|| State::new(seed(key.1, key.2), now));
        let dt = (now - st.last).clamp(0.0, 0.05);
        st.last = now;
        st.drawn = now;
        if st.content.zip(content).is_some_and(|(a, b)| a != b) && !reduced {
            st.settle_until = now + SETTLE;
        }
        st.content = content;

        // The pointer, px in the box, while it is within the rim's reach.
        let local = pointer
            .map(|p| [p[0] - origin[0], p[1] - origin[1]])
            .filter(|p| {
                p[0] >= -cfg.reach
                    && p[1] >= -cfg.reach
                    && p[0] <= size[0] + cfg.reach
                    && p[1] <= size[1] + cfg.reach
            });
        if content.is_none() {
            // Read the system preference on entry, not on every frame.
            if local.is_some() && st.pointer.is_none() && !reduced {
                st.high_contrast = crate::contrast::system_increase_contrast();
            }
            // Reverse from the current exposure, even on a rapid re-entry.
            let rate = if local.is_some() { 10. } else { -5.5 };
            st.inlay = (st.inlay + rate * dt as f32).clamp(0., 1.);
            if reduced || st.high_contrast || (local.is_none() && st.inlay == 0.) {
                st.pointer = if reduced { None } else { local };
                st.moved = None;
                st.inlay = 0.;
                st.dent.reset();
                st.field = None;
                return Step {
                    ring: Ring {
                        strength: 0.,
                        ..ring
                    },
                    animating: false,
                    pointer: local,
                };
            }
        }
        if local != st.pointer {
            if local.is_some() {
                st.moved = Some(now);
            }
            st.pointer = local;
        }
        let held = st.moved.is_some_and(|m| now - m <= HOLD);

        let mut animating = false;
        if reduced || ring.mode == Coverage::Text {
            // Glyphs only catch the cursor light; they never deform or emit a halo.
            st.dent.reset();
            st.field = None;
            animating = !reduced && held;
        } else if local.is_none() || held {
            // Within reach and moving (or just stopped), or springing back after it left.
            st.field = st.dent.step(
                dt as f32,
                if held { local } else { None },
                false,
                size,
                ring.radius,
                &cfg,
            );
            animating = held || st.field.is_some();
        }
        if !reduced && now < st.settle_until {
            animating = true;
        }
        if animating {
            st.time += dt;
        }
        let mut ring = ring.at(st.time).dented(st.field);
        if ring.mode != Coverage::Text {
            if st.alloy != Some(ring.look) {
                st.hotspot = Hotspot::default();
                st.alloy = Some(ring.look);
            }
            st.hotspot.configure(size, ring.corner());
            ring.glow = st.hotspot.tick(
                st.time * 1000.0,
                &|p| ring.look.sample(ring.sheet.uv(p), ring.time),
                st.field,
            );
        }
        if content.is_none() {
            ring.strength = st.inlay * st.inlay * (3. - 2. * st.inlay);
            if let Some(glow) = &mut ring.glow {
                glow.opacity *= 0.35 * ring.strength;
            }
            animating = if local.is_some() {
                animating || st.inlay < 1.
            } else {
                st.inlay > 0.
            };
        }
        Step {
            ring,
            animating,
            pointer: st.pointer,
        }
    })
}

/// Wakes the window when the pointer comes within `reach` of `bounds` or leaves it, and when it moves within it while
/// the element rests (`animating` false: after the hold, so the flow starts again); at rest nothing else draws a
/// frame. A moving pointer over a flowing element wakes nothing (its frames are already asked). Nothing under Reduce
/// Motion. Call it in the element's paint.
pub fn wake(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    reach: f32,
    animating: bool,
    reduced: bool,
) {
    if reduced {
        return;
    }
    let zone = bounds.dilate(px(reach));
    let inside = zone.contains(&window.mouse_position());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let now = zone.contains(&event.position);
        if now != inside || (now && !animating) {
            WAKES.fetch_add(1, Relaxed);
            window.refresh();
        }
    });
}

// On a thin edge the full sheet's red and blue bands resolve as separate
// pinpricks. Widen the transition and bring the reflections back together.
fn rim_finish(mut look: MetalLook, height: f32) -> MetalLook {
    let fine = vulpine_gpui_looks::metal::compactness(height);
    let dispersion = 1. - 0.78 * fine;
    look.shift_red *= dispersion;
    look.shift_blue *= dispersion;
    look.softness += (1. - look.softness) * 0.24 * fine;
    look.opacity *= 1. - 0.19 * fine;
    look
}

/// A metal rim over its parent's box (the parent `relative()`, this `absolute().inset_0()`): `look`'s material
/// `width` px wide round corners of `radius` (a pill: half its height), `content` a key of what the parent shows.
pub fn rim(look: MetalLook, radius: f32, width: f32, content: u64) -> impl IntoElement + Styled {
    source_rim(look, radius, width, content, None)
}

/// [`rim`], recorded as `source` for the labels that reflect it (`text::reflection`), with metal-fx's inner shadow
/// and the cursor light.
pub fn source_rim(
    look: MetalLook,
    radius: f32,
    width: f32,
    content: u64,
    source: Option<&'static str>,
) -> impl IntoElement + Styled {
    edge(look, radius, width, Some(content), source)
}

/// A hairline that catches light only under the cursor. No idle GPU draw.
pub(crate) fn inlay(look: MetalLook, radius: f32) -> impl IntoElement + Styled {
    edge(look, radius, 1.15, None, None)
}

fn edge(
    look: MetalLook,
    radius: f32,
    width: f32,
    content: Option<u64>,
    source: Option<&'static str>,
) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let id = window.window_handle().window_id();
            let reduced = REDUCED.with(Cell::get) || cx.reduce_motion();
            let mouse = window.mouse_position();
            let pointer = (content.is_some() || bounds.contains(&mouse))
                .then_some([f32::from(mouse.x), f32::from(mouse.y)]);
            let look = rim_finish(look, f32::from(bounds.size.height));
            let size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
            let step = advance(
                id,
                bounds,
                Ring::new(size, radius, width, look),
                content,
                pointer,
                reduced,
            );
            let mut ring = step.ring;
            if let Some(key) = source {
                record(key, bounds, f64::from(ring.time), look);
                let h = f32::from(bounds.size.height);
                ring = ring
                    .inner(0.6)
                    .lit(step.pointer.filter(|_| !reduced).map(|at| Light {
                        at,
                        sigma: h * 0.9,
                        amount: 0.7,
                    }));
            }
            if ring.strength > 0. {
                paint(window, bounds, ring);
            }
            if step.animating {
                ask(window);
            }
            let reach = if content.is_none() {
                0.
            } else {
                DentConfig::for_size(size).reach
            };
            wake(window, bounds, reach, step.animating, reduced);
        },
    )
}

#[derive(Default)]
struct Painter {
    library: Option<metal::Library>,
    pipelines: HashMap<(u64, u64), metal::RenderPipelineState>,
    /// Each text mask's texture, by its key, and the paint it was last used at.
    masks: HashMap<u64, (metal::Texture, u64)>,
    blank: Option<metal::Texture>,
    sampler: Option<metal::SamplerState>,
    tick: u64,
}

/// Paints a mask may go unused before its texture is freed.
const MASK_IDLE: u64 = 600;

impl Painter {
    fn texture(device: &metal::DeviceRef, width: u32, height: u32, bytes: &[u8]) -> metal::Texture {
        let d = metal::TextureDescriptor::new();
        d.set_texture_type(metal::MTLTextureType::D2);
        d.set_pixel_format(metal::MTLPixelFormat::R8Unorm);
        d.set_width(u64::from(width.max(1)));
        d.set_height(u64::from(height.max(1)));
        d.set_storage_mode(metal::MTLStorageMode::Shared);
        d.set_usage(metal::MTLTextureUsage::ShaderRead);
        let texture = device.new_texture(&d);
        texture.set_label("native-kit metal text");
        texture.replace_region(
            metal::MTLRegion::new_2d(0, 0, u64::from(width.max(1)), u64::from(height.max(1))),
            0,
            bytes.as_ptr().cast(),
            u64::from(width.max(1)),
        );
        texture
    }

    fn mask_texture(&mut self, device: &metal::DeviceRef, mask: Option<&Mask>) -> metal::Texture {
        self.tick += 1;
        let tick = self.tick;
        self.masks.retain(|_, (_, used)| tick - *used < MASK_IDLE);
        match mask {
            Some(m) => {
                let entry = self.masks.entry(m.key).or_insert_with(|| {
                    (Self::texture(device, m.width, m.height, &m.coverage), tick)
                });
                entry.1 = tick;
                entry.0.clone()
            }
            None => self
                .blank
                .get_or_insert_with(|| Self::texture(device, 1, 1, &[0]))
                .clone(),
        }
    }

    fn sampler(&mut self, device: &metal::DeviceRef) -> metal::SamplerState {
        self.sampler
            .get_or_insert_with(|| {
                let d = metal::SamplerDescriptor::new();
                d.set_min_filter(metal::MTLSamplerMinMagFilter::Linear);
                d.set_mag_filter(metal::MTLSamplerMinMagFilter::Linear);
                d.set_address_mode_s(metal::MTLSamplerAddressMode::ClampToZero);
                d.set_address_mode_t(metal::MTLSamplerAddressMode::ClampToZero);
                device.new_sampler(&d)
            })
            .clone()
    }
}

fn fail<T>(why: impl Into<String>) -> GpuResult<T> {
    Err(std::io::Error::other(why.into()).into())
}

impl Painter {
    fn pipeline(
        &mut self,
        device: &metal::DeviceRef,
        format: metal::MTLPixelFormat,
        samples: u64,
    ) -> GpuResult<metal::RenderPipelineState> {
        let key = (format as u64, samples);
        if let Some(state) = self.pipelines.get(&key) {
            return Ok(state.clone());
        }
        let library = match &self.library {
            Some(library) => library.clone(),
            None => {
                let options = metal::CompileOptions::new();
                // The twin's arithmetic (vulpine_gpui_looks::metal) is IEEE f32: keep the GPU's to it.
                options.set_fast_math_enabled(false);
                match device.new_library_with_source(MSL, &options) {
                    Ok(library) => {
                        self.library = Some(library.clone());
                        library
                    }
                    Err(why) => return fail(format!("metal shader: {why}")),
                }
            }
        };
        let function = |name: &str| match library.get_function(name, None) {
            Ok(function) => Ok(function),
            Err(why) => fail(format!("metal shader {name}: {why}")),
        };
        let descriptor = metal::RenderPipelineDescriptor::new();
        descriptor.set_label("metal_fragment");
        let (v, f) = (function("metal_vertex")?, function("metal_fragment")?);
        descriptor.set_vertex_function(Some(&v));
        descriptor.set_fragment_function(Some(&f));
        descriptor.set_raster_sample_count(samples);
        let Some(color) = descriptor.color_attachments().object_at(0) else {
            return fail("metal: no color attachment");
        };
        color.set_pixel_format(format);
        // GPUI's premultiplied "over".
        color.set_blending_enabled(true);
        color.set_rgb_blend_operation(metal::MTLBlendOperation::Add);
        color.set_alpha_blend_operation(metal::MTLBlendOperation::Add);
        color.set_source_rgb_blend_factor(metal::MTLBlendFactor::One);
        color.set_source_alpha_blend_factor(metal::MTLBlendFactor::One);
        color.set_destination_rgb_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        color.set_destination_alpha_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        match device.new_render_pipeline_state(&descriptor) {
            Ok(state) => {
                self.pipelines.insert(key, state.clone());
                Ok(state)
            }
            Err(why) => fail(format!("metal pipeline: {why}")),
        }
    }
}

/// `items` as a fragment shader's inline bytes at `index`: Metal refuses an empty buffer, so an empty slice sends one
/// zeroed entry (the uniforms' count says it holds nothing).
fn set_bytes<T: Copy + Default>(encoder: &metal::RenderCommandEncoderRef, index: u64, items: &[T]) {
    let zero = [T::default()];
    let items = if items.is_empty() { &zero[..] } else { items };
    encoder.set_fragment_bytes(
        index,
        std::mem::size_of_val(items) as u64,
        items.as_ptr().cast(),
    );
}

impl MetalSharedPainter for Painter {
    type Snapshot = Shot;

    fn paint(&mut self, context: &mut MetalDrawContext<'_>, shot: &Shot) -> GpuResult<()> {
        let target = context.target;
        let samples = u64::from(target.sample_count.max(1));
        let state = self.pipeline(context.device, context.color_format, samples)?;
        let scale = target.scale_factor;
        let origin = [
            target.bounds.origin.x.0 + shot.pad * scale,
            target.bounds.origin.y.0 + shot.pad * scale,
        ];
        let mut params = Params::new(
            &shot.ring,
            origin,
            scale,
            target.opacity,
            context.rounded_clips.len() as u32,
        );
        if let Some(m) = &shot.mask {
            let k = m.scale.max(1) as f32;
            params = params.with_mask(
                [m.width as f32 / k, m.height as f32 / k],
                [m.offset[0] as f32 / k, m.offset[1] as f32 / k],
            );
        }
        let texture = self.mask_texture(context.device, shot.mask.as_deref());
        let sampler = self.sampler(context.device);
        let encoder = context.encoder;
        encoder.set_render_pipeline_state(&state);
        set_bytes(encoder, 0, std::slice::from_ref(&params));
        set_bytes(encoder, 1, context.rounded_clips);
        encoder.set_fragment_texture(0, Some(&texture));
        encoder.set_fragment_sampler_state(0, Some(&sampler));
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        PAINTS.fetch_add(1, Relaxed);
        Ok(())
    }

    fn reset(&mut self, _: GpuResetReason) {
        *self = Painter::default();
    }
}

// MetalText, the badge and the reflection (CoreText's glyphs under the `metal-text` feature).
#[cfg(feature = "metal-text")]
#[path = "metal_text.rs"]
pub mod text;

// The metal drawn in a headless window against its CPU twin; at rest it asks for no frame; the pointer wakes it and it
// settles once the pointer leaves; Reduce Motion holds it still.
#[cfg(all(test, target_os = "macos"))]
#[path = "metal_tests.rs"]
mod frame_tests;
