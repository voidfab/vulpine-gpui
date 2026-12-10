//! The display-link fault injector. The platform starts a window's frames one of two ways: on macOS 14 and later a
//! `CAMetalDisplayLink` on the window's layer (gpui_apple's `MetalFrameSource::new`, every window since the gpui-fast
//! 0.1.17 rebase), before that, and while a window holds native views, the shared `CVDisplayLink` (`display_link.rs`,
//! `sys::DisplayLinkRef::start`). The patch's start, retry and session restart are the same code for both
//! (`MacWindowState::start_display_link`), so the injector sits under both (on the rebased fork a 0.1.12-era injector
//! under CoreVideo alone saw 0 calls):
//!
//! * CoreVideo: this binary defines `CVDisplayLinkStart`, so the linker binds the platform's call to it instead of
//!   CoreVideo's export (zeron's frame_source_recovery test does the same). Refused: `kCVReturnError`; a dud: 0
//!   without starting.
//! * Metal: this binary defines `objc_getClass`, so objc2's `AnyClass::get` (the `MetalFrameSource::is_available`
//!   check each Metal start makes) comes here. Refused: no `CAMetalDisplayLink` class, so the start finds no link
//!   and the platform retries it as it does a refused CoreVideo start. `install_metal` (the fault children) replaces
//!   `-[CAMetalDisplayLink addToRunLoop:forMode:]`; a dud: the link is made and handed to the window but never added
//!   to a run loop, so it delivers nothing (a link stopped behind the window's back).
//!
//! Unarmed, both forward to the system's own functions; armed, they refuse the next starts (`REFUSE`) or make the
//! next one a dud (`DUD`). Each start is counted, so a run in which neither hook was reached shows 0 calls and is
//! BLOCKED, not passed.

use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Starts still to refuse with `kCVReturnError`.
pub static REFUSE: AtomicU32 = AtomicU32::new(0);
/// Starts still to answer 0 without starting the link.
pub static DUD: AtomicU32 = AtomicU32::new(0);
pub static CALLS: AtomicU64 = AtomicU64::new(0);
pub static REFUSED: AtomicU64 = AtomicU64::new(0);
pub static DUDS: AtomicU64 = AtomicU64::new(0);
static REAL: AtomicUsize = AtomicUsize::new(0);
static REAL_GET_CLASS: AtomicUsize = AtomicUsize::new(0);
static REAL_ADD_TO_RUN_LOOP: AtomicUsize = AtomicUsize::new(0);
/// Every call in order: milliseconds since the first and what it answered ("refused", "dud", "started" or a
/// CoreVideo error code), for the fault rows' receipts.
pub static LOG: std::sync::Mutex<Vec<(f64, String)>> = std::sync::Mutex::new(Vec::new());
static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Milliseconds since the first call (the fault rows line their notifies up on this clock).
pub fn now_ms() -> f64 {
    (T0.get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
        * 10_000.0)
        .round()
        / 10.0
}

fn log(what: String) {
    let at = now_ms();
    if let Ok(mut log) = LOG.lock() {
        log.push((at, what));
    }
}

/// `kCVReturnError`.
const REFUSAL: i32 = -6660;
/// `RTLD_NEXT`: the next image after this one that defines the symbol (CoreVideo).
const RTLD_NEXT: *mut c_void = -1isize as *mut c_void;

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn class_getInstanceMethod(class: *mut c_void, selector: *const c_void) -> *mut c_void;
    fn method_getImplementation(method: *mut c_void) -> *mut c_void;
    fn method_getTypeEncoding(method: *mut c_void) -> *const c_char;
    fn class_replaceMethod(
        class: *mut c_void,
        selector: *const c_void,
        imp: *mut c_void,
        types: *const c_char,
    ) -> *mut c_void;
}

fn take(left: &AtomicU32) -> bool {
    left.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
        .is_ok()
}

#[allow(non_snake_case)]
#[unsafe(no_mangle)]
extern "C" fn CVDisplayLinkStart(link: *mut c_void) -> i32 {
    CALLS.fetch_add(1, Ordering::Relaxed);
    if take(&REFUSE) {
        REFUSED.fetch_add(1, Ordering::Relaxed);
        log("refused".into());
        return REFUSAL;
    }
    if take(&DUD) {
        DUDS.fetch_add(1, Ordering::Relaxed);
        log("dud".into());
        return 0;
    }
    let mut real = REAL.load(Ordering::Acquire);
    if real == 0 {
        // SAFETY: a symbol lookup with a NUL-terminated name.
        real = unsafe { dlsym(RTLD_NEXT, c"CVDisplayLinkStart".as_ptr()) } as usize;
        REAL.store(real, Ordering::Release);
    }
    if real == 0 {
        return REFUSAL;
    }
    // SAFETY: CoreVideo's CVDisplayLinkStart has this signature (a CVDisplayLinkRef in, a CVReturn out).
    let real: extern "C" fn(*mut c_void) -> i32 = unsafe { std::mem::transmute(real) };
    let code = real(link);
    log(if code == 0 {
        "started".into()
    } else {
        format!("CoreVideo {code}")
    });
    code
}

/// The Metal start's class check. Armed with `REFUSE`, a lookup of `CAMetalDisplayLink` finds nothing; every
/// other lookup goes to the runtime's own `objc_getClass`.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
extern "C" fn objc_getClass(name: *const c_char) -> *mut c_void {
    // SAFETY: the runtime's contract: `name` is a NUL-terminated class name.
    if !name.is_null()
        && unsafe { std::ffi::CStr::from_ptr(name) } == c"CAMetalDisplayLink"
        && take(&REFUSE)
    {
        CALLS.fetch_add(1, Ordering::Relaxed);
        REFUSED.fetch_add(1, Ordering::Relaxed);
        log("refused (Metal)".into());
        return std::ptr::null_mut();
    }
    let mut real = REAL_GET_CLASS.load(Ordering::Acquire);
    if real == 0 {
        // SAFETY: a symbol lookup with a NUL-terminated name.
        real = unsafe { dlsym(RTLD_NEXT, c"objc_getClass".as_ptr()) } as usize;
        REAL_GET_CLASS.store(real, Ordering::Release);
    }
    if real == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: the runtime's objc_getClass has this signature (a class name in, a class or nil out).
    let real: extern "C" fn(*const c_char) -> *mut c_void = unsafe { std::mem::transmute(real) };
    real(name)
}

/// `-[CAMetalDisplayLink addToRunLoop:forMode:]` once `install_metal` ran: each Metal start that found its
/// link ends here. Armed with `DUD`, the link is never added (it delivers no update); otherwise the original.
extern "C" fn add_to_run_loop(
    link: *mut c_void,
    selector: *const c_void,
    run_loop: *mut c_void,
    mode: *mut c_void,
) {
    CALLS.fetch_add(1, Ordering::Relaxed);
    if take(&DUD) {
        DUDS.fetch_add(1, Ordering::Relaxed);
        log("dud (Metal)".into());
        return;
    }
    let real = REAL_ADD_TO_RUN_LOOP.load(Ordering::Acquire);
    if real == 0 {
        log("no original addToRunLoop:forMode:".into());
        return;
    }
    // SAFETY: the method's original implementation: (self, _cmd, an NSRunLoop, an NSRunLoopMode), no result.
    let real: extern "C" fn(*mut c_void, *const c_void, *mut c_void, *mut c_void) =
        unsafe { std::mem::transmute(real) };
    real(link, selector, run_loop, mode);
    log("started (Metal)".into());
}

/// Puts `add_to_run_loop` under every `CAMetalDisplayLink` this process adds to a run loop (the fault children
/// call it before their window opens). A system without the class starts through `CVDisplayLinkStart` alone.
pub fn install_metal() {
    // SAFETY: Objective-C runtime calls with NUL-terminated names on a class and method that exist (each null
    // checked); the replacement has the replaced method's signature and type encoding.
    unsafe {
        let class = objc_getClass(c"CAMetalDisplayLink".as_ptr());
        if class.is_null() {
            return;
        }
        let selector = sel_registerName(c"addToRunLoop:forMode:".as_ptr());
        let method = class_getInstanceMethod(class, selector);
        if method.is_null() {
            return;
        }
        REAL_ADD_TO_RUN_LOOP.store(method_getImplementation(method) as usize, Ordering::Release);
        class_replaceMethod(
            class,
            selector,
            add_to_run_loop as *mut c_void,
            method_getTypeEncoding(method),
        );
    }
}
