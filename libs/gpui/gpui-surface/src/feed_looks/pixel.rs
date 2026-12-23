//! The feed looks on the AVFoundation reader's NV12 pixel buffers (macOS, feature `video-feed`): [`open`] reads a clip
//! file on its own thread and draws each frame in the look a [`LookSwitch`] names into a buffer from a CoreVideo pool
//! (IOSurface-backed NV12, the layout GPUI's `surface()` draws with no copy), so a window shows a looked frame exactly
//! as it shows a decoded one. With plain picked a frame passes through unread and no buffer is taken.

use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::Arc;

use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_video::{
    kCVPixelBufferHeightKey, kCVPixelBufferIOSurfacePropertiesKey,
    kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    kCVReturnSuccess, CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeightOfPlane,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferPool,
    CVPixelBufferUnlockBaseAddress,
};

use super::{BlankPlanes, Developed, LookSet, LookSwitch, Looked, Planes, Yuv, YuvMut};
use crate::video_feed::reader::{self, PixelBuffer, NV12};
use crate::video_feed::{Ahead, Decoder, Opener};

/// A CoreVideo pool of NV12 buffers of one size, made at the first frame a look draws (and again if the size
/// changes). A buffer goes back to the pool when its last holder (the window's renderer) lets it go.
#[derive(Default)]
pub struct PixelPool {
    pool: Option<(CFRetained<CVPixelBufferPool>, usize, usize)>,
}

// SAFETY: CoreVideo's pools are thread-safe (they serve decoders on their own threads); this one is used by the reader
// thread that owns it.
unsafe impl Send for PixelPool {}

/// A pool's buffer while a look draws into it. Only [`PixelPool`] makes one, it is not `Clone` and its buffer is
/// private, so it is the buffer's one holder until [`BlankPlanes::done`] hands it over as a [`PixelBuffer`], which
/// nothing safe can write.
pub struct BlankBuffer(PixelBuffer);

impl PixelPool {
    fn take(&mut self, width: usize, height: usize) -> Option<BlankBuffer> {
        if !matches!(&self.pool, Some((_, w, h)) if (*w, *h) == (width, height)) {
            self.pool = None;
            let attributes = pool_attributes(width, height);
            let mut raw: *mut CVPixelBufferPool = std::ptr::null_mut();
            // SAFETY: the attributes are a dictionary of CoreVideo's CFString keys and CF values, as the pool takes;
            // `raw` is a valid out pointer.
            let made = unsafe {
                CVPixelBufferPool::create(
                    None,
                    None,
                    Some(attributes.as_opaque()),
                    NonNull::from(&mut raw),
                )
            };
            if made != kCVReturnSuccess {
                return None;
            }
            // SAFETY: a successful create hands back a pool we own (+1).
            let pool = unsafe { CFRetained::from_raw(NonNull::new(raw)?) };
            self.pool = Some((pool, width, height));
        }
        let (pool, _, _) = self.pool.as_ref()?;
        let mut raw: *mut CVPixelBuffer = std::ptr::null_mut();
        // SAFETY: the pool is live; `raw` is a valid out pointer.
        let made =
            unsafe { CVPixelBufferPool::create_pixel_buffer(None, pool, NonNull::from(&mut raw)) };
        if made != kCVReturnSuccess {
            return None;
        }
        // SAFETY: a successful create hands back a buffer we own (+1).
        Some(BlankBuffer(PixelBuffer(unsafe {
            CFRetained::from_raw(NonNull::new(raw)?)
        })))
    }
}

/// The attributes of the pool's buffers: NV12 full range, `width` x `height`, IOSurface-backed, Metal-compatible.
fn pool_attributes(width: usize, height: usize) -> CFRetained<CFDictionary<CFString, CFType>> {
    let format = CFNumber::new_i32(NV12 as i32);
    let w = CFNumber::new_i32(i32::try_from(width).unwrap_or(i32::MAX));
    let h = CFNumber::new_i32(i32::try_from(height).unwrap_or(i32::MAX));
    let surface = CFDictionary::<CFString, CFType>::empty();
    let metal = CFBoolean::new(true);
    // SAFETY: CoreVideo's key constants are static CFStrings.
    let keys: [&CFString; 5] = unsafe {
        [
            kCVPixelBufferPixelFormatTypeKey,
            kCVPixelBufferWidthKey,
            kCVPixelBufferHeightKey,
            kCVPixelBufferIOSurfacePropertiesKey,
            kCVPixelBufferMetalCompatibilityKey,
        ]
    };
    let values: [&CFType; 5] = [&format, &w, &h, &surface, metal];
    CFDictionary::from_slices(&keys, &values)
}

/// One locked buffer's two planes: base, bytes a row and rows, for luma then chroma.
struct Locked {
    y: *mut u8,
    y_stride: usize,
    y_rows: usize,
    uv: *mut u8,
    uv_stride: usize,
    uv_rows: usize,
}

/// Lends `buffer`'s two planes, locked with `flags`, to `f` (None: it is not NV12 or could not be locked).
fn with_planes<R>(
    buffer: &PixelBuffer,
    flags: CVPixelBufferLockFlags,
    f: impl FnOnce(&Locked) -> R,
) -> Option<R> {
    if !buffer.is_nv12() {
        return None;
    }
    let b: &CVPixelBuffer = &buffer.0;
    // SAFETY: the buffer is live and retained; it is unlocked below with the same flags.
    if unsafe { CVPixelBufferLockBaseAddress(b, flags) } != kCVReturnSuccess {
        return None;
    }
    let plane = |i: usize| {
        (
            CVPixelBufferGetBaseAddressOfPlane(b, i).cast::<u8>(),
            CVPixelBufferGetBytesPerRowOfPlane(b, i),
            CVPixelBufferGetHeightOfPlane(b, i),
        )
    };
    let ((y, y_stride, y_rows), (uv, uv_stride, uv_rows)) = (plane(0), plane(1));
    let out = (!y.is_null() && !uv.is_null()).then(|| {
        f(&Locked {
            y,
            y_stride,
            y_rows,
            uv,
            uv_stride,
            uv_rows,
        })
    });
    // SAFETY: locked above with these flags.
    unsafe { CVPixelBufferUnlockBaseAddress(b, flags) };
    out
}

impl Planes for PixelBuffer {
    type Pool = PixelPool;
    type Blank = BlankBuffer;

    fn size(&self) -> (usize, usize) {
        (self.width(), self.height())
    }

    fn read<R>(&self, f: impl FnOnce(&Yuv<'_>) -> R) -> Option<R> {
        let (width, height) = self.size();
        with_planes(self, CVPixelBufferLockFlags::ReadOnly, |p| {
            // SAFETY: the buffer is locked, so each plane holds `stride * rows` bytes at its base; they are only read
            // while the lock holds (the borrow ends with `f`), and nothing safe writes a finished buffer (only a
            // `BlankBuffer`, which has no other holder, is written).
            let (y, uv) = unsafe {
                (
                    std::slice::from_raw_parts(p.y.cast_const(), p.y_stride * p.y_rows),
                    std::slice::from_raw_parts(p.uv.cast_const(), p.uv_stride * p.uv_rows),
                )
            };
            f(&Yuv {
                width,
                height,
                y,
                y_stride: p.y_stride,
                uv,
                uv_stride: p.uv_stride,
            })
        })
    }

    fn blank(pool: &mut PixelPool, width: usize, height: usize) -> Option<BlankBuffer> {
        pool.take(width, height)
    }
}

impl BlankPlanes for BlankBuffer {
    type Frame = PixelBuffer;

    fn write<R>(&mut self, f: impl FnOnce(&mut YuvMut<'_>) -> R) -> Option<R> {
        let (width, height) = self.0.size();
        with_planes(&self.0, CVPixelBufferLockFlags(0), |p| {
            // SAFETY: the buffer is locked for writing, and `&mut self` is the only way to it: a pool makes each blank
            // from a buffer nobody holds and its buffer never leaves it before `done` takes it; each plane holds
            // `stride * rows` bytes at its base, and the two planes do not overlap.
            let (y, uv) = unsafe {
                (
                    std::slice::from_raw_parts_mut(p.y, p.y_stride * p.y_rows),
                    std::slice::from_raw_parts_mut(p.uv, p.uv_stride * p.uv_rows),
                )
            };
            f(&mut YuvMut {
                width,
                height,
                y,
                y_stride: p.y_stride,
                uv,
                uv_stride: p.uv_stride,
            })
        })
    }

    fn done(self) -> PixelBuffer {
        self.0
    }
}

/// The source a looked feed plays a clip through: an [`Ahead`] of looked frames.
pub type LookedFeed = Ahead<Developed<PixelBuffer>>;

/// A clip file read from the top on its own thread, each frame drawn in `switch`'s look with `looks` (the grain
/// seeded by `seed`).
pub fn open(path: impl Into<PathBuf>, looks: LookSet, switch: LookSwitch, seed: u64) -> LookedFeed {
    let path: PathBuf = path.into();
    let open: Arc<Opener<Developed<PixelBuffer>>> = Arc::new(
        move |from: f64| -> Result<Box<dyn Decoder<Picture = Developed<PixelBuffer>>>, String> {
            let inner = reader::decoder(&path, from)?;
            let looked = Looked::new(
                inner,
                looks.clone(),
                switch.clone(),
                seed,
                PixelPool::default(),
            );
            Ok(Box::new(looked) as Box<dyn Decoder<Picture = Developed<PixelBuffer>>>)
        },
    );
    Ahead::new(reader::AHEAD, open)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Probe::<T>::CLONE` is the inherent `true` where `T: Clone`, else the trait's `false`.
    struct Probe<T>(std::marker::PhantomData<T>);
    trait NotClone {
        const CLONE: bool = false;
    }
    impl<T> NotClone for Probe<T> {}
    impl<T: Clone> Probe<T> {
        const CLONE: bool = true;
    }

    /// What `write`'s SAFETY note rests on: a frame being drawn has one holder. A finished one may have many.
    const _: () = assert!(!Probe::<BlankBuffer>::CLONE && Probe::<PixelBuffer>::CLONE);

    #[test]
    fn a_blank_is_the_very_buffer_it_becomes() {
        let mut pool = PixelPool::default();
        let mut blank = PixelBuffer::blank(&mut pool, 64, 36).expect("a blank");
        let base = blank
            .write(|dst| {
                dst.y.fill(200);
                dst.uv.fill(128);
                dst.y.as_ptr() as usize
            })
            .expect("written");
        let frame = blank.done();
        let shared = frame.clone();
        let read = |b: &PixelBuffer| b.read(|src| (src.y.as_ptr() as usize, src.luma(63, 35)));
        assert_eq!(read(&frame), Some((base, 200)), "no copy");
        assert_eq!(read(&shared), Some((base, 200)));
        // a buffer still held is never handed out again to be drawn into
        let mut next = PixelBuffer::blank(&mut pool, 64, 36).expect("a second");
        let other = next.write(|dst| dst.y.as_ptr() as usize).expect("written");
        assert_ne!(other, base);
    }
}
