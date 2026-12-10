//! The pixel look's CPU half: sprites as plain RGBA texels, the 9-slice that frames a card at any size with its corners
//! kept and its edges TILED (never stretched, so an edge's pattern keeps its pitch and the tile wrap shows no seam), a
//! 24 x 24 frame made here (CC0), a 3 x 5 font made here, a [`Board`] they are drawn on, and [`SpriteScene`], which
//! shows a board in a view (under [`super::PixelPass`] with [`super::Canvas::Fixed`] at the board's size, every texel a
//! crisp square).
//!
//! Colors are 8-bit as written (display-encoded, straight alpha). Nothing here knows what a card says.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use crate::passes::{wgpu, Frame, Gpu, Scene3d, Wake};

/// One texel: red, green, blue, alpha (straight), 8-bit as written.
pub type Texel = [u8; 4];

/// The fully transparent texel.
pub const CLEAR: Texel = [0, 0, 0, 0];

/// A picture of texels, row after row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    pub texels: Vec<Texel>,
}

impl Sprite {
    /// `width` x `height` texels of `fill` (each side at least 1).
    pub fn new(width: u32, height: u32, fill: Texel) -> Sprite {
        let (width, height) = (width.max(1), height.max(1));
        Sprite {
            width,
            height,
            texels: vec![fill; (width * height) as usize],
        }
    }

    pub fn get(&self, x: u32, y: u32) -> Texel {
        self.texels[(y * self.width + x) as usize]
    }

    /// Sets (x, y); a texel off the sprite is ignored.
    pub fn set(&mut self, x: i32, y: i32, texel: Texel) {
        if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
            let at = (y as u32 * self.width + x as u32) as usize;
            self.texels[at] = texel;
        }
    }

    /// The texels as RGBA bytes.
    pub fn bytes(&self) -> Vec<u8> {
        self.texels.iter().flatten().copied().collect()
    }
}

/// An 8-bit texel from a 0..1 color as written, opaque.
pub fn texel(rgb: [f32; 3]) -> Texel {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [b(rgb[0]), b(rgb[1]), b(rgb[2]), 255]
}

/// How a 9-slice fills its edges and middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edges {
    /// Repeat the source's edge run (its pattern keeps its pitch).
    #[default]
    Tile,
    /// Stretch the source's edge run to fit (nearest; a pattern's pitch changes with the size).
    Stretch,
}

/// The source coordinate for output coordinate `x` of `out` texels, from a source `src` texels wide with `inset`
/// texels of corner each side.
fn slice_axis(x: u32, out: u32, src: u32, inset: u32, edges: Edges) -> u32 {
    if x < inset {
        return x;
    }
    if x >= out - inset {
        return src - (out - x);
    }
    let run = (src - 2 * inset).max(1);
    let mid = out - 2 * inset;
    match edges {
        Edges::Tile => inset + (x - inset) % run,
        Edges::Stretch => inset + ((x - inset) * run / mid.max(1)).min(run - 1),
    }
}

/// `src` drawn as a 9-slice `width` x `height` texels: its `inset`-texel corners as they are, its edge runs and middle
/// repeated (or stretched). A size under two corners grows to two corners.
pub fn nine_slice(src: &Sprite, inset: u32, width: u32, height: u32, edges: Edges) -> Sprite {
    let inset = inset.min((src.width.min(src.height) - 1) / 2);
    let (width, height) = (width.max(2 * inset + 1), height.max(2 * inset + 1));
    let mut out = Sprite::new(width, height, CLEAR);
    for y in 0..height {
        let sy = slice_axis(y, height, src.height, inset, edges);
        for x in 0..width {
            let sx = slice_axis(x, width, src.width, inset, edges);
            out.texels[(y * width + x) as usize] = src.get(sx, sy);
        }
    }
    out
}

/// The frame's side, texels.
pub const FRAME_SIDE: u32 = 24;
/// The frame's corner (the 9-slice's inset), texels.
pub const FRAME_INSET: u32 = 8;

/// The inks a [`frame`] is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInks {
    pub outline: Texel,
    pub light: Texel,
    pub mid: Texel,
    pub shadow: Texel,
    pub fill: Texel,
}

/// A 24 x 24 pixel-art frame made here (CC0): a one-texel outline with its corners clipped, a bevel lit from the top
/// left, a band with a rivet every eight texels (so a wrong tile wrap shows as a broken rivet pitch), an inner line,
/// and the fill. Its 9-slice inset is [`FRAME_INSET`].
pub fn frame(inks: FrameInks) -> Sprite {
    let n = FRAME_SIDE;
    let mut s = Sprite::new(n, n, inks.fill);
    for y in 0..n {
        for x in 0..n {
            let e = x.min(y).min(n - 1 - x).min(n - 1 - y);
            let corner = (x == 0 || x == n - 1) && (y == 0 || y == n - 1);
            let along = if x.min(n - 1 - x) == e { y } else { x };
            let ink = match e {
                _ if corner => CLEAR,
                0 => inks.outline,
                1 if x == 1 || y == 1 => inks.light,
                1 => inks.shadow,
                2 if along % 8 == 4 => inks.light,
                2 => inks.mid,
                3 => inks.outline,
                _ => inks.fill,
            };
            s.texels[(y * n + x) as usize] = ink;
        }
    }
    s
}

/// The font's glyph width and height, texels; a character advances `FONT_W + 1`.
pub const FONT_W: u32 = 3;
pub const FONT_H: u32 = 5;

/// The 3 x 5 font made here (CC0): each glyph five rows of three bits, the left texel the high bit.
const GLYPHS: &[(char, [u8; 5])] = &[
    ('A', [0b010, 0b101, 0b111, 0b101, 0b101]),
    ('B', [0b110, 0b101, 0b110, 0b101, 0b110]),
    ('C', [0b011, 0b100, 0b100, 0b100, 0b011]),
    ('D', [0b110, 0b101, 0b101, 0b101, 0b110]),
    ('E', [0b111, 0b100, 0b110, 0b100, 0b111]),
    ('F', [0b111, 0b100, 0b110, 0b100, 0b100]),
    ('G', [0b011, 0b100, 0b101, 0b101, 0b011]),
    ('H', [0b101, 0b101, 0b111, 0b101, 0b101]),
    ('I', [0b111, 0b010, 0b010, 0b010, 0b111]),
    ('J', [0b001, 0b001, 0b001, 0b101, 0b010]),
    ('K', [0b101, 0b101, 0b110, 0b101, 0b101]),
    ('L', [0b100, 0b100, 0b100, 0b100, 0b111]),
    ('M', [0b101, 0b111, 0b111, 0b101, 0b101]),
    ('N', [0b110, 0b101, 0b101, 0b101, 0b101]),
    ('O', [0b010, 0b101, 0b101, 0b101, 0b010]),
    ('P', [0b110, 0b101, 0b110, 0b100, 0b100]),
    ('Q', [0b010, 0b101, 0b101, 0b110, 0b011]),
    ('R', [0b110, 0b101, 0b110, 0b101, 0b101]),
    ('S', [0b011, 0b100, 0b010, 0b001, 0b110]),
    ('T', [0b111, 0b010, 0b010, 0b010, 0b010]),
    ('U', [0b101, 0b101, 0b101, 0b101, 0b111]),
    ('V', [0b101, 0b101, 0b101, 0b101, 0b010]),
    ('W', [0b101, 0b101, 0b111, 0b111, 0b101]),
    ('X', [0b101, 0b101, 0b010, 0b101, 0b101]),
    ('Y', [0b101, 0b101, 0b010, 0b010, 0b010]),
    ('Z', [0b111, 0b001, 0b010, 0b100, 0b111]),
    ('0', [0b111, 0b101, 0b101, 0b101, 0b111]),
    ('1', [0b010, 0b110, 0b010, 0b010, 0b111]),
    ('2', [0b110, 0b001, 0b010, 0b100, 0b111]),
    ('3', [0b110, 0b001, 0b010, 0b001, 0b110]),
    ('4', [0b101, 0b101, 0b111, 0b001, 0b001]),
    ('5', [0b111, 0b100, 0b110, 0b001, 0b110]),
    ('6', [0b011, 0b100, 0b111, 0b101, 0b111]),
    ('7', [0b111, 0b001, 0b010, 0b010, 0b010]),
    ('8', [0b111, 0b101, 0b111, 0b101, 0b111]),
    ('9', [0b111, 0b101, 0b111, 0b001, 0b110]),
    (' ', [0, 0, 0, 0, 0]),
    ('.', [0, 0, 0, 0, 0b010]),
    (',', [0, 0, 0, 0b010, 0b100]),
    (':', [0, 0b010, 0, 0b010, 0]),
    ('-', [0, 0, 0b111, 0, 0]),
    ('+', [0, 0b010, 0b111, 0b010, 0]),
    ('=', [0, 0b111, 0, 0b111, 0]),
    ('>', [0b100, 0b010, 0b001, 0b010, 0b100]),
    ('<', [0b001, 0b010, 0b100, 0b010, 0b001]),
    ('/', [0b001, 0b001, 0b010, 0b100, 0b100]),
    ('%', [0b101, 0b001, 0b010, 0b100, 0b101]),
    ('!', [0b010, 0b010, 0b010, 0, 0b010]),
    ('?', [0b110, 0b001, 0b010, 0, 0b010]),
];

/// The characters the font draws (lower case draws as upper case).
pub fn charset() -> impl Iterator<Item = char> {
    GLYPHS.iter().map(|(c, _)| *c)
}

/// The rows of `c` (`None`: the font has no such glyph; it draws as a space).
pub fn glyph(c: char) -> Option<[u8; 5]> {
    let c = c.to_ascii_uppercase();
    GLYPHS.iter().find(|(g, _)| *g == c).map(|(_, rows)| *rows)
}

/// The width of `text` in texels (no trailing space).
pub fn text_width(text: &str) -> u32 {
    let n = text.chars().count() as u32;
    if n == 0 {
        0
    } else {
        n * (FONT_W + 1) - 1
    }
}

/// A picture made of fills, sprites and words, then shown by a [`SpriteScene`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board(Sprite);

impl Board {
    pub fn new(width: u32, height: u32, ground: Texel) -> Board {
        Board(Sprite::new(width, height, ground))
    }

    pub fn size(&self) -> (u32, u32) {
        (self.0.width, self.0.height)
    }

    pub fn fill(&mut self, x: i32, y: i32, width: u32, height: u32, texel: Texel) {
        for dy in 0..height as i32 {
            for dx in 0..width as i32 {
                self.0.set(x + dx, y + dy, texel);
            }
        }
    }

    /// `sprite` with its top-left at (x, y); a texel under half alpha is left out.
    pub fn blit(&mut self, sprite: &Sprite, x: i32, y: i32) {
        for sy in 0..sprite.height {
            for sx in 0..sprite.width {
                let t = sprite.get(sx, sy);
                if t[3] >= 128 {
                    self.0.set(x + sx as i32, y + sy as i32, t);
                }
            }
        }
    }

    /// `text` in the font from (x, y) (its top-left) in `ink`; the width drawn.
    pub fn text(&mut self, x: i32, y: i32, text: &str, ink: Texel) -> u32 {
        for (i, c) in text.chars().enumerate() {
            let left = x + i as i32 * (FONT_W + 1) as i32;
            let rows = glyph(c).unwrap_or([0; 5]);
            for (row, bits) in rows.iter().enumerate() {
                for col in 0..FONT_W {
                    if bits & (1 << (FONT_W - 1 - col)) != 0 {
                        self.0.set(left + col as i32, y + row as i32, ink);
                    }
                }
            }
        }
        text_width(text)
    }

    pub fn sprite(&self) -> &Sprite {
        &self.0
    }

    pub fn into_sprite(self) -> Sprite {
        self.0
    }
}

/// The window's handle on a [`SpriteScene`]: the picture to show, from any thread. Wake the view after
/// [`SpriteLink::show`].
#[derive(Debug, Default)]
pub struct SpriteLink {
    picture: Mutex<Option<Sprite>>,
    version: AtomicU64,
    /// Pictures uploaded.
    pub uploads: AtomicU64,
}

impl SpriteLink {
    pub fn new(picture: Sprite) -> Arc<SpriteLink> {
        let link = Arc::new(SpriteLink::default());
        link.show(picture);
        link
    }

    /// Shows `picture` from the next frame; `false` when it is the picture already shown.
    pub fn show(&self, picture: Sprite) -> bool {
        let mut held = self.picture.lock().expect("sprite lock poisoned");
        if held.as_ref() == Some(&picture) {
            return false;
        }
        *held = Some(picture);
        self.version.fetch_add(1, Relaxed);
        true
    }
}

const SHADER: &str = r#"
struct FullOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

struct U {
    size: vec4f,   // the target's width and height, the picture's
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var picture: texture_2d<f32>;

// The picture's texel under this pixel (nearest at any size), premultiplied.
@fragment
fn fs_sprite(i: FullOut) -> @location(0) vec4f {
    let at = min(floor(i.pos.xy * u.size.zw / u.size.xy), u.size.zw - 1.0);
    let t = textureLoad(picture, vec2i(at), 0);
    return vec4f(t.rgb * t.a, t.a);
}
"#;

struct Upload {
    version: u64,
    size: (u32, u32),
    bind: wgpu::BindGroup,
}

/// Shows a [`SpriteLink`]'s picture, nearest at any target size; at rest after every frame (it moves only when the
/// window shows a new picture and wakes the view).
pub struct SpriteScene {
    link: Arc<SpriteLink>,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    upload: Option<Upload>,
}

impl SpriteScene {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, link: Arc<SpriteLink>) -> SpriteScene {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pixel sprite"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pixel sprite"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_sprite"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pixel sprite"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        SpriteScene {
            link,
            pipeline,
            uniforms,
            upload: None,
        }
    }

    pub fn link(&self) -> Arc<SpriteLink> {
        self.link.clone()
    }

    /// Uploads the link's picture when it changed; its size.
    fn uploaded(&mut self, gpu: &Gpu) -> Option<(u32, u32)> {
        let version = self.link.version.load(Relaxed);
        if self.upload.as_ref().is_some_and(|u| u.version == version) {
            return self.upload.as_ref().map(|u| u.size);
        }
        let picture = self.link.picture.lock().ok()?.clone()?;
        let extent = wgpu::Extent3d {
            width: picture.width,
            height: picture.height,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pixel sprite"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &picture.bytes(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(picture.width * 4),
                rows_per_image: Some(picture.height),
            },
            extent,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pixel sprite"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        let size = (picture.width, picture.height);
        self.upload = Some(Upload {
            version,
            size,
            bind,
        });
        self.link.uploads.fetch_add(1, Relaxed);
        Some(size)
    }
}

impl Scene3d for SpriteScene {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let size = self.uploaded(f.gpu);
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("pixel sprite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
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
        });
        if let (Some(size), Some(upload)) = (size, &self.upload) {
            let u = [
                f.size.0 as f32,
                f.size.1 as f32,
                size.0 as f32,
                size.1 as f32,
            ];
            let bytes: Vec<u8> = u.iter().flat_map(|v| v.to_le_bytes()).collect();
            f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &upload.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        Wake::Idle
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        *self = SpriteScene::new(gpu, format, self.link.clone());
        true
    }
}
