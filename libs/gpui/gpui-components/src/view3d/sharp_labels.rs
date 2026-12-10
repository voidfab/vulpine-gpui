//! Labels on a plane in a surface3d frame, sharp at any tilt: a [`PlacedLabel`] is a [`super::labels::Label`] laid out
//! in its own plane's points and carried to the frame by a [`Plane`] (a 4x4 matrix from those points to clip space: a
//! flat view, a tilt, a 3D scene's camera).
//!
//! - **Two routes, chosen per label** ([`LabelMode`]). `Sharp`: Slug coverage ([`super::slug`]), each glyph's quad
//!   dilated by half a pixel in perspective and each pixel solving the glyph's curves, so an edge is one pixel wide at
//!   any magnification. `Coverage`: the CoreText mask [`super::labels::LabelPass`] uses, rasterized at the label's
//!   size in device pixels and sampled bilinearly across the plane, which blurs where a tilt magnifies it.
//! - **The default.** A label on a tilted or scaled plane draws sharp; one on [`Plane::flat`] keeps the coverage mask
//!   (texel for pixel it is exact, and flat labels stay on `LabelPass`'s atlas). The sharp-vectors receipt has the
//!   numbers behind the rule.
//! - **The frame.** One render pass that loads the drawable (`LoadOp::Load`) and draws over it premultiplied, like
//!   `LabelPass`; call it once a frame, after the scene. Plates are `LabelPass`'s only: a placed label is its words.

use std::collections::HashMap;

use super::labels::{rasterize, Label, Mask};
use super::slug::{shape, Outlines};
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu};

/// A column-major 4x4 matrix (`m[column][row]`), as WGSL's `mat4x4f` reads it.
pub type Mat4 = [[f32; 4]; 4];

/// The coverage mask's margin, device pixels ([`super::labels`]'s own).
const MARGIN_PX: f32 = 2.0;
/// The em padding around a glyph's box before its dilation (cidre's `DILATION_MARGIN`).
const EM_PAD: f32 = 0.02;
/// Shaped strings kept before the cache starts again (each is a few hundred bytes).
const SHAPED_MAX: usize = 512;
/// Coverage-route masks kept before the cache starts again.
const MASKS_MAX: usize = 64;

/// Where a label's plane is: its points (x right, y down, as a view's) carried to clip space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub clip_from_points: Mat4,
    /// Built by [`Plane::flat`]: one point is `scale` device pixels everywhere, texel for pixel.
    exact: bool,
}

fn mul(a: &Mat4, v: [f32; 4]) -> [f32; 4] {
    let mut o = [0.0; 4];
    for (c, col) in a.iter().enumerate() {
        for r in 0..4 {
            o[r] += col[r] * v[c];
        }
    }
    o
}

impl Plane {
    /// The view itself: a point at (x, y) lands where [`super::labels::LabelPass`] would draw it, on a frame of
    /// `size` device pixels at `scale`.
    pub fn flat(size: (u32, u32), scale: f32) -> Plane {
        let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
        Plane {
            clip_from_points: [
                [2.0 * scale / w, 0.0, 0.0, 0.0],
                [0.0, -2.0 * scale / h, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [-1.0, 1.0, 0.5, 1.0],
            ],
            exact: true,
        }
    }

    /// The view's points turned about `pivot` (view points): `pitch` degrees about the horizontal axis (the top
    /// leans away), then `yaw` about the vertical, seen in perspective from `distance` points in front of the view.
    /// The pivot stays where it was.
    pub fn tilted(
        size: (u32, u32),
        scale: f32,
        pivot: [f32; 2],
        pitch_deg: f32,
        yaw_deg: f32,
        distance: f32,
    ) -> Plane {
        let flat = Plane::flat(size, scale).clip_from_points;
        let (sp, cp) = pitch_deg.to_radians().sin_cos();
        let (sy, cy) = yaw_deg.to_radians().sin_cos();
        let d = distance.max(1.0);
        // a point of the plane, relative to the pivot, turned, then seen from `d` in front (z toward the viewer)
        let homogeneous = |x: f32, y: f32| -> [f32; 4] {
            // pitch about x: y down is toward the viewer's floor, so the top (y < 0) leans away (z < 0)
            let (y1, z1) = (y * cp, y * sp);
            // yaw about y
            let (x2, z2) = (x * cy + z1 * sy, -x * sy + z1 * cy);
            let w = 1.0 - z2 / d;
            mul(&flat, [pivot[0] * w + x2, pivot[1] * w + y1, 0.0, w])
        };
        let o = homogeneous(0.0, 0.0);
        let ex = homogeneous(1.0, 0.0);
        let ey = homogeneous(0.0, 1.0);
        let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
        // the map is linear in (x - pivot, y - pivot, 1): columns from the basis, the pivot moved to the origin
        let cx = sub(ex, o);
        let cy_ = sub(ey, o);
        let origin = [
            o[0] - cx[0] * pivot[0] - cy_[0] * pivot[1],
            o[1] - cx[1] * pivot[0] - cy_[1] * pivot[1],
            o[2] - cx[2] * pivot[0] - cy_[2] * pivot[1],
            o[3] - cx[3] * pivot[0] - cy_[3] * pivot[1],
        ];
        Plane {
            clip_from_points: [cx, cy_, [0.0, 0.0, 0.0, 0.0], origin],
            exact: false,
        }
    }

    /// Any plane: a scene's camera times the label's model matrix, from the label's points to clip space.
    pub fn from_matrix(clip_from_points: Mat4) -> Plane {
        Plane {
            clip_from_points,
            exact: false,
        }
    }

    /// Whether this is [`Plane::flat`]'s pixel-exact view.
    pub fn is_exact(&self) -> bool {
        self.exact
    }

    /// Where a point of the plane lands, device pixels on a frame of `size` (`None` behind the eye).
    pub fn project(&self, p: [f32; 2], size: (u32, u32)) -> Option<[f32; 2]> {
        let c = mul(&self.clip_from_points, [p[0], p[1], 0.0, 1.0]);
        if c[3] <= 1.0e-6 {
            return None;
        }
        Some([
            (c[0] / c[3] + 1.0) * 0.5 * size.0 as f32,
            (1.0 - c[1] / c[3]) * 0.5 * size.1 as f32,
        ])
    }
}

/// How a placed label's words are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LabelMode {
    /// Slug: each pixel solves the glyphs' curves; sharp at any tilt and size.
    Sharp,
    /// The CoreText coverage mask at the label's size in device pixels, sampled across the plane.
    Coverage,
}

/// A label in its plane's points, the plane, and its route (`None`: [`PlacedLabel::route`]'s default).
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedLabel {
    pub label: Label,
    pub plane: Plane,
    pub mode: Option<LabelMode>,
    /// The glyphs' coverage corrected for light ink on a dark ground (`crate::text_fx::contrast`: a contrast boost `k`
    /// and a display gamma), on either route; `None` draws the coverage as it is.
    pub correction: Option<Correction>,
}

/// A coverage correction: [`crate::text_fx::contrast`]'s boost and gamma.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Correction {
    pub k: f32,
    pub gamma: f32,
}

impl Correction {
    /// The light-on-dark default (a boost of 1 at gamma 1.8).
    pub const LIGHT_ON_DARK: Correction = Correction {
        k: crate::text_fx::contrast::ENHANCE,
        gamma: crate::text_fx::contrast::GAMMA,
    };

    /// The packed word the shaders read.
    fn code(self) -> u32 {
        crate::text_fx::contrast::code(self.k, self.gamma)
    }
}

impl PlacedLabel {
    pub fn new(label: Label, plane: Plane) -> PlacedLabel {
        PlacedLabel {
            label,
            plane,
            mode: None,
            correction: None,
        }
    }

    /// The same label with its coverage corrected.
    pub fn corrected(self, correction: Correction) -> PlacedLabel {
        PlacedLabel {
            correction: Some(correction),
            ..self
        }
    }

    pub fn mode(self, mode: LabelMode) -> PlacedLabel {
        PlacedLabel {
            mode: Some(mode),
            ..self
        }
    }

    /// The route it draws by: its own, else `Coverage` on a pixel-exact flat plane and `Sharp` on any other.
    pub fn route(&self) -> LabelMode {
        self.mode.unwrap_or(if self.plane.is_exact() {
            LabelMode::Coverage
        } else {
            LabelMode::Sharp
        })
    }
}

/// What a [`SharpLabelPass`] has drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SharpCounts {
    pub frames: u64,
    /// Labels drawn by Slug and by the coverage mask, summed over frames.
    pub sharp: u64,
    pub coverage: u64,
    /// Glyph outlines built (once per font and glyph) and their curves.
    pub glyphs: u64,
    pub curves: u64,
    /// Strings shaped by CoreText (once per words, size and weight while cached).
    pub shaped: u64,
    /// Bytes written for outlines (curves and bands), summed.
    pub uploaded_bytes: u64,
}

/// One glyph quad of the Slug route: its rect in the plane's points (x0, y0, x1, y1, y down), the same corners in em
/// (x0, y top, x1, y bottom, y up), the band transform, the ink (premultiplied), and (band start, band max, plane, 0).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct GlyphQuad {
    rect: [f32; 4],
    em: [f32; 4],
    band: [f32; 4],
    ink: [f32; 4],
    glyph: [u32; 4],
}

const GLYPH_BYTES: u64 = std::mem::size_of::<GlyphQuad>() as u64;

/// A shaped string's glyphs, relative to its text box's top left (points), and the box.
#[derive(Clone, Debug)]
struct Laid {
    /// Each inked glyph's quad at the box's top left, its ink and plane not yet set.
    glyphs: Vec<GlyphQuad>,
    size: [f32; 2],
}

fn premultiplied(c: [f32; 4]) -> [f32; 4] {
    let a = c[3].clamp(0.0, 1.0);
    [c[0] * a, c[1] * a, c[2] * a, a]
}

fn bytes<T: Copy>(items: &[T]) -> Vec<u8> {
    let n = std::mem::size_of_val(items);
    // SAFETY: T is plain old data (#[repr(C)] f32/u32 arrays here), read as bytes for an upload.
    unsafe { std::slice::from_raw_parts(items.as_ptr().cast::<u8>(), n) }.to_vec()
}

/// A label shader's source with the coverage correction's functions before it (`text_coverage`).
pub(crate) fn with_correction(body: &str) -> String {
    format!("{}{body}", crate::text_fx::contrast::WGSL)
}

pub(crate) const SLUG_SHADER: &str = r#"
struct U {
    viewport: vec2f,
    pad: vec2f,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> curves: array<vec4f>;
@group(0) @binding(2) var<storage, read> bands: array<u32>;
@group(0) @binding(3) var<storage, read> planes: array<mat4x4f>;

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) em: vec2f,
    @location(1) @interpolate(flat) band: vec4f,
    @location(2) @interpolate(flat) ink: vec4f,
    @location(3) @interpolate(flat) glyph: vec2u,
    @location(4) @interpolate(flat) fx: u32,
};

fn row(m: mat4x4f, i: u32) -> vec4f {
    return vec4f(m[0][i], m[1][i], m[2][i], m[3][i]);
}

@vertex
fn vs_glyph(
    @builtin(vertex_index) i: u32,
    @location(0) rect: vec4f,
    @location(1) em: vec4f,
    @location(2) band: vec4f,
    @location(3) ink: vec4f,
    @location(4) glyph: vec4u,
) -> Out {
    let cx = array<f32, 6>(0.0, 1.0, 0.0, 1.0, 1.0, 0.0);
    let cy = array<f32, 6>(0.0, 0.0, 1.0, 0.0, 1.0, 1.0);
    let c = vec2f(cx[i], cy[i]);
    let p = mix(rect.xy, rect.zw, c);
    let e = mix(em.xy, em.zw, c);
    // d(em)/d(points): the glyph's em box over its rect
    let inv_j = (em.zw - em.xy) / (rect.zw - rect.xy);
    let m = planes[glyph.z];
    // Slug's dilation: the corner moves out along its normal far enough to cover half a pixel in perspective
    let n = c * 2.0 - 1.0;
    let nn = normalize(n);
    let m0 = row(m, 0u);
    let m1 = row(m, 1u);
    let m3 = row(m, 3u);
    let s = dot(m3.xy, p) + m3.w;
    let t = dot(m3.xy, nn);
    let uu = (s * dot(m0.xy, nn) - t * (dot(m0.xy, p) + m0.w)) * u.viewport.x;
    let vv = (s * dot(m1.xy, nn) - t * (dot(m1.xy, p) + m1.w)) * u.viewport.y;
    let s2 = s * s;
    let st = s * t;
    let uv = uu * uu + vv * vv;
    let d = n * (s2 * (st + sqrt(uv)) / max(uv - st * st, 1e-12));
    var o: Out;
    o.pos = m * vec4f(p + d, 0.0, 1.0);
    o.em = e + inv_j * d;
    o.band = band;
    o.ink = ink;
    o.glyph = glyph.xy;
    o.fx = glyph.w;
    return o;
}

fn classify_roots(y1: f32, y2: f32, y3: f32) -> u32 {
    let i1 = bitcast<u32>(y1) >> 31u;
    let i2 = bitcast<u32>(y2) >> 30u;
    let i3 = bitcast<u32>(y3) >> 29u;
    var shift = (i2 & 2u) | (i1 & ~2u);
    shift = (i3 & 4u) | (shift & ~4u);
    return (0x2E74u >> shift) & 0x0101u;
}

fn solve_poly(p1: vec2f, p2: vec2f, p3: vec2f, axis: u32) -> vec2f {
    let o = 1u - axis;
    let a = p1 - p2 * 2.0 + p3;
    let b = p1 - p2;
    let disc = sqrt(max(b[o] * b[o] - a[o] * p1[o], 0.0));
    var t1 = 0.0;
    var t2 = 0.0;
    if (abs(a[o]) < 1e-5) {
        let r2b = 1.0 / (b[o] * 2.0);
        t1 = p1[o] * r2b;
        t2 = p1[o] * r2b;
    } else {
        let ra = 1.0 / a[o];
        t1 = (b[o] - disc) * ra;
        t2 = (b[o] + disc) * ra;
    }
    return vec2f((a[axis] * t1 - b[axis] * 2.0) * t1 + p1[axis],
                 (a[axis] * t2 - b[axis] * 2.0) * t2 + p1[axis]);
}

@fragment
fn fs_glyph(i: Out) -> @location(0) vec4f {
    let em = i.em;
    let ems_per_px = fwidth(em);
    let px_per_em = 1.0 / max(ems_per_px, vec2f(1e-9));
    let band_start = i.glyph.x;
    let band_max = vec2i(i32(i.glyph.y & 0xFFFFu), i32(i.glyph.y >> 16u));
    let bi = clamp(vec2i(em * i.band.xy + i.band.zw), vec2i(0), band_max);

    let h_header = band_start + u32(bi.y) * 2u;
    let h_count = bands[h_header];
    let h_list = band_start + bands[h_header + 1u];
    var x_cov = 0.0;
    var x_wgt = 0.0;
    for (var ci = 0u; ci < h_count; ci++) {
        let cl = bands[h_list + ci];
        let p12 = curves[cl] - vec4f(em, em);
        let p1 = p12.xy;
        let p2 = p12.zw;
        let p3 = curves[cl + 1u].xy - em;
        if (max(max(p1.x, p2.x), p3.x) * px_per_em.x < -0.5) {
            break;
        }
        let code = classify_roots(p1.y, p2.y, p3.y);
        if (code != 0u) {
            let r = solve_poly(p1, p2, p3, 0u) * px_per_em.x;
            if ((code & 1u) != 0u) {
                x_cov += saturate(r.x + 0.5);
                x_wgt = max(x_wgt, saturate(1.0 - abs(r.x) * 2.0));
            }
            if (code > 1u) {
                x_cov -= saturate(r.y + 0.5);
                x_wgt = max(x_wgt, saturate(1.0 - abs(r.y) * 2.0));
            }
        }
    }

    let v_header = band_start + u32(band_max.y + 1 + bi.x) * 2u;
    let v_count = bands[v_header];
    let v_list = band_start + bands[v_header + 1u];
    var y_cov = 0.0;
    var y_wgt = 0.0;
    for (var ci = 0u; ci < v_count; ci++) {
        let cl = bands[v_list + ci];
        let p12 = curves[cl] - vec4f(em, em);
        let p1 = p12.xy;
        let p2 = p12.zw;
        let p3 = curves[cl + 1u].xy - em;
        if (max(max(p1.y, p2.y), p3.y) * px_per_em.y < -0.5) {
            break;
        }
        let code = classify_roots(p1.x, p2.x, p3.x);
        if (code != 0u) {
            let r = solve_poly(p1, p2, p3, 1u) * px_per_em.y;
            if ((code & 1u) != 0u) {
                y_cov -= saturate(r.x + 0.5);
                y_wgt = max(y_wgt, saturate(1.0 - abs(r.x) * 2.0));
            }
            if (code > 1u) {
                y_cov += saturate(r.y + 0.5);
                y_wgt = max(y_wgt, saturate(1.0 - abs(r.y) * 2.0));
            }
        }
    }

    let denom = max(x_wgt + y_wgt, 1.0 / 65536.0);
    let cov = saturate(max(abs(x_cov * x_wgt + y_cov * y_wgt) / denom, min(abs(x_cov), abs(y_cov))));
    return i.ink * text_coverage(cov, i.ink, i.fx);
}
"#;

pub(crate) const MASK_SHADER: &str = r#"
@group(0) @binding(0) var<storage, read> planes: array<mat4x4f>;
@group(1) @binding(0) var mask: texture_2d<f32>;
@group(1) @binding(1) var linear: sampler;

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) ink: vec4f,
    @location(2) @interpolate(flat) fx: u32,
};

@vertex
fn vs_mask(
    @builtin(vertex_index) i: u32,
    @location(0) rect: vec4f,
    @location(1) ink: vec4f,
    @location(2) plane: vec4u,
) -> Out {
    let cx = array<f32, 6>(0.0, 1.0, 0.0, 1.0, 1.0, 0.0);
    let cy = array<f32, 6>(0.0, 0.0, 1.0, 0.0, 1.0, 1.0);
    let c = vec2f(cx[i], cy[i]);
    var o: Out;
    o.pos = planes[plane.x] * vec4f(mix(rect.xy, rect.zw, c), 0.0, 1.0);
    o.uv = c;
    o.ink = ink;
    o.fx = plane.y;
    return o;
}

@fragment
fn fs_mask(i: Out) -> @location(0) vec4f {
    return i.ink * text_coverage(textureSample(mask, linear, i.uv).r, i.ink, i.fx);
}
"#;

fn premultiplied_blend() -> wgpu::BlendState {
    let c = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState { color: c, alpha: c }
}

fn slug_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("surface3d sharp labels"),
        source: wgpu::ShaderSource::Wgsl(with_correction(SLUG_SHADER).into()),
    });
    let attributes = wgpu::vertex_attr_array![
        0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Uint32x4
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("surface3d sharp labels"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_glyph"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: GLYPH_BYTES,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_glyph"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(premultiplied_blend()),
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

const MASK_QUAD_BYTES: u64 = 48;

fn mask_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("surface3d plane masks"),
        source: wgpu::ShaderSource::Wgsl(with_correction(MASK_SHADER).into()),
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Uint32x4];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("surface3d plane masks"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_mask"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: MASK_QUAD_BYTES,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_mask"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(premultiplied_blend()),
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

/// A string's coverage mask on the device: its texture's bind group and its size and baseline (device pixels).
struct MaskEntry {
    bind: wgpu::BindGroup,
    mask: Mask,
    _texture: wgpu::Texture,
}

/// A buffer that grows to the next power of two of what it must hold.
struct Grown {
    buffer: wgpu::Buffer,
    capacity: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl Grown {
    fn new(device: &wgpu::Device, label: &'static str, usage: wgpu::BufferUsages) -> Grown {
        let capacity = 256;
        Grown {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: capacity,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            capacity,
            usage,
            label,
        }
    }

    /// Writes `data` from the start, growing first if it must; true when the buffer is a new one.
    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) -> bool {
        let need = (data.len() as u64).max(16);
        let grew = need > self.capacity;
        if grew {
            self.capacity = need.next_power_of_two();
            self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: self.capacity,
                usage: self.usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !data.is_empty() {
            queue.write_buffer(&self.buffer, 0, data);
        }
        grew
    }
}

/// The placed labels of one view, on its device: the Slug route's outlines and the coverage route's masks. Make it
/// in the scene's build, draw with it once at the end of the scene's frame.
pub struct SharpLabelPass {
    slug: wgpu::RenderPipeline,
    mask: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    curves: Grown,
    bands: Grown,
    planes: Grown,
    glyph_quads: Grown,
    mask_quads: Grown,
    slug_bind: Option<wgpu::BindGroup>,
    mask_planes_bind: Option<wgpu::BindGroup>,
    sampler: wgpu::Sampler,
    outlines: Outlines,
    /// The outline generation last uploaded.
    uploaded: u64,
    shaped: HashMap<(String, u32, bool), Laid>,
    masks: HashMap<(String, u32, bool), MaskEntry>,
    counts: SharpCounts,
}

impl SharpLabelPass {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> SharpLabelPass {
        let device = &gpu.device;
        let storage = wgpu::BufferUsages::STORAGE;
        SharpLabelPass {
            slug: gpu.pipeline("surface3d-sharp-labels", format, slug_pipeline),
            mask: gpu.pipeline("surface3d-plane-masks", format, mask_pipeline),
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("surface3d sharp label uniforms"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            curves: Grown::new(device, "surface3d glyph curves", storage),
            bands: Grown::new(device, "surface3d glyph bands", storage),
            planes: Grown::new(device, "surface3d label planes", storage),
            glyph_quads: Grown::new(device, "surface3d glyph quads", wgpu::BufferUsages::VERTEX),
            mask_quads: Grown::new(
                device,
                "surface3d plane mask quads",
                wgpu::BufferUsages::VERTEX,
            ),
            slug_bind: None,
            mask_planes_bind: None,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("surface3d plane masks"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            outlines: Outlines::default(),
            uploaded: 0,
            shaped: HashMap::new(),
            masks: HashMap::new(),
            counts: SharpCounts::default(),
        }
    }

    pub fn counts(&self) -> SharpCounts {
        self.counts
    }

    /// A label's words laid out for Slug at `scale` (the box matches the coverage mask's at that scale).
    fn laid(&mut self, label: &Label, scale: f32) -> Option<Laid> {
        let pt = label.size_px(1.0);
        let key = (label.words(), (pt * 4.0) as u32, label.strong);
        if let Some(l) = self.shaped.get(&key) {
            return Some(l.clone());
        }
        let shaped = shape(&key.0, pt, label.strong)?;
        self.counts.shaped += 1;
        let scale = scale.max(0.25);
        let margin = MARGIN_PX / scale;
        let w = ((shaped.width * scale).ceil() + 2.0 * MARGIN_PX) / scale;
        let h = (((shaped.ascent + shaped.descent) * scale).ceil() + 2.0 * MARGIN_PX) / scale;
        let baseline = margin + shaped.ascent;
        let mut glyphs = Vec::with_capacity(shaped.glyphs.len());
        for g in &shaped.glyphs {
            let before = self.outlines.glyph_count();
            let Some(info) = self.outlines.glyph(&g.font_name, &g.font, g.glyph) else {
                continue;
            };
            if self.outlines.glyph_count() > before {
                self.counts.glyphs += 1;
                self.counts.curves += u64::from(info.curves);
            }
            let [ex0, ey0, ex1, ey1] = info.bbox;
            let (ex0, ey0, ex1, ey1) = (ex0 - EM_PAD, ey0 - EM_PAD, ex1 + EM_PAD, ey1 + EM_PAD);
            let pen = [margin + g.at[0], baseline - g.at[1]];
            let s = g.size;
            glyphs.push(GlyphQuad {
                rect: [
                    pen[0] + ex0 * s,
                    pen[1] - ey1 * s,
                    pen[0] + ex1 * s,
                    pen[1] - ey0 * s,
                ],
                em: [ex0, ey1, ex1, ey0],
                band: info.band_transform,
                ink: [0.0; 4],
                glyph: [info.band_start, info.band_max, 0, 0],
            });
        }
        if self.shaped.len() >= SHAPED_MAX {
            self.shaped.clear();
        }
        let laid = Laid {
            glyphs,
            size: [w, h],
        };
        self.shaped.insert(key, laid.clone());
        Some(laid)
    }

    /// The coverage route's mask for a label at `scale`, rasterized and uploaded the first time.
    fn mask_entry(&mut self, gpu: &Gpu, label: &Label, scale: f32) -> Option<&MaskEntry> {
        let size_px = label.size_px(scale);
        let key = (label.words(), (size_px * 4.0) as u32, label.strong);
        if !self.masks.contains_key(&key) {
            let mask = rasterize(&key.0, size_px, label.strong)?;
            if self.masks.len() >= MASKS_MAX {
                self.masks.clear();
            }
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("surface3d plane mask"),
                size: wgpu::Extent3d {
                    width: mask.width,
                    height: mask.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            gpu.queue.write_texture(
                texture.as_image_copy(),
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
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surface3d plane mask"),
                layout: &self.mask.get_bind_group_layout(1),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.masks.insert(
                key.clone(),
                MaskEntry {
                    bind,
                    mask,
                    _texture: texture,
                },
            );
        }
        self.masks.get(&key)
    }

    /// Where each label's text box sits in its plane's points (x, y, width, height), by its route's layout.
    pub fn boxes(&mut self, labels: &[PlacedLabel], scale: f32) -> Vec<[f32; 4]> {
        labels
            .iter()
            .filter_map(|p| {
                let laid = self.laid(&p.label, scale)?;
                let o = p.label.align.origin(p.label.at, laid.size[0], laid.size[1]);
                Some([o[0], o[1], laid.size[0], laid.size[1]])
            })
            .collect()
    }

    /// Draws `labels` over what the frame's scene drew, in the frame's encoder and drawable (call it once, last).
    pub fn draw(&mut self, frame: &mut Frame<'_>, labels: &[PlacedLabel]) {
        if labels.is_empty() {
            return;
        }
        let gpu = frame.gpu;
        let scale = if frame.scale.is_finite() && frame.scale > 0.0 {
            frame.scale
        } else {
            1.0
        };
        let planes: Vec<Mat4> = labels.iter().map(|p| p.plane.clip_from_points).collect();
        let mut glyph_quads = Vec::new();
        let mut mask_draws: Vec<((String, u32, bool), [f32; 12])> = Vec::new();
        for (i, p) in labels.iter().enumerate() {
            let ink = premultiplied(p.label.ink);
            match p.route() {
                LabelMode::Sharp => {
                    let Some(laid) = self.laid(&p.label, scale) else {
                        continue;
                    };
                    let o = p.label.align.origin(p.label.at, laid.size[0], laid.size[1]);
                    for q in &laid.glyphs {
                        let r = q.rect;
                        glyph_quads.push(GlyphQuad {
                            rect: [r[0] + o[0], r[1] + o[1], r[2] + o[0], r[3] + o[1]],
                            ink,
                            glyph: [
                                q.glyph[0],
                                q.glyph[1],
                                i as u32,
                                p.correction.map_or(0, Correction::code),
                            ],
                            ..*q
                        });
                    }
                    self.counts.sharp += 1;
                }
                LabelMode::Coverage => {
                    let Some(entry) = self.mask_entry(gpu, &p.label, scale) else {
                        continue;
                    };
                    let (w, h) = (
                        entry.mask.width as f32 / scale,
                        entry.mask.height as f32 / scale,
                    );
                    let o = p.label.align.origin(p.label.at, w, h);
                    let key = (
                        p.label.words(),
                        (p.label.size_px(scale) * 4.0) as u32,
                        p.label.strong,
                    );
                    let plane = f32::from_bits(i as u32);
                    mask_draws.push((
                        key,
                        [
                            o[0],
                            o[1],
                            o[0] + w,
                            o[1] + h,
                            ink[0],
                            ink[1],
                            ink[2],
                            ink[3],
                            plane,
                            f32::from_bits(p.correction.map_or(0, Correction::code)),
                            0.0,
                            0.0,
                        ],
                    ));
                    self.counts.coverage += 1;
                }
            }
        }
        if glyph_quads.is_empty() && mask_draws.is_empty() {
            return;
        }
        let device = &gpu.device;
        let queue = &gpu.queue;
        let mut rebind = self.slug_bind.is_none();
        if self.outlines.generation != self.uploaded {
            let c = bytes(&self.outlines.curves);
            let b = bytes(&self.outlines.bands);
            self.counts.uploaded_bytes += (c.len() + b.len()) as u64;
            rebind |= self.curves.write(device, queue, &c);
            rebind |= self.bands.write(device, queue, &b);
            self.uploaded = self.outlines.generation;
        }
        let planes_grew = self.planes.write(device, queue, &bytes(&planes));
        rebind |= planes_grew;
        let u = [
            frame.size.0.max(1) as f32,
            frame.size.1.max(1) as f32,
            0.0,
            0.0,
        ];
        queue.write_buffer(&self.uniforms, 0, &bytes(&u));
        if rebind {
            self.slug_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surface3d sharp labels"),
                layout: &self.slug.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.curves.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.bands.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.planes.buffer.as_entire_binding(),
                    },
                ],
            }));
        }
        if planes_grew || self.mask_planes_bind.is_none() {
            self.mask_planes_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surface3d plane mask planes"),
                layout: &self.mask.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.planes.buffer.as_entire_binding(),
                }],
            }));
        }
        self.glyph_quads.write(device, queue, &bytes(&glyph_quads));
        let mask_rows: Vec<[f32; 12]> = mask_draws.iter().map(|(_, r)| *r).collect();
        self.mask_quads.write(device, queue, &bytes(&mask_rows));
        {
            let mut pass = frame
                .encoder
                .profiled_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("surface3d sharp labels"),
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
            if !mask_draws.is_empty() {
                pass.set_pipeline(&self.mask);
                if let Some(bind) = &self.mask_planes_bind {
                    pass.set_bind_group(0, bind, &[]);
                }
                pass.set_vertex_buffer(0, self.mask_quads.buffer.slice(..));
                for (n, (key, _)) in mask_draws.iter().enumerate() {
                    if let Some(entry) = self.masks.get(key) {
                        pass.set_bind_group(1, &entry.bind, &[]);
                        pass.draw(0..6, n as u32..n as u32 + 1);
                    }
                }
            }
            if !glyph_quads.is_empty() {
                pass.set_pipeline(&self.slug);
                if let Some(bind) = &self.slug_bind {
                    pass.set_bind_group(0, bind, &[]);
                }
                pass.set_vertex_buffer(0, self.glyph_quads.buffer.slice(..));
                pass.draw(0..6, 0..glyph_quads.len() as u32);
            }
        }
        self.counts.frames += 1;
    }
}

/// A label `degrees` tilted about its own point, as the gate and the showcase draw one: the plane pitched so its top
/// leans away, seen from `distance` points.
pub fn tilted_label(
    label: Label,
    size: (u32, u32),
    scale: f32,
    degrees: f32,
    distance: f32,
) -> PlacedLabel {
    let plane = Plane::tilted(size, scale, label.at, degrees, 0.0, distance);
    PlacedLabel::new(label, plane)
}

#[cfg(test)]
#[path = "sharp_labels_correction_tests.rs"]
mod correction_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_plane_lands_where_labels_draw() {
        let p = Plane::flat((800, 400), 2.0);
        assert_eq!(p.project([0.0, 0.0], (800, 400)), Some([0.0, 0.0]));
        assert_eq!(p.project([100.0, 50.0], (800, 400)), Some([200.0, 100.0]));
        assert!(p.is_exact());
    }

    #[test]
    fn a_tilt_keeps_its_pivot_and_foreshortens_the_top() {
        let size = (800, 400);
        let pivot = [200.0, 100.0];
        let p = Plane::tilted(size, 2.0, pivot, 50.0, 0.0, 400.0);
        let at = p.project(pivot, size).expect("in front");
        assert!(
            (at[0] - 400.0).abs() < 1e-3 && (at[1] - 200.0).abs() < 1e-3,
            "{at:?}"
        );
        // a point above the pivot leans away: closer to the pivot on screen than 20 pt
        let up = p.project([200.0, 80.0], size).expect("in front");
        assert!((200.0 - up[1]) / 2.0 < 20.0 * 0.8, "{up:?}");
        // one below comes toward the viewer: magnified past its cos
        let down = p.project([200.0, 120.0], size).expect("in front");
        assert!((down[1] - 200.0) / 2.0 > 20.0 * 50f32.to_radians().cos());
        assert!(!p.is_exact());
    }

    #[test]
    fn a_tilted_label_draws_sharp_and_a_flat_one_by_its_mask() {
        let l = Label::new("vulpi", [10.0, 10.0]);
        let flat = PlacedLabel::new(l.clone(), Plane::flat((100, 100), 1.0));
        assert_eq!(flat.route(), LabelMode::Coverage);
        let tilt = tilted_label(l.clone(), (100, 100), 1.0, 45.0, 300.0);
        assert_eq!(tilt.route(), LabelMode::Sharp);
        assert_eq!(tilt.mode(LabelMode::Coverage).route(), LabelMode::Coverage);
    }

    #[test]
    fn the_shaders_parse() {
        for src in [SLUG_SHADER, MASK_SHADER].map(with_correction) {
            let src = src.as_str();
            let module = wgpu::naga::front::wgsl::parse_str(src).map_err(|e| e.emit_to_string(src));
            let module = module.expect("parses");
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("validates");
        }
    }

    #[test]
    fn glyph_quads_are_eighty_bytes() {
        assert_eq!(GLYPH_BYTES, 80);
    }
}
