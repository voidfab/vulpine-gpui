//! `gate::alloc`, the warm-repaint allocation count, on its own: the counter (this thread only, nested, reallocations),
//! and a warm repaint of a resting view held under a budget its canary (the same view formatting its words on every
//! render) must break, so the count is never blind.

#[path = "support/headless.rs"]
mod support;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{div, prelude::*, AnyWindowHandle, Context, Entity, SharedString, Window};
use vulpine_gpui_gate::gate::alloc::{count, installed, over_budget, warm_repaint, Counting};

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn the_counter_counts_this_threads_allocations_only() {
    assert!(installed(), "this binary's allocator counts");
    let (v, one) = count(|| Vec::<u64>::with_capacity(16));
    assert_eq!(one.allocs, 1);
    assert_eq!(one.bytes, 128);
    drop(v);
    let ((), grown) = count(|| {
        let mut v = Vec::<u8>::with_capacity(1);
        v.extend_from_slice(&[0; 64]);
        std::hint::black_box(&v);
    });
    assert_eq!(grown.allocs, 2, "an allocation and its reallocation");
    let ((inner, ()), outer) = count(|| {
        let (_, inner) = count(|| drop(std::hint::black_box(Box::new(1u32))));
        drop(std::hint::black_box(Box::new(2u32)));
        (inner, ())
    });
    assert_eq!(
        (inner.allocs, outer.allocs),
        (1, 2),
        "nested counts each see their own stretch"
    );
    let ((), elsewhere) = count(|| {
        std::thread::scope(|s| {
            s.spawn(|| {
                for n in 0..100 {
                    std::hint::black_box(vec![n; 8]);
                }
            });
        })
    });
    assert!(
        elsewhere.allocs < 20,
        "another thread's 100 vectors are not this thread's: {elsewhere:?}"
    );
}

const WORDS: usize = 60;

/// A resting view: its words made once, drawn as they are.
struct Still {
    words: Vec<SharedString>,
}

/// The canary: the same view formatting every word again on each render.
struct Busy {
    renders: Rc<Cell<usize>>,
}

impl Render for Still {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .children(self.words.iter().map(|w| div().child(w.clone())))
    }
}

impl Render for Busy {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        div().flex().flex_col().children((0..WORDS).map(|n| {
            let words: Vec<String> = (0..8).map(|k| format!("row {n} word {k}")).collect();
            div().child(words.join(" "))
        }))
    }
}

fn measured<V: Render>(build: impl FnOnce() -> V + 'static) -> u64 {
    let mut headless = support::headless();
    let mut kept: Option<Entity<V>> = None;
    let handle = headless
        .open("alloc", 480.0, 900.0, |_, cx| {
            let view = cx.new(|_| build());
            kept = Some(view.clone());
            view
        })
        .expect("the window opens headless");
    let view = kept.expect("the view");
    let window: AnyWindowHandle = handle.into();
    warm_repaint(&mut headless, window, |h| {
        h.app().update(|cx| view.update(cx, |_, cx| cx.notify()))
    })
    .expect("counted")
    .median
    .allocs
}

/// What a warm repaint of 60 resting rows may allocate (the elements themselves: GPUI builds each anew; 160 measured
/// on an M2 Max, the formatting canary 820).
const STILL_BUDGET: u64 = 400;

#[test]
fn a_resting_views_warm_repaint_is_within_budget_and_its_canary_is_not() {
    let words: Vec<SharedString> = (0..WORDS)
        .map(|n| {
            SharedString::from(
                (0..8)
                    .map(|k| format!("row {n} word {k}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        })
        .collect();
    let still = measured(move || Still { words });
    let renders = Rc::new(Cell::new(0));
    let r = renders.clone();
    let busy = measured(move || Busy { renders: r });
    eprintln!("warm repaint allocations: still {still}, busy canary {busy}");
    assert!(renders.get() >= 7, "the canary rendered on every repaint");
    let repaint = |allocs| vulpine_gpui_gate::gate::alloc::Repaint {
        median: vulpine_gpui_gate::gate::alloc::Counts { allocs, bytes: 0 },
        max: Default::default(),
    };
    assert_eq!(over_budget("still", repaint(still), STILL_BUDGET), None);
    assert!(
        over_budget("busy", repaint(busy), STILL_BUDGET).is_some(),
        "the canary ({busy}) must break the budget the resting view ({still}) keeps: else the count is blind"
    );
}
