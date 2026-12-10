//! Bounded native window access: the surface refresh-rate query, and (feature `native-view`) the native content views.

use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

// PDFView, AVPlayerView and QLPreviewView on a GPUI element's bounds.
#[cfg(feature = "native-view")]
pub mod native_view;

pub fn ns_window(window: &gpui::Window) -> Option<Retained<NSWindow>> {
    let view = gpui_view(window)?;
    // SAFETY: GPUI hands out its live content view; it outlives this call,
    // which runs on the main thread.
    let view: &NSView = unsafe { view.cast::<NSView>().as_ref() };
    view.window()
}

/// GPUI's own view in `window` (the one that takes the keyboard), retained.
#[cfg(feature = "native-view")]
pub fn ns_view(window: &gpui::Window) -> Option<Retained<objc2::runtime::AnyObject>> {
    let view = gpui_view(window)?;
    // SAFETY: a live NSView on the main thread, retained for the caller.
    unsafe { Retained::retain(view.as_ptr().cast::<objc2::runtime::AnyObject>()) }
}

fn gpui_view(window: &gpui::Window) -> Option<std::ptr::NonNull<std::ffi::c_void>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    Some(appkit.ns_view)
}
