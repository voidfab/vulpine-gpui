//! The border beam in GPUI's own frame: the painter for [`super::BeamLayers`] on the in-frame GPU painter every kit
//! window links (a commit on the voidfab/gpui-fast fork), built on the aura's (the `vulpine_gpui_components::aura`):
//! the same one-quad pass, its shader compiled after `vulpine_gpui_looks::aura::MSL` so the rounded-rect SDF,
//! source-over, erf and the rounded clip groups are the aura's own; and [`BeamView`], a view that drives it from a
//! host's on and off.
//!
//! ```ignore
//! let beam = cx.new(|_| BeamView::new(Beam::default(), 14.0));   // over a box, absolutely over its whole bounds
//! beam.update(cx, |b, cx| b.set_on(true, cx));                    // the beam fades in and travels the border
//! beam.update(cx, |b, cx| b.set_on(false, cx));                   // and fades out where it stands
//! ```
//!
//! - **A ring of quads.** A paint covers only the strips the beam can light ([`super::BeamLayers::strips`]: the
//!   border's band, the inner glow's 28 pt and the bloom's 24 pt spill), never the card's middle, at its place in the
//!   draw order, clipped by its ancestors. Nothing reads the frame back.
//! - **0 frames at rest.** [`BeamView`] asks for a frame only while it fades or travels ([`super::Circuit`]); after its
//!   laps it slows to a still glow drawn once; off, it fades out and then paints nothing and asks for nothing
//!   ([`BeamView::frames_asked`] counts the asks).
//! - **Reduce Motion** (its own switch, or `App::reduce_motion`): a still glow, no travel, no hue drift, no fade.
//!
//! One painter per window, registered at the first paint (its pipeline compiled then, once per window and colour
//! format). [`snapshot`] counts the process's paints and errors. `tests/beam_gate.rs` holds the pixels against the CPU
//! twin and the rest.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;

use gpui_apple::metal;
use gpui_apple::{MetalDrawContext, MetalPrepareContext, MetalSharedPainter};
use vulpine_gpui_components::gpui::{
    canvas, div, point, px, size, Bounds, Context, GpuPainterHandle, GpuResetReason, IntoElement,
    ParentElement, Pixels, Render, Result as GpuResult, Styled, Window, WindowId,
};

use super::{Beam, BeamLayers, Blob, Circuit, Packed, MSL};

/// The process's beams, from any thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Strip paints drawn (each strip of each beam, each frame it shows).
    pub paints: u64,
    /// Painters registered (one per window that drew a beam).
    pub painters: u64,
    /// Callback errors (logged; the card draws without its beam that frame).
    pub errors: u64,
}

static PAINTS: AtomicU64 = AtomicU64::new(0);
static PAINTERS: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);

pub fn snapshot() -> Snapshot {
    Snapshot {
        paints: PAINTS.load(Relaxed),
        painters: PAINTERS.load(Relaxed),
        errors: ERRORS.load(Relaxed),
    }
}

thread_local! {
    /// Each window's painter (GPUI draws on the main thread).
    static HANDLES: RefCell<HashMap<WindowId, GpuPainterHandle<Shot>>> = RefCell::new(HashMap::new());
}

/// What one paint draws: the frame's buffers and one strip's top left in the card (pt).
#[derive(Clone, Debug)]
pub struct Shot {
    layers: Arc<(BeamLayers, Packed)>,
    offset: [f32; 2],
}

/// Paints `beam` over `card` (the card's own bounds; the beam's size should be the card's): the strips it can light,
/// its bloom spilling past the card. A dark beam paints nothing; an error is counted and logged.
pub fn paint(window: &mut Window, card: Bounds<Pixels>, beam: BeamLayers) {
    if beam.is_dark() {
        return;
    }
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
                eprintln!("vulpine-gpui-cards: beam: {error:#}");
                return;
            }
        },
    };
    let strips = beam.strips();
    let packed = beam.packed();
    let shared = Arc::new((beam, packed));
    for [x, y, w, h] in strips {
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        let bounds = Bounds {
            origin: point(card.origin.x + px(x), card.origin.y + px(y)),
            size: size(px(w), px(h)),
        };
        let shot = Shot {
            layers: shared.clone(),
            offset: [x, y],
        };
        if let Err(error) = window.paint_gpu(bounds, &handle, Arc::new(shot)) {
            ERRORS.fetch_add(1, Relaxed);
            eprintln!("vulpine-gpui-cards: beam: {error:#}");
            return;
        }
    }
}

#[derive(Default)]
struct Painter {
    library: Option<metal::Library>,
    states: HashMap<(u64, u64), metal::RenderPipelineState>,
}

fn fail<T>(why: impl Into<String>) -> GpuResult<T> {
    Err(std::io::Error::other(why.into()).into())
}

/// The beam's source: the aura's shader (its vertex stage and helpers), then the beam's fragment.
pub fn source() -> String {
    format!("{}\n{}", vulpine_gpui_looks::aura::MSL, MSL)
}

impl Painter {
    fn pipeline(
        &mut self,
        device: &metal::DeviceRef,
        format: metal::MTLPixelFormat,
        samples: u64,
    ) -> GpuResult<metal::RenderPipelineState> {
        if let Some(state) = self.states.get(&(format as u64, samples)) {
            return Ok(state.clone());
        }
        let library = match &self.library {
            Some(library) => library.clone(),
            None => {
                match device.new_library_with_source(&source(), &metal::CompileOptions::new()) {
                    Ok(library) => {
                        self.library = Some(library.clone());
                        library
                    }
                    Err(why) => return fail(format!("beam shader: {why}")),
                }
            }
        };
        let function = |name: &str| match library.get_function(name, None) {
            Ok(function) => Ok(function),
            Err(why) => fail(format!("beam shader {name}: {why}")),
        };
        let descriptor = metal::RenderPipelineDescriptor::new();
        descriptor.set_label("beam_layers");
        let (v, f) = (function("aura_vertex")?, function("beam_layers")?);
        descriptor.set_vertex_function(Some(&v));
        descriptor.set_fragment_function(Some(&f));
        descriptor.set_raster_sample_count(samples);
        let Some(color) = descriptor.color_attachments().object_at(0) else {
            return fail("beam: no color attachment");
        };
        color.set_pixel_format(format);
        // GPUI's premultiplied source-over
        color.set_blending_enabled(true);
        color.set_rgb_blend_operation(metal::MTLBlendOperation::Add);
        color.set_alpha_blend_operation(metal::MTLBlendOperation::Add);
        color.set_source_rgb_blend_factor(metal::MTLBlendFactor::One);
        color.set_source_alpha_blend_factor(metal::MTLBlendFactor::One);
        color.set_destination_rgb_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        color.set_destination_alpha_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        match device.new_render_pipeline_state(&descriptor) {
            Ok(state) => {
                self.states.insert((format as u64, samples), state.clone());
                Ok(state)
            }
            Err(why) => fail(format!("beam pipeline: {why}")),
        }
    }
}

/// `items` as a fragment shader's inline bytes at `index`: Metal refuses an empty buffer, so an empty slice sends one
/// zeroed entry (the counts say it holds nothing).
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

    fn prepare(&mut self, _: &mut MetalPrepareContext<'_>, _: &Shot) -> GpuResult<()> {
        Ok(())
    }

    fn paint(&mut self, context: &mut MetalDrawContext<'_>, shot: &Shot) -> GpuResult<()> {
        let target = context.target;
        let samples = u64::from(target.sample_count.max(1));
        let state = self.pipeline(context.device, context.color_format, samples)?;
        let (beam, packed) = &*shot.layers;
        let params = beam.params(
            packed,
            [target.bounds.origin.x.0, target.bounds.origin.y.0],
            shot.offset,
            target.scale_factor,
            target.opacity,
            context.rounded_clips.len() as u32,
        );
        let encoder = context.encoder;
        encoder.set_render_pipeline_state(&state);
        set_bytes(encoder, 0, std::slice::from_ref(&params));
        set_bytes::<Blob>(encoder, 1, &packed.blobs);
        set_bytes::<[f32; 2]>(encoder, 2, &packed.stops);
        set_bytes(encoder, 3, context.rounded_clips);
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        PAINTS.fetch_add(1, Relaxed);
        Ok(())
    }

    fn reset(&mut self, _: GpuResetReason) {
        *self = Painter::default();
    }
}

/// The view's clock: the wall clock, or one a host (a test, a film) moves by hand.
#[derive(Clone, Copy, Debug)]
enum Clock {
    Live(Instant),
    Manual(f64),
}

/// The beam over a box: absolutely over the box's whole bounds (a card, a window's panel), drawn after the box's
/// content so it rides the border over it. It paints nothing while off and at rest.
pub struct BeamView {
    beam: Beam,
    radius: f32,
    drive: Circuit,
    reduced: bool,
    clock: Clock,
    last: Option<f64>,
    frames_asked: u64,
    /// The box's size at the last paint (the lap's length follows it).
    seen: Rc<Cell<[f32; 2]>>,
}

impl BeamView {
    /// A step longer than this (a stall, a hidden window) is read as this.
    pub const MAX_STEP: f32 = 0.1;
    /// Laps a beam travels each time it is switched on before it slows to a still glow (a long tool run asks for no
    /// frame); a host may change it ([`BeamView::with_max_laps`]).
    pub const LAPS: f32 = 3.0;

    /// A beam in `beam`'s dress round a box with corners `radius`, off.
    pub fn new(beam: Beam, radius: f32) -> BeamView {
        let lap = beam.lap_seconds(super::REFERENCE_CARD.0, radius);
        BeamView {
            beam,
            radius,
            drive: Circuit::new(lap, false).with_max_laps(Some(BeamView::LAPS)),
            reduced: false,
            clock: Clock::Live(Instant::now()),
            last: None,
            frames_asked: 0,
            seen: Rc::new(Cell::new([0.0; 2])),
        }
    }

    /// Reduce Motion on (or off) for this beam alone.
    pub fn with_reduced_motion(mut self, reduced: bool) -> BeamView {
        self.reduced = reduced;
        self.drive.set_reduced(reduced);
        self
    }

    /// Laps before the still glow (`None`: it travels as long as it is on).
    pub fn with_max_laps(mut self, laps: Option<f32>) -> BeamView {
        self.drive.max_laps = laps;
        self
    }

    /// A clock a host moves by hand ([`BeamView::advance`]), from 0.
    pub fn with_manual_clock(mut self) -> BeamView {
        self.clock = Clock::Manual(0.0);
        self
    }

    /// The manual clock moved on by `dt` seconds (a live clock ignores it).
    pub fn advance(&mut self, dt: f64, cx: &mut Context<Self>) {
        if let Clock::Manual(t) = &mut self.clock {
            *t += dt;
            cx.notify();
        }
    }

    fn now(&self) -> f64 {
        match self.clock {
            Clock::Live(start) => start.elapsed().as_secs_f64(),
            Clock::Manual(t) => t,
        }
    }

    pub fn is_on(&self) -> bool {
        self.drive.is_on()
    }

    /// Switched on from the start: it fades in the first time it is drawn (a sample card that shows the beam when
    /// its page opens).
    pub fn lit(mut self) -> BeamView {
        self.drive.set_on(true);
        self
    }

    /// Travel the laps again (on), from where the beam stands: a host's replay after a change of dress.
    pub fn replay(&mut self, cx: &mut Context<Self>) {
        if self.drive.is_on() {
            self.drive.restart();
            cx.notify();
        }
    }

    /// On: the beam fades in and travels; off: it fades out where it stands.
    pub fn set_on(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.drive.is_on() {
            self.drive.set_on(on);
            cx.notify();
        }
    }

    pub fn beam(&self) -> Beam {
        self.beam
    }

    pub fn set_beam(&mut self, beam: Beam, cx: &mut Context<Self>) {
        if beam != self.beam {
            self.beam = beam;
            cx.notify();
        }
    }

    pub fn set_radius(&mut self, radius: f32, cx: &mut Context<Self>) {
        if radius != self.radius {
            self.radius = radius;
            cx.notify();
        }
    }

    /// Frames asked for since the view was made (the rest proof's counter).
    pub fn frames_asked(&self) -> u64 {
        self.frames_asked
    }

    /// Off and faded out: the view paints nothing and asks for nothing.
    pub fn at_rest(&self) -> bool {
        self.drive.at_rest()
    }

    /// Lit and standing still (its laps done, or Reduce Motion): drawn once, nothing asked.
    pub fn held(&self) -> bool {
        self.drive.held()
    }

    /// The beam fades or travels.
    pub fn needs_frame(&self) -> bool {
        self.drive.needs_frame()
    }

    /// The frame the view draws now over a box `size`.
    pub fn layers(&self, size: [f32; 2]) -> BeamLayers {
        self.beam.frame(
            size,
            self.radius,
            self.drive.turn(),
            self.beam.hue_at(self.drive.hue_seconds()),
            self.drive.fade(),
        )
    }
}

impl Render for BeamView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        self.drive.set_reduced(reduced);
        let seen = self.seen.get();
        if seen[0] > 0.0 && seen[1] > 0.0 {
            self.drive.lap_seconds = self.beam.lap_seconds(seen, self.radius);
        }
        let now = self.now();
        let dt = self.last.map_or(0.0, |at| {
            (now - at).clamp(0.0, f64::from(BeamView::MAX_STEP))
        }) as f32;
        self.drive.step(dt);
        let moving = self.drive.needs_frame();
        self.last = if moving { Some(now) } else { None };
        if moving {
            self.frames_asked += 1;
            window.request_animation_frame();
        }
        let lit = !self.drive.at_rest();
        let (beam, radius, drive, seen) = (self.beam, self.radius, self.drive, self.seen.clone());
        div().size_full().children(lit.then(|| {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
                    seen.set(size);
                    let layers = beam.frame(
                        size,
                        radius,
                        drive.turn(),
                        beam.hue_at(drive.hue_seconds()),
                        drive.fade(),
                    );
                    paint(window, bounds, layers);
                },
            )
            .size_full()
        }))
    }
}
