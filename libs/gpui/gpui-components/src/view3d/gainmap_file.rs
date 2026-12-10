//! Gain-map HDR photos from a file: the gain map an iPhone writes into its HEIC and JPEG photos (ImageIO's
//! `kCGImageAuxiliaryDataTypeHDRGainMap` auxiliary image), read beside the photo's SDR base into a [`GainMapped`] for
//! [`super::gainmap::GainMapScene`], so a real photo's light shows past UI white on an XDR panel and its SDR base on
//! any other screen.
//!
//! - **The rule** (Apple's HDR gain map, re-derived from Apple's documentation, "Applying Apple HDR effect to your
//!   photos"): the map is one 8-bit channel stored with the sRGB transfer; per pixel
//!   `hdr = sdr * (1 + (headroom - 1) * linear(map))`. The headroom is the map's XMP `HDRGainMap:HDRGainMapHeadroom`
//!   or, on older photos, two Apple maker-note values ([`apple_headroom`]). The ratio is re-stored as a log2 fraction
//!   of the headroom ([`log_store`]) so the kit's one gain-map decode ([`super::gainmap::GainParams`]) serves both, its
//!   weight rising with the screen's headroom up to the photo's.
//! - **Sizes.** The base is drawn into 8-bit sRGB at most [`SIDE_MAX`] on a side (a 48 MP photo becomes 2048 wide);
//!   the map (often a half or a quarter of the base) is resampled bilinearly to the same size.
//! - **The check** ([`decode_hdr`]): ImageIO's own HDR decode (macOS 15 and later) of the same file, which the tests
//!   hold the rebuilt picture to.
//!
//! ImageIO's keys are spelled as their string values (each constant's value is its own name, or the documented
//! dictionary key), so the kit links no symbol newer than the system it runs on.

use std::ffi::c_void;
use std::fmt;
use std::path::Path;

use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::data::CFData;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::geometry::{CGPoint, CGRect, CGSize};

use super::gainmap::{decode_srgb, GainMapped, GainParams, HdrImage};

/// The longest side a photo is drawn at.
pub const SIDE_MAX: u32 = 2048;

/// The most bytes a photo file may have.
pub const MAX_BYTES: u64 = 96 * 1024 * 1024;

/// `kCVPixelFormatType_OneComponent8` ('L008'), the map's format.
const L008: i64 = 0x4C30_3038;

/// `kCGBitmapFloatComponents`.
const FLOAT_COMPONENTS: u32 = 1 << 8;
/// `kCGImageAlphaPremultipliedLast`, `kCGBitmapByteOrder32Little`.
const PREMULTIPLIED_LAST: u32 = 1;
const BYTE_ORDER_32_LITTLE: u32 = 2 << 12;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageSourceCreateWithData(data: CFTypeRef, options: CFDictionaryRef) -> CFTypeRef;
    fn CGImageSourceGetCount(source: CFTypeRef) -> usize;
    fn CGImageSourceCreateImageAtIndex(
        source: CFTypeRef,
        index: usize,
        options: CFDictionaryRef,
    ) -> CFTypeRef;
    fn CGImageSourceCopyAuxiliaryDataInfoAtIndex(
        source: CFTypeRef,
        index: usize,
        kind: CFStringRef,
    ) -> CFDictionaryRef;
    fn CGImageSourceCopyPropertiesAtIndex(
        source: CFTypeRef,
        index: usize,
        options: CFDictionaryRef,
    ) -> CFDictionaryRef;
    fn CGImageMetadataCopyStringValueWithPath(
        metadata: CFTypeRef,
        parent: CFTypeRef,
        path: CFStringRef,
    ) -> CFStringRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    // host.rs declares the same symbol: the same signature, so the two never clash.
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut super::host::CGColorSpace;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: CFTypeRef,
        bitmap_info: u32,
    ) -> CFTypeRef;
    fn CGContextDrawImage(context: CFTypeRef, rect: CGRect, image: CFTypeRef);
    fn CGImageGetWidth(image: CFTypeRef) -> usize;
    fn CGImageGetHeight(image: CFTypeRef) -> usize;
}

/// Why a file gave no gain-mapped picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// ImageIO read no picture from it.
    NotAnImage,
    /// A picture with no HDR gain map (an ordinary SDR photo).
    NoGainMap,
    /// A gain map this reader does not take (its format, or a headroom at or under white).
    Unsupported(String),
    /// The file could not be read.
    Io(String),
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Why::NotAnImage => write!(f, "not a picture ImageIO reads"),
            Why::NoGainMap => write!(f, "an SDR picture: no HDR gain map"),
            Why::Unsupported(why) => write!(f, "a gain map this reader does not take: {why}"),
            Why::Io(why) => write!(f, "cannot read the file: {why}"),
        }
    }
}

impl std::error::Error for Why {}

/// Where a photo's headroom came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadroomFrom {
    /// The map's XMP `HDRGainMap:HDRGainMapHeadroom`.
    Xmp,
    /// Apple's maker notes 33 and 48 (photos before the XMP value).
    MakerNote,
}

/// A photo's base and gain map, ready for the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Photo {
    pub image: GainMapped,
    /// The photo's headroom: its brightest light, multiples of SDR white.
    pub headroom: f32,
    pub from: HeadroomFrom,
    /// The file's own size, px (the image may be drawn smaller).
    pub source_size: (u32, u32),
}

/// Apple's headroom from the maker-note values 33 and 48 (multiples of SDR white, at least 1).
pub fn apple_headroom(maker33: f32, maker48: f32) -> f32 {
    let stops = if maker33 < 1.0 {
        if maker48 <= 0.01 {
            -20.0 * maker48 + 1.8
        } else {
            -0.101 * maker48 + 1.601
        }
    } else if maker48 <= 0.01 {
        -70.0 * maker48 + 3.0
    } else {
        -0.303 * maker48 + 2.303
    };
    stops.max(0.0).exp2()
}

/// One stored map value (sRGB-encoded, 0..1) as the kit's log2 fraction of `headroom` (0..1).
pub fn log_store(stored: f32, headroom: f32) -> f32 {
    let lh = headroom.log2();
    if lh <= 0.0 {
        return 0.0;
    }
    let ratio = 1.0 + (headroom - 1.0) * decode_srgb(stored.clamp(0.0, 1.0));
    (ratio.log2() / lh).clamp(0.0, 1.0)
}

/// The size a `w` x `h` picture is drawn at: at most [`SIDE_MAX`] on a side, its aspect kept.
pub fn drawn_size(w: u32, h: u32) -> (u32, u32) {
    let side = w.max(h).max(1);
    if side <= SIDE_MAX {
        return (w.max(1), h.max(1));
    }
    let k = SIDE_MAX as f64 / side as f64;
    (
        ((w as f64 * k).round() as u32).max(1),
        ((h as f64 * k).round() as u32).max(1),
    )
}

/// A one-channel map `src` (`sw` x `sh`, `stride` bytes a row) resampled bilinearly to `w` x `h`. A map with no
/// pixels, or fewer bytes than its rows, gives no gain (zeros).
pub fn resample(src: &[u8], sw: u32, sh: u32, stride: usize, w: u32, h: u32) -> Vec<f32> {
    let mut out = Vec::with_capacity(w as usize * h as usize);
    if sw == 0
        || sh == 0
        || stride < sw as usize
        || stride
            .checked_mul(sh as usize)
            .is_none_or(|need| src.len() < need)
    {
        out.resize(w as usize * h as usize, 0.0);
        return out;
    }
    let at = |x: u32, y: u32| f32::from(src[y as usize * stride + x as usize]) / 255.0;
    for y in 0..h {
        let fy = ((y as f32 + 0.5) * sh as f32 / h as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let (y0, ty) = (fy.floor() as u32, fy.fract());
        let y1 = (y0 + 1).min(sh - 1);
        for x in 0..w {
            let fx = ((x as f32 + 0.5) * sw as f32 / w as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let (x0, tx) = (fx.floor() as u32, fx.fract());
            let x1 = (x0 + 1).min(sw - 1);
            let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
            let bottom = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
            out.push(top * (1.0 - ty) + bottom * ty);
        }
    }
    out
}

/// A CF object made by a Copy or Create call, released when dropped; `None` for a null.
fn owned(ptr: CFTypeRef) -> Option<CFType> {
    // SAFETY: a +1 reference from a Create or Copy call (or null, refused here).
    (!ptr.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(ptr) })
}

fn key(name: &'static str) -> CFString {
    CFString::from_static_string(name)
}

/// `dict[name]`, retained.
fn get(dict: &CFDictionary<CFType, CFType>, name: &'static str) -> Option<CFType> {
    dict.find(key(name).as_CFType()).map(|v| v.clone())
}

fn as_dict(value: &CFType) -> CFDictionary<CFType, CFType> {
    // SAFETY: the caller checked the value is a dictionary (its type id); get rule retains it.
    unsafe { CFDictionary::wrap_under_get_rule(value.as_CFTypeRef() as CFDictionaryRef) }
}

fn is_dict(value: &CFType) -> bool {
    value.type_of() == CFDictionary::<CFType, CFType>::type_id()
}

fn number(dict: &CFDictionary<CFType, CFType>, name: &'static str) -> Option<f64> {
    get(dict, name)?.downcast::<CFNumber>()?.to_f64()
}

/// An image source over `bytes`.
fn source(bytes: &[u8]) -> Result<CFType, Why> {
    let data = CFData::from_buffer(bytes);
    // SAFETY: a valid CFData; null options.
    let src = owned(unsafe { CGImageSourceCreateWithData(data.as_CFTypeRef(), std::ptr::null()) })
        .ok_or(Why::NotAnImage)?;
    // SAFETY: a live image source.
    if unsafe { CGImageSourceGetCount(src.as_CFTypeRef()) } == 0 {
        return Err(Why::NotAnImage);
    }
    Ok(src)
}

/// The first picture of `src`, decoded with `options`.
fn picture(src: &CFType, options: Option<&CFDictionary<CFType, CFType>>) -> Result<CFType, Why> {
    let opts = options.map_or(std::ptr::null(), |o| o.as_concrete_TypeRef());
    // SAFETY: a live image source; options a live dictionary or null.
    owned(unsafe { CGImageSourceCreateImageAtIndex(src.as_CFTypeRef(), 0, opts) })
        .ok_or(Why::NotAnImage)
}

fn image_size(image: &CFType) -> (u32, u32) {
    // SAFETY: a live CGImage.
    unsafe {
        (
            CGImageGetWidth(image.as_CFTypeRef()) as u32,
            CGImageGetHeight(image.as_CFTypeRef()) as u32,
        )
    }
}

/// `image` drawn at `w` x `h` into RGBA: 8-bit sRGB, or 32-bit float extended linear sRGB when `float`.
fn draw(image: &CFType, w: u32, h: u32, float: bool) -> Result<Vec<u8>, Why> {
    let (space, bpc, bpp, info) = if float {
        (
            "kCGColorSpaceExtendedLinearSRGB",
            32,
            16,
            PREMULTIPLIED_LAST | FLOAT_COMPONENTS | BYTE_ORDER_32_LITTLE,
        )
    } else {
        ("kCGColorSpaceSRGB", 8, 4, PREMULTIPLIED_LAST)
    };
    // SAFETY: the color space name is a valid CFString (CoreGraphics' constants' values are their names).
    let space = owned(unsafe {
        CGColorSpaceCreateWithName(key(space).as_concrete_TypeRef().cast()) as CFTypeRef
    })
    .ok_or_else(|| Why::Unsupported("no color space".into()))?;
    let row = w as usize * bpp;
    let mut pixels = vec![0u8; row * h as usize];
    // SAFETY: `pixels` holds `row * h` bytes and outlives the context, released at the end of this block.
    unsafe {
        let context = owned(CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            w as usize,
            h as usize,
            bpc,
            row,
            space.as_CFTypeRef(),
            info,
        ))
        .ok_or_else(|| Why::Unsupported("no bitmap context".into()))?;
        let rect = CGRect::new(
            &CGPoint::new(0.0, 0.0),
            &CGSize::new(f64::from(w), f64::from(h)),
        );
        CGContextDrawImage(context.as_CFTypeRef(), rect, image.as_CFTypeRef());
    }
    Ok(pixels)
}

/// The photo's headroom: the map's XMP value, else Apple's maker notes.
fn headroom(src: &CFType, aux: &CFDictionary<CFType, CFType>) -> Option<(f32, HeadroomFrom)> {
    if let Some(meta) = get(aux, "kCGImageAuxiliaryDataInfoMetadata") {
        let path = key("HDRGainMap:HDRGainMapHeadroom");
        // SAFETY: a live CGImageMetadata; the result is +1 or null.
        let value = owned(unsafe {
            CGImageMetadataCopyStringValueWithPath(
                meta.as_CFTypeRef(),
                std::ptr::null(),
                path.as_concrete_TypeRef(),
            ) as CFTypeRef
        });
        let parsed = value
            .and_then(|v| v.downcast::<CFString>())
            .and_then(|s| s.to_string().trim().parse::<f32>().ok());
        if let Some(h) = parsed.filter(|h| h.is_finite()) {
            return Some((h, HeadroomFrom::Xmp));
        }
    }
    // SAFETY: a live image source; the result is +1 or null.
    let props = owned(unsafe {
        CGImageSourceCopyPropertiesAtIndex(src.as_CFTypeRef(), 0, std::ptr::null()) as CFTypeRef
    })?;
    let props = as_dict(&props);
    let maker = get(&props, "{MakerApple}").filter(is_dict)?;
    let maker = as_dict(&maker);
    let (m33, m48) = (number(&maker, "33")?, number(&maker, "48")?);
    Some((
        apple_headroom(m33 as f32, m48 as f32),
        HeadroomFrom::MakerNote,
    ))
}

/// The photo in `bytes` with its Apple HDR gain map, for the gain-map scene.
pub fn read(bytes: &[u8]) -> Result<Photo, Why> {
    let src = source(bytes)?;
    let kind = key("kCGImageAuxiliaryDataTypeHDRGainMap");
    // SAFETY: a live image source; the result is +1 or null.
    let aux = owned(unsafe {
        CGImageSourceCopyAuxiliaryDataInfoAtIndex(src.as_CFTypeRef(), 0, kind.as_concrete_TypeRef())
            as CFTypeRef
    })
    .ok_or(Why::NoGainMap)?;
    let aux = as_dict(&aux);
    let (headroom, from) = headroom(&src, &aux)
        .ok_or_else(|| Why::Unsupported("no headroom in its metadata".into()))?;
    if headroom <= 1.0 + 1e-3 {
        return Err(Why::Unsupported(format!(
            "headroom {headroom}: nothing past white"
        )));
    }
    let desc = get(&aux, "kCGImageAuxiliaryDataInfoDataDescription")
        .filter(is_dict)
        .ok_or_else(|| Why::Unsupported("no map description".into()))?;
    let desc = as_dict(&desc);
    let field = |name| number(&desc, name).map(|v| v as i64);
    let (Some(mw), Some(mh), Some(stride), Some(format)) = (
        field("Width"),
        field("Height"),
        field("BytesPerRow"),
        field("PixelFormat"),
    ) else {
        return Err(Why::Unsupported("an incomplete map description".into()));
    };
    if format != L008 {
        return Err(Why::Unsupported(format!("map pixel format {format:#x}")));
    }
    let data = get(&aux, "kCGImageAuxiliaryDataInfoData")
        .and_then(|d| d.downcast::<CFData>())
        .ok_or_else(|| Why::Unsupported("no map data".into()))?;
    let (mw, mh, stride) = (mw.max(0) as u32, mh.max(0) as u32, stride.max(0) as usize);
    if mw == 0
        || mh == 0
        || stride < mw as usize
        || stride
            .checked_mul(mh as usize)
            .is_none_or(|need| data.bytes().len() < need)
    {
        return Err(Why::Unsupported(
            "a map smaller than its description".into(),
        ));
    }
    let base = picture(&src, None)?;
    let source_size = image_size(&base);
    let (w, h) = drawn_size(source_size.0, source_size.1);
    let rgba = draw(&base, w, h, false)?;
    let map = resample(data.bytes(), mw, mh, stride, w, h);
    let mut gain = Vec::with_capacity(rgba.len());
    for v in map {
        let s = (log_store(v, headroom) * 255.0).round() as u8;
        gain.extend_from_slice(&[s, s, s, 255]);
    }
    let lh = headroom.log2();
    Ok(Photo {
        image: GainMapped {
            width: w,
            height: h,
            base: rgba,
            gain,
            meta: GainParams {
                min_log2: 0.0,
                max_log2: lh,
                gamma: 1.0,
                offset_sdr: 0.0,
                offset_hdr: 0.0,
                capacity_min: 0.0,
                capacity_max: lh,
            },
        },
        headroom,
        from,
        source_size,
    })
}

/// The photo at `path` ([`read`]); at most [`MAX_BYTES`].
pub fn read_path(path: &Path) -> Result<Photo, Why> {
    let size = std::fs::metadata(path)
        .map_err(|e| Why::Io(e.to_string()))?
        .len();
    if size > MAX_BYTES {
        return Err(Why::Io(format!("{size} bytes, over {MAX_BYTES}")));
    }
    read(&std::fs::read(path).map_err(|e| Why::Io(e.to_string()))?)
}

/// ImageIO's own HDR decode of `bytes` (macOS 15 and later), as linear light at the drawn size: the picture
/// [`read`]'s rebuild is held to. On an older system, or for a file with no HDR, the SDR picture.
pub fn decode_hdr(bytes: &[u8]) -> Result<HdrImage, Why> {
    let src = source(bytes)?;
    let options = CFDictionary::from_CFType_pairs(&[(
        key("kCGImageSourceDecodeRequest").as_CFType(),
        key("kCGImageSourceDecodeToHDR").as_CFType(),
    )]);
    let image = picture(&src, Some(&options))?;
    let (sw, sh) = image_size(&image);
    let (w, h) = drawn_size(sw, sh);
    let floats = draw(&image, w, h, true)?;
    let (pixels, _) = floats.as_chunks::<16>();
    let rgb = pixels
        .iter()
        .map(|p| {
            std::array::from_fn(|c| {
                f32::from_le_bytes([p[c * 4], p[c * 4 + 1], p[c * 4 + 2], p[c * 4 + 3]])
            })
        })
        .collect();
    Ok(HdrImage {
        width: w,
        height: h,
        rgb,
    })
}

#[cfg(test)]
#[path = "gainmap_file_tests.rs"]
mod tests;
