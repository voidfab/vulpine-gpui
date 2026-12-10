//! The glyph atlas on the GPU: a 2D array texture of one-channel glyph cells, 32 a layer (beamterm's layout: a slot's
//! layer is `slot / 32`, its row `slot % 32`), each cell drawn once by [`Raster`] and written once. Printable ASCII is
//! written when the atlas is made; any other character the first time a cell shows it, into the slot [`Slots`] gives
//! it.

use super::super::{wgpu, Gpu};
use super::raster::{Face, Metrics, Raster};
use super::slots::{Placed, Slots, ASCII_SLOTS};

/// Glyph cells a layer of the array holds.
pub const PER_LAYER: u16 = 32;

/// What placing a character cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placing {
    pub slot: u16,
    /// Its bitmap was drawn and written now.
    pub drawn: bool,
    /// Another character gave its slot up for it.
    pub evicted: Option<char>,
    /// No slot could be given up this frame: the cell draws [`super::slots::FALLBACK`].
    pub overflowed: bool,
}

/// The most bytes an atlas takes (its slots' cells together): 64 MiB.
pub const ATLAS_BYTES: u64 = 64 << 20;

/// The largest size, at most `px` device pixels to the em, whose atlas of `capacity` slots fits the device: a layer
/// (32 cells tall) and a cell within `max_dim` (the device's `max_texture_dimension_2d`), and every cell together
/// within [`ATLAS_BYTES`]. A huge face is drawn smaller rather than refused by wgpu's validation.
pub fn fit_px(face: &Face, px: f32, max_dim: u32, capacity: u16) -> f32 {
    let mut px = px.max(1.0);
    let cells = u64::from(capacity.max(1));
    for _ in 0..16 {
        let (w, h) = face.metrics(px).cell;
        let tall = u64::from(h) * u64::from(PER_LAYER);
        let bytes = u64::from(w) * u64::from(h) * cells;
        if (tall <= u64::from(max_dim) && w <= max_dim && bytes <= ATLAS_BYTES) || px <= 1.0 {
            return px;
        }
        let k = (max_dim as f32 / tall as f32)
            .min(max_dim as f32 / w as f32)
            .min((ATLAS_BYTES as f32 / bytes as f32).sqrt())
            .min(1.0);
        px = (px * k * 0.98).floor().max(1.0);
    }
    px
}

pub struct Atlas {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    raster: Raster,
    slots: Slots,
    /// Glyph bitmaps drawn and written (ASCII's included).
    drawn: u64,
}

impl Atlas {
    /// An atlas of `capacity` slots for `raster`'s face and size, printable ASCII already in it.
    pub fn new(gpu: &Gpu, raster: Raster, capacity: u16) -> Atlas {
        let slots = Slots::new(capacity);
        let (w, h) = raster.metrics().cell;
        let layers = u32::from(slots.capacity().div_ceil(PER_LAYER));
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cells atlas"),
            size: wgpu::Extent3d {
                width: w,
                height: h * u32::from(PER_LAYER),
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("cells atlas"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let mut atlas = Atlas {
            texture,
            view,
            raster,
            slots,
            drawn: 0,
        };
        for slot in 0..ASCII_SLOTS {
            let ch = char::from(b' ' + slot as u8);
            atlas.write(gpu, slot, ch);
        }
        atlas
    }

    fn write(&mut self, gpu: &Gpu, slot: u16, ch: char) {
        let bitmap = self.raster.glyph(ch);
        let (w, h) = self.raster.metrics().cell;
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: u32::from(slot % PER_LAYER) * h,
                    z: u32::from(slot / PER_LAYER),
                },
                aspect: wgpu::TextureAspect::All,
            },
            &bitmap,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.drawn += 1;
    }

    /// A frame's cells are about to be placed (no slot they use is given up while they are).
    pub fn begin_frame(&mut self) {
        self.slots.begin_frame();
    }

    /// `ch`'s slot, its bitmap drawn and written the first time.
    pub fn place(&mut self, gpu: &Gpu, ch: char) -> Placing {
        match self.slots.place(ch) {
            Placed::Ascii(slot) | Placed::Held(slot) => Placing {
                slot,
                ..Placing::default()
            },
            Placed::Fresh { slot, evicted } => {
                self.write(gpu, slot, ch);
                Placing {
                    slot,
                    drawn: true,
                    evicted,
                    overflowed: false,
                }
            }
            Placed::Overflow(slot) => Placing {
                slot,
                overflowed: true,
                ..Placing::default()
            },
        }
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    pub fn metrics(&self) -> Metrics {
        self.raster.metrics()
    }

    /// Device pixels to the em the atlas was drawn at.
    pub fn px(&self) -> f32 {
        self.raster.px()
    }

    /// Glyph bitmaps drawn and written since the atlas was made.
    pub fn drawn(&self) -> u64 {
        self.drawn
    }
}
