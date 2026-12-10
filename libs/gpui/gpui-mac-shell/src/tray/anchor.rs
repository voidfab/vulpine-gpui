//! A menu-bar dropdown: the status item's click reports a [`DropPoint`] (the middle of its button and the button's
//! bottom edge, in screen points), and [`dropdown_bounds`] places a panel of a wanted size right under it, clamped to
//! the display it is on. The idea is gitsync's (https://github.com/hizkiajuan/gitsync at commit 5c22e94cd1, MIT; a
//! menu-bar app on gpui-kit, its `StatusItemAnchor` and panel clamp), re-derived here from its description: no line of
//! it is copied. A host opens its own window at the bounds (the conversation panel, the Admin's status); a right-click
//! or a control-click still opens the item's menu.
//!
//! Screen points here are GPUI's: the origin at the top left of the main display, y growing down (AppKit's are
//! flipped: its origin is the main display's bottom left).
//!
//! [`KeepOpen`] is the panel's grace window: a panel that opens another window loses focus to it, and closing on that
//! blur would close the panel under the person's click; for a moment after such an open the blur is ignored.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSEventModifierFlags, NSEventType, NSMenu, NSScreen, NSStatusBarButton,
    NSStatusItem,
};
use objc2_foundation::NSObjectProtocol;

use vulpine_gpui_surface::placement::Rect4;

use super::Tray;

/// The panel's width, its height range and how far it stays from the display's edges (gitsync's numbers).
pub const WIDTH: f32 = 420.0;
pub const MIN_HEIGHT: f32 = 300.0;
pub const MAX_HEIGHT: f32 = 700.0;
pub const MARGIN: f32 = 8.0;

/// Where a dropdown hangs from: the middle of the status item's button and the button's bottom edge, in screen points
/// (GPUI's: top-left origin, y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropPoint {
    pub center_x: f32,
    pub bottom_y: f32,
}

/// The panel's size for content `height` points tall: [`WIDTH`] wide, the height within [`MIN_HEIGHT`] and
/// [`MAX_HEIGHT`].
pub fn panel_size(height: f32) -> (f32, f32) {
    (WIDTH, height.clamp(MIN_HEIGHT, MAX_HEIGHT))
}

/// Where a panel of `size` (width, height) goes under `anchor` on `display` (`[x, y, w, h]`, the display the
/// anchor is on, in the same points): centred under the button, moved in to stay `margin` from the display's left
/// and right edges, its top at the button's bottom, and shortened to stay `margin` above the display's bottom. A panel
/// wider than the display less its margins is narrowed to fit. Pure: the tests hold the screen-edge cases.
pub fn dropdown_bounds(anchor: DropPoint, size: (f32, f32), display: Rect4, margin: f32) -> Rect4 {
    let [dx, dy, dw, dh] = display;
    let margin = margin.max(0.0);
    let width = size.0.min(dw - 2.0 * margin).max(0.0);
    let left = dx + margin;
    let right = (dx + dw - margin - width).max(left);
    let x = (anchor.center_x - width / 2.0).clamp(left, right);
    let top = anchor.bottom_y.clamp(dy, dy + dh);
    let room = (dy + dh - margin - top).max(0.0);
    let height = size.1.max(0.0).min(room);
    [x, top, width, height]
}

/// The display `anchor` is on, of `displays` (`[x, y, w, h]` each): the one holding its point, else the nearest.
pub fn display_of(anchor: DropPoint, displays: &[Rect4]) -> Option<Rect4> {
    let distance = |d: &Rect4| {
        let dx = (d[0] - anchor.center_x)
            .max(anchor.center_x - (d[0] + d[2]))
            .max(0.0);
        let dy = (d[1] - anchor.bottom_y)
            .max(anchor.bottom_y - (d[1] + d[3]))
            .max(0.0);
        dx * dx + dy * dy
    };
    displays
        .iter()
        .copied()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

/// A grace window in which the panel ignores losing focus (it opened another window).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeepOpen {
    until: Option<Instant>,
}

impl KeepOpen {
    /// Held for `secs` from now.
    pub fn for_secs(secs: f32) -> KeepOpen {
        KeepOpen::from(Instant::now(), secs)
    }

    /// Held for `secs` from `now` (a test's clock).
    pub fn from(now: Instant, secs: f32) -> KeepOpen {
        let secs = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
        KeepOpen {
            until: Some(now + Duration::from_secs_f32(secs)),
        }
    }

    /// Whether the panel stays open through a blur at `now`.
    pub fn holds_at(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }

    /// Whether it stays open through a blur now.
    pub fn holds(&self) -> bool {
        self.holds_at(Instant::now())
    }
}

/// The main display's height in AppKit points (the flip between AppKit's and GPUI's screen points).
fn main_display_height(mtm: MainThreadMarker) -> Option<f64> {
    let screens = NSScreen::screens(mtm);
    let main = screens.firstObject()?;
    Some(main.frame().size.height)
}

/// The anchor of a status item's button, read from its window's frame (the item's place in the menu bar).
fn button_anchor(button: &NSStatusBarButton, mtm: MainThreadMarker) -> Option<DropPoint> {
    let window = button.window()?;
    let frame = window.frame();
    let flip = main_display_height(mtm)?;
    Some(DropPoint {
        center_x: (frame.origin.x + frame.size.width / 2.0) as f32,
        bottom_y: (flip - frame.origin.y) as f32,
    })
}

pub(super) struct ClickIvars {
    item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    on_click: RefCell<Box<dyn FnMut(DropPoint)>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the target is main-thread-only like its status item.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VulpineTrayClick"]
    #[ivars = ClickIvars]
    pub(super) struct ClickTarget;

    unsafe impl NSObjectProtocol for ClickTarget {}

    impl ClickTarget {
        /// The button's action: a right-click or a control-click opens the menu; any other click reports the anchor.
        #[unsafe(method(click:))]
        fn click(&self, sender: &NSStatusBarButton) {
            let mtm = self.mtm();
            let menu_click = NSApplication::sharedApplication(mtm)
                .currentEvent()
                .is_some_and(|event| {
                    event.r#type() == NSEventType::RightMouseUp
                        || event.modifierFlags().contains(NSEventModifierFlags::Control)
                });
            let ivars = self.ivars();
            if menu_click {
                // The item opens its menu on a click while it has one: lend it the menu for this click.
                ivars.item.setMenu(Some(&ivars.menu));
                // SAFETY: NSControl's own action on the main thread, with no sender (AppKit allows nil).
                unsafe { sender.performClick(None) };
                ivars.item.setMenu(None);
                return;
            }
            if let Some(anchor) = button_anchor(sender, mtm) {
                // The callback is taken out while it runs, so no borrow is held across it: a click it causes itself
                // (Tray::click) finds a no-op instead of a held RefCell, which would abort across the ObjC boundary.
                let mut on_click = ivars.on_click.replace(Box::new(|_| {}));
                on_click(anchor);
                // The no-op that stood in while it ran is dropped.
                drop(ivars.on_click.replace(on_click));
            }
        }
    }
);

impl ClickTarget {
    fn new(mtm: MainThreadMarker, ivars: ClickIvars) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// AppKit's NSEventMask bits for a left and a right mouse up.
const LEFT_UP: u64 = 1 << 2;
const RIGHT_UP: u64 = 1 << 4;

impl Tray {
    /// A click on the item reports its [`DropPoint`] to `on_click` instead of opening the menu (the host opens its
    /// dropdown at [`dropdown_bounds`]); a right-click or a control-click still opens the menu. `false` when the item
    /// has no button.
    pub fn on_click(&mut self, on_click: impl FnMut(DropPoint) + 'static) -> bool {
        let Some(button) = self.item.button(self.mtm) else {
            return false;
        };
        let target = ClickTarget::new(
            self.mtm,
            ClickIvars {
                item: self.item.clone(),
                menu: self.menu.clone(),
                on_click: RefCell::new(Box::new(on_click)),
            },
        );
        self.item.setMenu(None);
        let receiver: &AnyObject = &target;
        // SAFETY: NSControl's own setters, on the main thread; the target outlives the button's use of it (the tray
        // keeps it, and the status item goes when the tray drops). `sendActionOn:` takes an NSEventMask.
        unsafe {
            let _: () = msg_send![&*button, setTarget: receiver];
            let _: () = msg_send![&*button, setAction: sel!(click:)];
            let _: isize = msg_send![&*button, sendActionOn: LEFT_UP | RIGHT_UP];
        }
        self.click = Some(target);
        true
    }

    /// The item's anchor now (`None` without a button or before it is placed in the menu bar).
    pub fn anchor(&self) -> Option<DropPoint> {
        let button = self.item.button(self.mtm)?;
        button_anchor(&button, self.mtm)
    }

    /// Acts as a left click on the item's button (AppKit's own `performClick:`; for tests).
    pub fn click(&self) {
        if let Some(button) = self.item.button(self.mtm) {
            // SAFETY: NSControl's own action on the main thread, with no sender (AppKit allows nil).
            unsafe { button.performClick(None) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Rect4 = [0.0, 0.0, 1512.0, 982.0];
    const MENU_BAR: f32 = 24.0;

    #[test]
    fn a_panel_hangs_centred_under_the_icon() {
        let anchor = DropPoint {
            center_x: 900.0,
            bottom_y: MENU_BAR,
        };
        let b = dropdown_bounds(anchor, (WIDTH, 520.0), MAIN, MARGIN);
        assert_eq!(b, [690.0, MENU_BAR, WIDTH, 520.0]);
    }

    #[test]
    fn at_the_right_edge_it_moves_in_to_the_margin() {
        let anchor = DropPoint {
            center_x: 1490.0,
            bottom_y: MENU_BAR,
        };
        let b = dropdown_bounds(anchor, (WIDTH, 520.0), MAIN, MARGIN);
        assert_eq!(b[0] + b[2], 1512.0 - MARGIN, "{b:?}");
        assert_eq!(b[2], WIDTH);
        let left = dropdown_bounds(
            DropPoint {
                center_x: 10.0,
                bottom_y: MENU_BAR,
            },
            (WIDTH, 520.0),
            MAIN,
            MARGIN,
        );
        assert_eq!(left[0], MARGIN, "{left:?}");
    }

    #[test]
    fn a_tall_panel_stops_above_the_bottom() {
        let anchor = DropPoint {
            center_x: 700.0,
            bottom_y: MENU_BAR,
        };
        let short: Rect4 = [0.0, 0.0, 1280.0, 600.0];
        let b = dropdown_bounds(anchor, panel_size(2000.0), short, MARGIN);
        assert_eq!(b[1], MENU_BAR);
        assert_eq!(b[1] + b[3], 600.0 - MARGIN, "{b:?}");
        assert_eq!(panel_size(2000.0), (WIDTH, MAX_HEIGHT));
        assert_eq!(panel_size(10.0), (WIDTH, MIN_HEIGHT));
    }

    #[test]
    fn on_a_second_display_it_stays_on_that_display() {
        let right: Rect4 = [1512.0, -200.0, 1920.0, 1080.0];
        let anchor = DropPoint {
            center_x: 3420.0,
            bottom_y: -200.0 + MENU_BAR,
        };
        assert_eq!(display_of(anchor, &[MAIN, right]), Some(right));
        let b = dropdown_bounds(anchor, (WIDTH, 520.0), right, MARGIN);
        assert_eq!(b[0] + b[2], 1512.0 + 1920.0 - MARGIN, "{b:?}");
        assert_eq!(b[1], -200.0 + MENU_BAR);
        // A display to the left of the main one has negative x; the clamp holds there too.
        let left: Rect4 = [-1440.0, 0.0, 1440.0, 900.0];
        let anchor = DropPoint {
            center_x: -1430.0,
            bottom_y: MENU_BAR,
        };
        assert_eq!(display_of(anchor, &[MAIN, left]), Some(left));
        assert_eq!(
            dropdown_bounds(anchor, (WIDTH, 300.0), left, MARGIN)[0],
            -1440.0 + MARGIN
        );
    }

    #[test]
    fn a_display_narrower_than_the_panel_narrows_it() {
        let tiny: Rect4 = [0.0, 0.0, 400.0, 300.0];
        let b = dropdown_bounds(
            DropPoint {
                center_x: 200.0,
                bottom_y: MENU_BAR,
            },
            (WIDTH, 520.0),
            tiny,
            MARGIN,
        );
        assert_eq!(
            b,
            [
                MARGIN,
                MENU_BAR,
                400.0 - 2.0 * MARGIN,
                300.0 - MARGIN - MENU_BAR
            ]
        );
    }

    #[test]
    fn keep_open_holds_for_its_seconds_only() {
        let t0 = Instant::now();
        let keep = KeepOpen::from(t0, 1.5);
        assert!(keep.holds_at(t0 + Duration::from_millis(1400)));
        assert!(!keep.holds_at(t0 + Duration::from_millis(1600)));
        assert!(!KeepOpen::default().holds_at(t0), "nothing held by default");
        assert!(!KeepOpen::from(t0, f32::NAN).holds_at(t0 + Duration::from_millis(1)));
    }
}
