//! Idle drawables back to the system.
//!
//! On macOS 14+ gpui-fast paces a window with a `CAMetalDisplayLink`, and the link cycles its frames through a pool of
//! drawables of its own: on a 3456 x 2234 px wide-color panel a transparent full-display window held five 59.6 MiB
//! IOSurfaces after one burst of four frames, though its layer's `maximumDrawableCount` is 3, and kept all five
//! resident for as long as it lived. None of the pool is needed while the window draws nothing: the surface on screen
//! stays the layer's contents.
//!
//! [`IdleRelease`] gives the pool back once a window has been quiet a while. Each [`IdleRelease::tick`] (the caller's
//! own once-a-second timer, so no new wakeup) reads every window's frame state and, for a window whose display link
//! has stayed paused with nothing to draw for [`IdleRelease::new`]'s number of ticks, bounces its layer's
//! `drawableSize` to 1 x 1 px and back in one go ([`trim_layer`]): the layer drops the drawables it holds and takes a
//! fresh one on its next frame, while the presented surface stays on screen. A window is trimmed once per quiet
//! stretch.
//!
//! **Re-arming.** A short burst (a caption's four frames in half a second) can fall between two ticks, so a window
//! may read quiet at every tick while it drew in between. The process's own phys_footprint is the witness: a window
//! trimmed before is re-armed once the footprint has grown, since the lowest it read after the trims, by half a
//! drawable of that window or more, and is trimmed again after the same quiet count. The footprint is one number for
//! the whole process, so the growth re-arms every trimmed window; trimming one whose pool is still empty costs nothing.
//!
//! **Cost.** Reading the frame state (`App::debug_state()`) takes a few milliseconds of the main thread (2.7 ms p50,
//! 30 ms worst, measured in the receipt), long enough to make a frame late if a tick lands on it. So a tick reads it
//! only while it has something to decide: a window not yet trimmed, or a footprint grown by a drawable since the
//! last trims ([`IdleRelease::wants_look`]). A quiet Glyph pays one `proc_pid_rusage` a second.
//!
//! The frame state is read from `App::debug_state()`, whose layout gpui-fast does not promise. [`observe`] fails
//! closed: a window whose state lacks the link's `paused` flag or the frame's `dirty` flag is inert (never trimmed,
//! never looked at again until the footprint grows), so a layout change costs the saving, never a frame (the `observe_*` tests pin the keys this reads).

use std::collections::HashMap;

/// One window's frame state at one tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    /// GPUI's window id (`WindowId::as_u64`).
    pub window: u64,
    /// The display link is attached and paused, and GPUI has nothing to draw or present.
    pub quiet: bool,
    /// The window draws through no display link this tick (hidden, or its state unreadable): neither trimmed nor
    /// waited for.
    pub inert: bool,
    /// One drawable's bytes at most (the layer's drawable size at 8 bytes a pixel); 0 when unknown.
    pub drawable_bytes: u64,
}

#[derive(Default)]
struct Stretch {
    quiet_ticks: u32,
    trimmed: bool,
    inert: bool,
}

/// Which windows to trim, tick by tick (see the module docs).
pub struct IdleRelease {
    after_ticks: u32,
    windows: HashMap<u64, Stretch>,
    /// The lowest process footprint read since the last trim, while any window stands trimmed.
    floor: Option<u64>,
    /// Half the smallest drawable of a trimmed window: the growth that re-arms (0 when none is known).
    rearm_bytes: u64,
}

impl IdleRelease {
    /// Trim a window once it has been quiet for `after_ticks` ticks in a row (at least 1).
    pub fn new(after_ticks: u32) -> Self {
        Self {
            after_ticks: after_ticks.max(1),
            windows: HashMap::new(),
            floor: None,
            rearm_bytes: 0,
        }
    }

    /// Whether this tick needs the windows' frame state (`App::debug_state()`, a few milliseconds on the main
    /// thread): no while every window stands trimmed and the footprint has not grown by [`Self::step`]'s re-arm
    /// amount since, which is the whole of a quiet stretch. Keeps the floor current when it says no.
    pub fn wants_look(&mut self, footprint: Option<u64>) -> bool {
        let (Some(floor), Some(now)) = (self.floor, footprint) else {
            return true;
        };
        if floor == u64::MAX
            || self.rearm_bytes == 0
            || self.windows.values().any(|s| !s.trimmed && !s.inert)
            || now >= floor.saturating_add(self.rearm_bytes)
        {
            return true;
        }
        self.floor = Some(floor.min(now));
        false
    }

    /// The windows to trim now, from this tick's observations and the process's footprint (None when unread). A
    /// window missing from the observations is forgotten.
    pub fn step(&mut self, observed: &[Observation], footprint: Option<u64>) -> Vec<u64> {
        self.windows
            .retain(|id, _| observed.iter().any(|o| o.window == *id));
        if let (Some(floor), Some(now)) = (self.floor, footprint) {
            let grew = now.saturating_sub(floor);
            let rearm = observed.iter().any(|o| {
                o.drawable_bytes > 0
                    && grew >= o.drawable_bytes / 2
                    && self.windows.get(&o.window).is_some_and(|s| s.trimmed)
            });
            if rearm {
                for stretch in self.windows.values_mut().filter(|s| s.trimmed) {
                    // this tick is the first quiet one of the new stretch
                    *stretch = Stretch::default();
                }
                self.floor = None;
            } else {
                self.floor = Some(floor.min(now));
            }
        }
        let mut trim = Vec::new();
        for o in observed {
            let stretch = self.windows.entry(o.window).or_default();
            if !o.quiet {
                *stretch = Stretch {
                    inert: o.inert,
                    ..Stretch::default()
                };
                continue;
            }
            stretch.quiet_ticks = stretch.quiet_ticks.saturating_add(1);
            if stretch.quiet_ticks >= self.after_ticks && !stretch.trimmed {
                stretch.trimmed = true;
                trim.push(o.window);
            }
        }
        self.rearm_bytes = observed
            .iter()
            .filter(|o| {
                o.drawable_bytes > 0 && self.windows.get(&o.window).is_some_and(|s| s.trimmed)
            })
            .map(|o| o.drawable_bytes / 2)
            .min()
            .unwrap_or(0);
        if !trim.is_empty() {
            // read again from the next tick: the trim's release lands after this one
            self.floor = Some(u64::MAX);
        } else if !self.windows.values().any(|s| s.trimmed) {
            self.floor = None;
        }
        trim
    }

    /// The footprint read a moment after a tick that trimmed (once Core Animation has let the drawables go): the
    /// floor a later burst's growth is measured from. Without it the next tick's read is the floor, and a burst
    /// that lands between the trim and that read is never seen.
    pub fn settle(&mut self, footprint: Option<u64>) {
        if let (Some(floor), Some(now)) = (self.floor, footprint) {
            self.floor = Some(floor.min(now));
        }
    }

    /// One tick: observe every window, trim those quiet long enough. Returns the windows trimmed.
    #[cfg(target_os = "macos")]
    pub fn tick(&mut self, cx: &mut gpui::App) -> Vec<u64> {
        let footprint = phys_footprint();
        if !self.wants_look(footprint) {
            return Vec::new();
        }
        let observed = observe(&cx.debug_state());
        let due = self.step(&observed, footprint);
        if due.is_empty() {
            return due;
        }
        let mut trimmed = Vec::new();
        for handle in cx.windows() {
            let id = handle.window_id().as_u64();
            if !due.contains(&id) {
                continue;
            }
            let done = handle
                .update(cx, |_, window, _| {
                    gpui_layer(window).is_some_and(|l| trim_layer(&l))
                })
                .unwrap_or(false);
            if done {
                trimmed.push(id);
            }
        }
        trimmed
    }
}

/// Every window's [`Observation`] from `App::debug_state()`'s JSON. Fails closed (see the module docs).
pub fn observe(state: &serde_json::Value) -> Vec<Observation> {
    let Some(windows) = state.get("windows").and_then(|w| w.as_array()) else {
        return Vec::new();
    };
    windows
        .iter()
        .filter_map(|w| {
            let window = w.get("id")?.as_u64()?;
            let at = |path: &[&str]| path.iter().try_fold(w, |v, key| v.get(key));
            let flag = |path: &[&str]| at(path).and_then(|v| v.as_bool());
            let attached = flag(&["platform", "frame_source", "attached"]);
            let paused = flag(&["platform", "frame_source", "paused"]);
            let dirty = flag(&["frame", "dirty"]);
            let needs_present = flag(&["frame", "needs_present"]);
            // A window on the CVDisplayLink fallback (a process that has not loaded QuartzCore's CAMetalDisplayLink
            // class) has no `paused` flag: it parks by detaching, and draws a burst's frames through the
            // layer's own pool of drawables (4 of them after one burst). Detached with nothing to draw is its quiet;
            // attached is busy.
            let cv_link = at(&["platform", "frame_source", "kind"]).and_then(|v| v.as_str())
                == Some("CVDisplayLink");
            let unreadable = dirty.is_none() || needs_present.is_none();
            let (inert, quiet) = if cv_link {
                let inert = attached.is_none() || unreadable;
                (
                    inert,
                    !inert
                        && attached == Some(false)
                        && dirty == Some(false)
                        && needs_present == Some(false),
                )
            } else {
                let inert = attached != Some(true) || paused.is_none() || unreadable;
                (
                    inert,
                    !inert
                        && paused == Some(true)
                        && dirty == Some(false)
                        && needs_present == Some(false),
                )
            };
            let size = at(&["platform", "renderer", "layer", "drawable_size"])
                .and_then(|v| v.as_array())
                .map(|v| v.iter().filter_map(|n| n.as_f64()).collect::<Vec<_>>());
            let drawable_bytes = match size.as_deref() {
                Some([w, h]) if *w > 0.0 && *h > 0.0 => (*w as u64) * (*h as u64) * 8,
                _ => 0,
            };
            Some(Observation {
                window,
                quiet,
                inert,
                drawable_bytes,
            })
        })
        .collect()
}

/// This process's phys_footprint (what Activity Monitor's Memory column shows), from `proc_pid_rusage`.
#[cfg(target_os = "macos")]
pub fn phys_footprint() -> Option<u64> {
    /// `struct rusage_info_v0` (sys/resource.h), whose ninth field is ri_phys_footprint.
    #[repr(C)]
    #[derive(Default)]
    struct RusageInfoV0 {
        uuid: [u8; 16],
        user_time: u64,
        system_time: u64,
        pkg_idle_wkups: u64,
        interrupt_wkups: u64,
        pageins: u64,
        wired_size: u64,
        resident_size: u64,
        phys_footprint: u64,
        proc_start_abstime: u64,
        proc_exit_abstime: u64,
    }
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfoV0) -> i32;
    }
    let mut info = RusageInfoV0::default();
    let pid = i32::try_from(std::process::id()).ok()?;
    // SAFETY: flavor 0 (RUSAGE_INFO_V0) fills exactly a rusage_info_v0, which `info` is.
    let rc = unsafe { proc_pid_rusage(pid, 0, &mut info) };
    (rc == 0).then_some(info.phys_footprint)
}

/// The CAMetalLayer GPUI draws the window into: the layer of the view GPUI hands out as the window's handle.
#[cfg(target_os = "macos")]
fn gpui_layer(window: &gpui::Window) -> Option<objc2::rc::Retained<objc2::runtime::AnyObject>> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    let view = appkit.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: GPUI's live view, on the main thread; `layer` and `isKindOfClass:` have no side effects.
    unsafe {
        let layer: Option<objc2::rc::Retained<AnyObject>> = msg_send![view, layer];
        let layer = layer?;
        let metal = AnyClass::get(c"CAMetalLayer")?;
        let is_metal: Bool = msg_send![&*layer, isKindOfClass: metal];
        is_metal.as_bool().then_some(layer)
    }
}

/// Drops the drawables a `CAMetalLayer` holds: its `drawableSize` to 1 x 1 px and back. The layer's contents (the
/// surface on screen) are untouched; the next frame gets a fresh drawable. Returns false when `layer` has no size.
#[cfg(target_os = "macos")]
pub fn trim_layer(layer: &objc2::runtime::AnyObject) -> bool {
    use objc2::msg_send;
    use objc2_foundation::NSSize;
    // SAFETY: a live CAMetalLayer (the caller's), on the main thread; drawableSize is a plain property.
    unsafe {
        let size: NSSize = msg_send![layer, drawableSize];
        if size.width < 1.0 || size.height < 1.0 {
            return false;
        }
        let _: () = msg_send![layer, setDrawableSize: NSSize::new(1.0, 1.0)];
        let _: () = msg_send![layer, setDrawableSize: size];
    }
    true
}

/// A window kept off screen for its next show gives its drawables back now, not after [`IdleRelease`]'s quiet ticks,
/// which never look at a hidden window: [`trim_layer`] on its GPUI layer. The surface it last showed stays the layer's
/// contents (clearing those froze the window's next show: its frames stopped after the first). Returns false when the
/// window has no GPUI layer.
#[cfg(target_os = "macos")]
pub fn release_hidden(window: &gpui::Window) -> bool {
    gpui_layer(window).is_some_and(|layer| trim_layer(&layer))
}

#[cfg(test)]
#[path = "drawable_pool_tests.rs"]
mod tests;
