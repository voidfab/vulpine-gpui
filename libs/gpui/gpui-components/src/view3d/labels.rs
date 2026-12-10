//! Labels drawn into a surface3d frame: words on a 3D picture, in the scene's own frame, on the view's own device, with
//! no copy of the picture.
//!
//! - **How.** A scene ends its [`vulpine_gpui_surface::Frame`] with [`LabelPass::draw`]: one render pass that loads the drawable as
//!   the scene left it (`LoadOp::Load`) and draws each [`Label`] as a quad, its text's coverage read from an atlas
//!   texture on the frame's device, premultiplied over the scene. The labels move with the picture in the same frame
//!   (a name over the fox follows the fox while it springs), and a frame at rest still draws nothing.
//! - **The text.** CoreText shapes and rasterizes each label's string once, at its size in device pixels, into an
//!   8-bit coverage mask (the system UI font, as GPUI's text), uploaded into the atlas
//!   ([`wgpu::Queue::write_texture`]) the first time the string is drawn at that size and reused after: a frame whose
//!   labels were drawn before uploads 0 bytes ([`LabelCounts`]).
//! - **A full atlas**. Each string holds its own cell (etagere's `AtlasAllocator`, the packer GPUI's own atlas uses).
//!   When a new string finds no room, the strings no label of the current frame drew give up their cells, the longest
//!   unused first, until it fits ([`LabelCounts::evictions`]); a string the current frame drew is never freed, so no
//!   quad of a frame reads a cell rewritten later in that frame. A frame whose own strings alone fill the atlas leaves
//!   the labels that do not fit out of that frame ([`LabelCounts::unplaced`]); the atlas starts again from empty only
//!   when no string holds a cell and a string still finds no room.
//! - **Why not vello.** The first lead was vello's GPU renderer drawing into the frame's encoder and view. When this
//!   pass was built vello's main branch pinned wgpu 29.0.3; the published `vello_gpu` 0.3.0 is on the kit's 30.0.1 and
//!   draws a 2D layer into a frame now ([`super::vello_layer`], feature `vello`). A label on a tilted or zoomed plane
//!   draws sharp by Slug ([`super::sharp_labels`]); this atlas stays the route for flat labels, texel for pixel.
//! - **Plates.** A label may sit on a rounded plate ([`Label::plate`]) so it reads over any part of the scene.

use std::collections::HashMap;

use core_foundation::attributed_string::CFMutableAttributedString;
use core_foundation::base::{CFRange, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::CFString;
use core_graphics::base::kCGImageAlphaNone;
use core_graphics::color_space::CGColorSpace;
use core_graphics::context::CGContext;
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use core_text::font::{kCTFontEmphasizedSystemFontType, kCTFontSystemFontType};
use core_text::line::CTLine;
use core_text::string_attributes::{
    kCTFontAttributeName, kCTForegroundColorFromContextAttributeName,
};
use etagere::{size2, AllocId, AtlasAllocator};

use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu};

/// The atlas's side, pixels: one R8 texture, 1 MiB on the device per pass. A drag of the showcase's fox, whose spot
/// changes its words every frame, filled 148 KB of it with 30 strings; a full atlas frees the strings the frame
/// does not draw.
pub const ATLAS_PX: u32 = 1024;
/// A label's text is cut to this many characters.
pub const MAX_CHARS: usize = 160;
/// The smallest and largest label, points.
pub const SIZE_MIN_PT: f32 = 6.0;
pub const SIZE_MAX_PT: f32 = 72.0;
/// The space around a label's text on its plate, points.
pub const PLATE_PAD_PT: f32 = 5.0;
/// The coverage mask's margin around the text, pixels (antialiasing reaches past the typographic box).
const MARGIN_PX: u32 = 2;

/// Where a label's point is on the label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// The point is the label's top left.
    #[default]
    TopLeft,
    /// The top's middle (a label hanging under its point).
    Top,
    /// The bottom's middle (a label standing over its point: a name over a head).
    Bottom,
    /// The left's middle (a label beside its point).
    Left,
    Center,
}

impl Align {
    /// The label's top left for a box `w` x `h` whose `align` point is `at`.
    pub fn origin(self, at: [f32; 2], w: f32, h: f32) -> [f32; 2] {
        match self {
            Align::TopLeft => at,
            Align::Top => [at[0] - w / 2.0, at[1]],
            Align::Bottom => [at[0] - w / 2.0, at[1] - h],
            Align::Left => [at[0], at[1] - h / 2.0],
            Align::Center => [at[0] - w / 2.0, at[1] - h / 2.0],
        }
    }
}

/// One label: its words, where (the view's points from its top left, as a scene lays out with
/// [`vulpine_gpui_surface::Frame::scale`]), how big, its ink, and the plate behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub at: [f32; 2],
    pub align: Align,
    /// Points (clamped to [`SIZE_MIN_PT`]..[`SIZE_MAX_PT`]).
    pub size_pt: f32,
    /// Semibold rather than regular.
    pub strong: bool,
    /// Straight (not premultiplied) RGBA 0..1, as the drawable stores it.
    pub ink: [f32; 4],
    /// A rounded plate behind the text, straight RGBA, or none.
    pub plate: Option<[f32; 4]>,
}

impl Label {
    /// White 12 pt text whose top left is `at`, no plate.
    pub fn new(text: impl Into<String>, at: [f32; 2]) -> Label {
        Label {
            text: text.into(),
            at,
            align: Align::TopLeft,
            size_pt: 12.0,
            strong: false,
            ink: [1.0, 1.0, 1.0, 1.0],
            plate: None,
        }
    }

    pub fn align(self, align: Align) -> Label {
        Label { align, ..self }
    }

    pub fn size(self, size_pt: f32) -> Label {
        Label { size_pt, ..self }
    }

    pub fn strong(self) -> Label {
        Label {
            strong: true,
            ..self
        }
    }

    pub fn ink(self, ink: [f32; 4]) -> Label {
        Label { ink, ..self }
    }

    pub fn plate(self, plate: [f32; 4]) -> Label {
        Label {
            plate: Some(plate),
            ..self
        }
    }

    /// The size in device pixels the text is rasterized at (whole quarter pixels, so a size reads one cache entry).
    pub fn size_px(&self, scale: f32) -> f32 {
        let pt = if self.size_pt.is_finite() {
            self.size_pt.clamp(SIZE_MIN_PT, SIZE_MAX_PT)
        } else {
            12.0
        };
        (pt * scale.clamp(0.5, 4.0) * 4.0).round() / 4.0
    }

    /// The words drawn: cut to [`MAX_CHARS`], line breaks as spaces.
    pub fn words(&self) -> String {
        self.text
            .chars()
            .take(MAX_CHARS)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    }
}

/// A string rasterized: its coverage (one byte a pixel, rows from the top) and where its baseline sits.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub width: u32,
    pub height: u32,
    /// From the mask's top to the text's baseline, pixels.
    pub baseline: f32,
    pub coverage: Vec<u8>,
}

/// Shapes and rasterizes `text` at `size_px` with CoreText (the system UI font, semibold when `strong`), white on
/// black in an 8-bit gray bitmap: its gray is the text's coverage. `None` for an empty string.
pub fn rasterize(text: &str, size_px: f32, strong: bool) -> Option<Mask> {
    if text.trim().is_empty() || !size_px.is_finite() || size_px <= 0.0 {
        return None;
    }
    let kind = if strong {
        kCTFontEmphasizedSystemFontType
    } else {
        kCTFontSystemFontType
    };
    let font = core_text::font::new_ui_font_for_language(kind, f64::from(size_px), None);
    let string = CFString::new(text);
    let range = CFRange::init(0, string.char_len());
    let mut attributed = CFMutableAttributedString::new();
    attributed.replace_str(&string, CFRange::init(0, 0));
    // SAFETY: CoreText's attribute keys are immutable CFStrings that live for the process.
    unsafe {
        attributed.set_attribute(range, kCTFontAttributeName, &font);
        attributed.set_attribute(
            range,
            kCTForegroundColorFromContextAttributeName,
            &CFBoolean::true_value(),
        );
    }
    let line = CTLine::new_with_attributed_string(attributed.as_concrete_TypeRef());
    let bounds = line.get_typographic_bounds();
    // cut to the atlas less its pixel of gutter, so every mask has a cell
    let width = (bounds.width.ceil() as u32 + 2 * MARGIN_PX).min(ATLAS_PX - 1);
    let height = ((bounds.ascent + bounds.descent).ceil() as u32 + 2 * MARGIN_PX).min(ATLAS_PX - 1);
    if width <= 2 * MARGIN_PX || height <= 2 * MARGIN_PX {
        return None;
    }
    let mut coverage = vec![0u8; (width * height) as usize];
    {
        let context = CGContext::create_bitmap_context(
            Some(coverage.as_mut_ptr().cast()),
            width as usize,
            height as usize,
            8,
            width as usize,
            &CGColorSpace::create_device_gray(),
            kCGImageAlphaNone,
        );
        context.set_gray_fill_color(0.0, 1.0);
        context.fill_rect(CGRect::new(
            &CGPoint::new(0.0, 0.0),
            &CGSize::new(f64::from(width), f64::from(height)),
        ));
        context.set_allows_font_smoothing(false);
        context.set_should_smooth_fonts(false);
        context.set_allows_antialiasing(true);
        context.set_should_antialias(true);
        context.set_gray_fill_color(1.0, 1.0);
        // CoreGraphics' origin is the bitmap's bottom left: the baseline sits the descent above the bottom margin.
        context.set_text_position(f64::from(MARGIN_PX), f64::from(MARGIN_PX) + bounds.descent);
        line.draw(&context);
    }
    Some(Mask {
        width,
        height,
        baseline: MARGIN_PX as f32 + bounds.ascent as f32,
        coverage,
    })
}

/// What a [`LabelPass`] has drawn and uploaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LabelCounts {
    /// Frames the pass drew into (any with a label).
    pub frames: u64,
    /// Labels drawn, summed over frames.
    pub drawn: u64,
    /// Strings rasterized (each new string and size, once).
    pub rasterized: u64,
    /// Coverage bytes written to the atlas.
    pub uploaded_bytes: u64,
    /// Times the atlas started again from empty (no string held a cell and a new one still found no room).
    pub atlas_resets: u64,
    /// Strings freed from a full atlas to make room (ones no label of the current frame drew).
    pub evictions: u64,
    /// Labels left out of a frame: their string did not fit beside the ones that frame already drew.
    pub unplaced: u64,
}

/// A string in the atlas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Entry {
    pub(crate) at: [u32; 2],
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) baseline: f32,
    /// Its cell in the allocator.
    pub(crate) id: AllocId,
    /// The last pass that drew it.
    pub(crate) last_frame: u64,
}

/// A string's key in the atlas: its words, its size in quarter pixels, semibold or not.
type Key = (String, u32, bool);

/// The atlas's bookkeeping apart from its texture: where each string sits and what a pass uploads. It holds no
/// device, so a test drives it with masks of its own and a texture in memory; [`LabelPass`] hands it CoreText's
/// [`rasterize`] and the queue's `write_texture`.
pub(crate) struct Atlas {
    side: u32,
    alloc: AtlasAllocator,
    entries: HashMap<Key, Entry>,
    /// The current pass (frame): a string it draws is never freed.
    frame: u64,
    /// The frame time of the current pass's draw, so two draws of one frame are one pass.
    now: Option<f64>,
    pub(crate) counts: LabelCounts,
}

impl Atlas {
    pub(crate) fn new(side: u32) -> Atlas {
        Atlas {
            side,
            alloc: AtlasAllocator::new(size2(side as i32, side as i32)),
            entries: HashMap::new(),
            frame: 0,
            now: None,
            counts: LabelCounts::default(),
        }
    }

    /// A new pass, unless `now` is the frame time of the last one (a second draw into the same frame, whose quads
    /// read the atlas after every write of that frame). `None` (a gate's `boxes`) is always a pass of its own.
    fn begin(&mut self, now: Option<f64>) {
        if now.is_none() || now != self.now {
            self.frame += 1;
        }
        self.now = now;
    }

    /// A cell for a `w` x `h` mask (with its pixel of gutter): the free room, else the cells of strings the current
    /// pass has not drawn, freed the longest unused first, else (no string left holding a cell) an atlas started
    /// again from empty. `None` when the strings this pass drew leave no room: the label is left out of the frame.
    fn place(&mut self, w: u32, h: u32) -> Option<etagere::Allocation> {
        if w + 1 > self.side || h + 1 > self.side {
            return None;
        }
        let size = size2(w as i32 + 1, h as i32 + 1);
        if let Some(cell) = self.alloc.allocate(size) {
            return Some(cell);
        }
        let mut idle: Vec<(u64, Key)> = self
            .entries
            .iter()
            .filter(|(_, e)| e.last_frame < self.frame)
            .map(|(key, e)| (e.last_frame, key.clone()))
            .collect();
        idle.sort();
        for (_, key) in idle {
            let Some(e) = self.entries.remove(&key) else {
                continue;
            };
            self.alloc.deallocate(e.id);
            self.counts.evictions += 1;
            if let Some(cell) = self.alloc.allocate(size) {
                return Some(cell);
            }
        }
        if self.entries.is_empty() {
            self.alloc.clear();
            self.counts.atlas_resets += 1;
            return self.alloc.allocate(size);
        }
        None
    }

    /// The string in the atlas, rasterized (`raster`) and uploaded (`upload`, at the mask's top left) the first time
    /// it is asked for at this size.
    fn entry(
        &mut self,
        key: Key,
        raster: &mut dyn FnMut(&str, f32, bool) -> Option<Mask>,
        upload: &mut dyn FnMut([u32; 2], &Mask),
    ) -> Option<Entry> {
        if let Some(e) = self.entries.get_mut(&key) {
            e.last_frame = self.frame;
            return Some(*e);
        }
        let mask = raster(&key.0, key.1 as f32 / 4.0, key.2)?;
        self.counts.rasterized += 1;
        let Some(cell) = self.place(mask.width, mask.height) else {
            self.counts.unplaced += 1;
            return None;
        };
        let at = [cell.rectangle.min.x as u32, cell.rectangle.min.y as u32];
        upload(at, &mask);
        self.counts.uploaded_bytes += mask.coverage.len() as u64;
        let entry = Entry {
            at,
            width: mask.width,
            height: mask.height,
            baseline: mask.baseline,
            id: cell.id,
            last_frame: self.frame,
        };
        self.entries.insert(key, entry);
        Some(entry)
    }

    /// The quads for `labels` at `scale`, one pass (rasterizing and uploading what is new); `now` is the frame's
    /// time ([`Atlas::begin`]).
    pub(crate) fn quads(
        &mut self,
        labels: &[Label],
        scale: f32,
        now: Option<f64>,
        raster: &mut dyn FnMut(&str, f32, bool) -> Option<Mask>,
        upload: &mut dyn FnMut([u32; 2], &Mask),
    ) -> Vec<Quad> {
        self.begin(now);
        let mut out = Vec::with_capacity(labels.len() * 2);
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        for label in labels {
            let words = label.words();
            let size_px = label.size_px(scale);
            let key = (words, (size_px * 4.0) as u32, label.strong);
            let Some(e) = self.entry(key, raster, upload) else {
                continue;
            };
            let pad = if label.plate.is_some() {
                (PLATE_PAD_PT * scale).round()
            } else {
                0.0
            };
            let (w, h) = (e.width as f32, e.height as f32);
            let at = [label.at[0] * scale, label.at[1] * scale];
            let origin = label.align.origin(at, w + 2.0 * pad, h + 2.0 * pad);
            // whole pixels: the mask is sampled texel for pixel
            let (x, y) = ((origin[0] + pad).round(), (origin[1] + pad).round());
            if let Some(plate) = label.plate {
                out.push(Quad {
                    rect: [x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad],
                    uv: [0.0; 4],
                    ink: premultiplied(plate),
                    kind: [1.0, (h + 2.0 * pad) * 0.35, 0.0, 0.0],
                });
            }
            let side = self.side as f32;
            out.push(Quad {
                rect: [x, y, w, h],
                uv: [
                    e.at[0] as f32 / side,
                    e.at[1] as f32 / side,
                    (e.at[0] + e.width) as f32 / side,
                    (e.at[1] + e.height) as f32 / side,
                ],
                ink: premultiplied(label.ink),
                kind: [0.0, e.baseline, 0.0, 0.0],
            });
        }
        out
    }
}

/// One quad: its rect (device pixels: x, y, width, height), its atlas rect (0..1: u0, v0, u1, v1), its ink
/// (premultiplied) and its kind (0 text, 1 plate; the plate's corner radius in pixels after).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Quad {
    pub(crate) rect: [f32; 4],
    pub(crate) uv: [f32; 4],
    pub(crate) ink: [f32; 4],
    pub(crate) kind: [f32; 4],
}

const QUAD_BYTES: u64 = std::mem::size_of::<Quad>() as u64;

fn quad_bytes(quads: &[Quad]) -> Vec<u8> {
    let mut out = Vec::with_capacity(quads.len() * QUAD_BYTES as usize);
    for q in quads {
        for v in q.rect.iter().chain(&q.uv).chain(&q.ink).chain(&q.kind) {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

fn premultiplied(c: [f32; 4]) -> [f32; 4] {
    let a = c[3].clamp(0.0, 1.0);
    [c[0] * a, c[1] * a, c[2] * a, a]
}

pub(crate) const SHADER: &str = r#"
struct U {
    size: vec2f,
    atlas: vec2f,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var nearest: sampler;

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) ink: vec4f,
    @location(2) local: vec2f,
    @location(3) half_size: vec2f,
    @location(4) kind: vec2f,
};

@vertex
fn vs_label(
    @builtin(vertex_index) i: u32,
    @location(0) rect: vec4f,
    @location(1) uv: vec4f,
    @location(2) ink: vec4f,
    @location(3) kind: vec4f,
) -> Out {
    // two triangles: corners (0,0) (1,0) (0,1) (1,0) (1,1) (0,1)
    let cx = array<f32, 6>(0.0, 1.0, 0.0, 1.0, 1.0, 0.0);
    let cy = array<f32, 6>(0.0, 0.0, 1.0, 0.0, 1.0, 1.0);
    let c = vec2f(cx[i], cy[i]);
    let px = rect.xy + c * rect.zw;
    var o: Out;
    o.pos = vec4f(px.x / u.size.x * 2.0 - 1.0, 1.0 - px.y / u.size.y * 2.0, 0.0, 1.0);
    o.uv = mix(uv.xy, uv.zw, c);
    o.ink = ink;
    o.local = (c - 0.5) * rect.zw;
    o.half_size = rect.zw * 0.5;
    o.kind = kind.xy;
    return o;
}

@fragment
fn fs_label(i: Out) -> @location(0) vec4f {
    var a = 0.0;
    if (i.kind.x > 0.5) {
        // a rounded plate: the box's signed distance, a pixel of antialiasing
        let r = min(i.kind.y, min(i.half_size.x, i.half_size.y));
        let q = abs(i.local) - i.half_size + vec2f(r);
        let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
        a = clamp(0.5 - d, 0.0, 1.0);
    } else {
        a = textureSampleLevel(atlas, nearest, i.uv, 0.0).r;
    }
    return i.ink * a;
}
"#;

fn pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("surface3d labels"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let attributes =
        wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
    let premultiplied = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("surface3d labels"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_label"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: QUAD_BYTES,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_label"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState {
                    color: premultiplied,
                    alpha: premultiplied,
                }),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// The labels of one view: its atlas, its buffers and its strings, on the view's device. Make it in the scene's
/// build (any thread), draw with it at the end of the scene's frame.
pub struct LabelPass {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    atlas: wgpu::Texture,
    uniforms: wgpu::Buffer,
    quads: wgpu::Buffer,
    capacity: u64,
    strings: Atlas,
}

impl LabelPass {
    /// The pass for drawables of `format` on `gpu` (the program is compiled once per device and format,
    /// [`Gpu::pipeline`]).
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> LabelPass {
        let device = &gpu.device;
        let pipeline = gpu.pipeline("surface3d-labels", format, pipeline);
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("surface3d label atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_PX,
                height: ATLAS_PX,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("surface3d label uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("surface3d label atlas"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("surface3d labels"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let capacity = 32;
        LabelPass {
            quads: quad_buffer(device, capacity),
            pipeline,
            bind,
            atlas,
            uniforms,
            capacity,
            strings: Atlas::new(ATLAS_PX),
        }
    }

    pub fn counts(&self) -> LabelCounts {
        self.strings.counts
    }

    /// Where `labels` would draw on a drawable at `scale`: each quad's rect in device pixels (x, y, width, height),
    /// a plate's before its text's. A gate holds a frame's changed pixels to these.
    pub fn boxes(&mut self, queue: &wgpu::Queue, labels: &[Label], scale: f32) -> Vec<[f32; 4]> {
        self.quads(queue, labels, scale, None)
            .into_iter()
            .map(|q| q.rect)
            .collect()
    }

    /// The quads for `labels` at `scale`, one pass (`now`: the frame's time, [`Atlas::begin`]): new strings
    /// rasterized by CoreText and written into the atlas texture on `queue` (the writes land before the frame's
    /// submit).
    fn quads(
        &mut self,
        queue: &wgpu::Queue,
        labels: &[Label],
        scale: f32,
        now: Option<f64>,
    ) -> Vec<Quad> {
        let texture = &self.atlas;
        self.strings
            .quads(labels, scale, now, &mut rasterize, &mut |at, mask| {
                write_mask(queue, texture, at, mask)
            })
    }

    /// Draws `labels` over what the frame's scene drew, in the frame's own encoder and drawable (call it last in the
    /// scene's draw). Nothing is encoded for no labels.
    pub fn draw(&mut self, frame: &mut Frame<'_>, labels: &[Label]) {
        if labels.is_empty() {
            return;
        }
        let gpu = frame.gpu;
        let quads = self.quads(&gpu.queue, labels, frame.scale, Some(frame.now));
        if quads.is_empty() {
            return;
        }
        let n = quads.len() as u64;
        if n > self.capacity {
            self.capacity = n.next_power_of_two();
            self.quads = quad_buffer(&gpu.device, self.capacity);
        }
        gpu.queue.write_buffer(&self.quads, 0, &quad_bytes(&quads));
        let u = [
            frame.size.0.max(1) as f32,
            frame.size.1.max(1) as f32,
            ATLAS_PX as f32,
            ATLAS_PX as f32,
        ];
        let bytes: Vec<u8> = u.iter().flat_map(|v| v.to_le_bytes()).collect();
        gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        {
            let mut pass = frame
                .encoder
                .profiled_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("surface3d labels"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: frame.target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.quads.slice(..n * QUAD_BYTES));
            pass.draw(0..6, 0..n as u32);
        }
        self.strings.counts.frames += 1;
        self.strings.counts.drawn += labels.len() as u64;
    }
}

/// One string's coverage written into the atlas texture with its top left at `at`.
fn write_mask(queue: &wgpu::Queue, texture: &wgpu::Texture, at: [u32; 2], mask: &Mask) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: at[0],
                y: at[1],
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        &mask.coverage,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(mask.width),
            rows_per_image: Some(mask.height),
        },
        wgpu::Extent3d {
            width: mask.width,
            height: mask.height,
            depth_or_array_layers: 1,
        },
    );
}

fn quad_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("surface3d label quads"),
        size: capacity * QUAD_BYTES,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
#[path = "labels_tests.rs"]
mod atlas_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_placed_by_its_point() {
        let (w, h) = (40.0, 10.0);
        assert_eq!(Align::TopLeft.origin([100.0, 50.0], w, h), [100.0, 50.0]);
        assert_eq!(Align::Top.origin([100.0, 50.0], w, h), [80.0, 50.0]);
        assert_eq!(Align::Bottom.origin([100.0, 50.0], w, h), [80.0, 40.0]);
        assert_eq!(Align::Left.origin([100.0, 50.0], w, h), [100.0, 45.0]);
        assert_eq!(Align::Center.origin([100.0, 50.0], w, h), [80.0, 45.0]);
    }

    #[test]
    fn sizes_and_words_are_bounded() {
        let l = Label::new("a\nb", [0.0, 0.0]);
        assert_eq!(l.words(), "a b");
        assert_eq!(l.size_px(2.0), 24.0);
        assert_eq!(l.clone().size(1000.0).size_px(1.0), SIZE_MAX_PT);
        assert_eq!(l.clone().size(f32::NAN).size_px(1.0), 12.0);
        let long = Label::new("x".repeat(500), [0.0, 0.0]);
        assert_eq!(long.words().chars().count(), MAX_CHARS);
    }

    #[test]
    fn coretext_draws_the_words_as_coverage() {
        let mask = rasterize("vulpi", 24.0, false).expect("a mask");
        assert!(mask.width > 40 && mask.width < 120, "{}", mask.width);
        assert!(mask.height >= 24 && mask.height < 40, "{}", mask.height);
        assert!(mask.baseline > 10.0 && mask.baseline < mask.height as f32);
        let lit = mask.coverage.iter().filter(|c| **c > 128).count();
        assert!(lit > 50, "inked pixels: {lit}");
        // the margin is clear and the top row holds no ink
        assert!(mask.coverage[..mask.width as usize].iter().all(|c| *c < 16));
        // a wider string is wider; a bold one at least as wide; nothing for nothing
        let wide = rasterize("vulpi vulpi", 24.0, false).expect("a mask");
        assert!(wide.width > mask.width);
        assert!(rasterize("vulpi", 24.0, true).expect("bold").width >= mask.width);
        assert_eq!(rasterize("   ", 24.0, false), None);
        assert_eq!(rasterize("x", f32::NAN, false), None);
    }

    #[test]
    fn quads_are_sixty_four_bytes_in_order() {
        let q = Quad {
            rect: [1.0, 2.0, 3.0, 4.0],
            ink: [0.5; 4],
            ..Quad::default()
        };
        let b = quad_bytes(&[q]);
        assert_eq!(b.len(), 64);
        assert_eq!(&b[4..8], &2.0f32.to_le_bytes());
        assert_eq!(&b[32..36], &0.5f32.to_le_bytes());
        assert_eq!(premultiplied([1.0, 0.5, 0.0, 0.5]), [0.5, 0.25, 0.0, 0.5]);
    }

    #[test]
    fn the_shader_parses() {
        let module =
            wgpu::naga::front::wgsl::parse_str(SHADER).map_err(|e| e.emit_to_string(SHADER));
        let module = module.expect("parses");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("validates");
    }
}
