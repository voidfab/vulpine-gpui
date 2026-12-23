//! One fragment program drawn inside GPUI's frame: the in-frame chart's Metal half (`view3d::chart_frame`) lifted out
//! of the chart, so any picture that is one full-screen WGSL program over a uniform block and a data buffer can sit in
//! flow in a card the way a forecast does.
//!
//! - **A program is a constant.** A [`Program`] names its WGSL, its two entry points and a label. It is translated to
//!   Metal by wgpu's own naga (its WGSL front end and MSL back end, already linked by `surface3d`) once per process,
//!   and compiled once per device and color format; every picture of that program shares the pipeline.
//! - **A picture says what to draw.** A [`Programmed`] snapshot answers its program, its uniform floats for the
//!   view's size and scale, its data floats and its clear color. [`ProgramContent`] is the [`Content`] that draws it:
//!   one triangle, binding 0 the uniform block, binding 1 the data (a WGSL `array<f32>`), drawn only when the
//!   snapshot changes (`crate::gpu_view`).
//! - **No motion of its own.** A picture at rest is never drawn again; an arrival or a move is the host's to step, a
//!   new snapshot a frame (`view3d::arrival::Arrival`).

use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::{Mutex, OnceLock};

use gpui::Result as GpuResult;
use gpui_apple::metal;

use crate::gpu_view::{fail, Content, MetalTarget};
use wgpu::naga;

/// A full-screen fragment program: a vertex stage that covers the view with one triangle and a fragment stage that
/// reads a uniform block (`@group(0) @binding(0)`) and a float array (`@group(0) @binding(1)`, `var<storage, read>`).
#[derive(Debug, PartialEq, Eq)]
pub struct Program {
    /// The program's name in errors and in Metal's labels; also its key in the process's caches, so each program's
    /// label is its own.
    pub label: &'static str,
    pub wgsl: &'static str,
    /// The entry points' names in the WGSL.
    pub vertex: &'static str,
    pub fragment: &'static str,
}

/// What a [`ProgramContent`] draws: a new one that differs draws the view again.
pub trait Programmed: Clone + PartialEq + Send + Sync + 'static {
    fn program(&self) -> &'static Program;

    /// Why the picture cannot be drawn, if it cannot (a body its program's buffers do not hold).
    fn check(&self) -> Result<(), String> {
        Ok(())
    }

    /// The uniform block, as the program lays it out (whole `vec4f`s), for a view of `size` device pixels at `scale`
    /// device pixels per point.
    fn uniforms(&self, size: [u32; 2], scale: f32) -> Vec<f32>;

    /// The data buffer (empty: the program reads none).
    fn data(&self) -> Vec<f32>;

    /// The color the view is cleared to before the program draws over all of it (display bytes, 0..1).
    fn clear(&self) -> [f32; 4];
}

/// The [`Content`] of a [`crate::gpu_view::GpuView`] whose snapshots are `P`.
pub struct ProgramContent<P> {
    /// Pictures drawn, for a test.
    pub drawn: u64,
    snapshot: PhantomData<fn(P)>,
}

impl<P> Default for ProgramContent<P> {
    fn default() -> Self {
        ProgramContent {
            drawn: 0,
            snapshot: PhantomData,
        }
    }
}

impl<P: Programmed> Content for ProgramContent<P> {
    type Snapshot = P;

    fn render(&mut self, frame: &mut MetalTarget<'_>, picture: &P) -> GpuResult<()> {
        draw(frame, picture)?;
        self.drawn += 1;
        Ok(())
    }
}

/// The program in Metal and its two entry points' names.
pub(crate) struct Translated {
    pub(crate) source: String,
    pub(crate) vertex: String,
    pub(crate) fragment: String,
}

/// The buffer slots the translation binds: the uniform block, the data, and the data's size (naga's runtime-array
/// bound).
const UNIFORMS: u8 = 0;
const DATA: u8 = 1;
const SIZES: u8 = 2;

/// The program's WGSL as Metal source, translated once per process.
fn translated(program: &'static Program) -> Result<&'static Translated, String> {
    type Cache = Mutex<HashMap<&'static str, &'static Result<Translated, String>>>;
    static ONCE: OnceLock<Cache> = OnceLock::new();
    let mut cache = ONCE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| format!("{}: the program cache is poisoned", program.label))?;
    let entry = cache
        .entry(program.label)
        .or_insert_with(|| Box::leak(Box::new(translate(program))));
    entry.as_ref().map_err(Clone::clone)
}

pub(crate) fn translate(program: &Program) -> Result<Translated, String> {
    use naga::back::msl;
    let wgsl = program.wgsl;
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| e.emit_to_string(wgsl))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .map_err(|e| format!("{e:?}"))?;
    let buffer = |slot| msl::BindTarget {
        buffer: Some(slot),
        ..Default::default()
    };
    let mut resources = msl::BindingMap::default();
    resources.insert(
        naga::ResourceBinding {
            group: 0,
            binding: 0,
        },
        buffer(UNIFORMS),
    );
    resources.insert(
        naga::ResourceBinding {
            group: 0,
            binding: 1,
        },
        buffer(DATA),
    );
    // Post passes can read the picture and two smaller light fields.
    for slot in 0..3u8 {
        resources.insert(
            naga::ResourceBinding {
                group: 0,
                binding: 2 + u32::from(slot),
            },
            msl::BindTarget {
                texture: Some(slot),
                ..Default::default()
            },
        );
    }
    let mut map = msl::EntryPointResourceMap::default();
    for entry in &module.entry_points {
        map.insert(
            entry.name.clone(),
            msl::EntryPointResources {
                resources: resources.clone(),
                immediates_buffer: None,
                sizes_buffer: Some(SIZES),
            },
        );
    }
    let options = msl::Options {
        lang_version: (2, 4),
        per_entry_point_map: map,
        fake_missing_bindings: false,
        ..Default::default()
    };
    let (source, names) =
        msl::write_string(&module, &info, &options, &msl::PipelineOptions::default())
            .map_err(|e| format!("{e:?}"))?;
    let name = |wanted: &str| {
        module
            .entry_points
            .iter()
            .zip(&names.entry_point_names)
            .find(|(entry, _)| entry.name == wanted)
            .and_then(|(_, name)| name.as_ref().ok().cloned())
            .ok_or_else(|| format!("the {} program has no entry point {wanted}", program.label))
    };
    Ok(Translated {
        vertex: name(program.vertex)?,
        fragment: name(program.fragment)?,
        source,
    })
}

/// The program's pipeline on a device for a format: compiled by its first view, shared by the rest.
fn pipeline(
    program: &'static Program,
    device: &metal::DeviceRef,
    format: metal::MTLPixelFormat,
) -> GpuResult<metal::RenderPipelineState> {
    type Key = (&'static str, u64, u64);
    static PIPELINES: OnceLock<Mutex<HashMap<Key, metal::RenderPipelineState>>> = OnceLock::new();
    let label = program.label;
    let key = (label, device.registry_id(), format as u64);
    let cache = PIPELINES.get_or_init(Default::default);
    if let Some(state) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return Ok(state);
    }
    let translated = match translated(program) {
        Ok(translated) => translated,
        Err(why) => return fail(format!("{label} program: {why}")),
    };
    let library =
        match device.new_library_with_source(&translated.source, &metal::CompileOptions::new()) {
            Ok(library) => library,
            Err(why) => return fail(format!("{label} program in Metal: {why}")),
        };
    let function = |name: &str| match library.get_function(name, None) {
        Ok(function) => Ok(function),
        Err(why) => fail(format!("{label} program {name}: {why}")),
    };
    let descriptor = metal::RenderPipelineDescriptor::new();
    descriptor.set_label(&format!("native-kit {label} (in frame)"));
    let (vertex, fragment) = (
        function(&translated.vertex)?,
        function(&translated.fragment)?,
    );
    descriptor.set_vertex_function(Some(&vertex));
    descriptor.set_fragment_function(Some(&fragment));
    let Some(color) = descriptor.color_attachments().object_at(0) else {
        return fail(format!("{label} pipeline: no color attachment"));
    };
    color.set_pixel_format(format);
    let state = match device.new_render_pipeline_state(&descriptor) {
        Ok(state) => state,
        Err(why) => return fail(format!("{label} pipeline: {why}")),
    };
    if let Ok(mut cache) = cache.lock() {
        cache.insert(key, state.clone());
    }
    Ok(state)
}

/// Draws `picture` over all of `frame`'s texture with its program: what [`ProgramContent`] does, for a [`Content`]
/// of another shape (the chart's).
pub fn draw<P: Programmed>(frame: &mut MetalTarget<'_>, picture: &P) -> GpuResult<()> {
    let program = picture.program();
    let label = program.label;
    if let Err(why) = picture.check() {
        return fail(format!("{label}: {why}"));
    }
    let uniforms = picture.uniforms(frame.size, frame.scale);
    let mut data = picture.data();
    let bytes = (data.len() * 4) as u32;
    if data.is_empty() {
        data.push(0.0);
    }
    let buffer = frame.device.new_buffer_with_data(
        data.as_ptr().cast(),
        (data.len() * 4) as u64,
        metal::MTLResourceOptions::StorageModeShared,
    );
    encode(
        frame,
        program,
        picture.clear(),
        &uniforms,
        Some((&buffer, bytes)),
        &[],
    )
}

pub(crate) fn encode(
    frame: &MetalTarget<'_>,
    program: &'static Program,
    clear: [f32; 4],
    uniforms: &[f32],
    data: Option<(&metal::BufferRef, u32)>,
    inputs: &[&metal::TextureRef],
) -> GpuResult<()> {
    let label = program.label;
    let state = pipeline(program, frame.device, frame.format)?;
    let pass = metal::RenderPassDescriptor::new();
    let Some(attachment) = pass.color_attachments().object_at(0) else {
        return fail(format!("{label} pass: no color attachment"));
    };
    let [r, g, b, a] = clear;
    attachment.set_texture(Some(frame.texture));
    attachment.set_load_action(metal::MTLLoadAction::Clear);
    attachment.set_clear_color(metal::MTLClearColor::new(
        f64::from(r),
        f64::from(g),
        f64::from(b),
        f64::from(a),
    ));
    attachment.set_store_action(metal::MTLStoreAction::Store);
    let encoder = frame.command_buffer.new_render_command_encoder(pass);
    encoder.set_label(&format!("native-kit {label} (in frame)"));
    encoder.set_render_pipeline_state(&state);
    let sizes = [data.map_or(0, |(_, n)| n)];
    for stage_bytes in [
        metal::RenderCommandEncoderRef::set_vertex_bytes,
        metal::RenderCommandEncoderRef::set_fragment_bytes,
    ] {
        stage_bytes(
            encoder,
            u64::from(UNIFORMS),
            std::mem::size_of_val(uniforms) as u64,
            uniforms.as_ptr().cast(),
        );
        stage_bytes(
            encoder,
            u64::from(SIZES),
            std::mem::size_of_val(&sizes) as u64,
            sizes.as_ptr().cast(),
        );
    }
    if let Some((buffer, _)) = data {
        encoder.set_vertex_buffer(u64::from(DATA), Some(buffer), 0);
        encoder.set_fragment_buffer(u64::from(DATA), Some(buffer), 0);
    }
    for (slot, input) in inputs.iter().enumerate() {
        encoder.set_fragment_texture(slot as u64, Some(input));
    }
    encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 3);
    encoder.end_encoding();
    Ok(())
}

/// What each of `pictures` costs the GPU to draw (the content draw; every other frame is one textured quad in
/// GPUI's pass), milliseconds: each drawn on a command buffer of its own into a private texture of `size` device
/// pixels at `scale`, on the system's default device. The first picture compiles the pipeline and is not timed, so
/// `n` pictures answer `n - 1` readings. For a receipt's frame-cost row and a test's budget.
pub fn gpu_ms<P: Programmed>(
    pictures: &[P],
    size: [u32; 2],
    scale: f32,
) -> Result<Vec<f64>, String> {
    content_gpu_ms(&mut ProgramContent::<P>::default(), pictures, size, scale)
}

/// Like [`gpu_ms`], including any post passes encoded by the view.
pub fn content_gpu_ms<C: Content>(
    content: &mut C,
    pictures: &[C::Snapshot],
    size: [u32; 2],
    scale: f32,
) -> Result<Vec<f64>, String> {
    use metal::foreign_types::ForeignTypeRef;

    let device = metal::Device::system_default().ok_or("no Metal device")?;
    let queue = device.new_command_queue();
    let texture = crate::gpu_view::render_texture(&device, size, metal::MTLPixelFormat::BGRA8Unorm);
    let mut ms = Vec::new();
    for (n, picture) in pictures.iter().enumerate() {
        let commands = queue.new_command_buffer();
        let mut frame = MetalTarget {
            device: &device,
            command_buffer: commands,
            texture: &texture,
            format: metal::MTLPixelFormat::BGRA8Unorm,
            size,
            scale,
        };
        content
            .render(&mut frame, picture)
            .map_err(|e| format!("{e:#}"))?;
        commands.commit();
        commands.wait_until_completed();
        // SAFETY: GPUStartTime and GPUEndTime are CFTimeInterval properties of a completed MTLCommandBuffer.
        let (start, end): (f64, f64) = unsafe {
            let buffer = &*commands.as_ptr().cast::<objc2::runtime::AnyObject>();
            (
                objc2::msg_send![buffer, GPUStartTime],
                objc2::msg_send![buffer, GPUEndTime],
            )
        };
        if n > 0 {
            ms.push((end - start) * 1000.0);
        }
    }
    Ok(ms)
}
