//! The previous-frame buffer: two textures of one size and format, one holding the last frame a pass drew and one the
//! pass draws next, swapped each frame. The looks with memory read it: phosphor ghosting ([`super::ghost`], the last
//! shown frame faded under the new one) and the datamosh hand-over ([`super::mosh`], the held accumulator the old
//! picture is dragged on). One implementation, so both keep the same rules:
//!
//! - **Made on demand, let go at rest.** A pass makes its history when it starts to remember (the first frame of a
//!   trail, the first frame of a hand-over) and drops it on the frame it stops: a view at rest holds no history and
//!   draws 0 frames. wgpu clears a new texture, so the first frame reads a transparent past.
//! - **Remade on a resize.** [`History::fits`] says whether the buffer still matches the drawable; a pass that gets
//!   `false` makes a new one (the past is dropped, as a resized window's trail would be wrong anyway).
//!
//! Library-shaped: wgpu textures and nothing else.

use super::wgpu;

/// A texture a pass draws into and reads back from (a render target and a sampled texture), at least 1 x 1.
pub fn texture(
    device: &wgpu::Device,
    label: &str,
    size: (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// The last frame and the next, swapped each frame.
pub struct History {
    size: (u32, u32),
    format: wgpu::TextureFormat,
    frames: [wgpu::TextureView; 2],
    /// Which frame holds the last one drawn.
    last: usize,
    /// Frames drawn into it since it was made.
    drawn: u64,
}

impl History {
    /// A fresh buffer (both frames transparent).
    pub fn new(
        device: &wgpu::Device,
        label: &str,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> History {
        History {
            size,
            format,
            frames: [
                texture(device, label, size, format),
                texture(device, label, size, format),
            ],
            last: 0,
            drawn: 0,
        }
    }

    /// Whether the buffer matches a drawable of `size` in `format`.
    pub fn fits(&self, size: (u32, u32), format: wgpu::TextureFormat) -> bool {
        self.size == size && self.format == format
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Both frames, so a pass can make a bind group for each ([`History::last`] picks the one to read this frame).
    pub fn frames(&self) -> &[wgpu::TextureView; 2] {
        &self.frames
    }

    /// Which of [`History::frames`] holds the last frame drawn.
    pub fn last(&self) -> usize {
        self.last
    }

    /// The last frame drawn (what this frame reads).
    pub fn prev(&self) -> &wgpu::TextureView {
        &self.frames[self.last]
    }

    /// The frame this frame draws into.
    pub fn next(&self) -> &wgpu::TextureView {
        &self.frames[1 - self.last]
    }

    /// After a frame was drawn into [`History::next`]: it is the last one now.
    pub fn advance(&mut self) {
        self.last = 1 - self.last;
        self.drawn += 1;
    }

    /// Frames drawn since the buffer was made.
    pub fn drawn(&self) -> u64 {
        self.drawn
    }
}
