//! Moving a frameless panel by hand: press and drag anywhere on the frame that is not a control (the chrome and the
//! content alike) and the window moves with the platform's own window move; a press that moves less than
//! [`DRAG_THRESHOLD`] stays a click. While the keyboard is in the panel the arrow keys nudge it, [`NUDGE`] points a
//! press, [`NUDGE_FINE`] with Shift. The frame's root is then a group named by the mover (its action, for VoiceOver:
//! "Move the fox window", say), whose description says the keys.
//!
//! A control is no grip: the frame's own controls say so on their press, and a caller's control says so by taking the
//! press (`window.prevent_default()`, as gpui-component's buttons do). The caller keeps one [`Mover`] for the
//! window's life and hands a clone to each [`super::Chrome`]: a press and its drag span frames. Library-shaped: no
//! caller's types; where the window ends up is the caller's to keep (it reads [`Mover::moves`]).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Div, InteractiveElement, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, SharedString, Stateful, Window,
};

/// How far (points) a press moves before it is a drag; under it, a press is a click.
pub const DRAG_THRESHOLD: f32 = 4.0;
/// An arrow key's step (points), and with Shift.
pub const NUDGE: f32 = 10.0;
pub const NUDGE_FINE: f32 = 1.0;

#[derive(Default)]
struct State {
    /// Where the left press began (window points), while it may still become a drag.
    press: Option<(f32, f32)>,
    /// The press began on a control (its own listener ran first).
    on_control: bool,
    drags: u32,
    nudges: u32,
    nudged: (f32, f32),
}

/// What a drag does: the platform's window move unless the caller names another (a headless test's window has none).
pub type OnDrag = Rc<dyn Fn(&mut Window)>;

/// The press, the drag and the nudges of one window (shared by every frame drawn for it).
#[derive(Clone)]
pub struct Mover {
    name: SharedString,
    state: Rc<RefCell<State>>,
    on_drag: Option<OnDrag>,
}

impl Default for Mover {
    fn default() -> Self {
        Mover::new("Move the window")
    }
}

impl Mover {
    /// A mover whose action is called `name` (the frame's group, for VoiceOver).
    pub fn new(name: impl Into<SharedString>) -> Mover {
        Mover {
            name: name.into(),
            state: Rc::default(),
            on_drag: None,
        }
    }

    /// The same mover doing `on_drag` when a press becomes a drag, instead of the platform's window move.
    pub fn on_drag(self, on_drag: impl Fn(&mut Window) + 'static) -> Mover {
        Mover {
            on_drag: Some(Rc::new(on_drag)),
            ..self
        }
    }

    pub fn name(&self) -> &SharedString {
        &self.name
    }

    /// A press began on a control: no drag starts from it.
    pub fn control_pressed(&self) {
        self.state.borrow_mut().on_control = true;
    }

    /// A left press at `at` (window points); `taken`: a control under it took it.
    pub fn press(&self, at: (f32, f32), taken: bool) {
        let mut s = self.state.borrow_mut();
        let on_control = std::mem::take(&mut s.on_control);
        s.press = (!taken && !on_control).then_some(at);
    }

    /// The pointer moved to `at` with the left button held: true once, when the press has moved
    /// [`DRAG_THRESHOLD`] or more (the drag starts; the press is over).
    pub fn moved(&self, at: (f32, f32)) -> bool {
        let mut s = self.state.borrow_mut();
        let Some(from) = s.press else {
            return false;
        };
        if (at.0 - from.0).hypot(at.1 - from.1) < DRAG_THRESHOLD {
            return false;
        }
        s.press = None;
        s.drags += 1;
        true
    }

    /// The press ended (or the button is up): nothing pending.
    pub fn release(&self) {
        let mut s = self.state.borrow_mut();
        s.press = None;
        s.on_control = false;
    }

    /// A nudge asked by the keys (points, y down).
    pub fn nudge(&self, by: (f32, f32)) {
        let mut s = self.state.borrow_mut();
        s.nudges += 1;
        s.nudged = (s.nudged.0 + by.0, s.nudged.1 + by.1);
    }

    /// How many times the person moved the window (drags started and nudges): 0 until they move it.
    pub fn moves(&self) -> u32 {
        let s = self.state.borrow();
        s.drags + s.nudges
    }

    /// The drags started.
    pub fn drags(&self) -> u32 {
        self.state.borrow().drags
    }

    /// The nudges' sum (points, y down).
    pub fn nudged(&self) -> (f32, f32) {
        self.state.borrow().nudged
    }

    /// What the frame's group says beside its name: the keys.
    pub fn description(&self) -> String {
        format!(
            "Drag it, or use the arrow keys: {NUDGE:.0} points a press, {NUDGE_FINE:.0} with Shift"
        )
    }
}

/// The nudge an arrow key asks for (points, y down; Shift the fine step); none for another key, or with Command,
/// Control, Option or Function held.
pub fn nudge_of(keys: &Keystroke) -> Option<(f32, f32)> {
    let m = &keys.modifiers;
    if m.platform || m.control || m.alt || m.function {
        return None;
    }
    let step = if m.shift { NUDGE_FINE } else { NUDGE };
    match keys.key.as_str() {
        "left" => Some((-step, 0.0)),
        "right" => Some((step, 0.0)),
        "up" => Some((0.0, -step)),
        "down" => Some((0.0, step)),
        _ => None,
    }
}

fn xy(p: Point<Pixels>) -> (f32, f32) {
    (f32::from(p.x), f32::from(p.y))
}

/// Marks a press on `el` (a control) as no grip.
pub(super) fn hold<E: InteractiveElement>(el: E, mover: Option<&Mover>) -> E {
    match mover {
        Some(m) => {
            let m = m.clone();
            el.on_mouse_down(MouseButton::Left, move |_, _, _| m.control_pressed())
        }
        None => el,
    }
}

/// The frame's root wired to `mover`: the press, the drag past the threshold (the platform's window move), the
/// release, and the arrow keys while the keyboard is in the frame.
pub(super) fn wire(root: Stateful<Div>, mover: &Mover) -> Stateful<Div> {
    let (down, drag, up, keys) = (mover.clone(), mover.clone(), mover.clone(), mover.clone());
    root.key_context("PanelFrame")
        // a control's listener runs before the root's: its mark, or the press it took, is read here
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, _| {
            down.press(xy(e.position), window.default_prevented())
        })
        .on_mouse_move(move |e: &MouseMoveEvent, window, _| {
            if e.pressed_button != Some(MouseButton::Left) {
                drag.release();
            } else if drag.moved(xy(e.position)) {
                match &drag.on_drag {
                    Some(on_drag) => on_drag(window),
                    None => window.start_window_move(),
                }
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, _, _| up.release())
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            if let Some(by) = nudge_of(&e.keystroke) {
                keys.nudge(by);
                move_by(window, by, cx);
                cx.stop_propagation();
            }
        })
}

/// Moves the window by `by` points, from a task (AppKit's move calls back into GPUI, which is in an update here).
#[cfg(target_os = "macos")]
fn move_by(window: &Window, by: (f32, f32), cx: &mut gpui::App) {
    if let Some(ns) = vulpine_gpui_surface::appkit::ns_window(window) {
        cx.spawn(async move |_| {
            let f = ns.frame();
            ns.setFrameOrigin(objc2_foundation::NSPoint::new(
                f.origin.x + f64::from(by.0),
                f.origin.y - f64::from(by.1),
            ));
        })
        .detach();
    }
}

#[cfg(not(target_os = "macos"))]
fn move_by(_: &Window, _: (f32, f32), _: &mut gpui::App) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_moved_under_the_threshold_is_a_click_and_past_it_one_drag() {
        let m = Mover::new("Move the panel");
        m.press((10.0, 10.0), false);
        assert!(!m.moved((12.0, 12.0)), "2.8 pt: still a click");
        m.release();
        assert_eq!(m.moves(), 0, "a click moves nothing");
        m.press((10.0, 10.0), false);
        assert!(!m.moved((13.0, 10.0)));
        assert!(
            m.moved((10.0 + DRAG_THRESHOLD, 10.0)),
            "the threshold itself is a drag"
        );
        assert!(
            !m.moved((40.0, 40.0)),
            "one drag per press: the platform moves the window from here"
        );
        assert_eq!((m.drags(), m.moves()), (1, 1));
        assert!(!m.moved((80.0, 80.0)), "no press after the drag started");
    }

    #[test]
    fn a_press_on_a_control_or_one_a_control_took_never_drags() {
        let m = Mover::default();
        m.control_pressed();
        m.press((10.0, 10.0), false);
        assert!(!m.moved((60.0, 60.0)), "the frame's own control");
        m.press((10.0, 10.0), true);
        assert!(!m.moved((60.0, 60.0)), "a caller's control took the press");
        m.press((10.0, 10.0), false);
        assert!(m.moved((60.0, 60.0)), "the mark is spent on its own press");
        m.control_pressed();
        m.release();
        m.press((10.0, 10.0), false);
        assert!(m.moved((60.0, 60.0)), "a release clears a stray mark");
    }

    #[test]
    fn the_arrow_keys_nudge_ten_points_and_one_with_shift() {
        let keys = |s: &'static str| Keystroke::parse(s).expect("a keystroke");
        assert_eq!(nudge_of(&keys("left")), Some((-NUDGE, 0.0)));
        assert_eq!(nudge_of(&keys("right")), Some((NUDGE, 0.0)));
        assert_eq!(nudge_of(&keys("up")), Some((0.0, -NUDGE)));
        assert_eq!(nudge_of(&keys("down")), Some((0.0, NUDGE)));
        assert_eq!(nudge_of(&keys("shift-left")), Some((-NUDGE_FINE, 0.0)));
        assert_eq!((NUDGE, NUDGE_FINE), (10.0, 1.0));
        for other in ["cmd-left", "alt-down", "ctrl-up", "tab", "space", "h"] {
            assert_eq!(nudge_of(&keys(other)), None, "{other}");
        }
        let m = Mover::new("Move the panel");
        m.nudge((-NUDGE, 0.0));
        m.nudge((0.0, NUDGE_FINE));
        assert_eq!((m.nudged(), m.moves(), m.drags()), ((-10.0, 1.0), 2, 0));
        assert_eq!(m.name().as_ref(), "Move the panel");
        assert!(
            m.description().contains("arrow keys"),
            "{}",
            m.description()
        );
    }
}
