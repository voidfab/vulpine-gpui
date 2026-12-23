//! What one click builds again, counted per view in the gate's headless app.
//!
//! gpui-fast before longbridge/gpui-fast#246 called `window.refresh()` on every press and every release, and on every
//! change of an element's pressed state, which any element with an id registers. A frame drawn after a refresh skips
//! every retained view, so one click anywhere built every view in the window again, twice: every page and panel, each
//! window's whole tree. With #246 a click on an element without an `active` style builds no view,
//! and a press on one with it builds that element's own view only, once for the press and once for the release.
//!
//! The window is two views: an outer one that listens for clicks around an inner one that listens for clicks and
//! hover. Each counts its own `render` calls. The gate draws a frame after each event, as the platform's next frame
//! would; a frame with nothing notified builds no view (the first test holds that, so a count here is the click's).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    black, div, point, px, white, AnyView, AnyWindowHandle, AppContext as _, Context,
    InteractiveElement as _, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, PlatformInput, Point, Render,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::Headless;

/// The root view: an element listening for clicks around the inner view.
struct Outer {
    inner: AnyView,
    builds: Rc<Cell<usize>>,
}

impl Render for Outer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.builds.set(self.builds.get() + 1);
        div()
            .id("outer")
            .size(px(400.0))
            .on_click(|_, _, _| {})
            .child(self.inner.clone())
    }
}

/// A 50 x 20 element at the window's top left that listens for clicks and hover, with an `active` style or without.
struct Pressable {
    active_style: bool,
    clicks: Rc<Cell<usize>>,
    hovered: Rc<RefCell<Vec<bool>>>,
    builds: Rc<Cell<usize>>,
}

impl Render for Pressable {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.builds.set(self.builds.get() + 1);
        let clicks = self.clicks.clone();
        let hovered = self.hovered.clone();
        let pressable = div()
            .id("pressable")
            .w(px(50.0))
            .h(px(20.0))
            .bg(black())
            .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
            .on_hover(move |is_hovered, _, _| hovered.borrow_mut().push(*is_hovered));
        if self.active_style {
            div().child(pressable.active(|style| style.bg(white())))
        } else {
            div().child(pressable)
        }
    }
}

/// The pressable's middle, in window points.
const AT: Point<Pixels> = Point {
    x: px(25.0),
    y: px(10.0),
};

struct Fixture {
    gate: Headless,
    window: AnyWindowHandle,
    outer: Rc<Cell<usize>>,
    pressable: Rc<Cell<usize>>,
    clicks: Rc<Cell<usize>>,
    hovered: Rc<RefCell<Vec<bool>>>,
}

impl Fixture {
    /// The window drawn, the pointer over the pressable and the frame settled.
    fn open(active_style: bool) -> Self {
        let mut gate = Headless::with_init(|_| {});
        let outer = Rc::new(Cell::new(0));
        let pressable = Rc::new(Cell::new(0));
        let clicks = Rc::new(Cell::new(0));
        let hovered = Rc::new(RefCell::new(Vec::new()));
        let (o, p, c, h) = (
            outer.clone(),
            pressable.clone(),
            clicks.clone(),
            hovered.clone(),
        );
        let handle = gate
            .open("press redraw", 400.0, 400.0, move |_, cx| {
                cx.new(|cx| Outer {
                    inner: cx
                        .new(|_| Pressable {
                            active_style,
                            clicks: c,
                            hovered: h,
                            builds: p,
                        })
                        .into(),
                    builds: o,
                })
            })
            .expect("the gate opens the window");
        let mut fixture = Fixture {
            gate,
            window: handle.into(),
            outer,
            pressable,
            clicks,
            hovered,
        };
        fixture.event(PlatformInput::MouseMove(MouseMoveEvent {
            position: AT,
            pressed_button: None,
            modifiers: Modifiers::default(),
        }));
        fixture.draw();
        fixture
    }

    /// (the outer view's builds, the pressable's builds) so far.
    fn builds(&self) -> (usize, usize) {
        (self.outer.get(), self.pressable.get())
    }

    fn draw(&mut self) {
        self.gate.draw(self.window).expect("the gate draws");
    }

    /// Hands the window one event as the platform does, then draws the frame that follows it.
    fn event(&mut self, input: PlatformInput) {
        self.gate
            .app()
            .update_window(self.window, |_, window, cx| {
                window.dispatch_event(input, cx);
            })
            .expect("the window takes the event");
        self.draw();
    }

    fn press(&mut self, at: Point<Pixels>) {
        self.event(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }));
    }

    fn release(&mut self, at: Point<Pixels>) {
        self.event(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        }));
    }
}

#[test]
fn a_frame_with_nothing_notified_builds_no_view() {
    let mut fixture = Fixture::open(false);
    let before = fixture.builds();
    assert!(
        before.0 >= 1 && before.1 >= 1,
        "both views drew: {before:?}"
    );
    fixture.draw();
    fixture.draw();
    assert_eq!(
        fixture.builds(),
        before,
        "a settled frame reuses both views (outer, pressable)"
    );
}

#[test]
fn a_click_without_an_active_style_builds_no_view() {
    let mut fixture = Fixture::open(false);
    let before = fixture.builds();
    fixture.press(AT);
    fixture.release(AT);
    assert_eq!(fixture.clicks.get(), 1, "the click reached its listener");
    assert_eq!(
        fixture.builds(),
        before,
        "one click built views again (outer, pressable): every press and release refreshed the window"
    );
}

#[test]
fn a_press_with_an_active_style_builds_only_its_own_view() {
    let mut fixture = Fixture::open(true);
    let (outer, pressable) = fixture.builds();
    fixture.press(AT);
    assert_eq!(
        fixture.builds(),
        (outer, pressable + 1),
        "the press shows the active style and builds only the pressed element's view (outer, pressable)"
    );
    fixture.release(AT);
    assert_eq!(
        fixture.builds(),
        (outer, pressable + 2),
        "the release takes it off, again only in its own view (outer, pressable)"
    );
    assert_eq!(fixture.clicks.get(), 1);
}

/// Moving with the button held reports the element as not hovered; after the release the hover listener hears that
/// the pointer is over it again. The refresh used to tell it; since #246 the release does. Passes on both sides.
#[test]
fn a_release_tells_a_hover_listener_the_pointer_is_over_it_again() {
    let mut fixture = Fixture::open(false);
    assert_eq!(*fixture.hovered.borrow(), [true]);
    fixture.press(AT);
    let nudged = point(AT.x + px(1.0), AT.y);
    fixture.event(PlatformInput::MouseMove(MouseMoveEvent {
        position: nudged,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    }));
    assert_eq!(
        *fixture.hovered.borrow(),
        [true, false],
        "held by the press"
    );
    fixture.release(nudged);
    assert_eq!(*fixture.hovered.borrow(), [true, false, true]);
    assert_eq!(fixture.clicks.get(), 1);
}
