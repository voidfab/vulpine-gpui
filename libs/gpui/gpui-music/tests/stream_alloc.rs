//! stream: nothing is allocated in the steady state. One test in its own binary, so no other test's allocations are
//! counted: after the stream is built and warmed, pushing and pulling a second of voice allocates nothing.
#[path = "common/glottal.rs"]
mod glottal;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use glottal::{voiced, FORMANTS, RATE};
use vulpine_gpui_music::stream::TuneStream;
use vulpine_gpui_music::sws::Scale;
use vulpine_gpui_music::tune::{Polish, TuneParams};

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the system allocator unchanged; the counter is the only addition.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the caller's contract is the system allocator's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: ptr came from System.alloc with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: ptr came from System.alloc with this layout.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn push_and_pull_allocate_nothing_once_running() {
    // syllables with gaps, so runs start and end inside the counted stretch
    let syllable = voiced(|t| 190.0 + 40.0 * t, 0.25, &FORMANTS, 0.5);
    let mut x = Vec::new();
    for _ in 0..6 {
        x.extend(&syllable);
        x.extend(vec![0.0f32; RATE as usize / 10]);
    }
    for params in [
        TuneParams::hard(Scale::Diatonic),
        TuneParams::gentle(Scale::Diatonic),
        TuneParams::speech(Polish::lively()),
    ] {
        let mut s = TuneStream::new(RATE, &params);
        let mut out = vec![0.0f32; 480];
        let warm = RATE as usize / 2;
        let mut fed = 0;
        let mut before = 0;
        while fed < x.len() {
            if fed >= warm && before == 0 {
                before = ALLOCATIONS.load(Ordering::Relaxed);
            }
            fed += s.push(&x[fed..(fed + 480).min(x.len())]);
            while s.pull(&mut out) > 0 {}
        }
        s.finish();
        while s.pull(&mut out) > 0 {}
        let after = ALLOCATIONS.load(Ordering::Relaxed);
        assert!(before > 0);
        assert_eq!(
            after - before,
            0,
            "{} allocations in the steady state",
            after - before
        );
    }
}
