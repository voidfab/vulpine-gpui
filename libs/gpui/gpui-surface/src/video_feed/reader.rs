//! A clip file's video track decoded by AVFoundation's `AVAssetReader` into NV12 pixel buffers that GPUI's `surface()`
//! draws as they are (no copy, no upload: the renderer reads the buffer's IOSurface), on an [`Ahead`] thread. macOS,
//! feature `video-feed`.
//!
//! The output is asked for NV12 full range, IOSurface-backed and Metal-compatible; a track whose matrix turns
//! its pixels (a portrait phone clip, stored sideways) read through the asset's video composition so its frames come
//! upright at the turned size. Only the picture is read: the clip's sound is never opened. Why the reader and not
//! `AVPlayer`: nothing is routed to a sound device, the host paces the frames itself (nothing runs between them, nothing
//! while paused), and it needs no main-queue callbacks, so a headless test drives it as a window does. Decoding is still
//! VideoToolbox's, in hardware where the Mac has it.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderOutput, AVAssetReaderStatus, AVAssetReaderTrackOutput,
    AVAssetReaderVideoCompositionOutput, AVAssetTrack, AVMediaTypeVideo, AVURLAsset,
    AVVideoComposition,
};
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGAffineTransform,
};
use objc2_core_media::{kCMTimePositiveInfinity, CMTime, CMTimeRange};
use objc2_core_video::{
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVReturnSuccess, CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetPlaneCount, CVPixelBufferGetWidth,
    CVPixelBufferGetWidthOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSDictionary, NSString, NSURL};

use super::{Ahead, Decoder, Footage, Opener, Timed};

/// Frames decoded ahead of the one shown.
pub const AHEAD: usize = 3;

/// The one pixel format the renderer's `surface()` draws: NV12, full range (a luma plane and a half-size interleaved
/// chroma plane).
pub const NV12: u32 = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;

/// A retained pixel buffer that may cross threads, to be read: nothing safe writes one, so any number of holders may. CoreVideo's buffers are reference counted atomically and the
/// decoder never touches one after it hands it over.
#[derive(Clone)]
pub struct PixelBuffer(pub CFRetained<CVPixelBuffer>);

// SAFETY: see the type's doc: a CVPixelBuffer's retain and release are thread-safe, and each one is written only by
// the thread that made it, before it is shared.
unsafe impl Send for PixelBuffer {}

impl std::fmt::Debug for PixelBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PixelBuffer({}x{})", self.width(), self.height())
    }
}

impl PixelBuffer {
    pub fn width(&self) -> usize {
        CVPixelBufferGetWidth(&self.0)
    }

    pub fn height(&self) -> usize {
        CVPixelBufferGetHeight(&self.0)
    }

    /// Whether it is two-plane NV12 (the layout the renderer reads).
    pub fn is_nv12(&self) -> bool {
        CVPixelBufferGetPixelFormatType(&self.0) == NV12 && CVPixelBufferGetPlaneCount(&self.0) == 2
    }

    /// The buffer GPUI's `surface()` takes.
    pub fn retained(&self) -> CFRetained<CVPixelBuffer> {
        self.0.clone()
    }

    /// The picture as straight 8-bit RGBA, `width` x `height`, every `step`th pixel each way (1: all of them): a CPU
    /// copy for a host that reads its page's pixels back where a surface does not show (a still, a hand-over). Full
    /// range BT.601, the matrix the renderer's surface shader inverts. None when it is not NV12 or cannot be locked.
    pub fn to_rgba(&self, step: usize) -> Option<(Vec<u8>, usize, usize)> {
        if !self.is_nv12() {
            return None;
        }
        let step = step.max(1);
        let flags = CVPixelBufferLockFlags::ReadOnly;
        // SAFETY: the buffer is a live, retained CVPixelBuffer; it is unlocked below with the same flags.
        if unsafe { CVPixelBufferLockBaseAddress(&self.0, flags) } != kCVReturnSuccess {
            return None;
        }
        let plane = |i: usize| {
            (
                CVPixelBufferGetBaseAddressOfPlane(&self.0, i)
                    .cast::<u8>()
                    .cast_const(),
                CVPixelBufferGetBytesPerRowOfPlane(&self.0, i),
                CVPixelBufferGetWidthOfPlane(&self.0, i),
                CVPixelBufferGetHeightOfPlane(&self.0, i),
            )
        };
        let ((y, ys, yw, yh), (c, cs, cw, ch)) = (plane(0), plane(1));
        let out = (!y.is_null() && !c.is_null() && yw > 0 && yh > 0).then(|| {
            let (w, h) = (yw.div_ceil(step), yh.div_ceil(step));
            let mut rgba = vec![0u8; w * h * 4];
            for oy in 0..h {
                let sy = oy * step;
                for ox in 0..w {
                    let sx = ox * step;
                    let (cx, cy) = ((sx / 2).min(cw - 1), (sy / 2).min(ch - 1));
                    // SAFETY: the buffer is locked, so each plane holds `stride * height` bytes at its base; the indices
                    // stay inside the plane's samples (two bytes a chroma sample).
                    let (l, cb, cr) = unsafe {
                        (
                            f32::from(*y.add(sy * ys + sx)),
                            f32::from(*c.add(cy * cs + cx * 2)) - 128.0,
                            f32::from(*c.add(cy * cs + cx * 2 + 1)) - 128.0,
                        )
                    };
                    let q = |v: f32| v.round().clamp(0.0, 255.0) as u8;
                    let at = (oy * w + ox) * 4;
                    rgba[at] = q(l + 1.402 * cr);
                    rgba[at + 1] = q(l - 0.344_136 * cb - 0.714_136 * cr);
                    rgba[at + 2] = q(l + 1.772 * cb);
                    rgba[at + 3] = 255;
                }
            }
            (rgba, w, h)
        });
        // SAFETY: locked above with these flags.
        unsafe { CVPixelBufferUnlockBaseAddress(&self.0, flags) };
        out
    }
}

/// The source a feed plays a clip file through: an [`Ahead`] of [`AHEAD`] frames over the file's video track.
pub type FileFeed = Ahead<PixelBuffer>;

/// A clip file read from the top on its own thread (the file is opened on that thread).
pub fn open(path: impl Into<PathBuf>) -> FileFeed {
    let path: PathBuf = path.into();
    let open: Arc<Opener<PixelBuffer>> = Arc::new(move |from: f64| decoder(&path, from));
    Ahead::new(AHEAD, open)
}

/// The clip file's decoder from `from` seconds, for an opener that wraps it (the feed looks' `Looked`). Call it on
/// the thread that reads (it may block on the file).
pub fn decoder(path: &Path, from: f64) -> Result<Box<dyn Decoder<Picture = PixelBuffer>>, String> {
    let reader = autoreleasepool(|_| Reader::open(path, from))?;
    Ok(Box::new(reader) as Box<dyn Decoder<Picture = PixelBuffer>>)
}

/// The size `w` x `h` a track's pixels take once turned by its matrix's `(a, b, c, d)` (a quarter turn swaps the sides).
pub fn turned_size((a, b, c, d): (f64, f64, f64, f64), w: f64, h: f64) -> (usize, usize) {
    let tw = (a * w + c * h).abs();
    let th = (b * w + d * h).abs();
    (tw.round() as usize, th.round() as usize)
}

/// Whether a track's matrix turns or flips its pixels (a portrait phone clip's does); a translation alone does not.
fn turns(t: &CGAffineTransform) -> bool {
    let off = |v: f64, want: f64| (v - want).abs() > 1e-6;
    off(t.a, 1.0) || off(t.b, 0.0) || off(t.c, 0.0) || off(t.d, 1.0)
}

/// The attributes of an NV12 buffer the renderer reads without a copy (IOSurface-backed, Metal-compatible).
fn nv12_attributes() -> CFRetained<CFDictionary<CFString, CFType>> {
    let format = CFNumber::new_i32(NV12 as i32);
    let surface = CFDictionary::<CFString, CFType>::empty();
    let metal = CFBoolean::new(true);
    // SAFETY: CoreVideo's key constants are static CFStrings.
    let (k_format, k_surface, k_metal) = unsafe {
        (
            kCVPixelBufferPixelFormatTypeKey,
            kCVPixelBufferIOSurfacePropertiesKey,
            kCVPixelBufferMetalCompatibilityKey,
        )
    };
    let keys: [&CFString; 3] = [k_format, k_surface, k_metal];
    let values: [&CFType; 3] = [&format, &surface, metal];
    CFDictionary::from_slices(&keys, &values)
}

fn seconds(time: CMTime) -> Option<f64> {
    // SAFETY: CMTimeGetSeconds reads the struct it is passed.
    let s = unsafe { time.seconds() };
    s.is_finite().then_some(s)
}

fn said(error: Option<Retained<objc2_foundation::NSError>>) -> String {
    error
        .map(|e| e.localizedDescription().to_string())
        .unwrap_or_else(|| "no reason given".into())
}

/// An open `AVAssetReader` on one clip's video track.
struct Reader {
    reader: Retained<AVAssetReader>,
    output: Retained<AVAssetReaderOutput>,
    clip: Footage,
}

// SAFETY: a Reader is made on the reader thread and used only there (Ahead's opener runs on its thread); it is sent
// nowhere else.
unsafe impl Send for Reader {}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: the reader is live; canceling a reader that started or finished is always allowed.
        unsafe { self.reader.cancelReading() };
    }
}

impl Decoder for Reader {
    type Picture = PixelBuffer;

    fn clip(&self) -> Footage {
        self.clip
    }

    fn next(&mut self) -> Option<Result<Timed<PixelBuffer>, String>> {
        loop {
            // A pool per frame: the sample buffers AVFoundation autoreleases are freed as the thread goes.
            let next = autoreleasepool(|_| {
                // SAFETY: the output was added to the reader, which started reading.
                let sample = unsafe { self.output.copyNextSampleBuffer() }?;
                // SAFETY: the sample is a live CMSampleBuffer; a sample with no image (a marker) gives None.
                let image = unsafe { sample.image_buffer() };
                // SAFETY: as above.
                let pts = seconds(unsafe { sample.presentation_time_stamp() }).unwrap_or(0.0);
                Some(image.map(|image| Timed {
                    pts,
                    picture: PixelBuffer(image),
                }))
            });
            match next {
                Some(Some(frame)) => return Some(Ok(frame)),
                // a sample with no image: read on
                Some(None) => continue,
                None => {
                    // SAFETY: the reader is live.
                    let status = unsafe { self.reader.status() };
                    if status == AVAssetReaderStatus::Completed {
                        return None;
                    }
                    // SAFETY: as above.
                    let why = said(unsafe { self.reader.error() });
                    return Some(Err(format!("the video could not be decoded: {why}")));
                }
            }
        }
    }
}

impl Reader {
    /// The asset, its first video track and a reader started on it from `from` seconds.
    fn open(path: &Path, from: f64) -> Result<Reader, String> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // SAFETY: a file URL and no options.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        // SAFETY: the extern static is AVFoundation's constant.
        let video = unsafe { AVMediaTypeVideo }.ok_or("AVFoundation names no video type")?;
        // The reader's thread may block on the asset's loading; the asynchronous loader would only make it wait here.
        #[allow(deprecated)]
        // SAFETY: the asset is live; the media type is AVFoundation's constant.
        let tracks = unsafe { asset.tracksWithMediaType(video) };
        let track = tracks
            .firstObject()
            .ok_or("the file has no video this Mac can read")?;
        // SAFETY: the track is live.
        let (size, fps, transform) = unsafe {
            (
                track.naturalSize(),
                track.nominalFrameRate(),
                track.preferredTransform(),
            )
        };
        let turned = turns(&transform);
        let (width, height) = if turned {
            turned_size(
                (transform.a, transform.b, transform.c, transform.d),
                size.width,
                size.height,
            )
        } else {
            (
                size.width.round().max(0.0) as usize,
                size.height.round().max(0.0) as usize,
            )
        };
        #[allow(deprecated)]
        // SAFETY: the asset is live.
        let duration = seconds(unsafe { asset.duration() }).unwrap_or(0.0);
        let settings = nv12_attributes();
        let settings: *const CFDictionary<CFString, CFType> = &*settings;
        // SAFETY: a CFDictionary is toll-free bridged to NSDictionary; its keys are CFStrings (NSStrings) and its
        // values a CFNumber, a CFDictionary and a CFBoolean (NSNumber, NSDictionary, NSNumber), as the output settings
        // take. The dictionary outlives this borrow (`settings` above lives to the end of the function).
        let settings: &NSDictionary<NSString, AnyObject> = unsafe {
            &*settings
                .cast::<c_void>()
                .cast::<NSDictionary<NSString, AnyObject>>()
        };
        let output = output_for(&asset, &track, settings, turned);
        // SAFETY: the asset is live.
        let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(&asset) }
            .map_err(|e| format!("the video could not be opened: {}", said(Some(e))))?;
        if from > 0.0 {
            // SAFETY: CMTimeMakeWithSeconds and the infinite duration are plain values.
            let range = unsafe {
                CMTimeRange {
                    start: CMTime::with_seconds(from, 600),
                    duration: kCMTimePositiveInfinity,
                }
            };
            // SAFETY: the reader has not started.
            unsafe { reader.setTimeRange(range) };
        }
        // SAFETY: the reader has not started; the output is for its asset's track.
        unsafe {
            if !reader.canAddOutput(&output) {
                return Err("the video's track cannot be read".into());
            }
            reader.addOutput(&output);
            if !reader.startReading() {
                return Err(format!(
                    "the video could not be read: {}",
                    said(reader.error())
                ));
            }
        }
        let clip = Footage {
            width,
            height,
            fps: if fps.is_finite() && fps > 0.0 {
                fps
            } else {
                30.0
            },
            duration,
        };
        Ok(Reader {
            reader,
            output,
            clip,
        })
    }
}

/// The output the frames are read from: the track's own pixels as stored, or, when its matrix turns them (a portrait
/// clip is stored sideways), the asset's video composition, which draws each frame through the track's
/// `preferredTransform` at the turned size. Either way NV12, and only the picture.
fn output_for(
    asset: &AVURLAsset,
    track: &AVAssetTrack,
    settings: &NSDictionary<NSString, AnyObject>,
    turned: bool,
) -> Retained<AVAssetReaderOutput> {
    if !turned {
        // SAFETY: the track and the settings are live; the settings name a pixel format the reader decodes to.
        let output = unsafe {
            AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                track,
                Some(settings),
            )
        };
        // SAFETY: the output is live; the frames are only read.
        unsafe { output.setAlwaysCopiesSampleData(false) };
        return Retained::into_super(output);
    }
    // The reader's thread may block on the asset's loading, as `tracksWithMediaType` does.
    #[allow(deprecated)]
    // SAFETY: the asset is live and its tracks were read (loaded).
    let composition = unsafe { AVVideoComposition::videoCompositionWithPropertiesOfAsset(asset) };
    let tracks = NSArray::from_slice(&[track]);
    // SAFETY: the tracks are the asset's video tracks; the settings name a pixel format the compositor draws.
    let output = unsafe {
        AVAssetReaderVideoCompositionOutput::assetReaderVideoCompositionOutputWithVideoTracks_videoSettings(
            &tracks,
            Some(settings),
        )
    };
    // SAFETY: the output and the composition are live; the reader has not started.
    unsafe {
        output.setVideoComposition(Some(&composition));
        output.setAlwaysCopiesSampleData(false);
    }
    Retained::into_super(output)
}
