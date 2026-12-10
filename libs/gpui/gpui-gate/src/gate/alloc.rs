//! Allocations counted per warm repaint, in a test binary only.
//!
//! A test binary that wants the count installs [`Counting`] as its global allocator (one line, never in a library or a
//! shipped binary):
//!
//! ```ignore
//! #[global_allocator]
//! static ALLOC: vulpine_gpui_gate::gate::alloc::Counting = vulpine_gpui_gate::gate::alloc::Counting;
//! ```
//!
//! [`count`] then counts every allocation (and reallocation) the closure makes **on the calling thread**: a draw runs on
//! the test's own thread, so a parallel test's work, the background executor and the test harness are never in the
//! number. Frees are not counted; the bytes are the sizes asked for. [`warm_repaint`] is the gate's measure: the
//! window's root notified and drawn again (built, laid out and painted, nothing changed), after two settle draws, so a
//! cache that fills on the first frames is not counted as the steady cost. A test whose binary forgot the
//! `#[global_allocator]` line reads zero for everything; [`installed`] says so, and [`warm_repaint`] refuses.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use gpui::AnyWindowHandle;

use super::{GateResult, Headless};

thread_local! {
    // Const-initialised, no destructor: reading them never allocates and never registers a TLS destructor, so the
    // allocator may touch them from inside an allocation.
    static ON: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
}

/// The system allocator, counting what the calling thread allocates while a [`count`] is open.
pub struct Counting;

fn note(size: usize) {
    let _ = ON.try_with(|on| {
        if on.get() {
            let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
            let _ = BYTES.try_with(|b| b.set(b.get() + size as u64));
        }
    });
}

// SAFETY: every call is forwarded to `System` with the caller's own arguments; the count beside it only reads and
// writes this thread's const-initialised cells, which never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: the caller's contract for `GlobalAlloc::alloc`, passed through.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: as `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        // SAFETY: the caller's contract for `GlobalAlloc::realloc`, passed through.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract for `GlobalAlloc::dealloc`, passed through.
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// What one counted stretch allocated on its thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Allocations and reallocations.
    pub allocs: u64,
    /// Bytes asked for by them.
    pub bytes: u64,
}

/// Runs `f` and counts what it allocated on this thread. Nested counts each see their own stretch.
pub fn count<R>(f: impl FnOnce() -> R) -> (R, Counts) {
    /// Puts the thread's switch back however `f` ends, a panic included (a panicking closure left the count running on
    /// its thread).
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = ON.try_with(|on| on.set(self.0));
        }
    }
    let _restore = Restore(ON.with(|on| on.replace(true)));
    let (a0, b0) = (ALLOCS.with(Cell::get), BYTES.with(Cell::get));
    let out = f();
    let counts = Counts {
        allocs: ALLOCS.with(Cell::get) - a0,
        bytes: BYTES.with(Cell::get) - b0,
    };
    (out, counts)
}

/// Whether this binary's global allocator is [`Counting`] (a boxed value counted as one allocation).
pub fn installed() -> bool {
    let (b, counts) = count(|| Box::new(std::hint::black_box(7u64)));
    drop(std::hint::black_box(b));
    counts.allocs >= 1
}

/// The repaints [`warm_repaint`] measures after its settle draws; the median is its number.
pub const REPAINTS: usize = 5;

/// One page's warm repaint: the median of [`REPAINTS`] counts, and the largest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Repaint {
    pub median: Counts,
    pub max: Counts,
}

/// Counts a warm repaint of `window`: `notify` marks what the repaint rebuilds (the root view, a page), then the
/// window is drawn, both counted; two such draws settle first. Refused when the binary's allocator does not count.
pub fn warm_repaint(
    headless: &mut Headless,
    window: AnyWindowHandle,
    mut notify: impl FnMut(&mut Headless),
) -> GateResult<Repaint> {
    if !installed() {
        return Err(
            "gate::alloc: this test binary's #[global_allocator] is not gate::alloc::Counting: every count reads 0"
                .into(),
        );
    }
    for _ in 0..2 {
        notify(headless);
        headless.draw(window)?;
    }
    let mut seen = Vec::with_capacity(REPAINTS);
    for _ in 0..REPAINTS {
        // The notify is counted with the draw: an app update flushes its effects, and a headless window that is dirty
        // may be drawn right there, before `draw` is asked.
        let (drawn, counts) = count(|| {
            notify(headless);
            headless.draw(window)
        });
        drawn?;
        seen.push(counts);
    }
    seen.sort_by_key(|c| c.allocs);
    let max = Counts {
        allocs: seen.iter().map(|c| c.allocs).max().unwrap_or(0),
        bytes: seen.iter().map(|c| c.bytes).max().unwrap_or(0),
    };
    Ok(Repaint {
        median: seen[REPAINTS / 2],
        max,
    })
}

/// A budget's verdict: `None` within it, else the finding line.
pub fn over_budget(name: &str, repaint: Repaint, budget: u64) -> Option<String> {
    (repaint.median.allocs > budget).then(|| {
        format!(
            "{name}: a warm repaint allocates {} times ({} bytes; budget {budget}, gate::alloc)",
            repaint.median.allocs, repaint.median.bytes
        )
    })
}
