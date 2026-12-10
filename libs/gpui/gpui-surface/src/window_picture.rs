//! A window's picture of itself: the window server's composition of ONE window, asked for by its number
//! (`CGWindowListCreateImage` with that window alone), written to a PNG and handed back as RGBA bytes, at the display's
//! pixels or at its points. A process reads its own windows this way without the Screen Recording grant
//! `screencapture -l` needs, and never the screen. CoreGraphics, ImageIO and CoreFoundation are system frameworks: no
//! crate. It ships (a window's `--capture-at`), so it lives in the engine and not in the dev-only capture kit
//! (libs/gpui/gpui-gate), whose films are drawn headless.

use std::ffi::{c_char, c_void, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

#[repr(C)]
#[derive(Clone, Copy)]
struct CgPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CgSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CgRect {
    origin: CgPoint,
    size: CgSize,
}

type Ref = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: Ref);
    fn CFURLCreateFromFileSystemRepresentation(
        alloc: Ref,
        buffer: *const u8,
        len: isize,
        is_directory: bool,
    ) -> Ref;
    fn CFStringCreateWithCString(alloc: Ref, text: *const c_char, encoding: u32) -> Ref;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(image: Ref) -> usize;
    fn CGImageGetHeight(image: Ref) -> usize;
    fn CGImageRelease(image: Ref);
    fn CGColorSpaceCreateDeviceRGB() -> Ref;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: Ref,
        bitmap_info: u32,
    ) -> Ref;
    fn CGContextDrawImage(context: Ref, rect: CgRect, image: Ref);
    fn CGContextRelease(context: Ref);
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageDestinationCreateWithURL(url: Ref, kind: Ref, count: usize, options: Ref) -> Ref;
    fn CGImageDestinationAddImage(dest: Ref, image: Ref, properties: Ref);
    fn CGImageDestinationFinalize(dest: Ref) -> bool;
}

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// `RTLD_DEFAULT` on Apple platforms.
const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
/// `kCGWindowListOptionIncludingWindow`.
const INCLUDING_WINDOW: u32 = 1 << 3;
/// `kCGWindowImageBoundsIgnoreFraming`, `kCGWindowImageBestResolution`, `kCGWindowImageNominalResolution`.
const IGNORE_FRAMING: u32 = 1 << 0;
const BEST_RESOLUTION: u32 = 1 << 3;
const NOMINAL_RESOLUTION: u32 = 1 << 4;
/// `kCGImageAlphaPremultipliedLast` (RGBA bytes).
const RGBA_PREMULTIPLIED: u32 = 1;
const UTF8: u32 = 0x0800_0100;

/// `CGWindowListCreateImage` is obsoleted in the SDK's headers but still served by CoreGraphics: looked up, not linked.
type CreateImage = unsafe extern "C" fn(CgRect, u32, u32, u32) -> Ref;

fn create_image() -> Option<CreateImage> {
    let name = CString::new("CGWindowListCreateImage").ok()?;
    // SAFETY: a lookup by name in the process's loaded images; the symbol's C signature is CoreGraphics'.
    let f = unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) };
    (!f.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, CreateImage>(f) })
}

/// Which pixels the window server composes the picture at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureScale {
    /// The display's pixels (2 to a point on a Retina display).
    Best,
    /// The window's points.
    Nominal,
}

impl PictureScale {
    /// The `CGWindowImageOption` bit that asks for this scale.
    pub const fn option_bits(self) -> u32 {
        match self {
            PictureScale::Best => BEST_RESOLUTION,
            PictureScale::Nominal => NOMINAL_RESOLUTION,
        }
    }
}

/// A picture as written: its size in pixels and its RGBA bytes (premultiplied), top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowPicture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// The window `number` as the window server composes it at `scale`, written to `path` as a PNG; its pixels.
pub fn window_picture(
    number: u32,
    scale: PictureScale,
    path: &Path,
) -> Result<WindowPicture, String> {
    let create = create_image().ok_or("CGWindowListCreateImage is not served")?;
    let null = CgRect {
        origin: CgPoint {
            x: f64::INFINITY,
            y: f64::INFINITY,
        },
        size: CgSize {
            width: 0.0,
            height: 0.0,
        },
    };
    // SAFETY: CoreGraphics, ImageIO and CoreFoundation calls on objects this function creates and releases; the
    // bitmap context draws into `rgba`, which outlives it.
    unsafe {
        let image = create(
            null,
            INCLUDING_WINDOW,
            number,
            IGNORE_FRAMING | scale.option_bits(),
        );
        if image.is_null() {
            return Err(format!("window {number}: no picture"));
        }
        let (w, h) = (CGImageGetWidth(image), CGImageGetHeight(image));
        let mut rgba = vec![0u8; w * h * 4];
        let space = CGColorSpaceCreateDeviceRGB();
        let context = CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            space,
            RGBA_PREMULTIPLIED,
        );
        if !context.is_null() {
            let all = CgRect {
                origin: CgPoint { x: 0.0, y: 0.0 },
                size: CgSize {
                    width: w as f64,
                    height: h as f64,
                },
            };
            CGContextDrawImage(context, all, image);
            CGContextRelease(context);
        }
        // CFRelease, not CGColorSpaceRelease: surface3d/host.rs declares that one with its own pointer type, and two
        // declarations of one symbol clash in a build with both (clashing_extern_declarations). CFRelease of NULL
        // crashes where CGColorSpaceRelease ignores it, hence the check.
        if !space.is_null() {
            CFRelease(space);
        }
        let bytes = path.as_os_str().as_bytes();
        let url = CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            false,
        );
        let kind = CFStringCreateWithCString(std::ptr::null(), c"public.png".as_ptr(), UTF8);
        let dest = CGImageDestinationCreateWithURL(url, kind, 1, std::ptr::null());
        let written = !dest.is_null() && {
            CGImageDestinationAddImage(dest, image, std::ptr::null());
            CGImageDestinationFinalize(dest)
        };
        for r in [dest, kind, url] {
            if !r.is_null() {
                CFRelease(r);
            }
        }
        CGImageRelease(image);
        if context.is_null() {
            return Err("no bitmap context".into());
        }
        if !written {
            return Err(format!("{}: not written", path.display()));
        }
        Ok(WindowPicture {
            width: w,
            height: h,
            rgba,
        })
    }
}

#[cfg(test)]
#[path = "window_picture_tests.rs"]
mod tests;
