//! What a presented frame says about itself (the contract of gpui-nightshade's `presentation` module, taken as an idea
//! only: no code of it is here).
//!
//! - [`FrameInfo`]: the frame's resize generation and its sequence, its size, its alpha and colour space, and the
//!   transport that carried it ([`Backend`]: what was allocated, not what was asked for).
//! - [`Generation`]: one view's resize counter. The element bumps it when it is laid out at a new size; a frame drawn
//!   before the bump is stale ([`FrameInfo::is_stale`]).
//! - [`Latest`]: the newest frame a view may paint. A frame never replaces one of a newer generation
//!   ([`Offer::Dropped`]); a frame the view was resized under is still shown when it is newer than the one held (it is
//!   counted [`Offer::Stale`]): with a serial producer that is always so, and dropping it would leave an even older
//!   picture over the new size and starve the view while a window is dragged.
//! - [`Capabilities`]: what a transport promises (GPU-resident; needs the window's own adapter).
//!
//! A view that is hidden, minimised or occluded presents nothing here: GPUI paints no frame for it, and a scene at
//! rest draws none (the zero-frames-at-rest rule).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// How a frame's alpha is to be read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alpha {
    /// Alpha is ignored: the picture covers its rectangle.
    #[default]
    Opaque,
    /// Colour and alpha are independent.
    Straight,
    /// Colour is already multiplied by alpha.
    Premultiplied,
}

/// The colour space a frame's values are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorSpace {
    /// sRGB, 0..1.
    #[default]
    Srgb,
    /// Extended sRGB in half floats: values past 0..1 carry a wide-gamut (P3) colour.
    ExtendedSrgb,
}

/// The transport that carried a frame to the window, as allocated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// The view's own CAMetalLayer, composed between GPUI's surfaces.
    Layer,
    /// IOSurface-backed buffers GPUI paints inside its own frame.
    IoSurface,
    /// Pixels read back to the CPU and handed over as an image.
    Readback,
}

/// What a [`Backend`] promises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// The picture never leaves the GPU.
    pub gpu_resident: bool,
    /// The scene must draw on the window's own adapter (a texture over shared memory is not copied between GPUs).
    pub requires_matching_adapter: bool,
}

impl Backend {
    pub fn capabilities(self) -> Capabilities {
        match self {
            Backend::Layer => Capabilities {
                gpu_resident: true,
                requires_matching_adapter: false,
            },
            Backend::IoSurface => Capabilities {
                gpu_resident: true,
                requires_matching_adapter: true,
            },
            Backend::Readback => Capabilities {
                gpu_resident: false,
                requires_matching_adapter: false,
            },
        }
    }

    /// The transport in words (a report's).
    pub fn word(self) -> &'static str {
        match self {
            Backend::Layer => "layer",
            Backend::IoSurface => "iosurface",
            Backend::Readback => "readback",
        }
    }
}

/// One presented frame's stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    /// The view's resize generation the frame was drawn for.
    pub generation: u64,
    /// The frame's number among the view's frames (1 the first).
    pub sequence: u64,
    /// Its size, pixels.
    pub size: (u32, u32),
    pub alpha: Alpha,
    pub color_space: ColorSpace,
    pub backend: Backend,
}

impl FrameInfo {
    /// Drawn for a generation older than `current`: the view was resized after the frame was begun.
    pub fn is_stale(&self, current: u64) -> bool {
        self.generation < current
    }
}

/// One view's resize generation, shared by its element (which bumps it) and its producer (which stamps frames with
/// it). Any thread.
#[derive(Debug, Default)]
pub struct Generation(AtomicU64);

impl Generation {
    pub fn current(&self) -> u64 {
        self.0.load(Relaxed)
    }

    /// The view was laid out at a new size: the generation after it.
    pub fn bump(&self) -> u64 {
        self.0.fetch_add(1, Relaxed) + 1
    }
}

/// What [`Latest::offer`] did with a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// It is the newest frame now.
    Published,
    /// It is the newest frame now, but the view was resized after it was begun (counted; it is still newer than the
    /// frame held, so it is shown until the new size's first frame lands).
    Stale,
    /// The frame held is of a newer generation: this one is dropped (a frame never replaces a newer one).
    Dropped,
}

/// The newest frame a view may paint, and its stamp.
#[derive(Clone, Debug)]
pub struct Latest<T> {
    held: Option<(FrameInfo, T)>,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Latest { held: None }
    }
}

impl<T> Latest<T> {
    /// Offers a finished frame drawn for `info.generation` while the view is at `current`.
    pub fn offer(&mut self, info: FrameInfo, frame: T, current: u64) -> Offer {
        if self
            .held
            .as_ref()
            .is_some_and(|(held, _)| held.generation > info.generation)
        {
            return Offer::Dropped;
        }
        let stale = info.is_stale(current);
        self.held = Some((info, frame));
        if stale {
            Offer::Stale
        } else {
            Offer::Published
        }
    }

    pub fn get(&self) -> Option<&(FrameInfo, T)> {
        self.held.as_ref()
    }

    pub fn info(&self) -> Option<FrameInfo> {
        self.held.as_ref().map(|(info, _)| *info)
    }

    /// Lets the held frame go (the view's buffers were made again).
    pub fn clear(&mut self) {
        self.held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(generation: u64, sequence: u64, size: (u32, u32)) -> FrameInfo {
        FrameInfo {
            generation,
            sequence,
            size,
            alpha: Alpha::Opaque,
            color_space: ColorSpace::Srgb,
            backend: Backend::IoSurface,
        }
    }

    #[test]
    fn a_late_frame_after_a_resize_still_replaces_an_older_one() {
        // The producer is serial, so the held frame is never newer than the one offered; dropping a late
        // frame would leave an even older one stretched over the new size, and starve the picture during a live drag
        let generation = Generation::default();
        let mut latest = Latest::default();
        let first = generation.current();
        assert_eq!(
            latest.offer(info(first, 1, (400, 300)), "400", generation.current()),
            Offer::Published
        );
        // the producer begins a frame at 400 x 300; the view is laid out at 600 x 300 before it finishes
        let begun = generation.current();
        let resized = generation.bump();
        assert!(resized > begun);
        assert_eq!(
            latest.offer(info(begun, 2, (400, 300)), "400 late", generation.current()),
            Offer::Stale,
            "reported stale"
        );
        assert_eq!(
            latest.get().map(|(_, f)| *f),
            Some("400 late"),
            "and still shown: it is newer than the one held"
        );
        // the new size's first frame lands
        assert_eq!(
            latest.offer(info(resized, 3, (600, 300)), "600", generation.current()),
            Offer::Published
        );
        assert_eq!(
            latest.info().map(|i| (i.sequence, i.size)),
            Some((3, (600, 300)))
        );
        latest.clear();
        assert!(latest.get().is_none());
    }

    #[test]
    fn a_frame_never_replaces_a_newer_one() {
        let mut latest = Latest::default();
        assert_eq!(
            latest.offer(info(2, 5, (600, 300)), "new", 2),
            Offer::Published
        );
        assert_eq!(
            latest.offer(info(1, 4, (400, 300)), "old", 2),
            Offer::Dropped
        );
        assert_eq!(latest.get().map(|(_, f)| *f), Some("new"));
    }

    #[test]
    fn each_transport_says_what_it_promises() {
        assert!(Backend::Layer.capabilities().gpu_resident);
        assert!(Backend::IoSurface.capabilities().requires_matching_adapter);
        assert_eq!(
            Backend::Readback.capabilities(),
            Capabilities {
                gpu_resident: false,
                requires_matching_adapter: false
            }
        );
        assert_eq!(
            [Backend::Layer, Backend::IoSurface, Backend::Readback].map(Backend::word),
            ["layer", "iosurface", "readback"]
        );
        // a frame of the current generation is never stale
        assert!(!info(4, 1, (1, 1)).is_stale(4));
        assert!(info(3, 1, (1, 1)).is_stale(4));
    }
}
