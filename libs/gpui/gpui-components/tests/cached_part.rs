//! A cached part is rendered again only when its input changes, however often its parent repaints, and a changed input
//! is drawn in the frame that sets it. What the part draws with (here a palette) is in its input, never captured beside
//! it, so a changed palette under the same rows redraws it too.

#[path = "support/headless.rs"]
mod support;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{div, prelude::*, px, rgb, AnyWindowHandle, Context, Entity, StyleRefinement, Window};
use vulpine_gpui_components::cached_part::{self, CachedPart};
use vulpine_gpui_gate::gate::Headless;

/// What the part draws from: its rows and its palette (a text color).
type Input = (usize, u32);

struct Parent {
    rows: usize,
    palette: u32,
    /// Held and drawn retained (sized by its rows), not cached at a style.
    retained: bool,
    parent_renders: Rc<Cell<u64>>,
    part: Option<Entity<CachedPart<Input>>>,
}

impl Render for Parent {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.parent_renders.set(self.parent_renders.get() + 1);
        let draw: cached_part::Draw<Input> = |(rows, palette), _, _| {
            div()
                .flex()
                .flex_col()
                .text_color(rgb(*palette))
                .children((0..*rows).map(|n| div().h(px(12.0)).child(format!("row {n}"))))
                .into_any_element()
        };
        let input = (self.rows, self.palette);
        let part = if self.retained {
            cached_part::hold("rows", input, draw, window, cx)
        } else {
            cached_part::keep("rows", input, draw, window, cx)
        };
        self.part = Some(part.clone());
        let drawn = if self.retained {
            cached_part::retained(&part)
        } else {
            cached_part::element(&part, StyleRefinement::default().size_full())
        };
        div()
            .size_full()
            .child(div().child(format!("parent {}", self.parent_renders.get())))
            .child(drawn)
    }
}

struct Opened {
    headless: Headless,
    parent: Entity<Parent>,
    window: AnyWindowHandle,
    parent_renders: Rc<Cell<u64>>,
}

fn open() -> Opened {
    open_as(false)
}

fn open_as(retained: bool) -> Opened {
    let mut headless = support::headless();
    let parent_renders = Rc::new(Cell::new(0));
    let r = parent_renders.clone();
    let mut kept = None;
    let handle = headless
        .open("cached part", 320.0, 600.0, |_, cx| {
            let v = cx.new(|_| Parent {
                rows: 200,
                palette: 0xe2e8f0,
                retained,
                parent_renders: r,
                part: None,
            });
            kept = Some(v.clone());
            v
        })
        .expect("opens headless");
    let window: AnyWindowHandle = handle.into();
    // settle: the frames that open the window may render a part made in them more than once
    headless.draw(window).expect("drawn");
    Opened {
        headless,
        parent: kept.expect("the parent"),
        window,
        parent_renders,
    }
}

impl Opened {
    fn part_renders(&mut self) -> u64 {
        let parent = self.parent.clone();
        self.headless.app().update(|cx| {
            let part = parent.read(cx).part.clone().expect("drawn");
            part.read(cx).renders()
        })
    }

    fn shown(&mut self) -> Input {
        let parent = self.parent.clone();
        self.headless.app().update(|cx| {
            let part = parent.read(cx).part.clone().expect("drawn");
            *part.read(cx).input()
        })
    }

    fn repaint(&mut self, change: impl FnOnce(&mut Parent)) {
        let parent = self.parent.clone();
        self.headless.app().update(|cx| {
            parent.update(cx, |p, cx| {
                change(p);
                cx.notify();
            })
        });
        self.headless.draw(self.window).expect("drawn");
    }
}

#[test]
fn a_parent_repaint_reuses_the_part_and_a_changed_input_redraws_it() {
    let mut o = open();
    let first = o.part_renders();
    assert!(first >= 1, "the part is rendered");
    for _ in 0..10 {
        o.repaint(|_| {});
    }
    assert!(
        o.parent_renders.get() >= 11,
        "the parent rendered on every repaint"
    );
    assert_eq!(
        o.part_renders(),
        first,
        "ten parent repaints with an equal input render the part not once more"
    );
    o.repaint(|p| p.rows = 201);
    // The part renders in the frame that sets its input; the set's notify, made during the parent's render, asks
    // GPUI for one more frame, which renders it once more (measured: 2). Never more than that.
    let after = o.part_renders();
    assert!(
        (first + 1..=first + 2).contains(&after),
        "a changed input renders the part again, at most twice: {first} -> {after}"
    );
    assert_eq!(o.shown(), (201, 0xe2e8f0));
}

/// A palette the draw uses is part of the input, so changing it alone (the same rows) redraws the part.
#[test]
fn a_changed_palette_under_the_same_rows_redraws_the_part() {
    let mut o = open();
    o.repaint(|_| {});
    let before = o.part_renders();
    o.repaint(|p| p.palette = 0xfda4af);
    assert!(
        o.part_renders() > before,
        "the palette is the part's input: a new one is drawn"
    );
    assert_eq!(o.shown(), (200, 0xfda4af));
}

/// A part held with `hold` and drawn `retained` (no size of its own: laid out by its rows) is drawn from its last frame
/// on a parent's repaint with an equal input, and a changed input redraws it in that frame.
#[test]
fn a_retained_part_sized_by_its_rows_is_reused_and_a_changed_input_redraws_it() {
    let mut o = open_as(true);
    let first = o.part_renders();
    assert!(first >= 1, "the part is rendered");
    for _ in 0..10 {
        o.repaint(|_| {});
    }
    assert!(
        o.parent_renders.get() >= 11,
        "the parent rendered on every repaint"
    );
    assert_eq!(
        o.part_renders(),
        first,
        "ten parent repaints with an equal input render the retained part not once more"
    );
    o.repaint(|p| p.rows = 201);
    let after = o.part_renders();
    assert!(
        (first + 1..=first + 2).contains(&after),
        "a changed input renders the part again, at most twice: {first} -> {after}"
    );
    assert_eq!(o.shown(), (201, 0xe2e8f0));
    let before = o.part_renders();
    o.repaint(|p| p.palette = 0xfda4af);
    assert!(o.part_renders() > before, "a new palette is drawn");
}
