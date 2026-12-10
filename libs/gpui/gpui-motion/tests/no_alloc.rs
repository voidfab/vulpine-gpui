//! Reading a motion each frame never touches the heap, after ginga's tests/no_alloc.rs (MIT OR Apache-2.0). A counting
//! global allocator counts this thread's allocations around every per-frame read the crate offers: a spring, a tween,
//! keyframes, a presence, a character's entrance, a flight, a glide and an easing.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use vulpine_gpui_motion::character::{self, Character, StaggerCurve};
use vulpine_gpui_motion::coast::Coast;
use vulpine_gpui_motion::flight::{Flight, Rect};
use vulpine_gpui_motion::presence::Presence;
use vulpine_gpui_motion::{Easing, Keyframes, Repeat, Spring, SpringConfig, Stop, Tween};

struct Counting;

thread_local! {
    /// Allocations made by this thread (the harness allocates on its own threads, and those are not the motion's).
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn allocations() -> usize {
    ALLOCATIONS.with(Cell::get)
}

// SAFETY: every call is forwarded unchanged to the system allocator; the counter never panics (`try_with`).
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds `GlobalAlloc::dealloc`'s contract.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn the_counter_sees_this_threads_allocations() {
    let before = allocations();
    drop(std::hint::black_box(Box::new(1_u8)));
    assert!(
        allocations() > before,
        "the counter must count, or the test below checks nothing"
    );
}

#[test]
fn reading_every_motion_a_frame_allocates_nothing() {
    let mut spring = Spring::new(0.0, 400.0, 0.0, SpringConfig::SNAPPY, 0.0);
    let tween = Tween::new(0.0, 1.0, 0.0, 0.3, Easing::CubicBezier(0.2, 0.8, 0.2, 1.0));
    let frames = Keyframes::new(
        [
            Stop::new(0.0, 0.0),
            Stop::new(0.5, 1.0),
            Stop::new(1.0, 0.0),
        ],
        1.0,
    )
    .repeat(Repeat::Forever);
    let mut hover = Presence::hover();
    let mut flight = Flight::new(
        Rect::new(0.0, 0.0, 10.0, 10.0),
        Rect::new(100.0, 50.0, 20.0, 20.0),
        0.0,
    );
    let mut sum = 0.0;
    let before = allocations();
    for frame in 0..10_000u32 {
        let now = f64::from(frame) / 120.0;
        if frame % 37 == 0 {
            spring.retarget(if frame % 74 == 0 { 0.0 } else { 400.0 }, now);
            hover.set_open(frame % 74 != 0, now);
            flight.turn(Rect::new(f64::from(frame % 7), 0.0, 10.0, 10.0), now);
        }
        sum += spring.position(now)
            + spring.velocity(now)
            + f64::from(u8::from(spring.is_settled(now)));
        sum += tween.value(now) + tween.velocity(now) + frames.value(now) + frames.velocity(now);
        sum += hover.amount(now) + f64::from(u8::from(hover.needs_frame(now)));
        for c in Character::ALL {
            let e = c.enter((frame % 6) as usize, 6, now % 1.0, frame % 2 == 0);
            sum += e.opacity + e.offset + c.exit_amount(now % 0.2, false);
        }
        sum += character::stagger_ms(StaggerCurve::Out, (frame % 9) as usize, 9, 30.0);
        let r = flight.at(now);
        sum += r.x + flight.chrome(now) + flight.glow(now) + flight.landed(now);
        let throw = Coast::QUICK.release_to_nearest(0.0, 800.0, &[0.0, 60.0, 120.0], 0.0);
        sum += throw.position(now % 1.0) + throw.velocity(now % 1.0);
        sum += Easing::EaseInOut.apply(now % 1.0);
    }
    let after = allocations();
    assert!(sum.is_finite() && sum != 0.0);
    assert_eq!(after - before, 0, "a per-frame read allocated");
}
